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

fn goto_view(s: &App, t: &tok::Theme) -> El {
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

fn ex_view(s: &App, t: &tok::Theme) -> El {
    let input = s.ex.as_ref().unwrap();
    col()
        .grow(1.0)
        .h_full()
        .fill(t.bg)
        .padding(60.0)
        .items_center()
        .child(
            col()
                .w(420.0)
                .gap(8.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
                .child(text(":").font(type_::SECTION).color(t.text_secondary))
                .child(
                    text_input(input, type_::MONO_CAPTION)
                        .key("ex-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder("w | q | wq | q! | line number", t.text_secondary)
                        .on_edit(|s: &mut App| s.ex.as_mut().unwrap())
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let cmd = s.ex.as_ref().map(|e| e.text.trim().to_string()).unwrap_or_default();
                                s.ex = None;
                                tx.focus("editor", false);
                                match cmd.as_str() {
                                    "w" => s.save(),
                                    "q" => s.close(s.active),
                                    "q!" => {
                                        let i = s.active;
                                        s.docs[i].dirty = false;
                                        s.close(i);
                                    }
                                    "wq" => {
                                        s.save();
                                        s.close(s.active);
                                    }
                                    _ => {
                                        if let Ok(n) = cmd.parse::<usize>() {
                                            let line = n.saturating_sub(1).min(s.vim_lines().saturating_sub(1));
                                            let p = s.vim_line_start(line);
                                            let d = &mut s.docs[s.active];
                                            d.edit.set_selection(p, p);
                                        } else {
                                            s.note = format!("unknown ex: {cmd}");
                                        }
                                    }
                                }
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
                .child(text("enter runs · esc cancels").font(type_::SECTION).color(t.text_secondary)),
        )
}

fn palette_view(s: &App, t: &tok::Theme) -> El {
    let is_cmd = s.palette.as_ref().map(|p| p.commands).unwrap_or(false);
    let idx = s.palette.as_ref().map(|p| p.index).unwrap_or(0);
    let rows: Vec<(String, String, Option<String>)> = if is_cmd {
        s.command_hits()
            .iter()
            .map(|(name, key)| (name.to_string(), format!("⌨ {key}"), Some(name.to_string())))
            .collect()
    } else {
        s.palette_hits()
            .iter()
            .map(|p| (name_of(p), p.parent().map(|d| pretty(d, &s.root)).unwrap_or_default(), None))
            .collect()
    };
    let mut list = col().w_full().gap(1.0);
    for (i, (label, sub, command)) in rows.iter().take(12).enumerate() {
        let on = i == idx;
        let path = s.palette_hits().get(i).map(|p| (*p).clone());
        let cmd = command.clone();
        let pth = path.clone();
        list = list.child(
            row()
                .w_full()
                .h(28.0)
                .items_center()
                .gap(10.0)
                .padding(7.0)
                .radius(5.0)
                .fill(if on { t.control_off } else { t.bg })
                .child(text(label).font(type_::LABEL).color(if on { t.text } else { t.text_secondary }))
                .child(text(sub).font(type_::SECTION).color(oklcha(0.62, 0.0, 0.0, 0.7)))
                .on_press(move |s: &mut App| match (&cmd, &pth) {
                    (Some(name), _) => s.pending_command = Some(name.clone()),
                    (None, Some(p)) => s.open(p.clone()),
                    _ => {}
                }),
        );
    }
    col()
        .grow(1.0)
        .h_full()
        .fill(t.bg)
        .padding(60.0)
        .items_center()
        .child(
            col()
                .w(560.0)
                .gap(10.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
                .child(
                    text(if is_cmd { "command palette" } else { "go to file" })
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                )
                .child(
                    text_input(&s.palette.as_ref().unwrap().input, type_::BODY)
                        .key("palette-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder(if is_cmd { "command" } else { "file name" }, t.text_secondary)
                        .on_edit(|s: &mut App| &mut s.palette.as_mut().unwrap().input)
                        .on_input_change(|s: &mut App, _tx: &mut Tx| {
                            if let Some(p) = &mut s.palette {
                                p.index = 0;
                            }
                        })
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let idx = s.palette.as_ref().map(|p| p.index).unwrap_or(0);
                                let cmd = s.palette.as_ref().map(|p| p.commands).unwrap_or(false);
                                if cmd {
                                    if let Some((name, _)) = s.command_hits().get(idx) {
                                        s.pending_command = Some((*name).to_string());
                                    }
                                } else {
                                    let hits: Vec<PathBuf> =
                                        s.palette_hits().iter().map(|p| (*p).clone()).collect();
                                    if let Some(p) = hits.get(idx).cloned() {
                                        s.open(p);
                                    }
                                    tx.focus("editor", false);
                                }
                                true
                            }
                            Key::Escape => {
                                s.palette = None;
                                tx.focus("editor", false);
                                true
                            }
                            Key::Down => {
                                let last = s.palette_rows().saturating_sub(1);
                                if let Some(p) = &mut s.palette {
                                    p.index = (p.index + 1).min(last);
                                }
                                true
                            }
                            Key::Up => {
                                if let Some(p) = &mut s.palette {
                                    p.index = p.index.saturating_sub(1);
                                }
                                true
                            }
                            _ => false,
                        }),
                )
                .child(list),
        )
    }

fn search_view(s: &App, t: &tok::Theme) -> El {
    let sr = s.search.as_ref().unwrap();
    let idx = sr.index;
    let mut list = col().w_full().gap(1.0);
    for (i, h) in sr.hits.iter().take(12).enumerate() {
        let on = i == idx;
        let name = name_of(&h.path);
        let dir = h.path.parent().map(|d| pretty(d, &s.root)).unwrap_or_default();
        list = list.child(
            row()
                .key(format!("hit-{i}"))
                .w_full()
                .h(26.0)
                .items_center()
                .gap(8.0)
                .padding(6.0)
                .radius(5.0)
                .fill(if on { t.control_off } else { t.bg })
                .child(text(name).font(type_::LABEL).color(if on { t.text } else { t.text_secondary }))
                .child(text(format!("L{}", h.line)).font(type_::SECTION).color(oklcha(0.62, 0.0, 0.0, 0.7)))
                .child(text(&dir).font(type_::SECTION).color(oklcha(0.55, 0.0, 0.0, 0.55)))
                .child(text(&h.text).font(type_::SECTION).color(t.text_secondary))
                .on_press(move |s: &mut App| s.open_hit(i)),
        );
    }
    let total = sr.hits.len();
    let note = if sr.input.text.is_empty() { String::new() } else { format!("{total} hits") };
    col()
        .grow(1.0)
        .h_full()
        .fill(t.bg)
        .padding(56.0)
        .items_center()
        .child(
            col()
                .w(760.0)
                .gap(10.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .child(text("search project").font(type_::SECTION).color(t.text_secondary))
                        .child(text(note).font(type_::SECTION).color(t.text_secondary)),
                )
                .child(
                    text_input(&sr.input, type_::BODY)
                        .key("search-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder("text to find across the sidebar's files", t.text_secondary)
                        .on_edit(|s: &mut App| &mut s.search.as_mut().unwrap().input)
                        .on_input_change(|s: &mut App, _tx: &mut Tx| s.run_search())

