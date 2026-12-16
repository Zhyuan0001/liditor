//! Editor surface, welcome screen, Markdown preview and the LSP hover/completion overlays.

use liditor_editor::decorations;
use liditor_ui::theme;
use rune::tok::{self, type_};
use rune::{El, ScrollSpec, col, el, oklcha, row, text};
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
    if idx == s.active {
        if let Some(f) = &s.find {
            for (k, (a, b)) in f.matches.iter().take(2000).enumerate() {
                let alpha = if k == f.index { 0.42 } else { 0.20 };
                spans.push(rune::Span::new(*a, *b).bg(p.accent.alpha(alpha), 0.0));
            }
        } else if heavy_ok && !(s.vim && s.vim_mode == VimMode::Normal) {
            // Subtle same-word highlights (Word occurrence highlight, like Zed / Notepad4).
            let (a, b) = d.edit.range();
            if a == b {
                for sp in decorations::word_highlight_spans(&d.edit.text, d.edit.focus, p.accent.alpha(0.13), 500) {
                    spans.push(sp);
                }
            }
        }
    }
    if s.vim && idx == s.active && s.vim_mode == VimMode::Normal {
        if let Some(span) = decorations::vim_cursor_span(&d.edit.text, d.edit.focus, p.text, p.bg) {
            spans.push(span);
        }
    }
    // Low-opacity background spans for bracket pairs by nesting depth and for indentation guides.
    if heavy_ok {
        for span in decorations::bracket_color_spans(&d.edit.text, [p.accent, p.control, p.type_], 4000) {
            spans.push(span);
        }
        if s.config.indent_guides {
            for span in decorations::indent_guide_spans(&d.edit.text, s.config.tab_width.max(1), p.text.alpha(0.09), 8000) {
                spans.push(span);
            }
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

/// Welcome screen shown for an empty untitled buffer: primary actions, workspace quick list and
/// the most useful shortcuts.
pub(crate) fn welcome(s: &App, t: &tok::Theme, pane_h: f32) -> El {
    let p = s.palette_colors();
    let action = |key: &'static str, label: String, primary: bool| {
        el()
            .key(key)
            .role("button")
            .label(&label)
            .h(30.0)
            .padding(12.0)
            .radius(6.0)
            .center()
            .fill(if primary { p.accent } else { t.control_off })
            .hover_fill(if primary { p.accent.alpha(0.9) } else { t.card })
            .child(text(&label).font(type_::SECTION).color(if primary { p.bg } else { t.text }))
    };
    let open_file = action("welcome-open-file", s.t("welcome.open_file").to_string(), true)
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| crate::files::pick_file(s, tx));
    let open_folder = action("welcome-open-folder", s.t("welcome.open_folder").to_string(), false)
        .on_press_tx(|s: &mut App, tx: &mut rune::Tx| crate::files::pick_folder(s, tx));
    let new_file = action("welcome-new", s.t("welcome.new_file").to_string(), false).on_press(|s: &mut App| s.new_doc());
    let settings = action("welcome-settings", s.t("welcome.settings").to_string(), false)
        .on_press(|s: &mut App| s.settings_open = !s.settings_open);

    let mut recent = col().w(560.0).gap(2.0);
    recent = recent.child(row().w_full().padding(4.0).child(text(s.t("welcome.recent")).font(type_::SECTION).color(t.text_secondary)));
    if s.files.is_empty() {
        recent = recent.child(text(s.t("welcome.no_recent")).font(type_::SECTION).color(t.text_secondary).padding(4.0));
    }
    for (i, path) in s.files.iter().take(6).enumerate() {
        let pth = path.clone();
        let name = crate::files::name_of(path);
        let rel = crate::files::pretty(path, &s.root);
        recent = recent.child(
            row()
                .key(format!("welcome-file-{i}"))
                .role("button")
                .label(&name)
                .w_full()
                .h(24.0)
                .items_center()
                .gap(8.0)
                .padding(6.0)
                .radius(4.0)
                .fill(t.bg)
                .hover_fill(t.control_off)
                .child(text(&name).font(type_::LABEL).color(t.text))
                .child(text(&rel).font(type_::SECTION).color(t.text_secondary).grow(1.0))
                .on_press(move |s: &mut App| {
                    s.open(&pth);
                }),
        );
    }

    let mut workspaces = col().w(560.0).gap(2.0);
    let others: Vec<_> = s.recent_workspaces.iter().filter(|p| p.as_path() != s.root.as_path() && p.is_dir()).take(5).cloned().collect();
    if !others.is_empty() {
        workspaces = workspaces.child(row().w_full().padding(4.0).child(text(s.t("welcome.workspace_recent")).font(type_::SECTION).color(t.text_secondary)));
        for (i, dir) in others.into_iter().enumerate() {
            let label = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| dir.to_string_lossy().to_string());
            let full = dir.to_string_lossy().to_string();
            let target = dir.clone();
            workspaces = workspaces.child(
                row()
                    .key(format!("welcome-workspace-{i}"))
                    .role("button")
                    .label(&label)
                    .w_full()
                    .h(24.0)
                    .items_center()
                    .gap(8.0)
                    .padding(6.0)
                    .radius(4.0)
                    .fill(t.bg)
                    .hover_fill(t.control_off)
                    .child(text(&label).font(type_::LABEL).color(t.text))
                    .child(text(&full).font(type_::SECTION).color(t.text_secondary).grow(1.0))
                    .on_press(move |s: &mut App| s.switch_root(target.clone())),
            );
        }
    }

    let shortcuts: [(&str, &str); 5] = [
        ("Ctrl+P", "palette.file"),
        ("Ctrl+Shift+P", "palette.command"),
        ("Ctrl+F", "find in file"),
        ("Ctrl+Shift+F", "search project"),
        ("Ctrl+E", "toggle preview"),
    ];
    let mut keys_list = col().w(560.0).gap(4.0);
    keys_list = keys_list.child(row().w_full().padding(4.0).child(text(s.t("welcome.shortcuts")).font(type_::SECTION).color(t.text_secondary)));
    for (combo, label_key) in shortcuts {
        keys_list = keys_list.child(
            row()
                .w_full()
                .h(22.0)
                .items_center()
                .justify_between()
                .child(text(combo).font(type_::MONO_CAPTION).color(t.text))
                .child(text(s.t(label_key)).font(type_::SECTION).color(t.text_secondary)),
        );
    }

    col()
        .w_full()
        .h(pane_h)
        .grow(1.0)
        .center()
        .gap(10.0)
        .fill(t.bg)
        .child(text("Liditor").font(type_::TITLE).color(p.accent))
        .child(text(s.t("welcome.title")).font(type_::TITLE).color(t.text))
        .child(text(s.t("welcome.subtitle")).font(type_::LABEL).color(t.text_secondary))
        .child(row().gap(8.0).child(open_file).child(open_folder).child(new_file).child(settings))
        .child(col().h(12.0))
        .child(recent)
        .child(workspaces)
        .child(keys_list)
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
pub(crate) fn lsp_overlay(s: &App, t: &tok::Theme) -> El {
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
        let mut panel = col()
            .key("completion")
            .w(380.0)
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
        return panel;
    }
    if let Some(h) = &s.hover {
        let p = s.palette_colors();
        let mut card = col()
            .key("hover")
            .w(460.0)
            .padding(9.0)
            .gap(4.0)
            .radius(8.0)
            .fill(t.card)
            .border(1.0, t.card_border)
            .shadow(10.0, 24.0, oklcha(0.0, 0.0, 0.0, 0.4))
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
        return card;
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
        let mut panel = col()
            .key("signature")
            .w(480.0)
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
        return panel;
    }
    col().w_full().h(0.0)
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
