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

fn sidebar(s: &App, t: &tok::Theme) -> El {
    let mut list = col().w_full().gap(1.0).padding(6.0);
    for (i, p) in s.files.iter().enumerate() {
        let path = p.clone();
        let label = name_of(p);
        let dir = pretty(p.parent().unwrap_or(p), &s.root);
        let open = s.docs.iter().any(|d| d.path.as_deref() == Some(path.as_path()));
        list = list.child(
            row()
                .key(format!("file-{i}"))
                .w_full()
                .h(26.0)
                .items_center()
                .gap(6.0)
                .padding(6.0)
                .radius(5.0)
                .fill(if open { t.control_off } else { t.bg })
                .child(text(&label).font(type_::LABEL).color(if open { t.text } else { t.text_secondary }))
                .child(text(&dir).font(type_::SECTION).color(oklcha(0.6, 0.0, 0.0, 0.66)))
                .on_press(move |s: &mut App| s.open(path.clone())),
        );
    }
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
                        .child(text("FILES").font(type_::SECTION).color(t.text_secondary))
                        .child(
                            text(s.root.file_name().and_then(|n| n.to_str()).unwrap_or(""))
                                .font(type_::SECTION)
                                .color(oklcha(0.6, 0.0, 0.0, 0.55)),
                        ),
                )
                .child(text(format!("{}", s.files.len())).font(type_::SECTION).color(oklcha(0.6, 0.0, 0.0, 0.6))),
        )
        .child(list.grow(1.0).scroll(ScrollSpec { stick_bottom: false }))
}


fn problems_panel(s: &App, t: &tok::Theme) -> El {
    let list = s.diag_list();
    // Highlight by where the caret actually is, not by a stored index: it survives re-analysis.
    let caret_line = {
        let d = &s.docs[s.active];
        let caret = d.edit.focus.min(d.edit.text.len());
        d.edit.text[..caret].bytes().filter(|b| *b == b'\n').count() as u32
    };
    let shown = list.len().min(6);
    let mut rows = col().w_full().gap(1.0);
    if list.is_empty() {
        rows = rows.child(
            text("no diagnostics").font(type_::SECTION).color(t.text_secondary).padding(6.0),
        );
    }
    for i in 0..shown {
        let d = &list[i];
        let on = d.line == caret_line;
        let color = match d.severity {
            1 => oklch(0.62, 0.19, 25.0),
            2 => oklch(0.74, 0.15, 70.0),
            _ => t.text_secondary,
        };
        let marker = if on { "▸" } else { " " };
        let label = format!(
            "{marker} {:>4}  {}",
            d.line + 1,
            d.message.lines().next().unwrap_or("")
        );
        rows = rows.child(
            el()
                .key(format!("prob-{i}"))
                .w_full()
                .h(22.0)
                .items_center()
                .padding(6.0)
                .radius(4.0)
                .child(text(label).font(type_::SECTION).color(color))
                .on_press(move |s: &mut App| {
                    s.goto_diag(i);
                }),
        );
    }
    if list.len() > shown {
        rows = rows.child(
            text(format!("… {} more (F8 to walk them)", list.len() - shown))
                .font(type_::SECTION)
                .color(t.text_secondary)
                .padding(6.0),
        );
    }
    col()
        .key("problems")
        .w_full()
        .gap(4.0)
        .padding(8.0)
        .fill(t.card)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(
                    text(format!("PROBLEMS  {}", list.len()))
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                )
                .child(
                    text("F8 next · Shift+F8 prev · Esc close")
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                ),
        )
        .child(rows)
}

fn find_bar(s: &App, t: &tok::Theme) -> El {
    let Some(f) = &s.find else { return el() };
    let note = s.find_note();
    let row1 = row()
        .key("find-bar")
        .w_full()
        .h(38.0)
        .items_center()
        .gap(10.0)
        .padding(10.0)
        .fill(t.card)
        .child(text("find").font(type_::SECTION).color(t.text_secondary))
        .child(
            text_input(&f.input, type_::MONO_CAPTION)
                .key("find-input")
                .single_line()
                .grow(1.0)
                .h(26.0)
                .color(t.text)
                .placeholder("type to search this file", t.text_secondary)
                .on_edit(|s: &mut App| &mut s.find.as_mut().unwrap().input)
                .on_input_change(|s: &mut App, _tx: &mut Tx| {
                    s.recompute_find();
                    s.jump_to_match();
                })
                .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                    Key::Tab if s.find.as_ref().map(|f| f.replace.is_some()).unwrap_or(false) => {
                        tx.focus("replace-input", false);
                        true
                    }
                    Key::Enter if s.find.as_ref().map(|f| f.replace.is_some()).unwrap_or(false) && ev.mods.shift => {
                        tx.focus("replace-input", false);
                        true
                    }
                    Key::Enter => {
                        s.step_find(if ev.mods.shift { -1 } else { 1 });
                        true
                    }
                    Key::Escape => {
                        if s.vim {
                            let q = s.find.as_ref().map(|f| f.input.text.clone()).unwrap_or_default();
                            if !q.is_empty() { s.vim_search = Some(q); }
                        }
                        s.find = None;
                        tx.focus("editor", false);
                        true
                    }
                    _ => false,
                }),
        )
        .child(text(note).font(type_::SECTION).color(t.text_secondary))
        .child(
            el()
                .key("find-prev")
                .size(24.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("↑").color(t.text_secondary))
                .on_press(|s: &mut App| s.step_find(-1)),
        )
        .child(
            el()
                .key("find-next")
                .size(24.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("↓").color(t.text_secondary))
                .on_press(|s: &mut App| s.step_find(1)),
        )
        .child(text("esc").font(type_::SECTION).color(t.text_secondary));

    let Some(repl) = &f.replace else { return row1 };
    let row2 = row()
        .w_full()
        .h(38.0)
        .items_center()
        .gap(10.0)
        .padding(10.0)
        .fill(t.card)
        .child(text("with").font(type_::SECTION).color(t.text_secondary))
        .child(
            text_input(repl, type_::MONO_CAPTION)
                .key("replace-input")
                .single_line()
                .grow(1.0)
                .h(26.0)
                .color(t.text)
                .placeholder("replacement", t.text_secondary)
                .on_edit(|s: &mut App| s.find.as_mut().unwrap().replace.as_mut().unwrap())
                .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                    Key::Enter if ev.mods.shift => {
                        s.replace_all();
                        true
                    }
                    Key::Enter => {
                        s.replace_one();
                        true
                    }
                    Key::Escape => {
                        s.find = None;
                        tx.focus("editor", false);
                        true
                    }
                    _ => false,
                }),
        )
        .child(
            el()
                .key("replace-one")
                .size(66.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("replace").font(type_::SECTION).color(t.text_secondary))
                .on_press(|s: &mut App| s.replace_one()),
        )
        .child(
            el()
                .key("replace-all")
                .size(48.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("all").font(type_::SECTION).color(t.text_secondary))
                .on_press(|s: &mut App| s.replace_all()),
        )
        .child(text("shift+enter = all").font(type_::SECTION).color(t.text_secondary));
    col().w_full().child(row1).child(row2)
}


fn editor(s: &App, k: &Kit, t: &tok::Theme, height: f32, width: Option<f32>) -> El {
    let d = &s.docs[s.active];
    let diags: &[lsp::Diag] = d
        .path
        .as_ref()
        .and_then(|p| s.lsp.as_ref().map(|c| (p, c)))
        .and_then(|(p, c)| c.diags.get(&lsp::uri_for(p)))
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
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

