//! Editor surface, welcome screen, Markdown preview and the LSP hover/completion overlays.

use liditor_editor::decorations;
use liditor_ui::theme;
use rune::tok::{self, type_};
use rune::{El, ScrollSpec, col, el, row, text};
use rune_kit::{CodeEditor, Kit, Markdown};

use crate::app::App;
use crate::files;
use crate::keys;
use crate::vim_ops::VimMode;

/// The code editor for buffer `idx`: syntax theme, diagnostics, Vim block cursor, wrap, tab
/// width and the full-width/height fill. The single-pane editor uses the key `editor`; the
/// split pane uses `editor-2`.
pub(crate) fn editor_doc(s: &App, idx: usize, k: &Kit, t: &tok::Theme, height: f32, width: Option<f32>) -> El {
    let Some(d) = s.docs.get(idx) else { return el() };
    let p = s.palette_colors();
    let marks = d.path.as_deref().map(|path| s.diag_marks(path)).unwrap_or_default();
    let mut spans = decorations::diagnostic_spans(&d.edit.text, &marks, p.error, p.warning, p.info);
    // Large documents skip the whole-text decoration passes each frame (bracket rainbow, word
    // highlight, indent guides): finding, diagnostics and syntax still work.
    let heavy_ok = d.edit.text.len() <= 300 * 1024;
    if heavy_ok {
        let palette = s.palette_colors();
        let colors = [palette.accent, palette.control, palette.type_];
        let guide_color = palette.text.alpha(0.09);
        let tab_width = s.config.tab_width.max(1);
        let mut cache = s.decor_cache.borrow_mut();
        let same_base = cache.doc == idx
            && cache.text == d.edit.text
            && cache.colors == colors
            && cache.guide_color == guide_color
            && cache.tab_width == tab_width
            && cache.indent_guides == s.config.indent_guides;
        if same_base {
            spans.extend(cache.base.iter().cloned());
        } else {
            let mut base = Vec::new();
            for span in decorations::bracket_color_spans(&d.edit.text, colors, 4000) {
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
        .on_edit(move |s: &mut App| &mut s.docs[idx].edit)
        .on_change(move |s: &mut App, _tx| s.after_editor_change(idx))
        .on_focus_change(|s: &mut App, focused, _tx| {
            if !focused {
                s.maybe_autosave_for_blur();
            }
        })
        .build(k)
        .key(if idx == s.active { "editor" } else { "editor-2" });
    if let Some(w) = width {
        e = e.w(w);
    } else {
        e = e.w_full();
    }
    e.fill(t.bg)
}

/// Start / welcome page shown for the startup welcome tab: a clean single column with the
/// primary actions (with shortcut chips) and recent workspaces, in the spirit of Winc/VS Code.
pub(crate) fn welcome(s: &App, t: &tok::Theme, pane_h: f32) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let radius = if sf.modern { sf.radius_xs } else { 4.0 };
    let badge = |glyph: &str| {
        el()
            .size(22.0, 22.0)
            .radius(if sf.modern { 6.0 } else { 3.0 })
            .center()
            .fill(p.accent.alpha(if p.dark { 0.16 } else { 0.12 }))
            .child(text(glyph).font(type_::SECTION).color(p.accent))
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
    let action = |key: &'static str, glyph: &'static str, label: String, keys: &'static str| -> El {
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
            .child(badge(glyph))
            .child(text(&label).font(type_::BODY).color(t.text).grow(1.0));
        if !keys.is_empty() {
            row_el = row_el.child(kbd(keys));
        }
        if sf.modern {
            row_el = row_el.continuous_corners();
        }
        row_el
    };

    let zh = s.lang.is_zh();
    let settings = action("welcome-settings", if zh { "设" } else { "S" }, s.t("welcome.settings").to_string(), "Ctrl+,")
        .on_press(|s: &mut App| s.settings_open = !s.settings_open);
    let new_file = action("welcome-new", if zh { "新" } else { "+" }, s.t("welcome.new_file").to_string(), "Ctrl+N")
        .on_press(|s: &mut App| s.new_doc());
    let open_file = action("welcome-open-file", if zh { "开" } else { "O" }, s.t("welcome.open_file").to_string(), "Ctrl+O")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| crate::files::pick_file(s, tx));
    let open_folder = action("welcome-open-folder", if zh { "夹" } else { "D" }, s.t("welcome.open_folder").to_string(), "Ctrl+Shift+O")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| crate::files::pick_folder(s, tx));
    let goto_file = action("welcome-goto-file", if zh { "转" } else { "G" }, s.t("welcome.goto_file").to_string(), "Ctrl+P")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| {
            s.palette = Some(crate::search_ops::Palette::new(false));
            tx.focus("palette-input", false);
        });
    let goto_line = action("welcome-goto-line", if zh { "行" } else { "L" }, s.t("welcome.goto_line").to_string(), "Ctrl+G")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| s.run_command("go to line", tx));
    let find_files = action("welcome-search", if zh { "搜" } else { "F" }, s.t("welcome.search").to_string(), "Ctrl+Shift+F")
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| s.run_command("search project", tx));
    let palette = action("welcome-palette", if zh { "令" } else { ">" }, s.t("welcome.palette").to_string(), "Ctrl+Shift+P")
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
                    .size(22.0, 22.0)
                    .radius(if sf.modern { 6.0 } else { 3.0 })
                    .center()
                    .fill(p.text.alpha(0.06))
                    .child(text(if zh { "夹" } else { "D" }).font(type_::SECTION).color(t.text_secondary)),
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
        .fill(t.bg)
        .items_center()
        .pt((pane_h * 0.10).clamp(18.0, 120.0))
        .child(
            col()
                .w(440.0)
                .gap(0.0)
                .child(text("Liditor").font(type_::TITLE).color(t.text))
                .child(
                    text(format!("{} {}", s.t("welcome.version"), env!("CARGO_PKG_VERSION")))
                        .font(type_::SECTION)
                        .color(t.text_secondary)
                        .padding(2.0),
                )
                .child(spacer(14.0))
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
                .child(recent),
        )
}

/// The breadcrumbs bar above the editor: folder path, file name and the symbol trail of the
/// caret line (from the Outline: Markdown headings or language-server document symbols).
/// Markdown buffers also get the four view-mode icons at the right end.
pub(crate) fn breadcrumbs(s: &App, t: &tok::Theme) -> El {
    let Some(d) = s.docs.get(s.active) else { return el().w_full().h(0.0) };
    if d.path.is_none() && !d.is_markdown() {
        return el().w_full().h(0.0);
    }
    let p = s.palette_colors();
    let mut crumbs: Vec<String> = Vec::new();
    if let Some(path) = d.path.as_ref() {
        crumbs.push(s.root.file_name().and_then(|n| n.to_str()).unwrap_or("workspace").to_string());
        let rel = files::pretty(path, &s.root);
        let parts: Vec<&str> = rel.split('/').filter(|x| !x.is_empty()).collect();
        for (i, part) in parts.iter().enumerate() {
            if i + 1 == parts.len() {
                break;
            }
            crumbs.push((*part).to_string());
        }
    }
    crumbs.push(d.name.clone());
    let trail = s.symbol_trail();
    let mut crumbs_row = row().items_center().gap(4.0).grow(1.0).min_w(0.0);
    let total = crumbs.len() + trail.len();
    let mut idx = 0usize;
    for c in crumbs.iter().chain(trail.iter()) {
        crumbs_row = crumbs_row.child(
            text(c)
                .font(type_::SECTION)
                .color(if idx + 1 == total { t.text } else { t.text_secondary }),
        );
        if idx + 1 < total {
            crumbs_row = crumbs_row.child(text("›").font(type_::SECTION).color(p.accent.alpha(0.8)));
        }
        idx += 1;
    }
    let mut row_el = row().key("breadcrumbs").w_full().shrink().min_w(0.0).h(24.0).items_center().gap(4.0).padding(10.0).fill(t.bg).child(crumbs_row);
    if d.is_markdown() {
        row_el = row_el.child(md_view_icons(s, t));
    }
    row_el
}

/// The four Markdown layout buttons (source / live edit / split / preview) shown at the right
/// end of the breadcrumb bar; the active mode is highlighted and clicking persists it.
fn md_view_icons(s: &App, t: &tok::Theme) -> El {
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
            .on_press(move |s: &mut App| s.set_md_mode(mode));
        group = group.child(button);
    }
    group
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

/// Dense, VSCode-style code minimap for the active buffer: one tiny bar per sampled line, the
/// caret's line in the accent colour, and a viewport indicator driven by live bindings (it
/// follows scrolling in the same frame without rebuilding the view).
pub(crate) fn minimap(s: &App, t: &tok::Theme, height: f32) -> El {
    let Some(d) = s.docs.get(s.active) else { return el() };
    let p = s.palette_colors();
    let sf = s.surface_style();
    let text = &d.edit.text;
    let lens: Vec<usize> = text.split('\n').map(|l| l.trim_end().chars().count().min(100)).collect();
    let total_lines = lens.len().max(1);
    let inner_h = (height - 8.0).max(1.0);
    let track_h = (total_lines as f32 * 3.0).min(inner_h).max(1.0);
    let max_bars = (track_h / 3.0).floor().max(1.0) as usize;
    let step = (total_lines as f32 / max_bars as f32).max(1.0);
    let caret = d.edit.focus.min(text.len());
    let caret_line = text[..caret].bytes().filter(|b| *b == b'\n').count();
    let base = p.muted.alpha(if p.dark { 0.5 } else { 0.42 });
    let accent = p.accent.alpha(0.85);
    let mut bars = col().w_full().gap(1.0);
    for j in 0..max_bars {
        let li = ((j as f32 * step) as usize).min(total_lines - 1);
        let n = lens[li];
        let w = if n == 0 { 0.0 } else { (n as f32 / 72.0).clamp(0.10, 1.0) * 52.0 + 6.0 };
        bars = bars.child(
            el()
                .w(w)
                .h(2.0)
                .radius(1.0)
                .motion(rune::Spring::NONE)
                .fill(if li == caret_line { accent } else { base }),
        );
    }
    let indicator = el()
        .w(64.0)
        .h(track_h)
        .radius(3.0)
        .fill(p.text.alpha(0.05))
        .border(1.0, p.text.alpha(0.14))
        .origin(0.5, 0.0)
        .live_offset(&s.minimap_offset)
        .live_h_frac(&s.minimap_height_frac)
        .pin(Some(5.0), Some(4.0), None, None);
    let bars_el = bars.pin(Some(9.0), Some(4.0), None, None);
    let mut frame = el()
        .key("minimap")
        .w(74.0)
        .h(height)
        .shrink()
        .border_sides([0.0, 0.0, 0.0, 1.0], p.text.alpha(0.06))
        .child(bars_el)
        .child(indicator);
    frame = if sf.modern { frame.fill(p.bg.alpha(0.55)) } else { frame.fill(t.bg) };
    frame
}

/// Height of the second split pane's compact header strip.
pub(crate) const PANE_HEADER_H: f32 = 26.0;

/// Compact header of the second split pane: file icon + name, activates that buffer on click and
/// closes the split from its × button.
pub(crate) fn pane_header(s: &App, idx: usize, t: &tok::Theme) -> El {
    let Some(d) = s.docs.get(idx) else { return el() };
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut r = row()
        .key("pane-header")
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
        .key("split-close")
        .role("button")
        .label(s.t("close split"))
        .size(20.0, 20.0)
        .radius(4.0)
        .center()
        .fill(p.text.alpha(0.0))
        .hover_fill(p.text.alpha(0.12))
        .motion(rune::Spring::NONE)
        .child(rune::icon(&liditor_ui::icons::CLOSE, 12.0).color(t.text_secondary))
        .on_press(|s: &mut App| s.close_split());
    r.child(close).on_press(move |s: &mut App| {
        if idx < s.docs.len() && s.split == Some(idx) {
            let old = s.active;
            s.active = idx;
            s.split = Some(old);
            s.after_activate();
        }
    })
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
        pane.fill(p.surface.alpha(0.62))
            .backdrop_blur(sf.blur)
            .radius(sf.radius)
            .border(1.0, p.text.alpha(0.08))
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
