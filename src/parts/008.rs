                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let idx = s.search.as_ref().map(|x| x.index).unwrap_or(0);
                                s.open_hit(idx);
                                s.search = None;
                                tx.focus("editor", false);
                                true
                            }
                            Key::Escape => {
                                s.search = None;
                                tx.focus("editor", false);
                                true
                            }
                            Key::Down => {
                                if let Some(x) = &mut s.search {
                                    x.index = (x.index + 1).min(x.hits.len().saturating_sub(1));
                                }
                                true
                            }
                            Key::Up => {
                                if let Some(x) = &mut s.search {
                                    x.index = x.index.saturating_sub(1);
                                }
                                true
                            }
                            _ => false,
                        }),
                )
                .child(list),
        )
}

fn vim_editor_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.vim { return false; }
    if s.vim_mode == VimMode::Insert && !matches!(e.key, Key::Escape) { return false; }
    s.vim_cmd(e, tx)
}

fn status_text(s: &App, line: usize, column: usize, selected: usize) -> String {
    let mut out = String::new();
    if s.vim { out.push_str(&format!("{}  ", s.vim_label())); }
    out.push_str(&format!(
        "Ln {line}, Col {column}{}    {}    {} lines    {}{}    {}    {}    aa {}    {}",
        if selected > 0 { format!("    sel {selected}") } else { String::new() },
        s.docs[s.active].lang.unwrap_or("plain"),
        s.docs[s.active].edit.text.lines().count(),
        if s.docs[s.active].dirty { "modified" } else { "saved" },
        if s.wrap { "  wrap" } else { "" },
        s.look.name(),
        MONO_PICKS[s.mono].0,
        if s.aa == 0 { format!("auto ({})", s.current_smoothing().1) } else { s.current_smoothing().1.to_string() },
        s.problems_note()
    ));
    out
}

fn view(s: &App, cx: &mut Cx<App>) -> El {
    cx.zoom(s.zoom);
    let t = s.look.tokens();
    let k = s.look.kit();
    let window = cx.window_size();
    let view_h = window.1 / s.zoom;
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
                .child(top_menu_button("File", Menu::File, s.menu == Some(Menu::File), &t))
                .child(top_menu_button("Edit", Menu::Edit, s.menu == Some(Menu::Edit), &t))
                .child(top_menu_button("View", Menu::View, s.menu == Some(Menu::View), &t))
                .child(top_menu_button("Help", Menu::Help, s.menu == Some(Menu::Help), &t)),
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
                        .child(text(if cfg!(target_os = "macos") { "⌘E preview" } else { "Ctrl+E preview" }).font(type_::SECTION).color(if s.preview { t.bg } else { t.text_secondary }))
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
                        .child(text("Settings").font(type_::SECTION).color(if s.settings_open { t.bg } else { t.text_secondary }))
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
            text(status_text(s, line, column, selected))
            .font(type_::SECTION)
            .color(t.text_secondary),
        )
        .child(
            text(if s.note.is_empty() { String::new() } else { s.note.clone() })
                .font(type_::SECTION)
                .color(oklcha(0.72, 0.02, 265.0, 1.0)),
        );

    let body = if s.help_open {
        help_panel(&t)
    } else if s.goto.is_some() {
        goto_view(s, &t)
    } else if s.ex.is_some() {
        ex_view(s, &t)
    } else if s.palette.is_some() {
        palette_view(s, &t)
    } else if s.search.is_some() {
        search_view(s, &t)
    } else {
        let problems_h = if s.problems_open {
            34.0 + (s.diag_list().len().min(6).max(1) as f32) * 23.0 + if s.diag_list().len() > 6 { 28.0 } else { 0.0 }
        } else {
            0.0
        };
        let chrome = 40.0 + 34.0 + 24.0 + if s.menu.is_some() { 38.0 } else { 0.0 } + if s.find.as_ref().map(|f| f.replace.is_some()).unwrap_or(false) { 76.0 } else if s.find.is_some() { 38.0 } else { 0.0 } + problems_h;
        let pane_h = (view_h - chrome - 6.0).max(180.0);
        let blank_new = s.docs.get(s.active).map(|d| d.path.is_none() && d.edit.text.is_empty()).unwrap_or(false);
        let main = if s.preview {
            let d = &s.docs[s.active];
            row()
                .w_full()
                .grow(1.0)
                .child(col().grow(1.7).shrink().h_full().child(editor(s, &k, &t, pane_h, None)))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .h_full()
                        .padding(16.0)
                        .fill(t.card)
                        .child(
                            col()
                                .w_full()
                                .grow(1.0)
                                .scroll(ScrollSpec { stick_bottom: false })
                                .child(Markdown::new(&d.edit.text).selectable(true).scroll_wide(true).build(&k).key("preview")),
                        ),
                )
        } else {
            row().w_full().grow(1.0).child(
                if blank_new {
                    welcome(&t, pane_h)
                } else {
                    editor(s, &k, &t, pane_h, None)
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
                    .child(if s.problems_open { problems_panel(s, &t) } else { col().w_full().h(0.0) }),
            )
            .child(if s.settings_open { settings_panel(s, &t) } else { col().w(0.0) })
    };

    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(top)
        .child(if s.menu.is_some() { menu_strip(s, &t) } else { col().h(0.0) })
        .child(tabs)
        .child(body)
        .child(status)
}

// ---------------------------------------------------------------- keys

fn on_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    let typed_v = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("v"));
    if (e.is_command('v') || typed_v) && e.mods.alt {
        s.vim = !s.vim;
        s.vim_mode = if s.vim { VimMode::Normal } else { VimMode::Insert };
        s.vim_count = 0;
        s.vim_pending = None;
        s.note = format!("vim mode {}", if s.vim { "on" } else { "off" });
        return true;
    }
    let typed_g = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("g"));
    if (e.is_command('g') || typed_g) && !e.mods.shift && !e.mods.alt {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        s.goto = Some(input);
        tx.focus("goto-input", false);
        return true;
    }
    if (e.mods.cmd || e.mods.ctrl || e.mods.logo) && e.mods.alt {
        let aa = e.is_command('a') || matches!(&e.key, Key::Text(t) if t.eq_ignore_ascii_case("a"));
        if aa {
            s.cycle_aa();
            return true;
        }
        let hit = e.is_command('f')
            || matches!(&e.key, Key::Text(t) if t.eq_ignore_ascii_case("f"));
        if hit {
            s.mono = (s.mono + 1) % MONO_PICKS.len();
            tx.set_font_families(SANS, MONO_PICKS[s.mono].1);
            return true;
        }
    }
    if let Key::Function(8) = e.key {
        let list = s.diag_list();
        if !list.is_empty() {
            let next = match (s.problem_at, e.mods.shift) {
                (None, false) => 0,
                (None, true) => list.len() - 1,
                (Some(cur), false) => (cur + 1) % list.len(),
                (Some(cur), true) => (cur + list.len() - 1) % list.len(),
            };
            s.goto_diag(next);
            tx.focus("editor", false);
        }
        return true;
    }
    if s.vim && s.vim_cmd(e, tx) {
        return true;
    }
    let typed_m = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("m"));
    if (e.is_command('m') || typed_m) && e.mods.shift {
        s.problems_open = !s.problems_open;
        s.problem_at = None;
        return true;
    }
    if e.is_command('r') && e.mods.shift {
        let i = s.active;
        if s.docs.get(i).map(|d| d.dirty).unwrap_or(false) {
            s.note = "unsaved changes; not reloading".into();
        } else {
            s.reload_from_disk(i);
        }
        return true;
    }
    if e.is_command('h') {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        let mut repl = TextEdit::new(String::new());
        repl.set_single_line(true);
        s.find = Some(Find { input, index: 0, matches: Vec::new(), replace: Some(repl) });
        tx.focus("find-input", false);
        return true;
    }
    if e.is_command('p') {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        s.palette = Some(Palette { input, index: 0, commands: e.mods.shift });
        tx.focus("palette-input", false);
        return true;
    }
    let typed_f = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("f"));
    if (e.is_command('f') || typed_f) && !e.mods.alt {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        if e.mods.shift {
            s.search = Some(Search { input, index: 0, hits: Vec::new() });
            tx.focus("search-input", false);
        } else {
            s.find = Some(Find { input, index: 0, matches: Vec::new(), replace: None });
            tx.focus("find-input", false);
        }
        return true;
    }
    if e.is_command('o') {
        if e.mods.shift {
            pick_folder(s, tx);
        } else {
            pick_file(s, tx);
        }
        return true;
    }
    if let Key::Function(1) = e.key {
        s.help_open = !s.help_open;
        return true;
    }
    if e.is_command('s') {
        s.save();
        return true;
    }
    if e.is_command('e') {
        s.preview = !s.preview;
        return true;
    }
    if e.is_command('t') {
        s.look = s.look.next();
        return true;
    }
    if e.is_command('=') || e.is_command('+') {
        s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0);
        return true;
    }
    if e.is_command('-') {
        s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0);
        return true;
    }
