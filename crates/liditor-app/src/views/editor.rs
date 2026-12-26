//! Editor surface, welcome screen, Markdown preview and the LSP hover/completion overlays.
//!
//! 中文模块导读（编辑器主体区域视图：代码编辑框 `editor_doc`、Markdown 预览 `preview_pane`、缩略图 `minimap`、吸顶作用域头 `sticky_scroll`、欢迎页、以及紧贴光标的补全/悬停/签名浮窗 `lsp_overlay`）：
//! - 最重要的绑定关系都在 `editor_doc` 后半段的链式调用里：`CodeEditor::new(&d.edit)` 直接把 Rune 的文本编辑器绑定到 `Doc.edit`；`.on_edit(...)` 指定底层编辑的是哪个缓冲区；`.on_change(...)` 每次文本变化后调 `after_editor_change(idx)` 同步脏标记/折叠/预览；`.on_key(keys::editor_key)` 把编辑器内部按键先送到我们的补全拦截器再交给文本框。
//! - 性能细节（答辩可讲）：文本装饰（彩虹括号、缩进参考线、同词高亮、诊断波浪线底色）用 `RefCell<DecorCache>` 缓存，**只有文本、主题色、语言或 tab 宽度真的变了才重算**，并且超过 300KB 的大文件自动关闭重型装饰保证输入不卡。

use liditor_core::config::MinimapMode;
use liditor_editor::decorations;
use liditor_editor::minimap;
use liditor_ui::theme;
use rune::tok::{self, type_};
use rune::{El, ScrollSpec, Tx, col, el, row, text};
use rune_kit::syntax::{Paint, Syntax};
use rune_kit::{CodeEditor, Kit, Markdown};

use crate::app::App;
use crate::keys;
use crate::vim_ops::VimMode;

/// The code editor for buffer `idx`: syntax theme, diagnostics, Vim block cursor, wrap, tab
/// width and the full-width/height fill. The single-pane editor uses the key `editor`; the
/// split pane uses `editor-2` and the optional third pane `editor-3`.
/// 为 `docs[idx]` 构建一个代码编辑器控件（主窗格、分栏窗格和 Markdown 上下对照模式都复用它）。
/// 装饰层叠加顺序（`spans` 列表后面的样式与前面的叠加）：先放诊断错误/警告底色波浪线 → 缓存的彩虹括号与缩进参考线 → 非查找态且非 Vim Normal 时的光标下「同词高亮」→ 查找匹配项高亮（当前选中那条透明度更高 0.42，其余 0.20）→ Vim Normal 模式下的块状光标反色覆盖 → Visual Block 矩形选区底色。
/// 折叠与 Git 标记：`.folds(folds)` 传折叠标题行与展开状态，点击行号旁小三角回调 `toggle_fold_line`；`.change_marks` 把后台 Git 计算的相对 HEAD 改动行映射成左侧彩色修改条（0 修改黄/橙、1 新增绿、2 删除红）。
pub(crate) fn editor_doc(s: &App, idx: usize, k: &Kit, t: &tok::Theme, height: f32, width: Option<f32>) -> El {
    let Some(d) = s.docs.get(idx) else { return el() };
    let p = s.palette_colors();
    let marks = d.path.as_deref().map(|path| s.diag_marks(path)).unwrap_or_default();
    let mut spans = decorations::diagnostic_spans(&d.edit.text, &marks, p.error, p.warning, p.info);
    // Large documents skip the whole-text decoration passes each frame (bracket rainbow, word
    // highlight, indent guides): finding, diagnostics and syntax still work.
    let heavy_ok = d.edit.text.len() <= 300 * 1024;
    // 大文件保护线：文档超过 300KB 时跳过彩虹括号、缩进参考线和同词高亮这些 O(n) 重装饰计算，只保留必要诊断与查找高亮——防止打开大型生成文件（如几千行的 bundle.js）时每次敲键都卡帧。
    if heavy_ok {
        let palette = s.palette_colors();
        let colors = [palette.accent, palette.control, palette.type_];
        let guide_color = palette.text.alpha(0.09);
        let tab_width = s.config.tab_width.max(1);
        let mut cache = s.decor_cache.borrow_mut();
        let same_base = cache.doc == idx
            && cache.text == d.edit.text
            && cache.colors == colors
            && cache.lang == d.lang
            && cache.guide_color == guide_color
            && cache.tab_width == tab_width
            && cache.indent_guides == s.config.indent_guides;
        // 装饰缓存命中判断：文档下标、全文内容、主题色、语言、参考线颜色、tab 宽度、开关全部与上次计算一致时直接复用 `cache.base` 里的样式区间，不重跑括号/缩进扫描。
        if same_base {
            spans.extend(cache.base.iter().cloned());
        } else {
            let mut base = Vec::new();
            for span in decorations::bracket_color_spans(&d.edit.text, colors, 4000, d.lang) {
                base.push(span);
            }
            if s.config.indent_guides {
                for span in decorations::indent_guide_spans(&d.edit.text, tab_width, guide_color, 8000) {
                    base.push(span);
                }
            }
            cache.doc = idx;
            cache.text = d.edit.text.clone();
            cache.colors = colors;
            cache.lang = d.lang;
            cache.guide_color = guide_color;
            cache.tab_width = tab_width;
            cache.indent_guides = s.config.indent_guides;
            cache.word_doc = usize::MAX;
            cache.base = base;
            spans.extend(cache.base.iter().cloned());
        }
        if idx == s.active
            && s.find.is_none()
            && !(s.vim && s.vim_mode == VimMode::Normal)
        {
            let (a, b) = d.edit.range();
            if a == b {
                let focus = d.edit.focus;
                let same_word = cache.word_doc == idx && cache.word_focus == focus && cache.word_accent == colors[0] && cache.text == d.edit.text;
                if !same_word {
                    cache.word = decorations::word_highlight_spans(&d.edit.text, focus, colors[0].alpha(0.13), 500);
                    cache.word_doc = idx;
                    cache.word_focus = focus;
                    cache.word_accent = colors[0];
                }
                spans.extend(cache.word.iter().cloned());
            }
        }
    }
    if idx == s.active {
        if let Some(f) = &s.find {
            for (k, (a, b)) in f.matches.iter().take(2000).enumerate() {
                let alpha = if k == f.index { 0.42 } else { 0.20 };
                spans.push(rune::Span::new(*a, *b).bg(p.accent.alpha(alpha), 0.0));
            }
        }
    }
    if s.vim && idx == s.active && s.vim_mode == VimMode::Normal {
        if let Some(span) = decorations::vim_cursor_span(&d.edit.text, d.edit.focus, p.text, p.bg) {
            spans.push(span);
        }
    }
    if s.vim && idx == s.active && s.vim_mode == VimMode::VisualBlock {
        for (a, b) in s.vim_block_ranges() {
            spans.push(rune::Span::new(a, b).bg(p.accent.alpha(0.28), 0.0));
        }
    }
    let folds: Vec<rune_kit::code_editor::FoldMarker> = d
        .folds
        .iter()
        .map(|r| rune_kit::code_editor::FoldMarker { line: r.start_line, collapsed: d.fold_state.is_collapsed(r.start_line) })
        .collect();
    let change_marks: Vec<rune_kit::code_editor::ChangeMark> = if idx == s.active {
        s.git_marks
            .iter()
            .map(|(line, kind)| rune_kit::code_editor::ChangeMark {
                line: *line,
                color: match kind {
                    0 => p.warning,
                    1 => p.success,
                    _ => p.error,
                },
            })
            .collect()
    } else {
        Vec::new()
    };
    let mm_lines = 1 + d.edit.text.bytes().filter(|b| *b == b'\n').count();
    let mm_track_h = ((height - 8.0).min(mm_lines as f32 * 3.0)).max(1.0);
    let mm_off = s.minimap_offset.clone();
    let mm_frac = s.minimap_height_frac.clone();
    let scroll_share = if idx == s.active { Some(s.editor_scroll.clone()) } else { None };
    let scroll_wake = if idx == s.active { s.wake.clone() } else { None };
    let mut e = CodeEditor::new(&d.edit)
        .label(&d.name)
        .language_opt(d.lang.map(str::to_string))
        .syntax_theme(s.syntax_theme())
        .line_numbers(true)
        .highlight_active_line(true)
        .highlight_matching_brackets(true)
        .auto_indent(true)
        .auto_close_pairs(true)
        .read_only(d.read_only)
        .tab_width(s.config.tab_width)
        .plain()
        .scroll_bar(true)
        .wrap(s.wrap)
        .height(height)
        .spans(spans)
        .folds(folds)
        .description(if change_marks.is_empty() {
            String::new()
        } else {
            let n = change_marks.len();
            format!("{n} change mark{}", if n == 1 { "" } else { "s" })
        })
        .change_marks(change_marks)
        .on_fold_toggle(move |s: &mut App, line: u32| s.toggle_fold_line(idx, line))
        .on_vertical_scroll(move |off, max, viewport| {
            if let Some(sc) = &scroll_share {
                sc.set(off);
            }
            // 滚动动画的最后一帧不会再触发下一次 poll：主动唤醒一帧，让吸顶作用域头按最终偏移刷新。
            if let Some(w) = &scroll_wake {
                w();
            }
            let total = max + viewport;
            if total > 0.5 {
                let frac = (viewport / total).clamp(0.02, 1.0);
                mm_frac.set(frac);
                mm_off.set([0.0, ((off / total) * mm_track_h).clamp(0.0, mm_track_h * (1.0 - frac))]);
            } else {
                mm_frac.set(1.0);
                mm_off.set([0.0, 0.0]);
            }
        })
        // 编辑器按键钩子：编辑器有焦点时，按键先走 `keys::editor_key`（里面第一步就是 `editor_overlay_key` 处理补全弹窗的 ↑↓/Enter/Esc 与引用列表导航），未被浮层消费的键再由 Rune 文本框默认处理。
        .on_key(keys::editor_key)
        .field_menu(
            move |s: &mut App, ctx: &rune::FieldMenuContext, _default_menu: rune::PopupMenu| {
                let item = |id: &str, label: &str, keys: &str| {
                    let item = rune::PopupItem::new(id, label);
                    match keys.parse::<rune::Shortcut>() {
                        Ok(sc) => item.key_equivalent(sc),
                        Err(_) => item,
                    }
                };
                let (a, b) = ctx.selection();
                let selected = a != b;
                let read_only = s.docs.get(idx).is_some_and(|d| d.read_only);
                rune::PopupMenu::new()
                    .item(item("liditor.definition", s.t("ctx.definition"), "F12"))
                    .item(item("liditor.references", s.t("ctx.references"), "Shift+F12"))
                    .item(item("liditor.rename", s.t("ctx.rename"), "F2"))
                    .item(item("liditor.format", s.t("ctx.format"), "Shift+Alt+F"))
                    .separator()
                    .item(item("liditor.compare", s.t("ctx.compare"), ""))
                    .item(item("liditor.commands", s.t("ctx.commands"), "Ctrl+Shift+P"))
                    .separator()
                    .item(rune::PopupItem::new("cut", s.t("ctx.cut")).enabled(selected && !read_only))
                    .item(rune::PopupItem::new("copy", s.t("ctx.copy")).enabled(selected))
                    .item(rune::PopupItem::new("paste", s.t("ctx.paste")).enabled(!read_only))
                    .item(rune::PopupItem::new("select-all", s.t("ctx.select_all")))
            },
            |s: &mut App, id: &str, _ctx: &rune::FieldMenuContext, tx: &mut rune::Tx| {
                let cmd = match id {
                    "liditor.definition" => "go to definition",
                    "liditor.references" => "go to references",
                    "liditor.rename" => "rename symbol",
                    "liditor.format" => "format document",
                    "liditor.compare" => "compare with saved",
                    "liditor.commands" => "command palette",
                    _ => return,
                };
                s.run_command(cmd, tx);
            },
        )
        // 数据绑定核心：告诉 Rune 控件「这个视图对应的是 `App.docs[idx].edit` 这块 `TextEdit` 数据」，打字直接写进该缓冲区；`.on_change` 随后触发 `after_editor_change` 通知 LSP 增量同步与状态更新；`.on_focus_change` 在编辑器失去焦点时触发「失焦自动保存」（若开启）。
        .on_edit(move |s: &mut App| &mut s.docs[idx].edit)
        .on_change(move |s: &mut App, _tx| s.after_editor_change(idx))
        .on_focus_change(|s: &mut App, focused, _tx| {
            if !focused {
                s.maybe_autosave_for_blur();
            }
        })
        .build(k)
        .key(if idx == s.active { "editor" } else if s.split == Some(idx) { "editor-2" } else { "editor-3" });
    if let Some(w) = width {
        e = e.w(w);
    } else {
        e = e.w_full();
    }
    e.fill(t.bg)
}

/// Pinned enclosing scope headers for the active editor, drawn over the top edge of the code
/// surface while the header lines have scrolled out of view. Styled to read as a continuation of
/// the editor (same code background, monospace face, indentation indent and hairline border) and
/// constrained to the editor width so it never covers the minimap. Clicking a row jumps back.
/// 编辑器顶部「吸顶作用域头」：把外层函数/结构体标题钉在可视区上沿，背景/字体/缩进与编辑区统一，宽度不含小地图；点击跳回定义行。
pub(crate) fn sticky_scroll(s: &App, t: &tok::Theme, width: f32) -> El {
    let lines: Vec<u32> = s.sticky_headers.borrow().clone();
    let Some(d) = s.docs.get(s.active) else { return col().w(0.0).h(0.0) };
    if lines.is_empty() || d.edit.text.len() > 512 * 1024 || width <= 0.0 {
        return col().w(0.0).h(0.0);
    }
    let style = s.kit().ty.mono;
    let line_h = style.line_px().max(1.0);
    let p = s.palette_colors();
    let bg = p.bg;
    let st = s.syntax_theme();
    let text_lines = liditor_core::text::line_count(&d.edit.text).max(1);
    let digits = text_lines.to_string().len().max(2);
    let digits_w = rune::text::measure(&"8".repeat(digits), &[], style, None).0;
    let fold_w = if d.folds.is_empty() { 0.0 } else { 14.0 };
    // 与 CodeEditor 的 gutter（数字宽 + 两侧 10pt 内边距 + 折叠列 14pt）及 code-pane 左内边距 10pt 对齐，文字带原始缩进直接落在代码列上。
    let code_x = (digits_w + 20.0).ceil() + fold_w + 10.0;
    let mut stack = col().key("sticky-scroll").w(width).shrink().fill(bg).shadow(5.0, 14.0, theme::shadow(&p));
    for (i, line) in lines.iter().enumerate() {
        let row_line = *line as usize;
        let pl = minimap::preview_lines(&d.edit.text, row_line, d.lang, 0, usize::MAX).pop();
        let raw = pl.as_ref().map(|x| x.text.clone()).unwrap_or_default();
        let label = if raw.is_empty() { " ".to_string() } else { raw };
        let spans: Vec<rune::Span> = pl
            .as_ref()
            .map(|x| {
                st.spans(&x.highlights, 0)
                    .into_iter()
                    .filter_map(|mut sp| {
                        let s0 = (sp.start as usize).min(label.len());
                        let e0 = (sp.end as usize).min(label.len());
                        if s0 >= e0 {
                            return None;
                        }
                        sp.start = s0 as u32;
                        sp.end = e0 as u32;
                        Some(sp)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let target = row_line + 1;
        stack = stack.child(
            row()
                .key(format!("sticky-line-{i}"))
                .role("button")
                .label(label.trim())
                .w_full()
                .h(line_h)
                .items_center()
                .pl(code_x)
                .pr(10.0)
                .fill(bg)
                .border_sides([2.0, 0.0, 0.0, 0.0], p.accent.alpha(0.38))
                .hover_fill(p.accent.alpha(if p.dark { 0.12 } else { 0.09 }))
                .motion(rune::Spring::NONE)
                .child(text(&label).font(style).color(t.text).spans(spans).grow(1.0).truncate())
                .on_press(move |s: &mut App| s.goto_line_col(target, 1)),
        );
    }
    stack = stack.child(el().w(width).h(1.0).fill(p.text.alpha(0.10)));
    stack.pin(Some(0.0), Some(0.0), None, None)
}

/// Right-pane empty state shown when every tab is closed but the workspace (left explorer) stays
/// open: a compact prompt with the three ways to get back to editing, never the full start page.
pub(crate) fn empty_editor(s: &App, t: &tok::Theme, pane_h: f32) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let btn = |key: &'static str, label: String, primary: bool, icon: &'static rune::Icon| -> El {
        let mut b = row()
            .key(key)
            .role("button")
            .label(&label)
            .h(32.0)
            .px(13.0)
            .items_center()
            .gap(7.0)
            .radius(if sf.modern { sf.radius_sm } else { 4.0 })
            .fill(if primary { p.accent } else if sf.modern { p.text.alpha(0.06) } else { t.control_off })
            .border(1.0, if primary { p.accent } else { p.text.alpha(0.10) })
            .hover_fill(if primary { p.accent } else { p.text.alpha(0.12) })
            .motion(rune::Spring::NONE)
            .child(rune::icon(icon, 13.5).color(if primary { p.bg } else { t.text }))
            .child(text(&label).font(type_::SECTION).color(if primary { p.bg } else { t.text }));
        if sf.modern {
            b = b.continuous_corners();
        }
        b
    };
    let new_btn = btn("empty-new", s.t("empty.new").to_string(), true, &liditor_ui::icons::NEW_FILE).on_press(|s: &mut App| s.new_doc());
    let open_btn = btn("empty-open-file", s.t("empty.open").to_string(), false, &liditor_ui::icons::OPEN_FILE)
        .on_press_tx(|s: &mut App, tx: &mut Tx| crate::files::pick_file(s, tx));
    let goto_btn = btn("empty-goto-file", s.t("empty.goto").to_string(), false, &liditor_ui::icons::GOTO_FILE).on_press_tx(|s: &mut App, tx: &mut Tx| {
        s.palette = Some(crate::search_ops::Palette::new(false));
        tx.focus("palette-input", false);
    });
    col()
        .key("editor-empty")
        .w_full()
        .h(pane_h)
        .items_center()
        .justify_center()
        .gap(8.0)
        .child(crate::views::brand_mark(108.0, s))
        .child(text("Liditor").font(type_::TITLE).color(t.text))
        .child(text(s.t("empty.no_file")).font(type_::BODY).color(t.text_secondary))
        .child(text(s.t("empty.hint")).font(type_::SECTION).color(t.text_secondary.alpha(0.82)))
        .child(el().h(6.0))
        .child(row().items_center().gap(8.0).child(new_btn).child(open_btn).child(goto_btn))
}

/// Start / welcome page shown for the startup welcome tab: a clean single column with the
/// primary actions (with shortcut chips) and recent workspaces, in the spirit of Winc/VS Code.
/// 欢迎页（空工作区或无打开文件时展示）：展示 Logo、中英文标语、常用快捷键速查卡片（新建、打开、命令面板、全局搜索、终端/运行等）与最近工作区/最近文件入口，点击即触发对应命令。
pub(crate) fn welcome(s: &App, t: &tok::Theme, pane_h: f32) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let radius = if sf.modern { sf.radius_xs } else { 4.0 };
    let badge = |icon: &'static rune::Icon| {
        let mut b = el()
            .size(24.0, 24.0)
            .radius(if sf.modern { 7.0 } else { 4.0 })
            .center()
            .fill(p.accent.alpha(if p.dark { 0.15 } else { 0.10 }))
            .border(1.0, p.accent.alpha(0.20))
            .motion(rune::Spring::NONE)
            .child(rune::icon(icon, 14.0).color(p.accent));
        if sf.modern {
            b = b.continuous_corners();
        }
        b
    };
    let kbd = |keys: &str| {
        el()
            .h(20.0)
            .padding(6.0)
            .radius(if sf.modern { 5.0 } else { 3.0 })
            .center()
            .fill(p.text.alpha(0.06))
            .child(text(keys).font(type_::MONO_CAPTION).color(t.text_secondary))
    };
    let action = |key: &'static str, icon: &'static rune::Icon, label: String, keys: &'static str| -> El {
        let mut row_el = row()
            .key(key)
            .role("button")
            .label(&label)
            .w_full()
            .h(34.0)
            .items_center()
            .gap(10.0)
            .padding(6.0)
            .radius(radius)
            .fill(p.bg.alpha(0.0))
            .hover_fill(if sf.modern { p.text.alpha(0.06) } else { t.hover })
            .child(badge(icon))
            .child(text(&label).font(type_::BODY).color(t.text).grow(1.0));
        if !keys.is_empty() {
            row_el = row_el.child(kbd(keys));
        }
        if sf.modern {
            row_el = row_el.continuous_corners();
        }
        row_el
    };

    let settings = action("welcome-settings", &liditor_ui::icons::SETTINGS, s.t("welcome.settings").to_string(), "Ctrl+,")
        .on_press(|s: &mut App| s.settings_open = !s.settings_open);
    let new_file = action("welcome-new", &liditor_ui::icons::NEW_FILE, s.t("welcome.new_file").to_string(), "Ctrl+N")
        .on_press(|s: &mut App| s.new_doc());
    let open_file = action("welcome-open-file", &liditor_ui::icons::OPEN_FILE, s.t("welcome.open_file").to_string(), "Ctrl+O")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| crate::files::pick_file(s, tx));
    let open_folder = action("welcome-open-folder", &rune_kit::glyphs::FOLDER_OPEN, s.t("welcome.open_folder").to_string(), "Ctrl+Shift+O")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| crate::files::pick_folder(s, tx));
    let goto_file = action("welcome-goto-file", &liditor_ui::icons::GOTO_FILE, s.t("welcome.goto_file").to_string(), "Ctrl+P")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| {
            s.palette = Some(crate::search_ops::Palette::new(false));
            tx.focus("palette-input", false);
        });
    let goto_line = action("welcome-goto-line", &liditor_ui::icons::GOTO_LINE, s.t("welcome.goto_line").to_string(), "Ctrl+G")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| s.run_command("go to line", tx));
    let find_files = action("welcome-search", &rune_kit::glyphs::SEARCH, s.t("welcome.search").to_string(), "Ctrl+Shift+F")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| s.run_command("search project", tx));
    let palette = action("welcome-palette", &liditor_ui::icons::COMMAND, s.t("welcome.palette").to_string(), "Ctrl+Shift+P")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| s.run_command("command palette", tx));

    let mut recent = col().w_full().gap(2.0);
    let mut head = row()
        .w_full()
        .items_center()
        .padding(4.0)
        .child(text(s.t("welcome.recent")).font(type_::SECTION).color(t.text_secondary).grow(1.0));
    if !s.recent_workspaces.is_empty() {
        head = head.child(
            el()
                .key("welcome-clear")
                .role("button")
                .label(s.t("welcome.clear_recent"))
                .h(20.0)
                .padding(6.0)
                .radius(radius)
                .center()
                .fill(p.bg.alpha(0.0))
                .hover_fill(if sf.modern { p.text.alpha(0.06) } else { t.hover })
                .child(text(s.t("welcome.clear_recent")).font(type_::SECTION).color(t.text_secondary))
                .on_press(|s: &mut App| s.clear_recent_workspaces()),
        );
    }
    recent = recent.child(head);
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    for dir in s.recent_workspaces.iter().filter(|dir| dir.is_dir()) {
        if !dirs.contains(dir) {
            dirs.push(dir.clone());
        }
        if dirs.len() >= 6 {
            break;
        }
    }
    if dirs.is_empty() {
        recent = recent.child(text(s.t("welcome.no_recent")).font(type_::SECTION).color(t.text_secondary).padding(6.0));
    }
    for (i, dir) in dirs.into_iter().enumerate() {
        let label = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| dir.to_string_lossy().to_string());
        let full = dir.to_string_lossy().to_string();
        let target = dir.clone();
        let mut row_el = row()
            .key(format!("welcome-workspace-{i}"))
            .role("button")
            .label(&label)
            .w_full()
            .h(34.0)
            .items_center()
            .gap(10.0)
            .padding(6.0)
            .radius(radius)
            .fill(p.bg.alpha(0.0))
            .hover_fill(if sf.modern { p.text.alpha(0.06) } else { t.hover })
            .child(
                el()
                    .size(24.0, 24.0)
                    .radius(if sf.modern { 7.0 } else { 4.0 })
                    .center()
                    .fill(p.text.alpha(0.06))
                    .child(rune::icon(&rune_kit::glyphs::FOLDER_OPEN, 14.0).color(t.text_secondary)),
            )
            .child(text(&label).font(type_::BODY).color(t.text))
            .child(text(&full).font(type_::SECTION).color(t.text_secondary).grow(1.0))
            .on_press(move |s: &mut App| s.switch_root(target.clone()));
        if sf.modern {
            row_el = row_el.continuous_corners();
        }
        recent = recent.child(row_el);
    }

    let spacer = |h: f32| el().w_full().h(h);
    col()
        .key("welcome-panel")
        .w_full()
        .h(pane_h)
        .fill(if sf.modern && s.glass_on() { p.bg.alpha(0.0) } else { t.bg })
        .items_center()
        .pt((pane_h * 0.06).clamp(12.0, 96.0))
        .child(
            col()
                .w(440.0)
                .gap(0.0)
                .child(crate::views::brand_mark(72.0, s))
                .child(text("Liditor").font(type_::TITLE).color(t.text))
                .child(
                    text(format!("{} {}", s.t("welcome.version"), env!("CARGO_PKG_VERSION")))
                        .font(type_::SECTION)
                        .color(t.text_secondary)
                        .padding(2.0),
                )
                .child(if s.docs.is_empty() {
                    text(s.t("welcome.all_closed")).font(type_::SECTION).color(p.accent).padding(4.0)
                } else {
                    text("").font(type_::SECTION).h(0.0)
                })
                .child(spacer(12.0))
                .child(text(s.t("welcome.start")).font(type_::SECTION).color(t.text_secondary).padding(4.0))
                .child(settings)
                .child(new_file)
                .child(open_file)
                .child(open_folder)
                .child(goto_file)
                .child(goto_line)
                .child(find_files)
                .child(palette)
                .child(spacer(16.0))
                .child(recent)
                .child(spacer(18.0))
                .child(
                    text("© 2026 Zhyuan0001 · github.com/Zhyuan0001/liditor")
                        .font(type_::SECTION)
                        .color(t.text_secondary.alpha(0.55)),
                ),
        )
}

/// The four Markdown layout buttons (source / live edit / split / preview) shown in the tab bar
/// for Markdown buffers; the active mode is highlighted and clicking persists it.
pub(crate) fn md_view_icons(s: &App, t: &tok::Theme) -> El {
    use liditor_core::config::MarkdownMode;
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut group = row().key("md-view-group").items_center().gap(2.0).shrink();
    for mode in [MarkdownMode::Source, MarkdownMode::Live, MarkdownMode::Split, MarkdownMode::Preview] {
        let active = s.md_mode == mode;
        let glyph = match mode {
            MarkdownMode::Source => "≡",
            MarkdownMode::Live => "▤",
            MarkdownMode::Split => "◫",
            MarkdownMode::Preview => "◉",
        };
        let label = theme::md_mode_label(s.lang, mode);
        let button = el()
            .key(format!("md-view-{}", mode.name()))
            .role("button")
            .label(label)
            .w(24.0)
            .h(20.0)
            .center()
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if active { p.accent.alpha(if p.dark { 0.24 } else { 0.15 }) } else { p.accent.alpha(0.0) })
            .border(1.0, if active { p.accent } else { p.accent.alpha(0.0) })
            .hover_fill(if active { p.accent.alpha(0.30) } else { p.text.alpha(0.08) })
            .child(text(glyph).font(type_::SECTION).color(if active { p.accent } else { t.text_secondary }))
            .help(label.to_string())
            .on_press(move |s: &mut App| s.set_md_mode(mode));
        group = group.child(button);
    }
    group
}

/// The two CSV/TSV view buttons (source / table) shown in the tab bar for table buffers.
pub(crate) fn table_view_icons(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let button = |key: &'static str, glyph: &'static str, active: bool, label: &str, on: bool| -> El {
        el()
            .key(key)
            .role("button")
            .label(label)
            .w(24.0)
            .h(20.0)
            .center()
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if active { p.accent.alpha(if p.dark { 0.24 } else { 0.15 }) } else { p.accent.alpha(0.0) })
            .border(1.0, if active { p.accent } else { p.accent.alpha(0.0) })
            .hover_fill(if active { p.accent.alpha(0.30) } else { p.text.alpha(0.08) })
            .child(text(glyph).font(type_::SECTION).color(if active { p.accent } else { t.text_secondary }))
            .help(label.to_string())
            .on_press(move |s: &mut App| s.set_csv_table(on))
    };
    row()
        .key("table-view-group")
        .items_center()
        .gap(2.0)
        .shrink()
        .child(button("table-view-source", "≡", !s.csv_table, s.t("table.source"), false))
        .child(button("table-view-table", "▦", s.csv_table, s.t("table.preview"), true))
}

/// The 5 pt gutter between the editor and its preview; dragging moves the split.
pub(crate) fn preview_divider(t: &tok::Theme, view_w: f32) -> El {
    el()
        .key("preview-divider")
        .w(5.0)
        .h_full()
        .fill(t.card)
        .on_drag(move |s: &mut App, d: &mut rune::Drag, _tx: &mut rune::Tx| match d.phase {
            rune::Phase::Down => d.data = s.preview_frac,
            rune::Phase::Move if view_w > 0.0 => {
                s.preview_frac = (d.data - d.dx / view_w).clamp(0.2, 0.75);
            }
            _ => {}
        })
}

/// Small metrics shared by the minimap bars and its hover preview.
struct MinimapMetrics {
    total_lines: usize,
    max_rows: usize,
    track_h: f32,
}

fn minimap_metrics(text: &str, height: f32) -> MinimapMetrics {
    let total_lines = liditor_core::text::line_count(text).max(1);
    let inner_h = (height - 8.0).max(1.0);
    let track_h = (total_lines as f32 * 3.0).min(inner_h).max(1.0);
    let max_rows = (track_h / 3.0).floor().max(1.0) as usize;
    MinimapMetrics { total_lines, max_rows, track_h }
}

/// Syntax-coloured code minimap for the active buffer. `MinimapMode::Code` draws each sampled
/// line as its coloured code shape (indent and per-token segments), while `MinimapMode::Bars`
/// draws one coarse bar per line. Both use the syntax palette (with plain text muted), mark the
/// caret line, follow scrolling through live bindings, and show a hover code preview.
/// 编辑器右侧代码缩略图：`Code` 模式按语法着色复现代码行轮廓（缩进 + token 片段），`Bars` 模式保留轻量粗横条；均用语法色板着色、标记光标行、实时联动视口滑块，并在鼠标悬停时弹出附近代码预览。
pub(crate) fn minimap(s: &App, t: &tok::Theme, height: f32) -> El {
    let Some(d) = s.docs.get(s.active) else { return el() };
    let p = s.palette_colors();
    let sf = s.surface_style();
    let st = s.syntax_theme();
    let text = &d.edit.text;
    let m = minimap_metrics(text, height);
    let detailed = matches!(s.config.minimap_mode, MinimapMode::Code);
    let rows = minimap::rows(text, d.lang, m.max_rows);
    let caret = d.edit.focus.min(text.len());
    let caret_line = text[..caret].bytes().filter(|b| *b == b'\n').count();
    let accent = p.accent.alpha(0.9);
    let plain = p.muted.alpha(if p.dark { 0.42 } else { 0.34 });
    let paint_color = |paint: Option<Paint>| -> rune::Color {
        match paint {
            Some(Paint::Kind(Syntax::Comment)) => st.paint(paint.unwrap()).alpha(if p.dark { 0.48 } else { 0.42 }),
            Some(pt) => st.paint(pt).alpha(if p.dark { 0.82 } else { 0.78 }),
            None => plain,
        }
    };
    let mut rows_col = col().key(if detailed { "minimap-code" } else { "minimap-bars" }).w(58.0).gap(1.0);
    let mut caret_row = None;
    for (j, mrow) in rows.iter().enumerate() {
        if mrow.line == caret_line {
            caret_row = Some(j);
        }
        let row_el = if detailed {
            let mut r = row().h(2.0).w(58.0).items_center().gap(0.0);
            let px = |c: usize| -> f32 { (c as f32 * 0.56).min(56.0) };
            let mut used = 0.0f32;
            for seg in &mrow.segments {
                if used >= 57.0 {
                    break;
                }
                let x0 = px(seg.start).max(used);
                let x1 = px(seg.end).max(x0 + 1.5).min(58.0);
                if x1 <= x0 {
                    continue;
                }
                if x0 > used + 0.01 {
                    r = r.child(el().w(x0 - used).h(2.0));
                }
                r = r.child(
                    el()
                        .w(x1 - x0)
                        .h(2.0)
                        .radius(1.0)
                        .motion(rune::Spring::NONE)
                        .fill(if mrow.line == caret_line { accent } else { paint_color(seg.paint) }),
                );
                used = x1;
            }
            if mrow.segments.is_empty() {
                r = r.child(el().w(0.0).h(2.0));
            }
            r
        } else {
            let indent_px = (mrow.indent as f32 * 0.5).min(14.0);
            let max_w = (58.0 - indent_px).max(4.0);
            let w = if mrow.len == 0 { 0.0 } else { ((mrow.len as f32 / 72.0).clamp(0.10, 1.0) * 52.0 + 6.0).min(max_w) };
            let dominant = mrow.segments.iter().find(|s| s.paint.is_some()).and_then(|s| s.paint);
            let color = if mrow.line == caret_line { accent } else { paint_color(dominant) };
            let mut r = row().h(2.0).w(58.0).items_center().gap(0.0);
            if indent_px > 0.0 {
                r = r.child(el().w(indent_px).h(2.0));
            }
            if w > 0.0 {
                r = r.child(el().w(w).h(2.0).radius(1.0).motion(rune::Spring::NONE).fill(color));
            }
            r
        };
        rows_col = rows_col.child(row_el);
    }
    let bars_el = rows_col.pin(Some(9.0), Some(4.0), None, None);
    let indicator = el()
        .w(64.0)
        .h(m.track_h)
        .radius(3.0)
        .fill(p.text.alpha(0.05))
        .border(1.0, p.text.alpha(0.14))
        .origin(0.5, 0.0)
        .live_offset(&s.minimap_offset)
        .live_h_frac(&s.minimap_height_frac)
        .pin(Some(5.0), Some(4.0), None, None);
    let mut frame = el()
        .key("minimap")
        .w(74.0)
        .h(height)
        .shrink()
        .border_sides([0.0, 0.0, 0.0, 1.0], p.text.alpha(0.06))
        .child(bars_el);
    if let Some(j) = caret_row {
        frame = frame.child(
            el()
                .key("minimap-caret")
                .w(2.0)
                .h(2.0)
                .radius(1.0)
                .fill(accent)
                .pin(Some(4.0), Some(4.0 + j as f32 * 3.0), None, None),
        );
    }
    if let Some(line) = s.minimap_hover {
        let y = 4.0 + (line as f32 / (m.total_lines.saturating_sub(1)).max(1) as f32) * m.track_h;
        frame = frame.child(
            el()
                .key("minimap-hover-line")
                .w(62.0)
                .h(2.0)
                .radius(1.0)
                .fill(p.accent.alpha(0.45))
                .motion(rune::Spring::NONE)
                .pin(Some(6.0), Some(y.clamp(4.0, (height - 6.0).max(4.0))), None, None),
        );
    }
    frame = frame.child(indicator);
    let line_h = s.kit().ty.mono.line_px();
    if m.total_lines > 1 {
        let track = m.track_h;
        frame = frame
            .on_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut rune::Tx| match d.phase {
                rune::Phase::Down | rune::Phase::Move => {
                    let frac = ((d.y - 4.0) / track.max(1.0)).clamp(0.0, 1.0);
                    minimap_seek(s, tx, frac, line_h, height);
                }
                rune::Phase::Up => {}
            })
            .on_pointer_move_local(move |s: &mut App, ev: rune::PointerEvent, _tx: &mut rune::Tx| {
                let total = liditor_core::text::line_count(s.docs.get(s.active).map(|d| d.edit.text.as_str()).unwrap_or("")).max(1);
                let y = ev.y - 4.0;
                if total <= 1 || y < 0.0 || y > track + 1.0 {
                    s.minimap_hover = None;
                    return;
                }
                let frac = (y / track.max(1.0)).clamp(0.0, 1.0);
                let line = ((frac * total.saturating_sub(1) as f32).round() as usize).min(total.saturating_sub(1));
                s.minimap_hover = Some(line);
            })
            .on_hover_change(|s: &mut App, inside, _| {
                if !inside {
                    s.minimap_hover = None;
                }
            });
    }
    frame = if sf.modern && s.glass_on() {
        frame.fill(p.bg.alpha(s.glass_fill_alpha(0.55)))
    } else if sf.modern {
        frame.fill(p.bg.alpha(0.55))
    } else {
        frame.fill(t.bg)
    };
    frame
}

/// Code preview card shown beside the minimap while a line is hovered: the target line plus
/// surrounding context, like an IDE minimap inspection tooltip.
/// 小地图悬停代码预览卡片：显示鼠标所指行及上下各若干行的上下文，目标行高亮；由 `editor_col` 覆盖层定位在小地图左侧。
pub(crate) fn minimap_preview(s: &App, t: &tok::Theme, height: f32, editor_w: f32) -> El {
    let Some(line) = s.minimap_hover else { return col().w(0.0).h(0.0) };
    if !s.config.show_minimap {
        return col().w(0.0).h(0.0);
    }
    let Some(d) = s.docs.get(s.active) else { return col().w(0.0).h(0.0) };
    let body = &d.edit.text;
    let total = liditor_core::text::line_count(body).max(1);
    let line = line.min(total - 1);
    let m = minimap_metrics(body, height);
    let p = s.palette_colors();
    let sf = s.surface_style();
    let st = s.syntax_theme();
    let style = s.kit().ty.mono;
    let line_h = style.line_px().max(12.0);
    let row_h = line_h + 2.0;
    let lines = minimap::preview_lines(body, line, d.lang, 4, 80);
    let card_h = 22.0 + lines.len() as f32 * row_h + 26.0;
    let ideal = 4.0 + (line as f32 / (total.saturating_sub(1)).max(1) as f32) * m.track_h - card_h * 0.5;
    let top = ideal.clamp(4.0, (height - card_h).max(4.0));
    let card_w = (editor_w * 0.52).clamp(320.0, 440.0);
    let mut lines_col = col().w_full().gap(1.0);
    for pl in &lines {
        let target = pl.line == line;
        let shown = if pl.text.is_empty() { " ".to_string() } else { pl.text.clone() };
        let spans: Vec<rune::Span> = st
            .spans(&pl.highlights, 0)
            .into_iter()
            .filter_map(|mut sp| {
                let s0 = (sp.start as usize).min(shown.len());
                let e0 = (sp.end as usize).min(shown.len());
                if s0 >= e0 {
                    return None;
                }
                sp.start = s0 as u32;
                sp.end = e0 as u32;
                Some(sp)
            })
            .collect();
        let mut r = row()
            .key(format!("minimap-preview-line-{}", pl.line))
            .w_full()
            .h(row_h)
            .items_center()
            .gap(8.0)
            .pl(5.0)
            .pr(7.0)
            .radius(if sf.modern { 4.0 } else { 2.0 })
            .motion(rune::Spring::NONE);
        if target {
            r = r
                .fill(p.accent.alpha(if p.dark { 0.17 } else { 0.12 }))
                .child(el().w(2.0).h((line_h * 0.72).max(8.0)).radius(1.0).fill(p.accent));
        } else {
            r = r.child(el().w(2.0).h(line_h));
        }
        lines_col = lines_col.child(
            r.child(text(format!("{:>4}", pl.line + 1)).font(style).color(if target { p.accent } else { p.muted }).w(30.0))
                .child(
                    text(&shown)
                        .font(style)
                        .color(if target { t.text } else { t.text_secondary })
                        .spans(spans)
                        .grow(1.0)
                        .truncate(),
                ),
        );
    }
    let badge = row()
        .h(18.0)
        .px(6.0)
        .items_center()
        .radius(if sf.modern { 4.0 } else { 2.0 })
        .fill(p.accent.alpha(if p.dark { 0.18 } else { 0.12 }))
        .child(text(format!("L{}", line + 1)).font(type_::SECTION).color(p.accent));
    let header = row()
        .w_full()
        .justify_between()
        .items_center()
        .child(badge)
        .child(text(d.lang.unwrap_or("")).font(type_::SECTION).color(t.text_secondary));
    let card = col()
        .key("minimap-preview")
        .role("note")
        .label(format!("L{}", line + 1))
        .w(card_w)
        .padding(8.0)
        .gap(4.0)
        .radius(if sf.modern { sf.radius_sm } else { 4.0 })
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(12.0, 28.0, theme::shadow(&p))
        .child(header)
        .child(el().w_full().h(1.0).fill(t.card_border))
        .child(lines_col);
    card.pin(None, Some(top), Some(82.0), None)
}

/// Click/drag on the minimap: jump the caret to the proportional line and centre the editor
/// viewport on it. Works for click (Down) and dragging (Move) through one `on_drag` handler.
/// 缩略图点击跳转：按点击比例 `frac` 换算目标行号，先展开该行所在折叠，把光标移到该行首，再用 `tx.scroll_to_y(...)` 把主编辑滚动区滚动到该行居中位置并把焦点交还编辑器。
fn minimap_seek(s: &mut App, tx: &mut Tx, frac: f32, line_h: f32, view_h: f32) {
    let Some(d) = s.docs.get(s.active) else { return };
    let total = liditor_core::text::line_count(&d.edit.text).max(1);
    let line = ((frac * total.saturating_sub(1) as f32).round() as usize).min(total.saturating_sub(1));
    let starts = liditor_core::text::line_starts(&d.edit.text);
    let at = starts.get(line).copied().unwrap_or(0);
    s.unfold_for_line(line as u32);
    if let Some(d) = s.docs.get_mut(s.active) {
        d.edit.set_selection(at, at);
    }
    let content_h = total as f32 * line_h + 16.0;
    let max_off = (content_h - view_h).max(0.0);
    let off = (line as f32 * line_h - view_h * 0.5 + line_h * 0.5).clamp(0.0, max_off);
    tx.scroll_to_y("editor/scroll-scroll-area/scroll", off);
    tx.focus("editor", false);
    s.note.clear();
}

/// Height of the second split pane's compact header strip.
pub(crate) const PANE_HEADER_H: f32 = 26.0;

/// Compact header of a split pane (`slot` 1 = second pane, 2 = third): file icon + name,
/// activates that buffer on click and closes the split from its × button.
pub(crate) fn pane_header_slot(s: &App, idx: usize, t: &tok::Theme, slot: usize) -> El {
    let Some(d) = s.docs.get(idx) else { return el() };
    let p = s.palette_colors();
    let sf = s.surface_style();
    let (hdr_key, close_key) = if slot <= 1 { ("pane-header", "split-close") } else { ("pane-header-2", "split-close-2") };
    let mut r = row()
        .key(hdr_key)
        .role("button")
        .label(&d.name)
        .w_full()
        .h(PANE_HEADER_H)
        .items_center()
        .gap(5.0)
        .pl(8.0)
        .pr(3.0)
        .fill(if sf.modern { p.surface } else { t.card })
        .border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.07));
    if s.config.file_icons {
        r = r.child(crate::views::sidebar::file_badge(&d.name, &p, &sf));
    }
    r = r.child(text(&d.name).font(type_::SECTION).color(t.text_secondary).grow(1.0));
    let close = el()
        .key(close_key)
        .role("button")
        .label(s.t("close split"))
        .size(20.0, 20.0)
        .radius(4.0)
        .center()
        .fill(p.text.alpha(0.0))
        .hover_fill(p.text.alpha(0.12))
        .motion(rune::Spring::NONE)
        .child(rune::icon(&liditor_ui::icons::CLOSE, 12.0).color(t.text_secondary))
        .help(s.t("close split").to_string())
        .on_press(|s: &mut App| s.close_split());
    r.child(close).on_press(move |s: &mut App| {
        if idx < s.docs.len() && s.split == Some(idx) {
            let old = s.active;
            s.active = idx;
            s.split = Some(old);
            s.after_activate();
        } else if idx < s.docs.len() && s.split_extra == Some(idx) {
            let old = s.active;
            s.active = idx;
            s.split_extra = Some(old);
            s.after_activate();
        }
    })
}

/// Split divider with a configurable key so a third pane can add its own drag handle.
pub(crate) fn split_divider_named(s: &App, _t: &tok::Theme, axis: crate::app::SplitAxis, avail: f32, key: &str) -> El {
    use crate::app::SplitAxis;
    let p = s.palette_colors();
    match axis {
        SplitAxis::Right => col()
            .key(key)
            .w(4.0)
            .h_full()
            .fill(p.text.alpha(0.05))
            .hover_fill(p.accent.alpha(0.45))
            .motion(rune::Spring::NONE)
            .on_drag(move |s: &mut App, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                let denom = s.view_scale.get().max(0.01) * avail.max(1.0);
                match d.phase {
                    rune::Phase::Down => d.data = s.split_frac,
                    rune::Phase::Move => s.split_frac = (d.data + d.dx / denom).clamp(0.2, 0.8),
                    rune::Phase::Up => {}
                }
            }),
        SplitAxis::Down => row()
            .key(key)
            .w_full()
            .h(4.0)
            .fill(p.text.alpha(0.05))
            .hover_fill(p.accent.alpha(0.45))
            .motion(rune::Spring::NONE)
            .on_drag(move |s: &mut App, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                let denom = s.view_scale.get().max(0.01) * avail.max(1.0);
                match d.phase {
                    rune::Phase::Down => d.data = s.split_frac,
                    rune::Phase::Move => s.split_frac = (d.data + d.dy / denom).clamp(0.2, 0.8),
                    rune::Phase::Up => {}
                }
            }),
    }
}

/// Drag handle between split panes; `avail` is the available width/height in view points.
pub(crate) fn split_divider(s: &App, _t: &tok::Theme, axis: crate::app::SplitAxis, avail: f32) -> El {
    use crate::app::SplitAxis;
    let p = s.palette_colors();
    match axis {
        SplitAxis::Right => col()
            .key("split-divider")
            .w(4.0)
            .h_full()
            .fill(p.text.alpha(0.05))
            .hover_fill(p.accent.alpha(0.45))
            .motion(rune::Spring::NONE)
            .on_drag(move |s: &mut App, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                let denom = s.view_scale.get().max(0.01) * avail.max(1.0);
                match d.phase {
                    rune::Phase::Down => d.data = s.split_frac,
                    rune::Phase::Move => s.split_frac = (d.data + d.dx / denom).clamp(0.2, 0.8),
                    rune::Phase::Up => {}
                }
            }),
        SplitAxis::Down => row()
            .key("split-divider")
            .w_full()
            .h(4.0)
            .fill(p.text.alpha(0.05))
            .hover_fill(p.accent.alpha(0.45))
            .motion(rune::Spring::NONE)
            .on_drag(move |s: &mut App, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                let denom = s.view_scale.get().max(0.01) * avail.max(1.0);
                match d.phase {
                    rune::Phase::Down => d.data = s.split_frac,
                    rune::Phase::Move => s.split_frac = (d.data + d.dy / denom).clamp(0.2, 0.8),
                    rune::Phase::Up => {}
                }
            }),
    }
}

/// The rendered Markdown preview, one widget per heading section so scrolling and caching stay
/// incremental.
/// Markdown 渲染预览窗格：把 `s.preview_blocks`（预先按 0.18s 节流算好的分段 Markdown 字符串数组）逐段用 Rune 的 `Markdown` 组件渲染成排版好的富文本（支持文本选择与横向滚动），外层套 Modern/Classic/毛玻璃三种面板容器。
pub(crate) fn preview_pane(s: &App, k: &Kit, t: &tok::Theme, height: f32, frac: f32) -> El {
    let blocks = if s.preview_doc == s.active { s.preview_blocks.clone() } else { Vec::new() };
    let sf = s.surface_style();
    let p = s.palette_colors();
    let mut list = col().w_full().gap(8.0).padding(if sf.modern { 20.0 } else { 16.0 });
    for (i, chunk) in blocks.into_iter().enumerate() {
        list = list.child(
            col()
                .key(format!("preview-sec-{i}"))
                .w_full()
                .child(Markdown::new(&chunk).selectable(true).scroll_wide(true).build(k)),
        );
    }
    let mut pane = col().grow(frac).shrink().h_full();
    pane = if sf.modern && s.glass_on() {
        let k = s.glass_highlight_k();
        let white = |a: f32| rune::oklcha(1.0, 0.0, 0.0, a.clamp(0.0, 0.85));
        pane.fill(p.surface.alpha(s.glass_fill_alpha(0.62)))
            .backdrop_blur(s.glass_sigma(1.5))
            .radius(sf.radius)
            .border_gradient(1.0, white(0.20 + 0.22 * k), white(0.07))
            .continuous_corners()
            .padding(6.0)
    } else if sf.modern {
        pane.fill(p.surface)
            .radius(sf.radius)
            .border(1.0, p.text.alpha(0.08))
            .continuous_corners()
            .padding(6.0)
    } else {
        pane.fill(t.card)
    };
    pane.child(
        col()
            .key("preview-scroll")
            .w_full()
            .h(height)
            .grow(1.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list),
    )
}

/// LSP overlays rendered under the editor area: completion popup, hover card, signature help.
/// LSP 三种「跟随光标的小浮窗」渲染器：**补全列表**（`s.completions`，含左侧补全列表 + 右侧当前项详情/文档预览，每项按 LSP `kind` 显示 `ƒ`函数/`C`类/`v`变量/`k`关键字等图标字母，点击某行直接 `accept_completion(i)` 接受补全）、**悬停提示**（`s.hover`）与**参数签名帮助**（`s.signature`）。
/// 列表窗口化（虚拟滚动简化版）：补全列表最多只渲染当前选中项周围 `start = index - 6` 起的 12 行，即使有上千个候选也不会一次画上千行控件拖慢帧率。
pub(crate) fn lsp_overlay(s: &App, t: &tok::Theme, anchor: Option<(f32, f32, f32)>, area_w: f32, area_h: f32) -> El {
    if let Some(cs) = &s.completions {
        let p = s.palette_colors();
        let mut list = col().w_full().gap(2.0);
        let start = cs.index.saturating_sub(6);
        let max_rows = 12usize;
        for (row_i, i) in (start..cs.items.len()).take(max_rows).enumerate() {
            let on = i == cs.index;
            let item = &cs.items[i];
            list = list.child(
                row()
                    .key(format!("completion-{i}"))
                    .w_full()
                    .h(24.0)
                    .items_center()
                    .gap(8.0)
                    .padding(6.0)
                    .radius(4.0)
                    .fill(if on { p.accent.alpha(0.18) } else { t.card })
                    .child(text(&item.label).font(type_::MONO_CAPTION).color(if on { t.text } else { t.text_secondary }).grow(1.0))
                    .child(text(completion_kind_badge(item.kind)).font(type_::SECTION).color(p.accent))
                    .on_press(move |s: &mut App| s.accept_completion(i)),
            );
            let _ = row_i;
        }
        let current = cs.items.get(cs.index);
        let detail = current.and_then(|it| it.detail.clone());
        let docs = current.and_then(|it| it.documentation.clone());
        let completion_w = (area_w - 16.0).clamp(260.0, 380.0);
        let mut panel = col()
            .key("completion")
            .w(completion_w)
            .padding(6.0)
            .gap(4.0)
            .radius(8.0)
            .fill(t.card)
            .border(1.0, t.card_border)
            .child(text(format!("{}  {}", s.t("lsp.completions"), cs.items.len())).font(type_::SECTION).color(t.text_secondary))
            .child(list);
        if let Some(d) = detail {
            panel = panel.child(text(d.lines().next().unwrap_or("")).font(type_::SECTION).color(p.accent));
        }
        if let Some(d) = docs {
            let clipped: String = d.lines().take(4).collect::<Vec<_>>().join("\n");
            panel = panel.child(text(clipped).font(type_::SECTION).color(t.text_secondary));
        }
        return anchor_panel(panel, anchor, 300.0, completion_w, area_w, area_h);
    }
    if let Some(h) = &s.hover {
        let p = s.palette_colors();
        let hover_w = (area_w - 16.0).clamp(260.0, 460.0);
        let mut card = col()
            .key("hover")
            .w(hover_w)
            .padding(9.0)
            .gap(4.0)
            .radius(8.0)
            .fill(t.card)
            .border(1.0, t.card_border)
            .shadow(10.0, 24.0, theme::shadow(&p))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(text(s.t("lsp.hover")).font(type_::SECTION).color(t.text_secondary))
                    .child(
                        el()
                            .key("hover-close")
                            .role("button")
                            .label(s.t("common.close"))
                            .size(18.0, 18.0)
                            .center()
                            .child(text("×").font(type_::LABEL).color(t.text_secondary))
                            .on_press(|s: &mut App| s.hover = None),
                    ),
            );
        if h.is_markdown {
            let k = s.kit();
            card = card.child(Markdown::new(&h.text).selectable(true).scroll_wide(true).build(&k));
        } else {
            let clipped: String = h.text.lines().take(12).collect::<Vec<_>>().join("\n");
            card = card.child(text(clipped).font(type_::SECTION).color(p.text));
        }
        return anchor_panel(card, anchor, 260.0, hover_w, area_w, area_h);
    }
    if let Some(sig) = &s.signature {
        if sig.signatures.is_empty() {
            return el().w(0.0).h(0.0);
        }
        let p = s.palette_colors();
        let active = sig.active_signature.unwrap_or(0) as usize;
        let s0 = &sig.signatures[active.min(sig.signatures.len() - 1)];
        let active_param = sig.active_parameter;
        let mut params = row().items_center().gap(6.0);
        for (pi, param) in s0.parameters.iter().enumerate() {
            let on = active_param == Some(pi as u32);
            params = params.child(
                el().padding(if on { 3.0 } else { 0.0 }).fill(if on { p.accent } else { t.card }).radius(if on { 3.0 } else { 0.0 })
                    .child(text(&param.label).font(type_::MONO_CAPTION).color(if on { p.bg } else { t.text_secondary })),
            );
        }
        let sig_w = (area_w - 16.0).clamp(260.0, 480.0);
        let mut panel = col()
            .key("signature")
            .w(sig_w)
            .padding(8.0)
            .gap(4.0)
            .radius(8.0)
            .fill(t.card)
            .border(1.0, t.card_border)
            .child(text(format!("{}  {}", s.t("lsp.signature"), s0.label)).font(type_::MONO_CAPTION).color(t.text))
            .child(params);
        if let Some(doc) = &s0.documentation {
            panel = panel.child(text(doc.lines().next().unwrap_or("")).font(type_::SECTION).color(t.text_secondary));
        }
        return anchor_panel(panel, anchor, 140.0, sig_w, area_w, area_h);
    }
    el().w(0.0).h(0.0)
}

/// 光标跟随浮窗的智能定位函数：若拿到了光标锚点 `(x, y, 行顶top)`，优先把浮窗放在光标下方 `y` 处；如果浮窗高度 `height_hint` 会超出编辑器区域下边界（`y + height_hint + 8 > area_h`），**自动翻到光标上方** `(top - height_hint - 4)`！同时 `x` 夹紧在 `[8, area_w - width - 8]` 内，保证靠右打字时补全框不会伸出屏幕右边缘被裁掉。
fn anchor_panel(panel: El, anchor: Option<(f32, f32, f32)>, height_hint: f32, width: f32, area_w: f32, area_h: f32) -> El {
    if let Some((x, y, top)) = anchor {
        let x = x.clamp(8.0, (area_w - width - 8.0).max(8.0));
        let mut y = y;
        if y + height_hint + 8.0 > area_h {
            y = (top - height_hint - 4.0).max(8.0);
        }
        panel.absolute(x, y)
    } else {
        panel.absolute(8.0, 40.0)
    }
}

fn completion_kind_badge(kind: Option<u8>) -> &'static str {
    match kind {
        Some(3) => "ƒ",
        Some(7) => "C",
        Some(22) => "S",
        Some(21) => "c",
        Some(6) => "v",
        Some(14) => "k",
        Some(15) => "m",
        Some(9) => "M",
        Some(13) => "E",
        _ => "·",
    }
}
