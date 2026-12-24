//! Key matching and dispatch. App-level shortcuts share the command ids from
//! `liditor_ui::commands`, user overrides from `[keys]` run first, and the editor's own callback
//! handles keys that Rune's text field would otherwise consume (`Alt+Left/Right/Up/Down`).
//!
//! 中文模块导读（键盘输入的第一道分发中心：决定按下的键是「打字」「弹窗导航」还是「编辑器命令」）：
//! - 背景知识：Rune 框架对按键有两条派发路径——① 全局窗口回调 `keys::on_key`（本文件，焦点不在普通文本框或未被文本框消费时触发）；② 编辑器文本框自己的按键回调 `keys::editor_key`（编辑器聚焦时，Rune 先把 ↑↓/Enter 等键交给文本框，因此补全列表上下选择、回车接受**必须**在 `editor_overlay_key` 里拦截，否则按 ↑ 就变成移动光标了！）。
//! - `on_key` 里注释标了 `// 0.` 到 `// 8.` 的优先级顺序，顺序就是语义：按键录制器 → 菜单 Escape → 用户自定义 `[keys]` 覆盖 → 各类浮层 Escape 关闭 → 编辑器浮层键 → Tab 软缩进 → Vim 模式状态机 → F1/F2/F8/F12 功能键 → Ctrl/Alt 组合键。

use rune::{Key, KeyEvent, Tx};

use crate::app::App;
use crate::files::{open_save_as, pick_file, pick_folder};
use crate::search_ops::{Palette, Search};
use crate::vim_ops::VimMode;

/// True when a key event matches a shortcut string like `"Ctrl+Shift+P"`.
/// 判断一个 `KeyEvent` 是否匹配形如 `"Ctrl+Shift+P"` 的快捷键字符串：解析修饰键集合（ctrl/shift/alt）并精确比对 `mods`（多按了 Shift 都不会误触不带 Shift 的快捷键），按键名做大小写与别名归一（`esc`/`escape`、`enter`/`return`、空格映射为 `space`）。
pub(crate) fn key_matches(e: &KeyEvent, combo: &str) -> bool {
    let mut want = combo.split('+').map(|p| p.trim().to_ascii_lowercase()).collect::<Vec<_>>();
    let key = want.pop().unwrap_or_default();
    let ctrl = want.iter().any(|m| m == "ctrl");
    let shift = want.iter().any(|m| m == "shift");
    let alt = want.iter().any(|m| m == "alt");
    let name = match &e.key {
        Key::Text(t) if t == " " => "space".into(),
        Key::Text(t) => t.to_ascii_lowercase(),
        Key::Escape => "esc".into(),
        Key::Enter => "enter".into(),
        Key::Tab => "tab".into(),
        Key::Backspace => "backspace".into(),
        Key::Delete => "delete".into(),
        Key::Up => "up".into(),
        Key::Down => "down".into(),
        Key::Left => "left".into(),
        Key::Right => "right".into(),
        Key::PageUp => "pageup".into(),
        Key::PageDown => "pagedown".into(),
        Key::Function(n) => format!("f{n}"),
        _ => return false,
    };
    let named = match name.as_str() {
        "esc" => key == "escape" || key == "esc",
        "enter" => key == "enter" || key == "return",
        _ => key == name,
    };
    // 修饰键严格相等判断：要求按下的修饰键集合与快捷键声明**一模一样**（比如配了 `Ctrl+P`，用户按 `Ctrl+Shift+P` 时这里必须为 false，不会抢后面的命令面板快捷键）。
    named && e.mods.ctrl == ctrl && e.mods.shift == shift && e.mods.alt == alt
}

/// Ctrl/Cmd + a character, with or without Shift/Alt as checked by the caller.
fn ctrl_char(e: &KeyEvent, ch: char) -> bool {
    let typed = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case(&ch.to_string()));
    e.is_command(ch) || typed
}

/// A text input owns the keyboard: the `:` line, find/replace, project search, the palette,
/// go-to-line, save-as, the file-tree prompts and the rename prompt.
/// 判断键盘当前是否归「浮层输入框」所有（`:` 命令行、查找替换、全局搜索、命令面板、跳行、另存为、文件树新建/重命名、重命名符号输入框任一存在即为真）。一旦为真，Vim 普通模式、Tab 缩进等编辑器快捷键全部让路，保证打字不被 Vim 截胡！
pub(crate) fn typing_in_overlay(s: &App) -> bool {
    s.ex.is_some()
        || s.find.is_some()
        || s.search.is_some()
        || s.palette.is_some()
        || s.goto.is_some()
        || s.save_as.is_some()
        || s.fs_prompt.is_some()
        || s.rename_prompt.is_some()
}

fn open_palette(s: &mut App, tx: &mut Tx, commands: bool) {
    s.palette = Some(Palette::new(commands));
    tx.focus("palette-input", false);
}

/// Build a `"Ctrl+Shift+P"`-style combo from a key event, for the keybinding recorder.
/// 把按键事件反向格式化回 `"Ctrl+Shift+P"` 字符串，用于「键盘映射」设置页里的按键录制功能（用户在界面上按一下想绑定的组合键，直接记录成配置文本）。
pub(crate) fn combo_of(e: &KeyEvent) -> Option<String> {
    let name = match &e.key {
        Key::Text(t) if t == " " => "Space".to_string(),
        Key::Text(t) if !t.is_empty() && t.chars().count() == 1 => t.to_ascii_uppercase(),
        Key::Enter => "Enter".into(),
        Key::Tab => "Tab".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Delete".into(),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::Left => "Left".into(),
        Key::Right => "Right".into(),
        Key::PageUp => "PageUp".into(),
        Key::PageDown => "PageDown".into(),
        Key::Function(n) => format!("F{n}"),
        _ => return None,
    };
    let mut parts: Vec<String> = Vec::new();
    if e.mods.ctrl || e.mods.cmd {
        parts.push("Ctrl".into());
    }
    if e.mods.shift {
        parts.push("Shift".into());
    }
    if e.mods.alt {
        parts.push("Alt".into());
    }
    parts.push(name);
    Some(parts.join("+"))
}

/// 全局窗口按键处理器：按文件内编号注释的严格优先级逐关匹配，任何一关返回 `true` 表示「此键已消费，框架不再继续往下传」；全部都不匹配时返回 `false` 交还给 Rune 默认处理（比如普通字符输入）。
pub(crate) fn on_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    // 第 0 关「按键录制」优先级最高：用户在设置页点了「录制快捷键」后，下一次按键无条件归录制器使用（Esc 取消，其余记为组合键写入配置），不能被已绑定的同名快捷键拦截。
    // 0. The keybinding recorder owns the next chord (Esc cancels).
    if let Some(idx) = s.key_record {
        if matches!(e.key, Key::Escape) {
            s.key_record = None;
            return true;
        }
        if let Some(combo) = combo_of(e) {
            if let Some(def) = liditor_ui::commands::COMMANDS.get(idx) {
                s.persist_key_override(def.id, Some(&combo));
                s.note = format!("{}: {combo} → {}", s.t("msg.key_recorded"), s.t(def.id));
            }
            s.key_record = None;
        }
        return true;
    }
    // 1. An open menu swallows Escape.
    if s.menu.is_some() && matches!(e.key, Key::Escape) {
        s.menu = None;
        return true;
    }
    // 第 2 关「用户自定义键位」优先于所有内置快捷键（包括 Ctrl+S、F 系列和 Vim）：这样高级用户可以按自己习惯把任意功能绑成顺手的组合键。
    // 2. User key overrides from `config.toml` `[keys]`.
    let mut custom = None;
    for (combo, action) in &s.config.keys {
        if key_matches(e, combo) {
            custom = Some(action.clone());
            break;
        }
    }
    if let Some(action) = custom {
        s.run_command(&action, tx);
        return true;
    }
    // 3. Overlay dismiss keys (the overlay inputs handle their own typing/Escape; these cover
    //    just the mouse-driven ones).
    if matches!(e.key, Key::Escape) {
        if s.path_menu {
            s.path_menu = false;
            return true;
        }
        if s.about_open {
            s.about_open = false;
            return true;
        }
        if s.settings_open {
            s.settings_open = false;
            return true;
        }
        if s.completions.is_some() {
            s.close_completions();
            return true;
        }
        if s.hover.take().is_some() {
            return true;
        }
        if s.branches.take().is_some() {
            return true;
        }
        if s.peek.take().is_some() {
            return true;
        }
        if s.locations.take().is_some() {
            return true;
        }
        if s.code_actions.take().is_some() {
            return true;
        }
        if s.signature.take().is_some() {
            return true;
        }
        if s.encoding_prompt.take().is_some() {
            return true;
        }
        if s.diff_open {
            s.diff_open = false;
            return true;
        }
        if s.history.take().is_some() {
            return true;
        }
        if s.git_prompt {
            s.git_prompt = false;
            tx.focus("editor", false);
            return true;
        }
        if s.git_discard.take().is_some() {
            return true;
        }
        if s.key_map_open {
            s.key_map_open = false;
            return true;
        }
        // Overlays whose inputs usually handle Escape themselves also close from anywhere
        // (e.g. after clicking a button inside the project search panel).
        if s.replace_preview.take().is_some() {
            return true;
        }
        if s.search.is_some() {
            s.cancel_project_search();
            s.search = None;
            tx.focus("editor", false);
            return true;
        }
        if s.palette.is_some() {
            s.palette = None;
            tx.focus("editor", false);
            return true;
        }
        if s.find.is_some() {
            s.find = None;
            tx.focus("editor", false);
            return true;
        }
    }
    // 编辑器浮层键优先：补全弹窗打开时 ↑↓/Enter/Tab/Esc 优先用于选择补全项，引用位置列表打开时用于上下选择并回车跳转，不能被当成普通移动光标或换行。
    if editor_overlay_key(s, e, tx) {
        return true;
    }
    // Tab 键分流：只在「不在任何浮层输入框里 + （非 Vim 模式 或 Vim 插入模式）」时才当作代码缩进 `insert_soft_tab` / `unindent_current_line`；否则 Tab 可用于焦点切换或 Vim 命令。
    // 5. Soft tabs (Tab / Shift+Tab) in the editor, never in overlays or Vim normal mode.
    if matches!(e.key, Key::Tab) && !e.mods.ctrl && !e.mods.alt && !typing_in_overlay(s) && (!s.vim || s.vim_mode == VimMode::Insert) && !matches!(e.mods.shift, _ if s.menu.is_some()) {
        if !e.mods.shift {
            s.insert_soft_tab();
        } else {
            s.unindent_current_line();
        }
        return true;
    }
    // Vim 状态机接管：开启 Vim 模式且不在浮层输入框时，把键事件交给 `vim_ops.rs` 的 `vim_cmd`（处理 Normal/Visual 模式的移动、operator-pending 操作符、计数前缀等）。
    // 6. Vim normal/visual mode.
    if s.vim && !typing_in_overlay(s) && s.vim_cmd(e, tx) {
        return true;
    }
    // 7. Function keys.
    if let Key::Function(n) = e.key {
        match n {
            1 => {
                open_palette(s, tx, true);
                return true;
            }
            2 => {
                s.run_command("rename symbol", tx);
                return true;
            }
            8 => {
                if !s.diag_list().is_empty() {
                    let delta = if e.mods.shift { -1 } else { 1 };
                    s.step_diagnostic(delta, e.mods.shift);
                    tx.focus("editor", false);
                }
                return true;
            }
            12 => {
                if e.mods.shift {
                    s.request_references();
                } else if e.mods.ctrl || e.mods.cmd {
                    s.request_implementation();
                } else if e.mods.alt {
                    s.request_peek_definition();
                } else {
                    s.request_definition();
                }
                return true;
            }
            _ => {}
        }
    }
    // 8. Ctrl/Alt shortcuts.
    if e.mods.alt && !e.mods.ctrl && !e.mods.cmd && !e.mods.logo {
        if matches!(e.key, Key::Left) {
            s.nav_back();
            return true;
        }
        if matches!(e.key, Key::Right) {
            s.nav_forward();
            return true;
        }
        if matches!(e.key, Key::Up) && !e.mods.shift && !s.vim {
            s.move_current_line(-1);
            return true;
        }
        if matches!(e.key, Key::Down) && !e.mods.shift && !s.vim {
            s.move_current_line(1);
            return true;
        }
        if matches!(e.key, Key::Down) && e.mods.shift {
            s.duplicate_current_line();
            return true;
        }
        if let Key::Text(t) = &e.key {
            if t.eq_ignore_ascii_case("z") && !e.mods.shift {
                s.wrap = !s.wrap;
                s.persist("wrap", if s.wrap { "true" } else { "false" });
                return true;
            }
        }
    }
    if ctrl_char(e, ',') && !e.mods.shift && !e.mods.alt {
        let opening = !s.settings_open;
        s.settings_open = opening;
        s.menu = None;
        s.help_open = false;
        if opening {
            s.request_focus("settings-search");
        }
        return true;
    }
    if (e.mods.cmd || e.mods.ctrl) && e.mods.alt {
        if ctrl_char(e, 'a') && !e.mods.shift {
            s.cycle_aa();
            return true;
        }
        if ctrl_char(e, 'f') && !e.mods.shift {
            s.mono = (s.mono + 1) % liditor_core::config::MONO_NAMES.len();
            s.apply_editor_fonts(tx);
            return true;
        }
        if ctrl_char(e, 'v') && !e.mods.shift {
            s.run_command("toggle vim mode", tx);
            return true;
        }
        if matches!(e.key, Key::Up) {
            if s.add_caret_above() {
                tx.focus("editor", false);
            }
            return true;
        }
        if matches!(e.key, Key::Down) {
            if s.add_caret_below() {
                tx.focus("editor", false);
            }
            return true;
        }
        if ctrl_char(e, 't') && !e.mods.shift {
            s.run_command("workspace symbol", tx);
            return true;
        }
    }
    if e.mods.ctrl || e.mods.cmd {
        // Ctrl 组合键分支里**先判断带 Shift 的组合（如 Ctrl+Shift+P、Ctrl+Shift+S、Ctrl+Shift+F）再判断不带 Shift 的（Ctrl+P、Ctrl+S、Ctrl+F）**，否则按 Ctrl+Shift+P 会先命中 `Ctrl+P` 分支变成「快速打开文件」而不是命令面板！
        // Ctrl+Shift combos first, so they never fall into their unshifted siblings.
        if ctrl_char(e, 'p') && e.mods.shift {
            open_palette(s, tx, true);
            return true;
        }
        if ctrl_char(e, 'p') && !e.mods.shift && !e.mods.alt {
            open_palette(s, tx, false);
            return true;
        }
        if ctrl_char(e, 's') && e.mods.shift {
            open_save_as(s, tx);
            return true;
        }
        if ctrl_char(e, 's') && !e.mods.shift && !e.mods.alt {
            s.run_command("save", tx);
            return true;
        }
        if ctrl_char(e, 'f') && e.mods.shift && !e.mods.alt {
            s.search = Some(Search::new());
            tx.focus("search-input", false);
            return true;
        }
        if ctrl_char(e, 'h') && e.mods.shift && !e.mods.alt {
            s.search = Some(Search::with_replace(true));
            tx.focus("search-input", false);
            return true;
        }
        if ctrl_char(e, 'f') && !e.mods.shift && !e.mods.alt {
            s.open_find(false, tx);
            return true;
        }
        if ctrl_char(e, 'h') && !e.mods.shift && !e.mods.alt {
            s.open_find(true, tx);
            return true;
        }
        if ctrl_char(e, 'r') && e.mods.shift {
            s.run_command("reload from disk", tx);
            return true;
        }
        if ctrl_char(e, 'r') && !e.mods.shift {
            s.run_command("go to symbol", tx);
            return true;
        }
        if ctrl_char(e, 'm') && e.mods.shift {
            s.run_command("problems panel", tx);
            return true;
        }
        if ctrl_char(e, 'g') && !e.mods.shift && !e.mods.alt {
            s.run_command("go to line", tx);
            return true;
        }
        if ctrl_char(e, 't') && e.mods.shift {
            s.run_command("reopen closed tab", tx);
            return true;
        }
        if ctrl_char(e, 't') && !e.mods.shift {
            s.run_command("toggle theme", tx);
            return true;
        }
        if ctrl_char(e, 'e') && !e.mods.shift && !e.mods.alt {
            s.run_command("toggle preview", tx);
            return true;
        }
        if ctrl_char(e, 'k') && e.mods.shift {
            s.run_command("delete line", tx);
            return true;
        }
        if ctrl_char(e, 'k') && !e.mods.shift {
            s.run_command("hover info", tx);
            return true;
        }
        if ctrl_char(e, 'd') && e.mods.shift {
            s.run_command("select all occurrences", tx);
            return true;
        }
        if ctrl_char(e, 'd') && !e.mods.shift {
            s.run_command("select next occurrence", tx);
            return true;
        }
        if ctrl_char(e, 'u') && !e.mods.shift && s.cursor_count() > 1 {
            s.run_command("undo last cursor", tx);
            return true;
        }
        if ctrl_char(e, '/') && !e.mods.shift {
            s.run_command("toggle comment", tx);
            return true;
        }
        if ctrl_char(e, '.') && !e.mods.shift {
            s.run_command("code actions", tx);
            return true;
        }
        if ctrl_char(e, 'l') && !e.mods.shift {
            s.run_command("select line", tx);
            return true;
        }
        if ctrl_char(e, ' ') && e.mods.shift {
            s.run_command("signature help", tx);
            return true;
        }
        if ctrl_char(e, ' ') && !e.mods.shift {
            s.run_command("completion", tx);
            return true;
        }
        if ctrl_char(e, 'b') && !e.mods.shift {
            s.run_command("toggle sidebar", tx);
            return true;
        }
        if ctrl_char(e, 'w') && !e.mods.shift {
            s.run_command("close tab", tx);
            return true;
        }
        if ctrl_char(e, 'n') && !e.mods.shift {
            s.run_command("new file", tx);
            return true;
        }
        if ctrl_char(e, 'o') && e.mods.shift {
            pick_folder(s, tx);
            return true;
        }
        if ctrl_char(e, 'o') && !e.mods.shift {
            pick_file(s, tx);
            return true;
        }
        if ctrl_char(e, 'v') && e.mods.shift && !e.mods.alt {
            tx.read_clipboard(|s: &mut App, content, _tx| {
                let text = content.text().to_string();
                if !text.is_empty() {
                    let d = &mut s.docs[s.active];
                    let (a, b) = d.edit.range();
                    d.edit.set_selection(a.min(b), a.max(b));
                    d.edit.insert(&text);
                    d.folds_dirty = true;
                    s.mark_edited();
                    s.note = s.t("msg.pasted").to_string();
                }
            });
            return true;
        }
        if e.is_command('=') || e.is_command('+') {
            s.run_command("zoom in", tx);
            return true;
        }
        if e.is_command('-') {
            s.run_command("zoom out", tx);
            return true;
        }
        if e.is_command('0') {
            s.run_command("reset zoom", tx);
            return true;
        }
        if ctrl_char(e, '\\') && !e.mods.shift {
            s.run_command("toggle split", tx);
            return true;
        }
    }
    if e.mods.shift && e.mods.alt && matches!(&e.key, Key::Text(t) if t.eq_ignore_ascii_case("f")) {
        s.format_document();
        return true;
    }
    false
}

/// Keys delivered to the focused code editor before Rune's built-in text-field motions.
/// Overlay keys that must run before the editor text field's built-in key handling.
///
/// Rune routes keys to the focused text input before falling back to `App::on_key`. With the
/// editor focused (the normal case for LSP completions, reference lists and code actions),
/// `Up`/`Down` move the caret and `Enter` inserts a newline unless `editor_key` handles them here.
/// 编辑器聚焦时的「浮层优先键」拦截器（既被 `on_key` 调用，也被编辑器控件的 `editor_key` 回调最开头调用）：
/// 解决的核心问题：当代码编辑器有焦点时，Rune 默认会把 ↑/↓/Enter 直接交给文本缓冲区移动光标或插入换行；而补全弹窗、引用列表、代码操作菜单浮在编辑器上方时，用户按 ↑↓/Enter 明明是想**操作弹窗**。所以这里在文本框动作发生前抢先匹配并 `return true` 消费掉。
pub(crate) fn editor_overlay_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    // Lists driven by the mouse also answer Enter/Up/Down so they stay keyboard reachable.
    if s.locations.is_some() {
        match e.key {
            Key::Down => {
                if let Some(l) = &mut s.locations {
                    l.index = (l.index + 1).min(l.items.len().saturating_sub(1));
                }
                return true;
            }
            Key::Up => {
                if let Some(l) = &mut s.locations {
                    l.index = l.index.saturating_sub(1);
                }
                return true;
            }
            Key::Enter => {
                let idx = s.locations.as_ref().map(|l| l.index).unwrap_or(0);
                s.accept_location(idx);
                tx.focus("editor", false);
                return true;
            }
            _ => {}
        }
    }
    if s.code_actions.is_some() && matches!(e.key, Key::Enter) {
        s.apply_code_action_at(0);
        tx.focus("editor", false);
        return true;
    }
    // 4. Completion popup keys take priority over editor typing.
    if s.completions.is_some() {
        match e.key {
            Key::Enter | Key::Tab => {
                let idx = s.completions.as_ref().map(|c| c.index).unwrap_or(0);
                s.accept_completion(idx);
                return true;
            }
            Key::Up => {
                s.move_completion(-1);
                return true;
            }
            Key::Down => {
                s.move_completion(1);
                return true;
            }
            Key::Escape => {
                s.close_completions();
                return true;
            }
            _ => {}
        }
    }
    false
}

pub(crate) fn editor_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.key_record.is_none() && editor_overlay_key(s, e, tx) {
        return true;
    }
    // Smart selection expansion / shrinking (LSP selectionRange with a local fallback).
    if e.mods.shift && e.mods.alt && !e.mods.ctrl && !e.mods.cmd && !e.mods.logo {
        match e.key {
            Key::Right => {
                s.expand_selection(true);
                return true;
            }
            Key::Left => {
                s.expand_selection(false);
                return true;
            }
            _ => {}
        }
    }
    // The text field reads Alt+Left/Right as word/line moves; our navigation and line moves
    // must win while the editor is focused.
    if e.mods.alt && !e.mods.shift && !e.mods.ctrl && !e.mods.cmd && !e.mods.logo {
        match e.key {
            Key::Left => {
                s.nav_back();
                return true;
            }
            Key::Right => {
                s.nav_forward();
                return true;
            }
            Key::Up if !s.vim => {
                s.move_current_line(-1);
                return true;
            }
            Key::Down if !s.vim => {
                s.move_current_line(1);
                return true;
            }
            _ => {}
        }
    }
    if matches!(e.key, Key::Tab)
        && !e.mods.ctrl
        && !e.mods.cmd
        && !e.mods.alt
        && !e.mods.logo
        && s.config.snippets
        && (!s.vim || s.vim_mode == VimMode::Insert)
        && s.expand_snippet_at_caret()
    {
        return true;
    }
    if !s.vim {
        return false;
    }
    if s.vim_mode == VimMode::Insert && !matches!(e.key, Key::Escape) {
        return false;
    }
    s.vim_cmd(e, tx)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{CompletionState, SESSION_IO_LOCK, test_app};
    use liditor_lsp::protocol;
    use serde_json::json;

    fn dup_popup(app: &mut App, uri: &str) {
        let items = protocol::parse_completion(&json!([
            {"label": "dupitem", "textEdit": {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}}, "newText": "first_choice"}},
            {"label": "dupitem", "textEdit": {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}}, "newText": "second_choice"}}
        ])).items;
        let popup_gen = app.completion_gen + 1;
        app.completion_gen = popup_gen;
        app.completions = Some(CompletionState { items, index: 0, uri: uri.to_string(), popup_gen });
    }

    fn ev(key: Key) -> KeyEvent {
        KeyEvent { key, mods: rune::Mods::default() }
    }

    #[test]
    fn editor_key_navigates_and_accepts_completion_before_textbox() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("liditor-keys-comp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pa = dir.join("a.rs");
        std::fs::write(&pa, "fn main() {}\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        let uri = liditor_lsp::protocol::path_to_uri(&pa);
        let mut tx = Tx::default();

        dup_popup(&mut app, &uri);
        // Regression: when the editor text field is focused, Down must move the popup selection
        // rather than reaching keys::on_key after the textbox has already moved the caret.
        assert!(editor_key(&mut app, &ev(Key::Down), &mut tx));
        assert_eq!(app.completions.as_ref().unwrap().index, 1, "Down must select item 1 in completion popup");
        assert_eq!(app.docs[0].edit.text, "fn main() {}\n", "Down must not edit or move completion target");

        assert!(editor_key(&mut app, &ev(Key::Enter), &mut tx));
        assert!(app.completions.is_none(), "Enter accepts and closes popup");
        assert!(app.docs[0].edit.text.contains("second_choice main() {}"), "Enter inserts selected item: {:?}", app.docs[0].edit.text);
        assert!(!app.docs[0].edit.text.contains("first_choice"));

        // Tab also accepts a completion from the focused editor without inserting a tab.
        dup_popup(&mut app, &uri);
        assert!(editor_key(&mut app, &ev(Key::Tab), &mut tx));
        assert!(app.completions.is_none());
        assert!(app.docs[0].edit.text.contains("first_choice"), "Tab inserts item 0: {:?}", app.docs[0].edit.text);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn editor_key_escape_closes_only_completion_popup() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("liditor-keys-esc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pa = dir.join("a.rs");
        std::fs::write(&pa, "let x = 1;\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        let uri = liditor_lsp::protocol::path_to_uri(&pa);
        let mut tx = Tx::default();

        dup_popup(&mut app, &uri);
        assert!(editor_key(&mut app, &ev(Key::Escape), &mut tx));
        assert!(app.completions.is_none(), "Escape closes completion popup");
        assert_eq!(app.docs[0].edit.text, "let x = 1;\n");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
