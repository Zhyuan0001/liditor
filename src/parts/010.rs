#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    File,
    Edit,
    View,
    Help,
}

fn top_menu_button(label: &str, which: Menu, open: bool, t: &tok::Theme) -> El {
    el()
        .key(format!("menu-{}", label.to_ascii_lowercase()))
        .role("button")
        .label(label)
        .h(26.0)
        .padding(9.0)
        .radius(5.0)
        .center()
        .fill(if open { t.card } else { t.bg })
        .child(text(label).font(type_::LABEL).color(if open { t.text } else { t.text_secondary }))
        .on_press(move |s: &mut App| {
            s.menu = if s.menu == Some(which) { None } else { Some(which) };
            s.settings_open = false;
        })
}

fn slug(label: &str) -> String {
    label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn menu_action(label: &str, f: fn(&mut App), t: &tok::Theme) -> El {
    el()
        .key(format!("act-{}", slug(label)))
        .role("button")
        .label(label)
        .h(26.0)
        .padding(9.0)
        .radius(5.0)
        .center()
        .fill(t.control_off)
        .child(text(label).font(type_::SECTION).color(t.text))
        .on_press(move |s: &mut App| {
            s.menu = None;
            f(s);
        })
}

fn menu_action_tx(label: &str, f: fn(&mut App, &mut Tx), t: &tok::Theme) -> El {
    el()
        .key(format!("act-{}", slug(label)))
        .role("button")
        .label(label)
        .h(26.0)
        .padding(9.0)
        .radius(5.0)
        .center()
        .fill(t.control_off)
        .child(text(label).font(type_::SECTION).color(t.text))
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            s.menu = None;
            f(s, tx);
        })
}

fn menu_strip(s: &App, t: &tok::Theme) -> El {
    let mut bar = row().w_full().h(38.0).items_center().gap(4.0).padding(8.0).fill(t.card);
    match s.menu {
        Some(Menu::File) => {
            bar = bar
                .child(menu_action("New", act_new, t))
                .child(menu_action_tx("Open file…", pick_file, t))
                .child(menu_action_tx("Open folder…", pick_folder, t))
                .child(menu_action("Save", act_save, t))
                .child(menu_action("Close tab", act_close_tab, t));
        }
        Some(Menu::Edit) => {
            bar = bar
                .child(menu_action_tx("Find", act_find, t))
                .child(menu_action_tx("Replace", act_replace, t))
                .child(menu_action_tx("Project search", act_project_search, t))
                .child(menu_action_tx("Command palette", act_palette, t));
        }
        Some(Menu::View) => {
            bar = bar
                .child(menu_action(if s.preview { "Preview off" } else { "Preview on" }, act_preview, t))
                .child(menu_action("Next theme", act_theme, t))
                .child(menu_action("Zoom −", act_zoom_out, t))
                .child(menu_action("Zoom +", act_zoom_in, t))
                .child(menu_action("100%", act_zoom_reset, t))
                .child(menu_action(if s.wrap { "Wrap off" } else { "Wrap on" }, act_wrap, t))
                .child(menu_action(if s.vim { "Vim off" } else { "Vim on" }, act_vim, t));
        }
        Some(Menu::Help) => {
            bar = bar
                .child(menu_action("Keyboard shortcuts", act_help, t))
                .child(menu_action("About editor-lite", act_about, t));
        }
        None => {}
    }
    bar
}

fn settings_panel(s: &App, t: &tok::Theme) -> El {
    let themes = [
        (Look::Nocturne, "nocturne"),
        (Look::Daylight, "daylight"),
        (Look::Sepia, "sepia"),
        (Look::Ink, "ink"),
    ];
    let mut chips = row().w_full().gap(3.0);
    for (look, name) in themes {
        chips = chips.child(
            el()
                .key(format!("set-theme-{name}"))
                .h(24.0)
                .grow(1.0)
                .radius(5.0)
                .center()
                .fill(if s.look == look { tok::accent(0, true) } else { t.control_off })
                .child(text(name).font(type_::SECTION).color(if s.look == look { t.bg } else { t.text_secondary }))
                .on_press(move |s: &mut App| s.look = look),
        );
    }
    let mut fonts = row().w_full().gap(3.0);
    for i in 0..MONO_PICKS.len() {
        let label = MONO_PICKS[i].0;
        fonts = fonts.child(
            el()
                .key(format!("set-font-{label}"))
                .h(24.0)
                .grow(1.0)
                .radius(5.0)
                .center()
                .fill(if s.mono == i { tok::accent(0, true) } else { t.control_off })
                .child(text(label).font(type_::SECTION).color(if s.mono == i { t.bg } else { t.text_secondary }))
                .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                    s.mono = i;
                    tx.set_font_families(SANS, MONO_PICKS[i].1);
                }),
        );
    }

    col()
        .key("settings")
        .w(252.0)
        .h_full()
        .gap(8.0)
        .padding(12.0)
        .fill(t.card)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text("SETTINGS").font(type_::SECTION).color(t.text_secondary))
                .child(
                    el()
                        .key("settings-close")
                        .size(22.0, 22.0)
                        .radius(5.0)
                        .center()
                        .child(text("×").font(type_::LABEL).color(t.text_secondary))
                        .on_press(|s: &mut App| s.settings_open = false),
                ),
        )
        .child(text("Theme").font(type_::SECTION).color(t.text_secondary))
        .child(chips)
        .child(text("Monospace font").font(type_::SECTION).color(t.text_secondary))
        .child(fonts)
        .child(text("Zoom").font(type_::SECTION).color(t.text_secondary))
        .child(
            row()
                .w_full()
                .gap(3.0)
                .items_center()
                .child(
                    el()
                        .key("set-zoom-out")
                        .size(30.0, 24.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .child(text("−").color(t.text))
                        .on_press(|s: &mut App| s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0)),
                )
                .child(text(format!("{:.0}%", s.zoom * 100.0)).font(type_::SECTION).color(t.text).grow(1.0).center())
                .child(
                    el()
                        .key("set-zoom-in")
                        .size(30.0, 24.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .child(text("+").color(t.text))
                        .on_press(|s: &mut App| s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0)),
                )
                .child(
                    el()
                        .key("set-zoom-reset")
                        .h(24.0)
                        .padding(8.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .child(text("100%").font(type_::SECTION).color(t.text_secondary))
                        .on_press(|s: &mut App| s.zoom = 1.0),
                ),
        )
        .child(text("Behavior").font(type_::SECTION).color(t.text_secondary))
        .child(
            row()
                .w_full()
                .gap(3.0)
                .child(
                    el()
                        .key("set-wrap")
                        .h(26.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if s.wrap { tok::accent(0, true) } else { t.control_off })
                        .child(text(if s.wrap { "wrap: on" } else { "wrap: off" }).font(type_::SECTION).color(if s.wrap { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| s.wrap = !s.wrap),
                )
                .child(
                    el()
                        .key("set-vim")
                        .h(26.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if s.vim { tok::accent(0, true) } else { t.control_off })
                        .child(text(if s.vim { "vim: on" } else { "vim: off" }).font(type_::SECTION).color(if s.vim { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.vim = !s.vim;
                            s.vim_mode = if s.vim { VimMode::Normal } else { VimMode::Insert };
                        }),
                ),
        )
        .child(text("Font smoothing").font(type_::SECTION).color(t.text_secondary))
        .child(
            el()
                .key("set-aa")
                .w_full()
                .h(26.0)
                .radius(5.0)
                .center()
                .fill(t.control_off)
                .child(text(s.current_smoothing().1).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.cycle_aa()),
        )
        .child(
            el()
                .key("set-help")
                .w_full()
                .h(26.0)
                .radius(5.0)
                .center()
                .fill(t.control_off)
                .child(text("Keyboard shortcuts").font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.help_open = true),
        )
}

fn welcome(t: &tok::Theme, pane_h: f32) -> El {
    col()
        .w_full()
        .h(pane_h)
        .grow(1.0)
        .center()
        .gap(10.0)
        .fill(t.bg)
        .child(text("Open a file or a folder").font(type_::TITLE).color(t.text))
        .child(
            text("editor-lite has no project model: pick a folder and it lists the text files inside.")
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            row()
                .gap(8.0)
                .child(menu_action_tx("Open file…", pick_file, t))
                .child(menu_action_tx("Open folder…", pick_folder, t))
                .child(menu_action("New file", act_new, t))
                .child(menu_action("Settings", act_settings, t)),
        )
}

fn help_panel(t: &tok::Theme) -> El {
    let rows: [(&str, &str); 14] = [
        ("Ctrl+N / Ctrl+W / Ctrl+S", "new tab / close tab / save"),
        ("Ctrl+O", "open a file"),
        ("Ctrl+Shift+O", "open a folder"),
        ("Ctrl+P", "quick open (files)"),
        ("Ctrl+Shift+P", "command palette"),
        ("Ctrl+F / Ctrl+H", "find / replace"),
        ("Ctrl+Shift+F", "project search"),
        ("Ctrl+E", "Markdown preview"),
        ("Ctrl+T", "next theme"),
        ("Ctrl+= / Ctrl+- / Ctrl+0", "zoom in / out / reset"),
        ("Alt+Z", "toggle word wrap"),
        ("Ctrl+Alt+V", "toggle Vim mode"),
        ("Ctrl+G", "go to line"),
        ("F8 / Shift+F8", "next / previous diagnostic"),
    ];
    let mut list = col().w_full().gap(6.0);
    for (keys, what) in rows {
        list = list.child(
            row()
                .w_full()
                .h(24.0)
                .items_center()
                .justify_between()
                .child(text(keys).font(type_::MONO_CAPTION).color(t.text))
                .child(text(what).font(type_::SECTION).color(t.text_secondary)),
        );
    }
    col()
        .key("help")
        .w_full()
        .grow(1.0)
        .h_full()
        .padding(28.0)
        .gap(10.0)
        .fill(t.bg)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text("KEYBOARD SHORTCUTS").font(type_::TITLE).color(t.text))
                .child(
                    el()
                        .key("help-close")
                        .size(24.0, 24.0)
                        .radius(5.0)
                        .center()
                        .child(text("×").font(type_::LABEL).color(t.text_secondary))
                        .on_press(|s: &mut App| s.help_open = false),
                ),
        )
        .child(list.grow(1.0).scroll(ScrollSpec { stick_bottom: false }))
}

// ---------------------------------------------------------------- menu actions

fn act_new(s: &mut App) { s.new_doc(); }
fn act_save(s: &mut App) { s.save(); }
fn act_close_tab(s: &mut App) { let i = s.active; s.close(i); }
fn act_preview(s: &mut App) { s.preview = !s.preview; }
fn act_theme(s: &mut App) { s.look = s.look.next(); }
fn act_zoom_in(s: &mut App) { s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0); }
fn act_zoom_out(s: &mut App) { s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0); }
fn act_zoom_reset(s: &mut App) { s.zoom = 1.0; }
fn act_wrap(s: &mut App) { s.wrap = !s.wrap; }
fn act_vim(s: &mut App) {
    s.vim = !s.vim;
    s.vim_mode = if s.vim { VimMode::Normal } else { VimMode::Insert };
}
fn act_help(s: &mut App) { s.help_open = true; }
fn act_about(s: &mut App) { s.note = "editor-lite 0.1.1 — MIT, no telemetry".into(); }
fn act_settings(s: &mut App) { s.settings_open = true; s.help_open = false; }

fn act_find(s: &mut App, tx: &mut Tx) { open_find(s, tx, false); }
fn act_replace(s: &mut App, tx: &mut Tx) { open_find(s, tx, true); }
fn act_project_search(s: &mut App, tx: &mut Tx) {
    let mut input = TextEdit::new(String::new());
    input.set_single_line(true);
    s.search = Some(Search { input, index: 0, hits: Vec::new() });
    tx.focus("search-input", false);
}
fn act_palette(s: &mut App, tx: &mut Tx) {
    let mut input = TextEdit::new(String::new());
    input.set_single_line(true);
    s.palette = Some(Palette { input, index: 0, commands: true });
    tx.focus("palette-input", false);
}
