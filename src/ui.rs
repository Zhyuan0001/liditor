//! Window layout and the editor-area widgets: tabs, sidebar, status chips, preview

use super::*;

pub(crate) const SIDEBAR_W: f32 = 226.0;

pub(crate) const TAB_H: f32 = 34.0;

pub(crate) fn tab(s: &App, i: usize, t: &tok::Theme) -> El {
    let d = &s.docs[i];
    let on = i == s.active;
    let dot = if d.dirty { el().key(format!("dot-{i}")).size(6.0, 6.0).radius(3.0).fill(tok::accent(0, true)) } else { el() };
    let close = el()
        .key(format!("close-{i}"))
        .size(16.0, 16.0)
        .radius(4.0)
        .center()
        .child(text("×").font(type_::LABEL).color(t.text_secondary))
        .on_press(move |s: &mut App| s.close(i));
    row()
        .key(format!("tab-{i}"))
        .role("tab")
        .label(&d.name)
        .h(TAB_H)
        .items_center()
        .gap(6.0)
        .padding(8.0)
        .radius(6.0)
        .fill(if on { t.card } else { t.bg })
        .child(dot)
        .child(text(&d.name).font(if on { type_::BODY } else { type_::LABEL }).color(if on { t.text } else { t.text_secondary }))
        .child(close)
        .on_press(move |s: &mut App| s.active = i)
}

pub(crate) fn sidebar(s: &App, t: &tok::Theme) -> El {
    let sel = s.tree_sel.clone();
    let root = s.root.clone();
    let tree = tree_dir(s, &root, t, 0);
    let new_target = sel.clone().filter(|p| p.is_dir()).unwrap_or_else(|| {
        sel.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| s.root.clone())
    });
    let target_file = new_target.clone();
    let target_dir = new_target;
    let rename_target = sel.clone().unwrap_or_else(|| s.root.clone());
    let delete_target = sel.clone().unwrap_or_else(|| s.root.clone());
    let toolbar = row()
        .w_full()
        .h(28.0)
        .gap(2.0)
        .padding(4.0)
        .child(tree_button("tree-new-file", "+f", t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::NewFile, target_file.clone(), "untitled.md", tx);
        }))
        .child(tree_button("tree-new-dir", "+d", t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::NewDir, target_dir.clone(), "new-folder", tx);
        }))
        .child(tree_button("tree-rename", "rename", t, move |s: &mut App, tx: &mut Tx| {
            let name = name_of(&rename_target);
            s.open_fs_prompt(FsKind::Rename, rename_target.clone(), &name, tx);
        }))
        .child(tree_button("tree-delete", "del", t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::Delete, delete_target.clone(), "", tx);
        }));
    col()
        .w(SIDEBAR_W)
        .h_full()
        .fill(t.card)
        .child(
            row()
                .w_full()
                .h(30.0)
                .items_center()
                .justify_between()
                .padding(10.0)
                .child(
                    row()
                        .items_center()
                        .gap(6.0)
                        .child(text(s.tr("FILES", "文件")).font(type_::SECTION).color(t.text_secondary))
                        .child(
                            text(s.root.file_name().and_then(|n| n.to_str()).unwrap_or(""))
                                .font(type_::SECTION)
                                .color(oklcha(0.6, 0.0, 0.0, 0.55)),
                        ),
                )
                .child(text(format!("{}", s.files.len())).font(type_::SECTION).color(oklcha(0.6, 0.0, 0.0, 0.6))),
        )
        .child(toolbar)
        .child(tree.grow(1.0).scroll(ScrollSpec { stick_bottom: false }))
}

pub(crate) fn editor_doc(s: &App, idx: usize, k: &Kit, t: &tok::Theme, height: f32, width: Option<f32>, split: bool) -> El {
    let d = &s.docs[idx];
    let diags: &[lsp::Diag] = match d.path.as_ref() {
        Some(p) => s.lsp_for(p).and_then(|c| c.diags.get(&lsp::uri_for(p))).map(|v| v.as_slice()).unwrap_or(&[]),
        None => &[],
    };
    let mut e = CodeEditor::new(&d.edit)
        .label(&d.name)
        .language_opt(d.lang.map(str::to_string))
        .line_numbers(true)
        .highlight_active_line(true)
        .highlight_matching_brackets(true)
        .auto_indent(true)
        .auto_close_pairs(true)
        .plain()
        .scroll_bar(true)
        .wrap(s.wrap)
        .height(height)
        .spans({
            let mut spans = diag_spans(&d.edit.text, diags);
            spans.extend(vim_cursor_spans(s, &d.edit.text, t));
            spans
        })
        .on_key(vim_editor_key)
        .on_edit(|s: &mut App| {
            let i = s.active;
            let changed = s.docs[i].edit.text != s.docs[i].saved;
            s.docs[i].dirty = changed;
            s.note.clear();
            &mut s.docs[i].edit
        })
        .build(k)
        .key("editor");
    if let Some(w) = width {
        e = e.w(w);
    } else {
        e = e.w_full();
    }
    e.fill(t.bg)
}

pub(crate) fn goto_view(s: &App, t: &tok::Theme) -> El {
    let input = s.goto.as_ref().unwrap();
    col()
        .grow(1.0)
        .h_full()
        .fill(t.bg)
        .padding(60.0)
        .items_center()
        .child(
            col()
                .w(360.0)
                .gap(8.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
                .child(text("go to line").font(type_::SECTION).color(t.text_secondary))
                .child(
                    text_input(input, type_::BODY)
                        .key("goto-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder("line number", t.text_secondary)
                        .on_edit(|s: &mut App| s.goto.as_mut().unwrap())
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let n: usize = s.goto.as_ref().map(|g| g.text.trim().parse().unwrap_or(1)).unwrap_or(1);
                                let line = n.saturating_sub(1).min(s.vim_lines().saturating_sub(1));
                                let p = s.vim_line_start(line);
                                let d = &mut s.docs[s.active];
                                d.edit.set_selection(p, p);
                                s.goto = None;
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

pub(crate) fn status_text(s: &App, line: usize, column: usize, selected: usize) -> String {
    let mut out = String::new();
    if s.vim { out.push_str(&format!("{}  ", s.vim_label())); }
    let pos = if s.zh {
        format!("行 {line}，列 {column}")
    } else {
        format!("Ln {line}, Col {column}")
    };
    out.push_str(&format!(
        "{pos}{}    {}    {} {}    {}{}    {}    {}    aa {}    {}",
        if selected > 0 { if s.zh { format!("    已选 {selected}") } else { format!("    sel {selected}") } } else { String::new() },
        s.docs[s.active].lang.unwrap_or(if s.zh { "纯文本" } else { "plain" }),
        s.docs[s.active].edit.text.lines().count(),
        if s.zh { "行" } else { "lines" },
        if s.docs[s.active].dirty { s.tr("modified", "已修改") } else { s.tr("saved", "已保存") },
        if s.wrap { s.tr("  wrap", "  换行") } else { "" },
        s.look.name(),
        MONO_PICKS[s.mono].0,
        if s.aa == 0 { format!("auto ({})", s.current_smoothing().1) } else { s.current_smoothing().1.to_string() },
        s.problems_note()
    ));
    out
}

pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    cx.zoom(s.zoom);
    let t = s.look.tokens();
    let k = s.look.kit();
    let window = cx.window_size();
    let view_h = window.1 / s.zoom;
    let view_w = window.0 / s.zoom;
    let (line, column) = s.caret();
    let selected = s.docs[s.active].edit.selected().chars().count();

    let top = row()
        .w_full()
        .h(40.0)
        .items_center()
        .justify_between()
        .padding(12.0)
        .fill(t.card)
        .child(
            row()
                .items_center()
                .gap(3.0)
                .child(text("editor-lite").font(type_::TITLE).color(t.text).padding(6.0))
                .child(top_menu_button("file", s.tr("File", "文件"), Menu::File, s.menu == Some(Menu::File), &t))
                .child(top_menu_button("edit", s.tr("Edit", "编辑"), Menu::Edit, s.menu == Some(Menu::Edit), &t))
                .child(top_menu_button("view", s.tr("View", "视图"), Menu::View, s.menu == Some(Menu::View), &t))
                .child(top_menu_button("help", s.tr("Help", "帮助"), Menu::Help, s.menu == Some(Menu::Help), &t)),
        )
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(
                    el()
                        .key("toggle-preview")
                        .role("button")
                        .label("Preview")
                        .h(24.0)
                        .padding(9.0)
                        .radius(6.0)
                        .fill(if s.preview { tok::accent(0, true) } else { t.control_off })
                        .center()
                        .child(text(s.tr(if cfg!(target_os = "macos") { "⌘E preview" } else { "Ctrl+E preview" }, "Ctrl+E 预览")).font(type_::SECTION).color(if s.preview { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| s.preview = !s.preview),
                )
                .child(
                    el()
                        .key("settings-toggle")
                        .role("button")
                        .label("Settings")
                        .h(24.0)
                        .padding(9.0)
                        .radius(6.0)
                        .fill(if s.settings_open { tok::accent(0, true) } else { t.control_off })
                        .center()
                        .child(text(s.tr("Settings", "设置")).font(type_::SECTION).color(if s.settings_open { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.settings_open = !s.settings_open;
                            s.menu = None;
                            s.help_open = false;
                        }),
                ),
        );

    let mut tabs = row().w_full().h(TAB_H).items_center().gap(2.0).padding(6.0).fill(t.bg);
    for i in 0..s.docs.len() {
        tabs = tabs.child(tab(s, i, &t));
    }
    tabs = tabs.child(
        el()
            .key("new-tab")
            .size(24.0, 24.0)
            .radius(5.0)
            .center()
            .child(text("+").font(type_::LABEL).color(t.text_secondary))
            .on_press(|s: &mut App| s.new_doc()),
    );

    let status = row()
        .w_full()
        .h(24.0)
        .items_center()
        .justify_between()
        .padding(12.0)
        .fill(t.card)
        .child(
            row().items_center().gap(8.0)
                .child(text(status_text(s, line, column, selected)).font(type_::SECTION).color(t.text_secondary))
                .child(status_chip("eol", s.docs[s.active].eol.label(), &t, |s: &mut App| {
                    let d = &mut s.docs[s.active];
                    d.eol = d.eol.next();
                    d.dirty = true;
                    s.note = if s.zh { format!("换行符：{}", d.eol.label()) } else { format!("line endings: {}", d.eol.label()) };
                }))
                .child(status_chip("bom", if s.docs[s.active].bom { "BOM" } else if s.zh { "无 BOM" } else { "no BOM" }, &t, |s: &mut App| {
                    let d = &mut s.docs[s.active];
                    d.bom = !d.bom;
                    d.dirty = true;
                    s.note = if s.zh { format!("BOM：{}", if d.bom { "开" } else { "关" }) } else { format!("BOM: {}", if d.bom { "on" } else { "off" }) };
                }))
                .child(if s.docs[s.active].read_only {
                    status_chip("readonly", s.tr("read-only", "只读"), &t, |s: &mut App| s.note = if s.zh { "文件不是有效 UTF-8".into() } else { "file is not valid UTF-8".into() })
                } else { el() }),
        )
        .child(
            row().items_center().gap(8.0)
                .child(if s.docs[s.active].conflict {
                    row().gap(4.0)
                        .child(status_chip("reload-disk", s.tr("disk changed: reload", "磁盘已变：重载"), &t, |s: &mut App| s.reload_force()))
                        .child(status_chip("overwrite-disk", s.tr("overwrite", "覆盖"), &t, |s: &mut App| s.overwrite_conflict()))
                } else { el() })
                .child(text(if s.note.is_empty() { String::new() } else { s.note.clone() })
                    .font(type_::SECTION)
                    .color(oklcha(0.72, 0.02, 265.0, 1.0))),
        );

    let body = if s.help_open {
        help_panel(s, &t)
    } else if s.goto.is_some() {
        goto_view(s, &t)
    } else if s.ex.is_some() {
        ex_view(s, &t)
    } else if s.save_as.is_some() {
        save_as_view(s, &t)
    } else if s.fs_prompt.is_some() {
        fs_prompt_view(s, &t)
    } else if s.palette.is_some() {
        palette_view(s, &t)
    } else if s.search.is_some() {
        search_view(s, &t)
    } else {
        let problems_h = if s.problems_open { 220.0 } else { 0.0 };
        let chrome = 40.0 + 34.0 + 24.0 + if s.find.as_ref().map(|f| f.replace.is_some()).unwrap_or(false) { 76.0 } else if s.find.is_some() { 38.0 } else { 0.0 } + problems_h;
        let pane_h = (view_h - chrome - 6.0).max(180.0);
        let blank_new = s.docs.get(s.active).map(|d| d.path.is_none() && d.edit.text.is_empty()).unwrap_or(false);
        let main = if s.preview {
            let frac = s.preview_frac.clamp(0.2, 0.75);
            row()
                .w_full()
                .grow(1.0)
                .child(col().grow(1.0 - frac).shrink().h_full().child(editor_doc(s, s.active, &k, &t, pane_h, None, false)))
                .child(preview_divider(&t, view_w))
                .child(preview_pane(s, &k, &t, pane_h, frac))
        } else if let Some(second) = s.split.filter(|i| *i < s.docs.len()) {
            row().w_full().grow(1.0).gap(1.0)
                .child(col().grow(1.0).shrink().h_full().child(editor_doc(s, s.active, &k, &t, pane_h, None, false)))
                .child(col().grow(1.0).shrink().h_full().child(editor_doc(s, second, &k, &t, pane_h, None, true)))
        } else {
            row().w_full().grow(1.0).child(
                if blank_new {
                    welcome(s, &t, pane_h)
                } else {
                    editor_doc(s, s.active, &k, &t, pane_h, None, false)
                },
            )
        };
        row()
            .w_full()
            .grow(1.0)
            .h_full()
            .child(sidebar(s, &t))
            .child(
                col()
                    .grow(1.0)
                    .h_full()
                    .fill(t.bg)
                    .child(find_bar(s, &t))
                    .child(main)
                    .child(lsp_overlay(s, &t))
                    .child(if s.problems_open { problems_panel(s, &t) } else { col().w_full().h(0.0) }),
            )
            .child(if s.settings_open { settings_panel(s, &t) } else { col().w(0.0) })
    };

    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(top)
        .child(tabs)
        .child(body)
        .child(status)
        .child(menu_scrim(s))
        .child(menu_overlay(s, &t))
}

/// The open menu floats over the tabs and the editor, just under the bar it belongs to. The x is
/// where its button sits; the four labels are fixed, so a table beats measuring the bar.
fn menu_overlay(s: &App, t: &tok::Theme) -> El {
    let x = match s.menu {
        Some(Menu::File) => 104.0,
        Some(Menu::Edit) => 150.0,
        Some(Menu::View) => 196.0,
        Some(Menu::Help) => 246.0,
        None => return el().w(0.0).h(0.0),
    };
    menu_panel(s, t).absolute(x, 40.0)
}

/// An open menu swallows the next click outside itself: pressing the editor closes it instead of
/// moving the caret somewhere invisible behind the panel. The bar itself stays live so its labels
/// can switch menus.
fn menu_scrim(s: &App) -> El {
    if s.menu.is_none() {
        return el().w(0.0).h(0.0);
    }
    // The wash is almost invisible, but an element with no fill is not hit-tested, so a
    // transparent scrim would let every click through to the editor underneath.
    el().absolute(0.0, 40.0).w_full().h_full().fill(oklcha(0.0, 0.0, 0.0, 0.001)).on_press(|s: &mut App| s.menu = None)
}

pub(crate) fn status_chip(key: &str, label: &str, t: &tok::Theme, f: fn(&mut App)) -> El {
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(18.0)
        .padding(5.0)
        .radius(4.0)
        .center()
        .fill(t.control_off)
        .hover_fill(t.card)
        .child(text(label).font(type_::SECTION).color(t.text_secondary))
        .on_press(move |s: &mut App| f(s))
}

pub(crate) fn toggle_chip(key: &str, label: &str, on: bool, t: &tok::Theme) -> El {
    let key_s = key.to_string();
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(20.0)
        .padding(5.0)
        .radius(4.0)
        .center()
        .fill(if on { tok::accent(0, true) } else { t.control_off })
        .child(text(label).font(type_::SECTION).color(if on { t.bg } else { t.text_secondary }))
        .on_press(move |s: &mut App| {
            match key_s.as_str() {
                "find-case" => if let Some(f) = &mut s.find { f.case = !f.case; },
                "find-word" => if let Some(f) = &mut s.find { f.word = !f.word; },
                "find-regex" => if let Some(f) = &mut s.find { f.regex = !f.regex; },
                "search-case" => if let Some(x) = &mut s.search { x.case = !x.case; },
                "search-word" => if let Some(x) = &mut s.search { x.word = !x.word; },
                "search-regex" => if let Some(x) = &mut s.search { x.regex = !x.regex; },
                _ => {}
            }
            if key_s.starts_with("find") {
                s.recompute_find();
                s.jump_to_match();
            } else {
                s.run_search();
            }
        })
}

pub(crate) fn markdown_sections(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut section = 0usize;
    for line in text.split_inclusive('\n') {
        if line.starts_with('#') && !current.trim().is_empty() {
            out.push((section, std::mem::take(&mut current)));
            section += 1;
        }
        current.push_str(line);
    }
    if !current.is_empty() { out.push((section, current)); }
    out
}

pub(crate) fn section_at(text: &str, byte: usize) -> usize {
    let mut section = 0usize;
    let mut pos = 0usize;
    for line in text.split_inclusive('\n') {
        if pos > byte { break; }
        if line.starts_with('#') && pos > 0 { section += 1; }
        pos += line.len();
    }
    section
}

/// The 5 pt gutter between the editor and its preview. Dragging it moves the split; the share
/// lives on `App`, so the divider does not need state of its own.
fn preview_divider(t: &tok::Theme, view_w: f32) -> El {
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

pub(crate) fn preview_pane(s: &App, k: &Kit, t: &tok::Theme, height: f32, frac: f32) -> El {
    let blocks = if s.preview_doc == s.active { s.preview_blocks.clone() } else { Vec::new() };
    let mut list = col().w_full().gap(6.0).padding(16.0);
    for (i, chunk) in blocks.into_iter().enumerate() {
        list = list.child(
            col()
                .key(format!("preview-sec-{i}"))
                .w_full()
                .child(Markdown::new(&chunk).selectable(true).scroll_wide(true).build(k)),
        );
    }
    col()
        .grow(frac)
        .shrink()
        .h_full()
        .fill(t.card)
        .child(
            col()
                .key("preview-scroll")
                .w_full()
                .h(height)
                .grow(1.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(list),
        )
}
