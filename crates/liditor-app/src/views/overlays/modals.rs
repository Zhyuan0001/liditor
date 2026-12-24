//! Centered modal prompts, pickers and lists over the editor: go-to, Ex, save-as,
//! filesystem prompts, encoding, LSP locations/peek/code actions, diffs, history,
//! problems, help, Git prompts, discard/commit confirms and the keymap editor.
//!
//! 中文模块导读（各类功能性中小弹窗与底部面板集合：跳行、Ex 命令、另存为、文件树输入、重命名、编码选择、位置列表、Peek 预览、代码操作灯泡、Diff 视图与部分暂存、分支切换、本地历史、Problems 问题面板、快捷键速查帮助、放弃更改确认、键位绑定录制、Git 提交弹窗）：
//! - 这一大堆弹窗共享两个公共外壳：① `floating_layer(s, card)` 负责画半透明背景遮罩（点击遮罩调用 `s.dismiss_overlay()` 一键关闭当前弹窗）并把卡片放在顶部往下 8% 的位置；② `centered_panel` / `modal_card` 负责画统一的毛玻璃圆角卡片背景。
//! - 列表型弹窗通用交互三件套（几乎每个函数里都能看到）：输入框或列表区 `.on_input_key(...)` 里处理 `Key::Up`/`Key::Down` 移动选中下标、`Key::Enter` 执行对应操作并关闭弹窗、`Key::Escape` 关闭并把焦点交还编辑器 `tx.focus("editor", false)`。

use liditor_core::encoding::TextEncoding;
use liditor_ui::commands::COMMANDS;
use liditor_ui::i18n::tr;
use liditor_ui::widgets;
use rune::tok::{self, type_};
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text, text_input};

use crate::app::App;
use crate::files::{self, fs_prompt_title};
use crate::views::{PROBLEMS_H, STATUS_H, TOP_H, modal_card};

// ---------------------------------------------------------------- small prompts

/// A floating glass card over the still-visible editor: a soft scrim (click to dismiss) with the
/// card centered horizontally near the top, like VS Code's quick input.
/// 弹窗通用背景层 + 居中容器：底层铺一个 `absolute(0,0)` 铺满整个内容区的半透明遮罩 `overlay-scrim`（颜色用 `scrim_soft`：深色主题 alpha 0.30、浅色主题 alpha 0.13），点击遮罩任意位置调用 `s.dismiss_overlay()` 取消当前打开的模态浮层；上层卡片紧跟在后加入布局树（在同一父容器里后画的元素排在更上层），从而浮在遮罩之上接收鼠标点击。
pub(crate) fn floating_layer(s: &App, card: El) -> El {
    let p = s.palette_colors();
    let area_h = (s.view_h.get() - TOP_H - STATUS_H).max(120.0);
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_start()
        .pt((area_h * 0.08).clamp(14.0, 64.0))
        .transition(rune::Transition::none())
        .instant_entrances()
        .child(
            el()
                .key("overlay-scrim")
                .transition(rune::Transition::none())
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(liditor_ui::theme::scrim_soft(&p))
                // 点击遮罩即关闭弹窗：`dismiss_overlay()` 按优先级依次关掉当前最上层的模态状态字段（把 `Option` 置 `None` 或把 `bool` 置 false），用户体验与 Esc 关闭一致。
                .on_press(|s: &mut App| s.dismiss_overlay()),
        )
        .child(card)
}

fn centered_panel(s: &App, t: &tok::Theme, width: f32, child: El) -> El {
    floating_layer(s, modal_card(width, t, s).child(child))
}

/// Available height for a scrolling list inside a floating card.
fn list_height(s: &App, reserve: f32, max: f32) -> f32 {
    (s.view_h.get() - TOP_H - STATUS_H - reserve).clamp(96.0, max)
}

/// 跳转到行弹窗（支持输入 `行` 或 `行:列`）：`goto` 输入框按键 Enter 解析并调用 `goto_line_col` 跳转后关闭。
pub(crate) fn goto_view(s: &App, t: &tok::Theme) -> El {
    let Some(input) = &s.goto else { return el() };
    centered_panel(
        s,
        t,
        360.0,
        col()
            .w_full()
            .gap(8.0)
            .child(text(s.t("goto.title")).font(type_::SECTION).color(t.text_secondary))
            .child(
                text_input(input, type_::BODY)
                    .key("goto-input")
                    .single_line()
                    .grow(1.0)
                    .h(28.0)
                    .color(t.text)
                    .placeholder(s.t("goto.placeholder"), t.text_secondary)
                    .on_edit(|s: &mut App| s.goto.as_mut().unwrap())
                    .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                        Key::Enter => {
                            let raw = s.goto.as_ref().map(|g| g.text.trim().to_string()).unwrap_or_default();
                            let mut parts = raw.split(':');
                            let line: usize = parts.next().and_then(|v| v.trim().parse().ok()).unwrap_or(1);
                            let col: usize = parts.next().and_then(|v| v.trim().parse().ok()).unwrap_or(1);
                            s.goto = None;
                            s.goto_line_col(line.max(1), col.max(1));
                            tx.focus("editor", false);
                            true
                        }
                        Key::Escape => {
                            s.goto = None;
                            tx.focus("editor", false);
                            true
                        }
                        _ => false,
                    }),
            ),
    )
}

/// Vim 的 `:` Ex 命令输入小条：Enter 调 `run_ex(&s.ex_text)` 执行 Ex 命令并关闭。
pub(crate) fn ex_view(s: &App, t: &tok::Theme) -> El {
    let Some(input) = &s.ex else { return el() };
    centered_panel(
        s,
        t,
        460.0,
        col()
            .w_full()
            .gap(8.0)
            .child(text(s.t("ex.title")).font(type_::SECTION).color(t.text_secondary))
            .child(
                text_input(input, type_::MONO_CAPTION)
                    .key("ex-input")
                    .single_line()
                    .grow(1.0)
                    .h(28.0)
                    .color(t.text)
                    .placeholder(s.t("ex.placeholder"), t.text_secondary)
                    .on_edit(|s: &mut App| s.ex.as_mut().unwrap())
                    .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                        Key::Enter => {
                            let cmd = s.ex.as_ref().map(|e| e.text.trim().to_string()).unwrap_or_default();
                            s.ex = None;
                            s.run_ex_line(&cmd, tx);
                            true
                        }
                        Key::Escape => {
                            s.ex = None;
                            tx.focus("editor", false);
                            true
                        }
                        _ => false,
                    }),
            )
            .child(text(s.t("ex.hint")).font(type_::SECTION).color(t.text_secondary)),
    )
}

/// 「另存为」输入弹窗：预填当前文件名或建议路径，回车确认后更新当前 `Doc.path`/`name`/`lang` 并用新路径写盘（若是新文件则转正）。切 UTF-8 保存等场景复用。
pub(crate) fn save_as_view(s: &App, t: &tok::Theme) -> El {
    let Some(input) = &s.save_as else { return el() };
    centered_panel(
        s,
        t,
        520.0,
        col()
            .w_full()
            .gap(8.0)
            .child(text(s.t("save_as.title")).font(type_::SECTION).color(t.text_secondary))
            .child(
                text_input(input, type_::MONO_CAPTION)
                    .key("save-as-input")
                    .single_line()
                    .grow(1.0)
                    .h(28.0)
                    .color(t.text)
                    .placeholder(s.t("save_as.placeholder"), t.text_secondary)
                    .on_edit(|s: &mut App| s.save_as.as_mut().unwrap())
                    .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                        Key::Enter => {
                            let raw = s.save_as.as_ref().map(|i| i.text.trim().to_string()).unwrap_or_default();
                            let path = if std::path::Path::new(&raw).is_absolute() { std::path::PathBuf::from(&raw) } else { s.root.join(&raw) };
                            s.save_as = None;
                            s.save_path(path);
                            tx.focus("editor", false);
                            true
                        }
                        Key::Escape => {
                            s.save_as = None;
                            tx.focus("editor", false);
                            true
                        }
                        _ => false,
                    }),
            )
            .child(text(s.t("save_as.hint")).font(type_::SECTION).color(t.text_secondary)),
    )
}

/// 文件树「新建文件 / 新建文件夹 / 重命名 / 删除确认」共用的输入小弹窗：标题随 `FsPrompt.kind` 变化（删除确认提示不可逆风险），回车调用 `apply_fs_prompt`。
pub(crate) fn fs_prompt_view(s: &App, t: &tok::Theme) -> El {
    let Some(p) = &s.fs_prompt else { return el() };
    let title = fs_prompt_title(s.lang, p.kind);
    let target = p.target.to_string_lossy().to_string();
    let mut body = col()
        .w_full()
        .gap(8.0)
        .child(text(title).font(type_::SECTION).color(t.text_secondary))
        .child(
            text(if p.kind == files::FsKind::Delete { format!("{} {target}?", s.t("fs.delete_confirm")) } else { format!("{title}: {target}") })
                .font(type_::LABEL)
                .color(t.text),
        )
        .child(
            text(if p.kind == files::FsKind::Delete { s.t("fs.delete_warning") } else if p.kind == files::FsKind::Rename { s.t("fs.new_name_hint") } else { s.t("fs.name_hint") })
                .font(type_::SECTION)
                .color(t.text_secondary),
        );
    body = if p.kind == files::FsKind::Delete {
        body.child(
            row()
                .gap(8.0)
                .justify_end()
                .child(
                    el()
                        .key("fs-confirm")
                        .role("button")
                        .label(s.t("common.delete"))
                        .h(26.0)
                        .padding(9.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .child(text(s.t("common.delete")).font(type_::SECTION).color(t.text))
                        .on_press_tx(|s: &mut App, tx: &mut Tx| s.apply_fs_prompt(tx)),
                )
                .child(
                    el()
                        .key("fs-cancel")
                        .role("button")
                        .label(s.t("common.cancel"))
                        .h(26.0)
                        .padding(9.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .child(text(s.t("common.cancel")).font(type_::SECTION).color(t.text_secondary))
                        .on_press_tx(|s: &mut App, tx: &mut Tx| s.close_fs_prompt(tx)),
                ),
        )
    } else {
        body.child(
            text_input(&p.input, type_::MONO_CAPTION)
                .key("fs-input")
                .single_line()
                .grow(1.0)
                .h(28.0)
                .color(t.text)
                .placeholder(s.t("fs.placeholder_name"), t.text_secondary)
                .on_edit(|s: &mut App| &mut s.fs_prompt.as_mut().unwrap().input)
                .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                    Key::Enter => {
                        s.apply_fs_prompt(tx);
                        true
                    }
                    Key::Escape => {
                        s.close_fs_prompt(tx);
                        true
                    }
                    _ => false,
                }),
        )
    };
    let body = body.w_full();
    floating_layer(s, modal_card(520.0, t, s).child(body))
}

/// LSP 符号重命名（F2）弹窗：输入新名字按回车调 `submit_rename` 发 LSP rename 请求，服务器返回跨文件 `WorkspaceEdit` 后一次性改完所有引用处。
pub(crate) fn rename_prompt_view(s: &App, t: &tok::Theme) -> El {
    let Some(p) = &s.rename_prompt else { return el() };
    centered_panel(
        s,
        t,
        460.0,
        col()
            .w_full()
            .gap(8.0)
            .child(text(s.t("lsp.rename_title")).font(type_::SECTION).color(t.text_secondary))
            .child(
                text_input(&p.input, type_::MONO_CAPTION)
                    .key("rename-input")
                    .single_line()
                    .grow(1.0)
                    .h(28.0)
                    .color(t.text)
                    .placeholder(s.t("lsp.rename_placeholder"), t.text_secondary)
                    .on_edit(|s: &mut App| &mut s.rename_prompt.as_mut().unwrap().input)
                    .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                        Key::Enter => {
                            s.submit_rename(tx);
                            true
                        }
                        Key::Escape => {
                            s.rename_prompt = None;
                            tx.focus("editor", false);
                            true
                        }
                        _ => false,
                    }),
            )
            .child(text(s.t("save_as.hint")).font(type_::SECTION).color(t.text_secondary)),
    )
}

/// 编码选择弹窗：列出 UTF-8（含/不含 BOM）、UTF-16 LE/BE、GBK、Shift-JIS、Latin-1 等支持编码，根据 `EncodingPrompt.reopen` 决定是「用所选编码重新解码当前文件」还是「把当前文档另存为该编码」。
pub(crate) fn encoding_view(s: &App, t: &tok::Theme) -> El {
    let Some(prompt) = &s.encoding_prompt else { return el() };
    let encodings = [
        TextEncoding::Utf8,
        TextEncoding::Utf16Le,
        TextEncoding::Utf16Be,
        TextEncoding::Gbk,
        TextEncoding::ShiftJis,
        TextEncoding::Latin1,
    ];
    let current = s.docs.get(s.active).map(|d| d.encoding);
    let mut list = col().w_full().gap(3.0);
    for enc in encodings {
        let on = current == Some(enc);
        let label = enc.label().to_string();
        list = list.child(
            el()
                .key(format!("enc-{}", enc.label()))
                .role("button")
                .label(&label)
                .w_full()
                .h(26.0)
                .padding(8.0)
                .radius(5.0)
                .center()
                .fill(if on { s.palette_colors().accent } else { t.control_off })
                .child(text(&label).font(type_::SECTION).color(if on { s.palette_colors().bg } else { t.text }))
                .on_press(move |s: &mut App| {
                    if let Some(p) = s.encoding_prompt.take() {
                        if p.reopen {
                            s.reopen_with_encoding(enc);
                        } else {
                            s.set_save_encoding(enc);
                        }
                    }
                    s.request_focus("editor");
                }),
        );
    }
    let hint = if prompt.reopen { s.t("encoding.reopen_hint") } else { s.t("encoding.save_hint") };
    centered_panel(
        s,
        t,
        380.0,
        col()
            .w_full()
            .gap(8.0)
            .child(text(s.t("encoding.title")).font(type_::SECTION).color(t.text_secondary))
            .child(text(hint).font(type_::SECTION).color(t.text_secondary))
            .child(list),
    )
}

// ---------------------------------------------------------------- lists over the editor

/// 跳转目标列表弹窗（例如 F12 定义在多处有匹配、Shift+F12 查找引用返回多条结果时弹出）：每行显示文件相对路径、行号与该行代码摘要，回车或点击跳转并压入 `nav_back` 历史栈。
pub(crate) fn locations_view(s: &App, t: &tok::Theme) -> El {
    let Some(list) = &s.locations else { return el() };
    let p = s.palette_colors();
    let mut rows = col().w_full().gap(1.0);
    for (i, loc) in list.items.iter().take(200).enumerate() {
        let on = i == list.index;
        let name = files::name_of(&loc.path);
        let dir = loc.path.parent().map(|d| files::pretty(d, &s.root)).unwrap_or_default();
        let position = format!("{}:{}", loc.line + 1, loc.col + 1);
        rows = rows.child(
            row()
                .key(format!("loc-{i}"))
                .role("button")
                .label(&name)
                .w_full()
                .h(26.0)
                .items_center()
                .gap(8.0)
                .padding(6.0)
                .radius(4.0)
                .fill(if on { p.accent.alpha(0.18) } else { p.accent.alpha(0.0) })
                .hover_fill(p.accent.alpha(0.14))
                .motion(rune::Spring::NONE)
                .child(text(&name).font(type_::LABEL).color(t.text))
                .child(text(&dir).font(type_::SECTION).color(t.text_secondary).grow(1.0))
                .child(text(&position).font(type_::SECTION).color(p.accent))
                .on_press(move |s: &mut App| {
                    s.accept_location(i);
                    s.request_focus("editor");
                }),
        );
    }
    let panel = modal_card(520.0, t, s)
        .key("locations-panel")
        .child(
            row().w_full().justify_between().items_center()
                .child(text(s.t(list.title_key)).font(type_::SECTION).color(t.text_secondary))
                .child(text(format!("{}  ·  Esc", list.items.len())).font(type_::SECTION).color(t.text_secondary)),
        )
        .child(col().key("locations-list").w_full().h(((list.items.len().min(12) as f32) * 27.0 + 6.0).clamp(56.0, list_height(s, 140.0, 360.0))).scroll(ScrollSpec { stick_bottom: false }).child(rows));
    floating_layer(s, panel)
}

/// 内联定义预览弹窗（Peek Definition）：只读展示目标位置上下文 24 行文本并高亮目标行，右上角提供「打开文件并跳转」按钮，看定义而不打断当前编辑上下文。
pub(crate) fn peek_view(s: &App, t: &tok::Theme) -> El {
    let Some(peek) = &s.peek else { return el() };
    let p = s.palette_colors();
    let mut lines = col().w_full().gap(1.0);
    for (i, line) in peek.lines.iter().enumerate() {
        let on = i == peek.focus;
        lines = lines.child(
            el()
                .w_full()
                .padding(2.0)
                .radius(3.0)
                .fill(if on { p.accent.alpha(0.18) } else { t.card })
                .child(text(line).font(type_::MONO_CAPTION).color(if on { t.text } else { t.text_secondary })),
        );
    }
    let title = format!(
        "{} — {}:{}",
        s.t("lsp.peek_title"),
        files::name_of(&peek.loc.path),
        peek.loc.line + 1
    );
    let panel = modal_card(520.0, t, s)
        .key("peek-panel")
        .child(
            row().w_full().justify_between().items_center()
                .child(text(&title).font(type_::SECTION).color(p.accent))
                .child(
                    el()
                        .key("peek-close")
                        .role("button")
                        .label(s.t("common.close"))
                        .h(22.0)
                        .padding(8.0)
                        .radius(4.0)
                        .center()
                        .fill(t.control_off)
                        .hover_fill(t.hover)
                        .motion(rune::Spring::NONE)
                        .child(text(s.t("common.close")).font(type_::SECTION).color(t.text))
                        .on_press(|s: &mut App| s.peek = None),
                ),
        )
        .child(col().key("peek-lines").w_full().h(((peek.lines.len().min(16) as f32) * 22.0 + 10.0).clamp(70.0, list_height(s, 150.0, 340.0))).scroll(ScrollSpec { stick_bottom: false }).child(lines))
        .child(text(format!("{}  ·  Esc", files::pretty(&peek.loc.path, &s.root))).font(type_::SECTION).color(t.text_secondary));
    floating_layer(s, panel)
}

/// 代码操作 / 快速修复菜单（灯泡菜单）：列出服务器返回的所有 CodeAction（优先修复 quickfix、重构 refactor、来源整理 source 等），回车或点击执行对应的 `WorkspaceEdit` 或 `executeCommand`。
pub(crate) fn code_actions_view(s: &App, t: &tok::Theme) -> El {
    let Some(actions) = &s.code_actions else { return el() };
    let mut rows = col().w_full().gap(2.0);
    for (i, a) in actions.iter().enumerate() {
        let label = if a.is_preferred { format!("★ {}", a.title) } else { a.title.clone() };
        let sub = a.kind.clone().unwrap_or_default();
        rows = rows.child(
            row()
                .key(format!("action-{i}"))
                .role("button")
                .label(&a.title)
                .w_full()
                .h(28.0)
                .items_center()
                .gap(8.0)
                .padding(7.0)
                .radius(5.0)
                .fill(t.card)
                .hover_fill(t.control_off)
                .child(text(&label).font(type_::LABEL).color(t.text).grow(1.0))
                .child(text(sub).font(type_::SECTION).color(t.text_secondary))
                .on_press(move |s: &mut App| {
                    s.apply_code_action_at(i);
                    s.request_focus("editor");
                }),
        );
    }
    let panel = modal_card(520.0, t, s)
        .key("code-actions-panel")
        .child(
            row().w_full().justify_between().items_center()
                .child(text(s.t("lsp.actions")).font(type_::SECTION).color(t.text_secondary))
                .child(text("Esc").font(type_::SECTION).color(t.text_secondary)),
        )
        .child(rows);
    floating_layer(s, panel)
}

/// 内嵌 Diff 对比视图（顶部标题栏 + 文件改动 Hunk 列表 + 主体 `DiffView` 组件）：
/// 重点看顶部 `!s.diff_hunks.is_empty() && !staged` 这一段「按 Hunk / 按行暂存」工具条（只在查看**未暂存**改动的 Git Diff 时出现！）：每个 hunk 显示 `@@` 头摘要、一个「暂存此块」按钮，以及**逐行勾选区**（只列出 `+`/`-` 变更行并带勾选框 `hunk_line_selected`）——用户勾选想提交的某几行，点「暂存所选行」就会调用 `git_stage_hunk_lines` 生成 `partial_hunk_patch` 只把选中的行写进 Git 暂存区。
pub(crate) fn diff_view(s: &App, k: &rune_kit::Kit, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let view = rune_kit::diff::DiffView::new(|s: &App| &s.diff, |s: &mut App| &mut s.diff).build(s, k);
    let mut root = col()
        .key("diff")
        .w_full()
        .h_full()
        .fill(t.bg)
        .gap(4.0)
        .padding(16.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text(if s.diff_title.is_empty() { s.t("diff.title") } else { s.diff_title.as_str() }).font(type_::TITLE).color(t.text))
                .child(
                    el()
                        .key("diff-close")
                        .role("button")
                        .label(s.t("diff.close"))
                        .h(24.0)
                        .padding(9.0)
                        .radius(5.0)
                        .center()
                        .fill(p.accent)
                        .child(text(s.t("diff.close")).font(type_::SECTION).color(p.bg))
                        .on_press(|s: &mut App| s.diff_open = false),
                ),
        );
    // Per-hunk staging for a single unstaged file diff.
    // 部分暂存工具条显示条件：必须是 Git 文件的「未暂存」对比视图（`staged == false`）才有 hunks 行勾选暂存；如果是「已暂存」对比或「与上次保存对比」，这里就不显示暂存按钮。
    if !s.diff_hunks.is_empty() && s.diff_file.as_ref().is_some_and(|(_, staged)| !staged) {
        let mut hlist = col().w_full().gap(2.0);
        for (i, h) in s.diff_hunks.iter().enumerate() {
            hlist = hlist.child(
                row()
                    .key(format!("hunk-row-{i}"))
                    .w_full()
                    .h(22.0)
                    .items_center()
                    .gap(6.0)
                    .padding(4.0)
                    .radius(4.0)
                    .fill(t.card)
                    .child(text(format!("#{}  {}", i + 1, h.summary)).font(type_::MONO_CAPTION).color(t.text_secondary).grow(1.0))
                    .child(text(format!("+{} -{}", h.adds, h.dels)).font(type_::SECTION).color(t.text_secondary))
                    .child(
                        el()
                            .key(format!("hunk-lines-{i}"))
                            .role("button")
                            .label(s.t("diff.pick_lines"))
                            .h(18.0)
                            .padding(5.0)
                            .radius(4.0)
                            .center()
                            .fill(t.control_off)
                            .hover_fill(t.hover)
                            .child(text(s.t("diff.pick_lines")).font(type_::SECTION).color(t.text_secondary))
                            .on_press(move |s: &mut App| {
                                s.diff_line_open = if s.diff_line_open == Some(i) { None } else { Some(i) };
                            }),
                    )
                    .child(
                        el()
                            .key(format!("hunk-stage-{i}"))
                            .role("button")
                            .label(s.t("diff.stage_hunk"))
                            .h(18.0)
                            .padding(5.0)
                            .radius(4.0)
                            .center()
                            .fill(p.accent)
                            .child(text(s.t("diff.stage_hunk")).font(type_::SECTION).color(p.bg))
                            .on_press(move |s: &mut App| s.git_stage_hunk(i)),
                    ),
            );
        }
        let h = (s.diff_hunks.len().min(3) as f32) * 24.0 + 6.0;
        root = root.child(col().key("diff-hunks").w_full().h(h).gap(2.0).scroll(ScrollSpec { stick_bottom: false }).child(hlist));
    }
    // Per-line staging: click "Lines" on a hunk, toggle the +/- lines, stage the picked subset.
    if let Some(hi) = s.diff_line_open
        && s.diff_file.as_ref().is_some_and(|(_, staged)| !staged)
        && let Some(hunk) = s.diff_hunks.get(hi)
    {
        let mut lines_view = col().w_full().gap(2.0);
        let mut changed = 0usize;
        let mut selected = 0usize;
        for line in &hunk.lines {
            if !matches!(line.tag, '+' | '-') {
                continue;
            }
            let ci = changed;
            changed += 1;
            if line.selected {
                selected += 1;
            }
            let tag = line.tag;
            let content = line.text.clone();
            let is_sel = line.selected;
            let tag_col = if tag == '+' { p.success } else { p.error };
            lines_view = lines_view.child(
                row()
                    .key(format!("hunk-line-{hi}-{ci}"))
                    .role("button")
                    .label(format!("{tag}{content}"))
                    .w_full()
                    .h(20.0)
                    .items_center()
                    .gap(6.0)
                    .padding(6.0)
                    .radius(3.0)
                    .fill(if is_sel { p.accent.alpha(0.22) } else { t.card })
                    .hover_fill(t.control_off)
                    .child(text(tag.to_string()).font(type_::MONO_CAPTION).color(tag_col))
                    .child(text(if is_sel { "✓" } else { "○" }).font(type_::SECTION).color(if is_sel { p.accent } else { t.text_secondary }))
                    .child(text(&content).font(type_::MONO_CAPTION).color(t.text).grow(1.0).truncate())
                    .on_press(move |s: &mut App| s.git_toggle_hunk_line(hi, ci)),
            );
        }
        if changed > 0 {
            let panel_h = (changed.min(6) as f32) * 22.0 + 32.0;
            let head = row()
                .w_full()
                .items_center()
                .gap(6.0)
                .padding(2.0)
                .child(text(format!("{} #{}", s.t("diff.lines_title"), hi + 1)).font(type_::SECTION).color(t.text_secondary).grow(1.0))
                .child(text(format!("{selected}/{changed}")).font(type_::MONO_CAPTION).color(t.text_secondary))
                .child(
                    el()
                        .key(format!("hunk-stage-lines-{hi}"))
                        .role("button")
                        .label(s.t("diff.stage_lines"))
                        .h(18.0)
                        .padding(5.0)
                        .radius(4.0)
                        .center()
                        .fill(p.accent)
                        .child(text(s.t("diff.stage_lines")).font(type_::SECTION).color(p.bg))
                        .on_press(move |s: &mut App| s.git_stage_hunk_lines(hi)),
                );
            root = root.child(
                col()
                    .key("hunk-lines-panel")
                    .w_full()
                    .h(panel_h)
                    .gap(2.0)
                    .child(head)
                    .child(col().key("hunk-lines-scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(lines_view)),
            );
        }
    }
    root.child(col().key("diff-body").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(view))
}

/// Local branch picker opened from the Source Control header.
/// Git 分支选择弹窗：列出本地与远程分支（当前所在分支带标记），支持在输入框输入新分支名直接「创建并切换新分支」。
pub(crate) fn branches_view(s: &App, t: &tok::Theme) -> El {
    let Some(list) = &s.branches else { return el() };
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut rows = col().w_full().gap(2.0);
    if list.is_empty() {
        rows = rows.child(text(s.t("branches.empty")).font(type_::LABEL).color(t.text_secondary).padding(8.0));
    }
    for (i, b) in list.iter().enumerate() {
        let name = b.name.clone();
        let current = b.current;
        let upstream = b.upstream.clone().unwrap_or_default();
        let mut row_el = row()
            .key(format!("branch-row-{i}"))
            .role("button")
            .label(&b.name)
            .w_full()
            .h(26.0)
            .items_center()
            .gap(8.0)
            .padding(6.0)
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if current { p.accent.alpha(0.16) } else { t.card })
            .hover_fill(t.control_off)
            .child(text(if current { "●" } else { "○" }).font(type_::SECTION).color(if current { p.accent } else { t.text_secondary }))
            .child(text(&b.name).font(type_::LABEL).color(if current { p.accent } else { t.text }).grow(1.0))
            .child(text(upstream).font(type_::SECTION).color(t.text_secondary))
            .on_press(move |s: &mut App| s.switch_branch(&name));
        if sf.modern {
            row_el = row_el.continuous_corners();
        }
        rows = rows.child(row_el);
    }
    centered_panel(
        s,
        t,
        420.0,
        col()
            .key("branches-panel")
            .w_full()
            .gap(8.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(text(s.t("branches.title")).font(type_::TITLE).color(t.text))
                    .child(
                        el()
                            .key("branches-close")
                            .role("button")
                            .label(s.t("common.close"))
                            .size(22.0, 22.0)
                            .radius(if sf.modern { 11.0 } else { 4.0 })
                            .center()
                            .fill(t.control_off)
                            .child(text("×").font(type_::LABEL).color(t.text_secondary))
                            .on_press(|s: &mut App| s.branches = None),
                    ),
            )
            .child(text(s.t("branches.hint")).font(type_::SECTION).color(t.text_secondary))
            .child(col().key("branches-list").w_full().h(((list.len().min(8) as f32) * 28.0 + 6.0).clamp(64.0, 220.0)).scroll(ScrollSpec { stick_bottom: false }).child(rows)),
    )
}

/// 本地历史快照列表弹窗：列出当前文件最近 20 次保存时自动记录的时间戳快照，选中某一条可以「对比差异」（打开 Diff 视图）或「恢复此版本」（只改内存缓冲区，不自动写盘）。
pub(crate) fn history_view(s: &App, t: &tok::Theme) -> El {
    let Some(view) = &s.history else { return el() };
    let p = s.palette_colors();
    let mut rows = col().w_full().gap(2.0);
    for (i, (label, _file)) in view.entries.iter().enumerate() {
        rows = rows.child(
            row()
                .w_full()
                .h(30.0)
                .items_center()
                .gap(8.0)
                .padding(6.0)
                .radius(5.0)
                .fill(t.card)
                .child(text(format!("{} {label}", s.t("history.time"))).font(type_::MONO_CAPTION).color(t.text).grow(1.0))
                .child(
                    el()
                        .key(format!("history-compare-{i}"))
                        .role("button")
                        .label(s.t("history.compare"))
                        .h(22.0)
                        .padding(8.0)
                        .radius(4.0)
                        .center()
                        .fill(t.control_off)
                        .child(text(s.t("history.compare")).font(type_::SECTION).color(t.text))
                        .on_press(move |s: &mut App| s.history_compare(i)),
                )
                .child(
                    el()
                        .key(format!("history-restore-{i}"))
                        .role("button")
                        .label(s.t("history.restore"))
                        .h(22.0)
                        .padding(8.0)
                        .radius(4.0)
                        .center()
                        .fill(p.accent)
                        .child(text(s.t("history.restore")).font(type_::SECTION).color(p.bg))
                        .on_press(move |s: &mut App| s.history_restore(i)),
                ),
        );
    }
    let title = format!("{} — {}", s.t("history.title"), files::name_of(&view.path));
    let panel = modal_card(520.0, t, s)
        .key("history-panel")
        .child(
            row().w_full().justify_between().items_center()
                .child(text(&title).font(type_::SECTION).color(t.text_secondary))
                .child(text("Esc").font(type_::SECTION).color(t.text_secondary)),
        )
        .child(col().key("history-list").w_full().h(((s.history.as_ref().map_or(3, |h| h.entries.len()).min(12) as f32) * 27.0 + 6.0).clamp(64.0, list_height(s, 140.0, 360.0))).scroll(ScrollSpec { stick_bottom: false }).child(rows));
    floating_layer(s, panel)
}

// ---------------------------------------------------------------- problems

/// 底部 Problems 问题面板（点击状态栏左下错误/警告计数展开）：列出全部 LSP 诊断（错误红、警告黄、提示蓝），每行显示文件路径、行号和诊断信息，点击某条调用 `goto_diag` 跳到出错位置并选中对应范围。
pub(crate) fn problems_panel(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let list = s.all_diags();
    let caret_line = s
        .docs
        .get(s.active)
        .map(|d| d.edit.text[..d.edit.focus.min(d.edit.text.len())].bytes().filter(|b| *b == b'\n').count() as u32)
        .unwrap_or(0);
    let active_path = s.docs.get(s.active).and_then(|d| d.path.clone());
    let mut rows = col().w_full().gap(1.0);
    if list.is_empty() {
        rows = rows.child(text(s.t("sidebar.outline_empty")).font(type_::SECTION).color(t.text_secondary).padding(6.0));
    }
    for (i, (path, _server, d)) in list.iter().enumerate().take(300) {
        let on = Some(path) == active_path.as_ref() && d.line == caret_line;
        let color = match d.severity {
            1 => p.error,
            2 => p.warning,
            _ => t.text_secondary,
        };
        let marker = if on { "▸" } else { " " };
        let name = files::name_of(path);
        let label = format!("{marker} {:>4}  {}  {}", d.line + 1, name, d.message.lines().next().unwrap_or(""));
        let path_c = path.clone();
        let line = d.line;
        let col = d.col;
        rows = rows.child(
            el()
                .key(format!("prob-{i}"))
                .role("button")
                .label(&label)
                .w_full()
                .h(22.0)
                .items_center()
                .padding(6.0)
                .radius(4.0)
                .fill(if on { p.accent.alpha(0.14) } else { t.card })
                .child(text(label).font(type_::SECTION).color(color))
                .on_press(move |s: &mut App| {
                    let loc = crate::app::Loc { path: path_c.clone(), line, col };
                    s.open_location(&loc);
                    s.problem_at = Some(0);
                }),
        );
    }
    col()
        .key("problems")
        .w_full()
        .h(PROBLEMS_H)
        .gap(4.0)
        .padding(8.0)
        .fill(t.card)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text(format!("{}  {}", s.t("status.problems"), list.len())).font(type_::SECTION).color(t.text_secondary))
                .child(
                    text(format!("F8 / Shift+F8  ·  {}", s.t("common.close")))
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                ),
        )
        .child(col().key("problems-scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(rows))
}

// ---------------------------------------------------------------- help panel

/// 帮助面板（F1 帮助页，`s.help_open` 全屏主区域）：以表格形式列出默认快捷键速查表和 Vim 常用键位说明，方便演示现场忘记快捷键时按一下就能查。
pub(crate) fn help_panel(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let groups = ["file", "edit", "selection", "search", "view", "go", "language", "help"];
    let mut list = col().w_full().gap(4.0);
    for g in groups {
        let group_key = format!("group.{g}");
        let group_label = tr(s.lang, &group_key);
        let mut any = false;
        let mut rows = col().w_full().gap(2.0);
        for cmd in COMMANDS.iter().filter(|c| c.group == g && !c.keys.is_empty()) {
            any = true;
            rows = rows.child(
                row()
                    .w_full()
                    .h(24.0)
                    .items_center()
                    .justify_between()
                    .child(text(cmd.keys.join("  /  ")).font(type_::MONO_CAPTION).color(t.text))
                    .child(text(tr(s.lang, cmd.id)).font(type_::SECTION).color(t.text_secondary)),
            );
        }
        if any {
            list = list.child(
                col()
                    .w_full()
                    .gap(2.0)
                    .child(text(group_label).font(type_::SECTION).color(p.accent).padding(4.0))
                    .child(rows),
            );
        }
    }

    col()
        .key("help")
        .w_full()
        .grow(1.0)
        .h_full()
        .padding(28.0)
        .gap(8.0)
        .fill(t.bg)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text(s.t("help.title")).font(type_::TITLE).color(t.text))
                .child(
                    el()
                        .key("help-close")
                        .role("button")
                        .label(s.t("common.close"))
                        .size(24.0, 24.0)
                        .radius(5.0)
                        .center()
                        .child(text("×").font(type_::LABEL).color(t.text_secondary))
                        .on_press(|s: &mut App| s.help_open = false),
                ),
        )
        .child(text(s.t("help.subtitle")).font(type_::SECTION).color(t.text_secondary))
        .child(col().key("help-scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(list))
}

// ---------------------------------------------------------------- git discard confirm

/// 放弃更改的二次确认弹窗（红色危险操作样式）：明确列出将要放弃磁盘改动的文件（或目录），只有用户点确认按钮才调 `queue_git_discard` 发给 Git worker 执行 `git restore` / 删除未跟踪文件，取消则关闭弹窗。
pub(crate) fn git_discard_view(s: &App, t: &tok::Theme) -> El {
    let Some(req) = &s.git_discard else { return el() };
    let p = s.palette_colors();
    let count = req.paths.len();
    let mut list = col().w_full().gap(2.0);
    for (path, untracked) in req.paths.iter().take(8) {
        let line = if *untracked {
            format!("{}  ({})", path.to_string_lossy(), s.t("git.untracked_tag"))
        } else {
            path.to_string_lossy().to_string()
        };
        list = list.child(text(line).font(type_::MONO_CAPTION).color(t.text));
    }
    if count > 8 {
        list = list.child(text(format!("… +{}", count - 8)).font(type_::SECTION).color(t.text_secondary));
    }
    let body = col()
        .w_full()
        .gap(8.0)
        .child(text(s.t("git.discard_title")).font(type_::SECTION).color(t.text_secondary))
        .child(text(s.t("git.discard_body")).font(type_::LABEL).color(t.text))
        .child(list)
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    el()
                        .key("git-discard-cancel")
                        .role("button")
                        .label(s.t("common.cancel"))
                        .h(26.0)
                        .padding(9.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .child(text(s.t("common.cancel")).font(type_::SECTION).color(t.text_secondary))
                        .on_press(|s: &mut App| s.git_discard = None),
                )
                .child(
                    el()
                        .key("git-discard-confirm")
                        .role("button")
                        .label(s.t("git.discard_confirm"))
                        .h(26.0)
                        .padding(9.0)
                        .radius(5.0)
                        .center()
                        .fill(p.accent)
                        .child(text(s.t("git.discard_confirm")).font(type_::SECTION).color(p.bg))
                        .on_press(|s: &mut App| s.git_confirm_discard()),
                ),
        );
    floating_layer(s, modal_card(480.0, t, s).child(body))
}

// ---------------------------------------------------------------- keymap editor

/// 键盘快捷键自定义面板（可在设置中心或独立弹窗打开）：
/// 打开时先做一次**全表冲突检测**：遍历 `COMMANDS` 算出每个命令实际生效的快捷键列表（`config.keys` 里有用户自定义覆盖就用用户的，否则用默认 `cmd.keys`），把每个组合键（转小写）的出现次数统计进 `counts` 哈希表；某行绑定的键在 `counts` 里出现次数 > 1 就在右侧标红提示「冲突」（不过真正的冲突键在保存/绑定时也会被 `persist_key_override` 自动剔除并写盘）。
/// 点「录制」（Record）按钮把 `s.key_record = Some(i)`，下一次在 `keys::on_key` 第 0 关录下的组合键就被绑定给第 `i` 个命令并持久化到 `config.toml` 的 `[keys]` 表。
pub(crate) fn keymap_view(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut effective: Vec<Vec<String>> = Vec::with_capacity(COMMANDS.len());
    for cmd in COMMANDS.iter() {
        let over: Vec<String> = s.config.keys.iter().filter(|(_, a)| a == cmd.id).map(|(c, _)| c.clone()).collect();
        let keys: Vec<String> = if over.is_empty() { cmd.keys.iter().map(|k| k.to_string()).collect() } else { over };
        for k in &keys {
            *counts.entry(k.to_lowercase()).or_insert(0) += 1;
        }
        effective.push(keys);
    }
    let mut list = col().w_full().gap(2.0);
    for (i, cmd) in COMMANDS.iter().enumerate() {
        let keys = &effective[i];
        let conflict = keys.iter().any(|k| counts.get(&k.to_lowercase()).copied().unwrap_or(0) > 1);
        let recording = s.key_record == Some(i);
        let combo_text = if keys.is_empty() { s.t("keymap.none").to_string() } else { keys.join(" / ") };
        let has_override = s.config.keys.iter().any(|(_, a)| a == cmd.id);
        let record_label = if recording { s.t("keymap.recording") } else { s.t("keymap.record") };
        let mut r = row()
            .key(format!("keymap-row-{i}"))
            .role("listitem")
            .label(cmd.id)
            .w_full()
            .h(26.0)
            .items_center()
            .gap(6.0)
            .padding(4.0)
            .radius(4.0)
            .child(text(s.t(cmd.id)).font(type_::SECTION).color(t.text).w(220.0))
            .child(text(combo_text).font(type_::MONO_CAPTION).color(if keys.is_empty() { t.text_secondary } else { t.text }).grow(1.0))
            .child(if conflict { text(s.t("keymap.conflict")).font(type_::SECTION).color(p.accent).w(40.0) } else { text("").font(type_::SECTION).w(40.0) })
            .child(
                el()
                    .key(format!("keymap-record-{i}"))
                    .role("button")
                    .label(record_label)
                    .h(22.0)
                    .padding(8.0)
                    .radius(4.0)
                    .center()
                    .fill(if recording { p.accent } else { t.control_off })
                    .child(text(record_label).font(type_::SECTION).color(if recording { p.bg } else { t.text }))
                    .on_press(move |s: &mut App| {
                        s.key_record = Some(i);
                    }),
            );
        if has_override {
            r = r.child(
                el()
                    .key(format!("keymap-reset-{i}"))
                    .role("button")
                    .label(s.t("keymap.reset"))
                    .h(22.0)
                    .padding(8.0)
                    .radius(4.0)
                    .center()
                    .fill(t.control_off)
                    .child(text(s.t("keymap.reset")).font(type_::SECTION).color(t.text_secondary))
                    .on_press(move |s: &mut App| {
                        s.persist_key_override(cmd.id, None);
                    }),
            );
        }
        if recording {
            r = r.fill(t.control_off);
        }
        list = list.child(r);
    }
    let hint = if s.key_record.is_some() { s.t("keymap.recording").to_string() } else { s.t("keymap.hint").to_string() };
    let hint_color = if s.key_record.is_some() { p.accent } else { t.text_secondary };
    let card = col()
        .key("keymap")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text(s.t("keymap.title")).font(type_::TITLE).color(t.text))
                .child(
                    el()
                        .key("keymap-close")
                        .role("button")
                        .label(s.t("keymap.close"))
                        .size(24.0, 24.0)
                        .radius(5.0)
                        .center()
                        .child(text("×").font(type_::LABEL).color(t.text_secondary))
                        .on_press(|s: &mut App| {
                            s.key_map_open = false;
                            s.key_record = None;
                        }),
                ),
        )
        .child(text(hint).font(type_::SECTION).color(hint_color))
        .child(col().key("keymap-scroll").w_full().h(list_height(s, 150.0, 380.0)).scroll(ScrollSpec { stick_bottom: false }).child(list));
    floating_layer(s, modal_card(660.0, t, s).child(card))
}

// ---------------------------------------------------------------- settings

/// 快捷 Git 提交弹窗（命令面板 `git commit` 触发）：与侧边栏 SCM 共用 `s.git_commit` 缓冲区，回车或点确认调 `git_commit_now()` 把 commit 任务交给后台 Git 线程。
pub(crate) fn git_commit_view(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    centered_panel(
        s,
        t,
        480.0,
        col()
            .w_full()
            .gap(8.0)
            .child(text(s.t("git.commit_title")).font(type_::SECTION).color(t.text_secondary))
            .child(
                text_input(&s.git_commit, type_::MONO_CAPTION)
                    .key("git-commit-input")
                    .single_line()
                    .grow(1.0)
                    .h(28.0)
                    .color(t.text)
                    .placeholder(s.t("git.commit_placeholder"), t.text_secondary)
                    .on_edit(|s: &mut App| &mut s.git_commit)
                    .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                        Key::Enter => {
                            s.git_commit_now();
                            tx.focus("editor", false);
                            true
                        }
                        Key::Escape => {
                            s.git_prompt = false;
                            tx.focus("editor", false);
                            true
                        }
                        _ => false,
                    }),
            )
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(widgets::chip::<App>("git-amend-toggle", s.t("git.amend"), s.git_amend, &p, |s: &mut App| s.git_amend = !s.git_amend))
                    .child(text(s.t("save_as.hint")).font(type_::SECTION).color(t.text_secondary)),
            ),
    )
}

/// About Liditor dialog: high-resolution brand mark, version, description, developer, project
/// repository (with copy button), licence and technology stack.
/// 关于 Liditor 面板：高分辨率 Logo、版本与简介、开发者、项目仓库（可复制地址）、许可证与技术栈信息。
pub(crate) fn about_view(s: &App, t: &tok::Theme) -> El {
    use liditor_ui::icons;
    let p = s.palette_colors();
    let sf = s.surface_style();
    let version = env!("CARGO_PKG_VERSION");
    let hero = col()
        .w_full()
        .items_center()
        .gap(5.0)
        .child(crate::views::brand_mark(92.0, s))
        .child(text("Liditor").font(type_::TITLE).color(t.text))
        .child(
            el()
                .h(20.0)
                .px(9.0)
                .radius(10.0)
                .center()
                .fill(p.accent.alpha(if p.dark { 0.16 } else { 0.10 }))
                .border(1.0, p.accent.alpha(0.25))
                .child(text(format!("v{version}")).font(type_::MONO_CAPTION).color(p.accent)),
        )
        .child(
            row()
                .w_full()
                .justify_center()
                .child(text(s.t("about.description")).font(type_::SECTION).color(t.text_secondary)),
        );

    let row_radius = if sf.modern { sf.radius_xs } else { 4.0 };
    let info_row = |key: &'static str,
                    icon: &'static rune::Icon,
                    label: String,
                    value: String,
                    copy: bool|
     -> El {
        let mut r = row()
            .key(key)
            .w_full()
            .min_h(42.0)
            .items_center()
            .gap(10.0)
            .padding(7.0)
            .radius(row_radius)
            .fill(if sf.modern { p.text.alpha(0.035) } else { t.control_off })
            .border(1.0, p.text.alpha(0.06))
            .motion(rune::Spring::NONE)
            .child(
                el()
                    .size(28.0, 28.0)
                    .radius(if sf.modern { 8.0 } else { 4.0 })
                    .center()
                    .fill(p.accent.alpha(if p.dark { 0.14 } else { 0.10 }))
                    .child(rune::icon(icon, 15.0).color(p.accent)),
            )
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(1.0)
                    .child(text(label).font(type_::SECTION).color(t.text_secondary))
                    .child(text(value).font(type_::BODY).color(t.text)),
            );
        if copy {
            r = r.child(
                el()
                    .key("about-copy-repo")
                    .role("button")
                    .label(s.t("about.copy_repo").to_string())
                    .h(26.0)
                    .px(9.0)
                    .items_center()
                    .gap(5.0)
                    .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                    .fill(p.accent.alpha(0.14))
                    .hover_fill(p.accent.alpha(0.24))
                    .motion(rune::Spring::NONE)
                    .child(rune::icon(&rune_kit::glyphs::COPY, 12.5).color(p.accent))
                    .child(text(s.t("about.copy_repo")).font(type_::SECTION).color(p.accent))
                    .on_press_tx(|s: &mut App, tx: &mut Tx| {
                        tx.copy("https://github.com/Zhyuan0001/liditor".to_string());
                        s.note = s.t("about.copied").to_string();
                    }),
            );
        }
        if sf.modern {
            r = r.continuous_corners();
        }
        r
    };

    let rows = col()
        .w_full()
        .gap(6.0)
        .child(info_row("about-developer", &icons::USER, s.t("about.developer").to_string(), "Zhyuan0001".to_string(), false))
        .child(info_row(
            "about-project",
            &icons::REPO,
            s.t("about.project").to_string(),
            "github.com/Zhyuan0001/liditor".to_string(),
            true,
        ))
        .child(info_row("about-license", &icons::LICENSE, s.t("about.license").to_string(), s.t("about.license_value").to_string(), false))
        .child(info_row("about-tech", &icons::CPU, s.t("about.tech").to_string(), s.t("about.tech_value").to_string(), false));

    let footer = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(10.0)
        .child(text(s.t("about.copyright")).font(type_::SECTION).color(t.text_secondary.alpha(0.65)))
        .child(
            el()
                .key("about-close")
                .role("button")
                .label(s.t("about.close").to_string())
                .h(30.0)
                .px(16.0)
                .center()
                .radius(if sf.modern { sf.radius_sm } else { 4.0 })
                .fill(p.accent)
                .hover_fill(p.accent)
                .motion(rune::Spring::NONE)
                .child(text(s.t("about.close")).font(type_::SECTION).color(p.bg))
                .on_press_tx(|s: &mut App, tx: &mut Tx| {
                    s.about_open = false;
                    tx.focus("editor", false);
                }),
        );

    let card = modal_card(500.0, t, s)
        .key("about-panel")
        .role("dialog")
        .label(s.t("about.title").to_string())
        .padding(18.0)
        .gap(10.0)
        .child(hero)
        .child(el().w_full().h(1.0).fill(p.text.alpha(0.08)))
        .child(rows)
        .child(footer);
    floating_layer(s, card)
}
