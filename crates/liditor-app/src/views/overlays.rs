//! Overlay panels: find/replace bar, command palette, project search, prompts, encoding picker,
//! code actions, locations/peek, help, settings and the problems panel.

use liditor_core::config::{Language, ThemeChoice};
use liditor_core::encoding::TextEncoding;
use liditor_ui::commands::{group_i18n_key, COMMANDS};
use liditor_ui::i18n::tr;
use liditor_ui::theme;
use liditor_ui::widgets;
use rune::tok::{self, type_};
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text, text_input};

use crate::app::App;
use crate::files::{self, fs_prompt_title};
use crate::search_ops::PaletteMode;
use crate::views::{PROBLEMS_H, SETTINGS_W, modal_card};

// ---------------------------------------------------------------- find bar

pub(crate) fn find_bar(s: &App, t: &tok::Theme) -> El {
    let Some(f) = &s.find else { return el().w_full().h(0.0) };
    let p = s.palette_colors();
    let note = s.find_note();
    let has_replace = f.replace.is_some();

    let find_input = text_input(&f.input, type_::MONO_CAPTION)
        .key("find-input")
        .single_line()
        .grow(1.0)
        .h(26.0)
        .color(t.text)
        .placeholder(s.t("find.placeholder"), t.text_secondary)
        .on_edit(|s: &mut App| &mut s.find.as_mut().unwrap().input)
        .on_input_change(|s: &mut App, _tx: &mut Tx| {
            s.recompute_find();
            s.jump_to_match();
        })
        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
            Key::Tab if s.find.as_ref().is_some_and(|f| f.replace.is_some()) => {
                tx.focus("replace-input", false);
                true
            }
            Key::Enter if s.find.as_ref().is_some_and(|f| f.replace.is_some()) && ev.mods.shift => {
                tx.focus("replace-input", false);
                true
            }
            Key::Enter => {
                s.remember_find_query();
                let delta = if ev.mods.shift { -1 } else { 1 };
                s.step_find(delta);
                true
            }
            Key::Up => {
                s.find_history_step(1);
                true
            }
            Key::Down => {
                s.find_history_step(-1);
                true
            }
            Key::Escape => {
                s.remember_find_query();
                if s.vim {
                    if let Some(q) = s.find.as_ref().map(|f| f.input.text.clone()) {
                        if !q.is_empty() {
                            s.vim_search = Some(q);
                        }
                    }
                }
                s.find = None;
                tx.focus("editor", false);
                true
            }
            _ => false,
        });

    let row1 = row()
        .key("find-bar")
        .w_full()
        .h(38.0)
        .items_center()
        .gap(10.0)
        .padding(10.0)
        .fill(t.card)
        .child(text(s.t("find.title")).font(type_::SECTION).color(t.text_secondary))
        .child(find_input)
        .child(text(&note).font(type_::SECTION).color(t.text_secondary))
        .child(widgets::chip::<App>("find-case", "Aa", f.case, &p, |s: &mut App| {
            if let Some(f) = &mut s.find {
                f.case = !f.case;
            }
            s.recompute_find();
            s.jump_to_match();
        }))
        .child(widgets::chip::<App>("find-word", "ab", f.word, &p, |s: &mut App| {
            if let Some(f) = &mut s.find {
                f.word = !f.word;
            }
            s.recompute_find();
            s.jump_to_match();
        }))
        .child(widgets::chip::<App>("find-regex", ".*", f.regex, &p, |s: &mut App| {
            if let Some(f) = &mut s.find {
                f.regex = !f.regex;
            }
            s.recompute_find();
            s.jump_to_match();
        }))
        .child(widgets::chip::<App>("find-selection", s.t("find.selection_chip"), f.selection.is_some(), &p, |s: &mut App| {
            let range = s.docs.get(s.active).map(|d| d.edit.range()).unwrap_or((0, 0));
            if let Some(f) = &mut s.find {
                if f.selection.is_some() {
                    f.selection = None;
                } else if range.0 != range.1 {
                    f.selection = Some(range);
                }
            }
            s.recompute_find();
            s.jump_to_match();
        }))
        .child(
            el()
                .key("find-prev")
                .role("button")
                .label("↑")
                .size(24.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("↑").color(t.text_secondary))
                .on_press(|s: &mut App| s.step_find(-1)),
        )
        .child(
            el()
                .key("find-next")
                .role("button")
                .label("↓")
                .size(24.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("↓").color(t.text_secondary))
                .on_press(|s: &mut App| s.step_find(1)),
        )
        .child(text("esc").font(type_::SECTION).color(t.text_secondary));

    if !has_replace {
        return col().w_full().child(row1);
    }
    let repl = f.replace.as_ref().unwrap();
    let row2 = row()
        .w_full()
        .h(38.0)
        .items_center()
        .gap(10.0)
        .padding(10.0)
        .fill(t.card)
        .child(text("↳").font(type_::SECTION).color(t.text_secondary))
        .child(
            text_input(repl, type_::MONO_CAPTION)
                .key("replace-input")
                .single_line()
                .grow(1.0)
                .h(26.0)
                .color(t.text)
                .placeholder(s.t("find.replace_placeholder"), t.text_secondary)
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
                .role("button")
                .label(s.t("find.replace"))
                .h(22.0)
                .padding(8.0)
                .radius(4.0)
                .center()
                .fill(t.control_off)
                .child(text(s.t("find.replace")).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.replace_one()),
        )
        .child(
            el()
                .key("replace-all")
                .role("button")
                .label(s.t("find.replace_all"))
                .h(22.0)
                .padding(8.0)
                .radius(4.0)
                .center()
                .fill(t.control_off)
                .child(text(s.t("find.replace_all")).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.replace_all()),
        )
        .child(text(s.t("find.hint_all")).font(type_::SECTION).color(t.text_secondary));
    col().w_full().child(row1).child(row2)
}

// ---------------------------------------------------------------- palette

fn palette_row(s: &App, index: usize, label: &str, sub: &str, active: bool, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    row()
        .key(format!("palette-row-{index}"))
        .role("button")
        .label(label)
        .w_full()
        .h(22.0)
        .items_center()
        .gap(10.0)
        .padding(5.0)
        .radius(4.0)
        .fill(if active { p.accent.alpha(0.18) } else { t.card })
        .child(text(label).font(type_::LABEL).color(if active { t.text } else { t.text_secondary }).grow(1.0))
        .child(text(sub).font(type_::SECTION).color(t.text_secondary))
}

pub(crate) fn palette_view(s: &App, t: &tok::Theme) -> El {
    let Some(pal) = &s.palette else { return el() };
    let mode = pal.mode();
    let idx = pal.index;
    let title_key: &'static str = match mode {
        PaletteMode::Files => "palette.file",
        PaletteMode::Commands => "palette.command",
        PaletteMode::Line => "palette.line",
        PaletteMode::FileSymbols => "palette.symbol",
        PaletteMode::WorkspaceSymbols => "palette.workspace_symbol",
        PaletteMode::Help => "palette.help",
    };
    let placeholder = match mode {
        PaletteMode::Commands => s.t("palette.placeholder_command"),
        _ => s.t("palette.placeholder_file"),
    };
    const VISIBLE: usize = 40;
    let mut list = col().w_full().gap(2.0);
    match mode {
        PaletteMode::Commands => {
            let hits = s.palette_command_hits();
            if hits.is_empty() {
                list = list.child(no_match_row(s, t));
            }
            for (i, cmd) in hits.iter().take(VISIBLE).enumerate() {
                let on = i == idx;
                let group_key = group_i18n_key(cmd.group);
                let group_label = tr(s.lang, &group_key);
                let label = tr(s.lang, cmd.id);
                let sub = if cmd.keys.is_empty() { group_label.to_string() } else { format!("{group_label}  ·  {}", cmd.keys.join(" ")) };
                let id = cmd.id.to_string();
                list = list.child(
                    palette_row(s, i, label, &sub, on, t).on_press(move |s: &mut App| {
                        let id = id.clone();
                        s.palette = None;
                        s.pending_command = Some(id);
                    }),
                );
            }
        }
        PaletteMode::Files => {
            let hits = s.palette_file_hits();
            if hits.is_empty() {
                list = list.child(no_match_row(s, t));
            }
            for (i, (path, _, _)) in hits.iter().take(VISIBLE).enumerate() {
                let on = i == idx;
                let label = files::name_of(path);
                let sub = path.parent().map(|d| files::pretty(d, &s.root)).unwrap_or_default();
                let pth = path.clone();
                list = list.child(palette_row(s, i, &label, &sub, on, t).on_press(move |s: &mut App| {
                    let pth = pth.clone();
                    s.palette = None;
                    s.open(&pth);
                    s.request_focus("editor");
                }));
            }
        }
        PaletteMode::Line => {
            if s.palette_line_target().is_none() {
                list = list.child(no_match_row(s, t));
            }
        }
        PaletteMode::FileSymbols => {
            let hits = s.palette_symbol_hits();
            if hits.is_empty() {
                list = list.child(no_match_row(s, t));
            }
            for (i, item) in hits.iter().take(VISIBLE).enumerate() {
                let on = i == idx;
                let sub = format!("L{}", item.line + 1);
                let line = item.line as usize + 1;
                list = list.child(palette_row(s, i, &item.name, &sub, on, t).on_press(move |s: &mut App| {
                    s.palette = None;
                    s.goto_line_col(line, 1);
                    s.request_focus("editor");
                }));
            }
        }
        PaletteMode::WorkspaceSymbols => {
            let hits = s.palette_workspace_symbol_hits();
            if hits.is_empty() {
                list = list.child(no_match_row(s, t));
            }
            for (i, ws) in hits.iter().take(VISIBLE).enumerate() {
                let on = i == idx;
                let path = liditor_lsp::protocol::uri_to_path(&ws.location.uri);
                let sub = format!("{}:{}", files::name_of(&path), ws.location.range.start.line + 1);
                let loc = crate::app::Loc { path, line: ws.location.range.start.line, col: ws.location.range.start.character };
                list = list.child(palette_row(s, i, &ws.name, &sub, on, t).on_press(move |s: &mut App| {
                    let loc = loc.clone();
                    s.palette = None;
                    s.open_location(&loc);
                    s.request_focus("editor");
                }));
            }
        }
        PaletteMode::Help => {
            list = list.child(
                col().w_full().gap(6.0).padding(8.0)
                    .child(text(s.t("palette.mode_hint")).font(type_::LABEL).color(t.text_secondary))
                    .child(text(s.t("help.subtitle")).font(type_::SECTION).color(t.text_secondary)),
            );
        }
    }

    let body = match mode {
        PaletteMode::Line => {
            let target = s.palette_line_target().map(|(l, c)| format!("→ {} {l}  {} {c}", s.t("status.ln"), s.t("status.col"))).unwrap_or_default();
            col().w_full().gap(4.0).child(palette_row(s, 0, &target, "Enter", true, t).on_press(|s: &mut App| {
                if let Some((line, col)) = s.palette_line_target() {
                    s.palette = None;
                    s.goto_line_col(line, col);
                }
            }))
        }
        _ => list,
    };

    let panel = modal_card(540.0, t, s)
        .key("palette-panel")
        .padding(10.0)
        .gap(6.0)
        .child(text(s.t(title_key)).font(type_::SECTION).color(t.text_secondary))
        .child(
            text_input(&pal.input, type_::BODY)
                .key("palette-input")
                .single_line()
                .grow(1.0)
                .h(26.0)
                .color(t.text)
                .placeholder(placeholder, t.text_secondary)
                .on_edit(|s: &mut App| &mut s.palette.as_mut().unwrap().input)
                .on_input_change(|s: &mut App, _tx: &mut Tx| s.palette_changed())
                .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                    Key::Enter => {
                        let idx = s.palette.as_ref().map(|p| p.index).unwrap_or(0);
                        s.palette_accept(idx, tx);
                        true
                    }
                    Key::Escape => {
                        s.palette = None;
                        tx.focus("editor", false);
                        true
                    }
                    Key::Down => {
                        let last = s.palette_rows().min(VISIBLE).saturating_sub(1);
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
        .child(el().w_full().h(1.0).fill(t.card_border))
        .child(col().key("palette-list").w_full().h(300.0).scroll(ScrollSpec { stick_bottom: false }).child(body));

    col()
        .grow(1.0)
        .h_full()
        .fill(rune::oklcha(0.0, 0.0, 0.0, 0.45))
        .padding(12.0)
        .items_center()
        .justify_start()
        .child(panel)
}

fn no_match_row(s: &App, t: &tok::Theme) -> El {
    row()
        .w_full()
        .h(30.0)
        .items_center()
        .padding(7.0)
        .child(text(s.t("palette.no_match")).font(type_::LABEL).color(t.text_secondary))
}

// ---------------------------------------------------------------- project search

pub(crate) fn search_view(s: &App, t: &tok::Theme) -> El {
    let Some(sr) = &s.search else { return el() };
    let p = s.palette_colors();
    let idx = sr.index;
    let mut list = col().w_full().gap(1.0);
    if sr.hits.is_empty() && !sr.input.text.trim().is_empty() && !sr.searching {
        list = list.child(text(s.t("search.no_hits")).font(type_::SECTION).color(t.text_secondary).padding(6.0));
    }
    for (i, h) in sr.hits.iter().take(300).enumerate() {
        let on = i == idx;
        let name = files::name_of(&h.path);
        let dir = h.path.parent().map(|d| files::pretty(d, &s.root)).unwrap_or_default();
        list = list.child(
            row()
                .key(format!("hit-{i}"))
                .role("button")
                .label(&name)
                .w_full()
                .h(26.0)
                .items_center()
                .gap(8.0)
                .padding(6.0)
                .radius(5.0)
                .fill(if on { p.accent.alpha(0.18) } else { t.bg })
                .child(text(&name).font(type_::LABEL).color(if on { t.text } else { t.text_secondary }))
                .child(text(format!("L{}", h.line)).font(type_::SECTION).color(p.accent))
                .child(text(&dir).font(type_::SECTION).color(t.text_secondary.alpha(0.7)))
                .child(text(&h.text).font(type_::SECTION).color(t.text_secondary))
                .on_press(move |s: &mut App| {
                    s.open_hit(i);
                    s.cancel_project_search();
                    s.search = None;
                    s.request_focus("editor");
                }),
        );
    }
    let total = sr.hits.len();
    let note = if sr.input.text.trim().is_empty() {
        String::new()
    } else if sr.searching {
        format!("{} ({})", s.t("search.searching"), sr.files_scanned)
    } else {
        format!("{total} {}", s.t("search.hits"))
    };
    let main_input = text_input(&sr.input, type_::BODY)
        .key("search-input")
        .single_line()
        .grow(1.0)
        .h(28.0)
        .color(t.text)
        .placeholder(s.t("search.placeholder"), t.text_secondary)
        .on_edit(|s: &mut App| &mut s.search.as_mut().unwrap().input)
        .on_input_change(|s: &mut App, _tx: &mut Tx| s.start_project_search())
        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
            Key::Enter => {
                let idx = s.search.as_ref().map(|x| x.index).unwrap_or(0);
                let has = s.search.as_ref().is_some_and(|x| !x.hits.is_empty());
                if has {
                    s.open_hit(idx);
                }
                s.cancel_project_search();
                s.search = None;
                tx.focus("editor", false);
                true
            }
            Key::Escape => {
                s.cancel_project_search();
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
            Key::Tab => {
                tx.focus("search-include", false);
                true
            }
            _ => false,
        });

    let include = text_input(&sr.include, type_::MONO_CAPTION)
        .key("search-include")
        .single_line()
        .grow(1.0)
        .h(24.0)
        .color(t.text)
        .placeholder(s.t("search.include_placeholder"), t.text_secondary)
        .on_edit(|s: &mut App| &mut s.search.as_mut().unwrap().include)
        .on_input_change(|s: &mut App, _tx: &mut Tx| s.start_project_search())
        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
            Key::Tab => {
                if ev.mods.shift {
                    tx.focus("search-input", false);
                } else {
                    tx.focus("search-exclude", false);
                }
                true
            }
            Key::Escape => {
                s.cancel_project_search();
                s.search = None;
                tx.focus("editor", false);
                true
            }
            _ => false,
        });
    let exclude = text_input(&sr.exclude, type_::MONO_CAPTION)
        .key("search-exclude")
        .single_line()
        .grow(1.0)
        .h(24.0)
        .color(t.text)
        .placeholder(s.t("search.exclude_placeholder"), t.text_secondary)
        .on_edit(|s: &mut App| &mut s.search.as_mut().unwrap().exclude)
        .on_input_change(|s: &mut App, _tx: &mut Tx| s.start_project_search())
        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
            Key::Tab => {
                if ev.mods.shift {
                    tx.focus("search-include", false);
                } else if s.search.as_ref().is_some_and(|x| x.replace.is_some()) {
                    tx.focus("search-replace-input", false);
                } else {
                    tx.focus("search-input", false);
                }
                true
            }
            Key::Escape => {
                s.cancel_project_search();
                s.search = None;
                tx.focus("editor", false);
                true
            }
            _ => false,
        });

    let mut panel = modal_card(560.0, t, s)
        .padding(10.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text(s.t("search.title")).font(type_::SECTION).color(t.text_secondary))
                .child(text(&note).font(type_::SECTION).color(t.text_secondary)),
        )
        .child(main_input)
        .child(
            row()
                .w_full()
                .gap(4.0)
                .child(widgets::chip::<App>("search-case", "Aa", sr.case, &p, |s: &mut App| {
                    if let Some(x) = &mut s.search {
                        x.case = !x.case;
                    }
                    s.start_project_search();
                }))
                .child(widgets::chip::<App>("search-word", "ab", sr.word, &p, |s: &mut App| {
                    if let Some(x) = &mut s.search {
                        x.word = !x.word;
                    }
                    s.start_project_search();
                }))
                .child(widgets::chip::<App>("search-regex", ".*", sr.regex, &p, |s: &mut App| {
                    if let Some(x) = &mut s.search {
                        x.regex = !x.regex;
                    }
                    s.start_project_search();
                }))
                .child(widgets::chip::<App>("search-toggle-replace", s.t("search.replace_toggle"), sr.replace.is_some(), &p, |s: &mut App| {
                    if let Some(x) = &mut s.search {
                        if x.replace.is_some() {
                            x.replace = None;
                        } else {
                            let mut e = rune::TextEdit::new(String::new());
                            e.set_single_line(true);
                            x.replace = Some(e);
                            s.request_focus("search-replace-input");
                        }
                    }
                }))
                .child(text("esc").font(type_::SECTION).color(t.text_secondary)),
        )
        .child(row().w_full().gap(6.0).child(include).child(exclude));

    if let Some(repl) = &sr.replace {
        panel = panel.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text_input(repl, type_::MONO_CAPTION)
                        .key("search-replace-input")
                        .single_line()
                        .grow(1.0)
                        .h(26.0)
                        .color(t.text)
                        .placeholder(s.t("search.replace_placeholder"), t.text_secondary)
                        .on_edit(|s: &mut App| s.search.as_mut().unwrap().replace.as_mut().unwrap())
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let (m, f) = s.replace_in_project();
                                if m > 0 {
                                    let note = format!("{} {m} {} · {f} {}", s.t("search.replaced"), s.t("search.affected"), s.t("search.files_replaced"));
                                    s.note = note;
                                }
                                true
                            }
                            Key::Tab => {
                                if ev.mods.shift {
                                    tx.focus("search-exclude", false);
                                } else {
                                    tx.focus("search-input", false);
                                }
                                true
                            }
                            Key::Escape => {
                                s.cancel_project_search();
                                s.search = None;
                                tx.focus("editor", false);
                                true
                            }
                            _ => false,
                        }),
                )
                .child(
                    el()
                        .key("search-replace-all")
                        .role("button")
                        .label(s.t("search.replace_all"))
                        .h(24.0)
                        .padding(9.0)
                        .radius(5.0)
                        .center()
                        .fill(p.accent)
                        .child(text(s.t("search.replace_all")).font(type_::SECTION).color(p.bg))
                        .on_press(|s: &mut App| {
                            let (m, f) = s.replace_in_project();
                            if m > 0 {
                                let note = format!("{} {m} {} · {f} {}", s.t("search.replaced"), s.t("search.affected"), s.t("search.files_replaced"));
                                s.note = note;
                            }
                        }),
                ),
        );
    }

    panel = panel.child(col().key("search-results").w_full().h(150.0).scroll(ScrollSpec { stick_bottom: false }).child(list));
    col().grow(1.0).h_full().fill(t.bg).padding(12.0).items_center().child(panel)
}

// ---------------------------------------------------------------- small prompts

fn centered_panel(s: &App, t: &tok::Theme, width: f32, child: El) -> El {
    let _ = s;
    col().grow(1.0).h_full().fill(t.bg).padding(24.0).items_center().child(modal_card(width, t, s).child(child))
}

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

pub(crate) fn fs_prompt_view(s: &App, t: &tok::Theme) -> El {
    let Some(p) = &s.fs_prompt else { return el() };
    let title = fs_prompt_title(s.lang, p.kind);
    let target = p.target.to_string_lossy().to_string();
    let mut body = col()
        .w(520.0)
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
    col().grow(1.0).h_full().fill(t.bg).padding(24.0).items_center().child(body)
}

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
                .fill(if on { p.accent.alpha(0.18) } else { t.card })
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
        .child(col().key("locations-list").w_full().h(360.0).scroll(ScrollSpec { stick_bottom: false }).child(rows));
    col().grow(1.0).h_full().fill(rune::oklcha(0.0, 0.0, 0.0, 0.4)).padding(16.0).items_center().child(panel)
}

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
                        .child(text(s.t("common.close")).font(type_::SECTION).color(t.text))
                        .on_press(|s: &mut App| s.peek = None),
                ),
        )
        .child(col().key("peek-lines").w_full().h(340.0).scroll(ScrollSpec { stick_bottom: false }).child(lines))
        .child(text(format!("{}  ·  Esc", files::pretty(&peek.loc.path, &s.root))).font(type_::SECTION).color(t.text_secondary));
    col().grow(1.0).h_full().fill(rune::oklcha(0.0, 0.0, 0.0, 0.4)).padding(16.0).items_center().child(panel)
}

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
    col().grow(1.0).h_full().fill(rune::oklcha(0.0, 0.0, 0.0, 0.4)).padding(16.0).items_center().child(panel)
}

pub(crate) fn diff_view(s: &App, k: &rune_kit::Kit, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let view = rune_kit::diff::DiffView::new(|s: &App| &s.diff, |s: &mut App| &mut s.diff).build(s, k);
    col()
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
        )
        .child(col().key("diff-body").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(view))
}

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
        .child(col().key("history-list").w_full().h(360.0).scroll(ScrollSpec { stick_bottom: false }).child(rows));
    col().grow(1.0).h_full().fill(rune::oklcha(0.0, 0.0, 0.0, 0.4)).padding(16.0).items_center().child(panel)
}

// ---------------------------------------------------------------- problems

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
        .w(460.0)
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
    col().grow(1.0).h_full().fill(t.bg).padding(24.0).items_center().child(body)
}

// ---------------------------------------------------------------- keymap editor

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
    col()
        .key("keymap")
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
        .child(col().key("keymap-scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(list))
}

// ---------------------------------------------------------------- settings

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

pub(crate) fn settings_panel(s: &App, t: &tok::Theme) -> El {
    use liditor_core::config::{MarkdownMode, StyleChoice};
    use crate::app::SettingsCat;

    let p = s.palette_colors();
    let sf = s.surface_style();
    let q = s.settings_search.text.trim().to_lowercase();
    let searching = !q.is_empty();
    let hit = |cat: SettingsCat, keys: &[&'static str]| -> bool {
        if searching {
            keys.iter().any(|k| tr(s.lang, k).to_lowercase().contains(&q) || k.to_lowercase().contains(&q))
        } else {
            s.settings_cat == SettingsCat::All || s.settings_cat == cat
        }
    };

    let toggle = |key: &str, label: String, on: bool, p: &theme::Palette, sf: &theme::Surface, f: &'static dyn Fn(&mut App)| -> El {
        let mut e = el()
            .key(key)
            .role("button")
            .label(&label)
            .h(26.0)
            .grow(1.0)
            .radius(if sf.modern { sf.radius_xs } else { 5.0 })
            .center()
            .fill(if on { p.accent } else if sf.modern { p.text.alpha(0.07) } else { p.text.alpha(0.10) })
            .border(1.0, if on { p.accent } else if sf.modern { p.text.alpha(0.06) } else { p.accent.alpha(0.0) })
            .child(text(&label).font(type_::SECTION).color(if on { p.bg } else { p.muted }))
            .on_press(move |s: &mut App| f(s));
        if sf.modern {
            e = e.continuous_corners();
        }
        e
    };
    let card = |title: &str, desc: &str, children: Vec<El>| -> El {
        let mut c = col()
            .w_full()
            .gap(5.0)
            .padding(9.0)
            .radius(if sf.modern { sf.radius_sm } else { 4.0 })
            .fill(if sf.modern { p.surface.alpha(0.42) } else { t.bg })
            .border(1.0, if sf.modern { p.text.alpha(0.07) } else { t.card_border });
        if sf.modern {
            c = c.continuous_corners();
        }
        let mut body = col().w_full().gap(6.0);
        for child in children {
            body = body.child(child);
        }
        let mut c = c.child(text(title).font(type_::SECTION).color(p.accent));
        if !desc.is_empty() {
            c = c.child(text(desc).font(type_::SECTION).color(t.text_secondary.alpha(0.82)));
        }
        c.child(body)
    };
    let choice = |key: String, title: String, desc: String, active: bool, on_press: Box<dyn Fn(&mut App)>| -> El {
        let mut c = col()
            .key(key)
            .role("button")
            .label(&title)
            .grow(1.0)
            .gap(3.0)
            .padding(9.0)
            .radius(if sf.modern { sf.radius_sm } else { 3.0 })
            .fill(if active {
                p.accent.alpha(if p.dark { 0.24 } else { 0.15 })
            } else if sf.modern {
                p.text.alpha(0.05)
            } else {
                t.control_off
            })
            .border(1.0, if active { p.accent } else if sf.modern { p.text.alpha(0.08) } else { t.card_border })
            .hover_fill(if sf.modern { p.text.alpha(0.09) } else { t.hover })
            .child(text(title).font(type_::SECTION).color(if active { p.accent } else { t.text }))
            .child(text(desc).font(type_::SECTION).color(t.text_secondary))
            .on_press(move |s: &mut App| on_press(s));
        if sf.modern {
            c = c.continuous_corners();
        }
        c
    };
    let mut body = col().w_full().gap(8.0).padding(2.0);
    let mut shown_any = false;

    // ------------------------------------------------------------ appearance
    let show_theme = hit(SettingsCat::Appearance, &["settings.theme", "theme", "主题", "极夜", "白昼", "幻境", "暖棕", "night", "day", "mirage", "gruvbox"]);
    let show_style = hit(SettingsCat::Appearance, &["settings.style", "style", "风格", "圆角", "现代", "方正", "classic", "modern", "rounded"]);
    let show_glass = hit(SettingsCat::Appearance, &["settings.glass", "glass", "磨砂", "玻璃", "特效", "性能", "模糊", "blur", "performance"]);
    let show_accent = hit(SettingsCat::Appearance, &["settings.accent", "accent", "强调色", "配色", "颜色", "color"]);
    let show_file_icons = hit(SettingsCat::Appearance, &["settings.file_icons", "图标", "icon", "icons", "文件图标"]);
    let show_lang = hit(SettingsCat::Appearance, &["settings.language", "language", "语言", "中文", "english"]);
    let show_font = hit(SettingsCat::Appearance, &["settings.font", "font", "字体", "system", "dejavu", "liberation", "noto", "lmmono", "font_primary", "font_fallback", "本机字体", "字体列表", "mono"]);
    let show_zoom = hit(SettingsCat::Appearance, &["settings.zoom", "zoom", "缩放", "settings.ui_density", "density", "密度", "尺寸", "大小", "scale"]);
    let show_aa = hit(SettingsCat::Appearance, &["settings.font_smoothing", "smoothing", "平滑", "抗锯齿", "antialias", "aa"]);
    if show_theme || show_style || show_glass || show_accent || show_file_icons || show_lang || show_font || show_zoom || show_aa {
        shown_any = true;
        let mut parts: Vec<El> = Vec::new();

        if show_lang {
        // Language
        parts.push(text(s.t("settings.language")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            row()
                .w_full()
                .gap(4.0)
                .child(widgets::segment::<App>("set-lang-en", "English", s.lang == Language::En, &p, |s: &mut App| s.set_language(Language::En)))
                .child(widgets::segment::<App>("set-lang-zh", "中文", s.lang == Language::Zh, &p, |s: &mut App| s.set_language(Language::Zh))),
        );

        }
        if show_theme {
        // Theme colour cards
        parts.push(text(s.t("settings.theme")).font(type_::SECTION).color(t.text).padding(2.0));
        for chunk in ThemeChoice::ALL.chunks(4) {
            let mut r = row().w_full().gap(3.0);
            for &th in chunk {
                let active = s.theme == th;
                let thp = theme::palette(th);
                let label = theme::theme_label(s.lang, th).to_string();
                let chip = row()
                    .key(format!("set-theme-{}", th.name()))
                    .role("button")
                    .label(&label)
                    .h(28.0)
                    .grow(1.0)
                    .items_center()
                    .justify_between()
                    .padding(6.0)
                    .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                    .fill(if active { p.accent.alpha(if p.dark { 0.24 } else { 0.15 }) } else if sf.modern { p.text.alpha(0.05) } else { t.control_off })
                    .border(1.0, if active { p.accent } else { p.text.alpha(0.07) })
                    .child(text(&label).font(type_::SECTION).color(if active { p.accent } else { t.text }))
                    .child(
                        el()
                            .size(12.0, 12.0)
                            .radius(if sf.modern { 6.0 } else { 2.0 })
                            .fill(thp.accent)
                            .border(1.0, p.bg.alpha(0.6)),
                    )
                    .on_press(move |s: &mut App| {
                        s.theme = th;
                        s.persist("theme", th.name());
                    });
                r = r.child(chip);
            }
            parts.push(r);
        }

        }
        if show_style {
        // Surface style cards
        parts.push(text(s.t("settings.style")).font(type_::SECTION).color(t.text).padding(2.0));
        let mut style_row = row().w_full().gap(4.0);
        for style in StyleChoice::ALL {
            let active = s.style == style;
            let title = theme::style_label(s.lang, style).to_string();
            let desc = tr(s.lang, match style {
                StyleChoice::Modern => "style.modern_desc",
                StyleChoice::Classic => "style.classic_desc",
            }).to_string();
            style_row = style_row.child(choice(
                format!("set-style-{}", style.name()),
                title,
                desc,
                active,
                Box::new(move |s: &mut App| s.set_surface_style(style)),
            ));
        }
        parts.push(style_row);

        }
        if show_glass {
            let on = s.config.glass_effects;
            let degraded = s.glass_degraded && on && s.style == StyleChoice::Modern;
            let label = if degraded {
                format!("{}: {} ({})", s.t("settings.glass"), s.t("settings.on"), s.t("settings.glass_auto"))
            } else {
                format!("{}: {}", s.t("settings.glass"), s.t(if on { "settings.on" } else { "settings.off" }))
            };
            parts.push(toggle("set-glass", label, on, &p, &sf, &|s: &mut App| s.toggle_glass_effects()));
            if s.glass_degraded {
                parts.push(text(s.t("settings.glass_degraded")).font(type_::SECTION).color(p.warning));
            }
        }
        if show_accent {
            parts.push(text(s.t("settings.accent")).font(type_::SECTION).color(t.text).padding(2.0));
            let mut acc = row().w_full().gap(4.0).items_center();
            let active_default = s.config.accent.is_none();
            acc = acc.child(
                el()
                    .key("set-accent-default")
                    .role("button")
                    .label(s.t("accent.default"))
                    .h(22.0)
                    .padding(6.0)
                    .radius(if sf.modern { sf.radius_xs } else { 3.0 })
                    .center()
                    .fill(if active_default { p.accent } else if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                    .child(text(s.t("accent.default")).font(type_::SECTION).color(if active_default { p.bg } else { t.text_secondary }))
                    .on_press(|s: &mut App| s.set_accent(None)),
            );
            for (name, hexv) in theme::ACCENTS {
                let active = s.config.accent.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(hexv));
                let color = rune::color::hex(hexv).unwrap_or(p.accent);
                let label = s.t(match name {
                    "blue" => "accent.blue",
                    "purple" => "accent.purple",
                    "pink" => "accent.pink",
                    "orange" => "accent.orange",
                    "green" => "accent.green",
                    "teal" => "accent.teal",
                    _ => "accent.graphite",
                });
                acc = acc.child(
                    el()
                        .key(format!("set-accent-{name}"))
                        .role("button")
                        .label(label)
                        .size(22.0, 22.0)
                        .radius(if sf.modern { 11.0 } else { 3.0 })
                        .fill(color)
                        .border(if active { 2.0 } else { 1.0 }, if active { t.text } else { p.bg.alpha(0.55) })
                        .on_press(move |s: &mut App| s.set_accent(Some(hexv))),
                );
            }
            parts.push(acc);
        }
        if show_file_icons {
            let label = format!("{}: {}", s.t("settings.file_icons"), s.t(if s.config.file_icons { "settings.on" } else { "settings.off" }));
            parts.push(toggle("set-file-icons", label, s.config.file_icons, &p, &sf, &|s: &mut App| {
                s.config.file_icons = !s.config.file_icons;
                s.persist("file_icons", if s.config.file_icons { "true" } else { "false" });
            }));
        }
        if show_font {
        // Font
        parts.push(text(s.t("settings.font")).font(type_::SECTION).color(t.text).padding(2.0));
        let names: Vec<usize> = (0..liditor_core::config::MONO_NAMES.len()).collect();
        for chunk in names.chunks(3) {
            let mut row_fonts = row().w_full().gap(4.0);
            for &i in chunk {
                let label = liditor_core::config::MONO_NAMES[i];
                let active = s.mono == i;
                row_fonts = row_fonts.child(
                    el()
                        .key(format!("set-font-{label}"))
                        .role("button")
                        .label(label)
                        .h(24.0)
                        .grow(1.0)
                        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                        .center()
                        .fill(if active { p.accent } else if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                        .border(1.0, if active { p.accent } else { p.accent.alpha(0.0) })
                        .child(text(label).font(type_::SECTION).color(if active { p.bg } else { t.text_secondary }))
                        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                            s.set_font_preset(i, tx);
                            s.persist("font", label);
                        }),
                );
            }
            parts.push(row_fonts);
        }
        // Custom font list: primary (Latin/monospace first) + CJK fallback, VS Code style.
        parts.push(text(s.t("settings.font_primary")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            text_input(&s.font_primary_input, type_::MONO_CAPTION)
                .key("font-primary-input")
                .single_line()
                .w_full()
                .h(26.0)
                .color(t.text)
                .placeholder(s.t("settings.font_primary_ph"), t.text_secondary)
                .on_edit(|s: &mut App| &mut s.font_primary_input)
                .on_input_change(|s: &mut App, tx: &mut Tx| {
                    let v = s.font_primary_input.text.trim().to_string();
                    s.config.font_primary = (!v.is_empty()).then(|| v.clone());
                    s.persist("font_primary", &v);
                    s.apply_editor_fonts(tx);
                }),
        );
        parts.push(text(s.t("settings.font_fallback")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            text_input(&s.font_fallback_input, type_::MONO_CAPTION)
                .key("font-fallback-input")
                .single_line()
                .w_full()
                .h(26.0)
                .color(t.text)
                .placeholder(s.t("settings.font_fallback_ph"), t.text_secondary)
                .on_edit(|s: &mut App| &mut s.font_fallback_input)
                .on_input_change(|s: &mut App, tx: &mut Tx| {
                    let v = s.font_fallback_input.text.trim().to_string();
                    s.config.font_fallback = (!v.is_empty()).then(|| v.clone());
                    s.persist("font_fallback", &v);
                    s.apply_editor_fonts(tx);
                }),
        );
        if !s.local_fonts.is_empty() {
            parts.push(text(format!("{} ({})", s.t("settings.local_fonts"), s.local_fonts.len())).font(type_::SECTION).color(t.text).padding(2.0));
            let mut fonts_list = col().w_full().gap(2.0);
            for (fi, font) in s.local_fonts.iter().take(120).enumerate() {
                let name = font.clone();
                let name_b = font.clone();
                fonts_list = fonts_list.child(
                    row()
                        .key(format!("font-local-{fi}"))
                        .w_full()
                        .h(22.0)
                        .items_center()
                        .gap(4.0)
                        .child(text(font).font(type_::SECTION).color(t.text).grow(1.0))
                        .child(
                            el()
                                .key(format!("font-local-primary-{fi}"))
                                .role("button")
                                .label(s.t("settings.font_use_primary"))
                                .h(18.0)
                                .padding(5.0)
                                .radius(3.0)
                                .center()
                                .fill(t.control_off)
                                .child(text(s.t("settings.font_use_primary")).font(type_::SECTION).color(t.text_secondary))
                                .on_press_tx(move |s: &mut App, tx: &mut Tx| s.set_font_primary(&name, tx)),
                        )
                        .child(
                            el()
                                .key(format!("font-local-fallback-{fi}"))
                                .role("button")
                                .label(s.t("settings.font_use_fallback"))
                                .h(18.0)
                                .padding(5.0)
                                .radius(3.0)
                                .center()
                                .fill(t.control_off)
                                .child(text(s.t("settings.font_use_fallback")).font(type_::SECTION).color(t.text_secondary))
                                .on_press_tx(move |s: &mut App, tx: &mut Tx| s.set_font_fallback(&name_b, tx)),
                        ),
                );
            }
            parts.push(col().w_full().h(112.0).scroll(ScrollSpec { stick_bottom: false }).child(fonts_list));
            parts.push(
                el()
                    .key("font-clear-custom")
                    .role("button")
                    .label(s.t("settings.font_clear"))
                    .w_full()
                    .h(24.0)
                    .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                    .center()
                    .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                    .child(text(s.t("settings.font_clear")).font(type_::SECTION).color(t.text_secondary))
                    .on_press_tx(|s: &mut App, tx: &mut Tx| s.set_font_preset(s.mono, tx)),
            );
        }

        }
        if show_zoom {
        // Zoom
        parts.push(text(s.t("settings.zoom")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            row()
                .w_full()
                .gap(4.0)
                .items_center()
                .child(
                    el()
                        .key("set-zoom-out")
                        .role("button")
                        .label("-")
                        .size(30.0, 24.0)
                        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                        .center()
                        .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                        .child(text("−").color(t.text))
                        .on_press(|s: &mut App| {
                            s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0);
                            s.persist("zoom", &format!("{:.2}", s.zoom));
                        }),
                )
                .child(text(format!("{:.0}%", s.zoom * 100.0)).font(type_::SECTION).color(t.text).grow(1.0).center())
                .child(
                    el()
                        .key("set-zoom-in")
                        .role("button")
                        .label("+")
                        .size(30.0, 24.0)
                        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                        .center()
                        .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                        .child(text("+").color(t.text))
                        .on_press(|s: &mut App| {
                            s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0);
                            s.persist("zoom", &format!("{:.2}", s.zoom));
                        }),
                )
                .child(
                    el()
                        .key("set-zoom-reset")
                        .role("button")
                        .label(s.t("common.reset"))
                        .h(24.0)
                        .padding(8.0)
                        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                        .center()
                        .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                        .child(text(s.t("common.reset")).font(type_::SECTION).color(t.text_secondary))
                        .on_press(|s: &mut App| {
                            s.zoom = 1.0;
                            s.persist("zoom", "1.00");
                        }),
                ),
        );

        // Interface density (auto follows window width / system scale)
        parts.push(text(s.t("settings.ui_density")).font(type_::SECTION).color(t.text).padding(2.0));
        let mut dens = row().w_full().gap(3.0);
        for d in liditor_core::config::UiDensity::ALL {
            let active = s.config.ui_density == d;
            let label = theme::density_label(s.lang, d);
            dens = dens.child(
                el()
                    .key(format!("set-density-{}", d.name()))
                    .role("button")
                    .label(label)
                    .h(24.0)
                    .grow(1.0)
                    .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                    .center()
                    .fill(if active { p.accent } else if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                    .child(text(label).font(type_::SECTION).color(if active { p.bg } else { t.text_secondary }))
                    .on_press(move |s: &mut App| s.set_ui_density(d)),
            );
        }
        parts.push(dens);
        parts.push(text(s.t("settings.density_hint")).font(type_::SECTION).color(t.text_secondary));
        }
        if show_aa {
        // Font smoothing
        parts.push(text(s.t("settings.font_smoothing")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            el()
                .key("set-aa")
                .role("button")
                .label(s.current_smoothing().1)
                .w_full()
                .h(26.0)
                .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                .child(text(s.current_smoothing().1).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.cycle_aa()),
        );
        }
        parts.push(text(s.t("settings.appearance_desc")).font(type_::SECTION).color(t.text_secondary.alpha(0.75)));
        body = body.child(card(s.t("settings.appearance"), "", parts));
    }

    // ------------------------------------------------------------ editor
    if hit(
        SettingsCat::Editor,
        &[
            "settings.editor", "settings.behavior", "behavior", "行为", "settings.autosave", "autosave", "自动保存",
            "settings.trim_on_save", "trim", "修剪", "settings.indent_guides", "guides", "参考线", "settings.show_whitespace",
            "whitespace", "空白", "vim", "wrap", "换行", "settings.tab_width", "tab", "制表符", "editor",
        ],
    ) {
        shown_any = true;
        let wrap_label = format!("{}: {}", s.t("settings.behavior"), s.t(if s.wrap { "settings.on" } else { "settings.off" }));
        let vim_label = format!("Vim: {}", s.t(if s.vim { "settings.on" } else { "settings.off" }));
        let autosave_label = format!(
            "{}: {}",
            s.t("settings.autosave"),
            s.t(match s.config.auto_save {
                liditor_core::config::AutoSaveMode::Off => "settings.autosave.off",
                liditor_core::config::AutoSaveMode::AfterDelay => "settings.autosave.afterDelay",
                liditor_core::config::AutoSaveMode::OnFocusChange => "settings.autosave.onFocusChange",
            })
        );
        let trim_label = format!("{}: {}", s.t("settings.trim_on_save"), s.t(if s.config.trim_on_save { "settings.on" } else { "settings.off" }));
        let guides_label = format!("{}: {}", s.t("settings.indent_guides"), s.t(if s.config.indent_guides { "settings.on" } else { "settings.off" }));
        let ws_label = format!("{}: {}", s.t("settings.show_whitespace"), s.t(if s.config.show_whitespace { "settings.on" } else { "settings.off" }));
        let mut tab_row = row().w_full().gap(4.0);
        for w in [2usize, 4, 8] {
            let active = s.config.tab_width == w;
            tab_row = tab_row.child(
                el()
                    .key(format!("set-tab-{w}"))
                    .role("button")
                    .label(&format!("{w}"))
                    .h(24.0)
                    .grow(1.0)
                    .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                    .center()
                    .fill(if active { p.accent } else if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                    .child(text(format!("{w}")).font(type_::SECTION).color(if active { p.bg } else { t.text_secondary }))
                    .on_press(move |s: &mut App| {
                        s.config.tab_width = w;
                        s.persist("tab_width", &w.to_string());
                    }),
            );
        }
        let parts = vec![
            row()
                .w_full()
                .gap(4.0)
                .child(toggle("set-wrap", wrap_label, s.wrap, &p, &sf, &|s: &mut App| {
                    s.wrap = !s.wrap;
                    s.persist("wrap", if s.wrap { "true" } else { "false" });
                }))
                .child(toggle("set-vim", vim_label, s.vim, &p, &sf, &|s: &mut App| {
                    s.vim = !s.vim;
                    s.vim_mode = if s.vim { crate::vim_ops::VimMode::Normal } else { crate::vim_ops::VimMode::Insert };
                    s.persist("vim", if s.vim { "true" } else { "false" });
                })),
            toggle("set-autosave", autosave_label, s.config.auto_save != liditor_core::config::AutoSaveMode::Off, &p, &sf, &|s: &mut App| {
                s.config.auto_save = match s.config.auto_save {
                    liditor_core::config::AutoSaveMode::Off => liditor_core::config::AutoSaveMode::AfterDelay,
                    liditor_core::config::AutoSaveMode::AfterDelay => liditor_core::config::AutoSaveMode::OnFocusChange,
                    liditor_core::config::AutoSaveMode::OnFocusChange => liditor_core::config::AutoSaveMode::Off,
                };
                s.persist("auto_save", s.config.auto_save.name());
            }),
            toggle("set-trim", trim_label, s.config.trim_on_save, &p, &sf, &|s: &mut App| {
                s.config.trim_on_save = !s.config.trim_on_save;
                s.persist("trim_on_save", if s.config.trim_on_save { "true" } else { "false" });
            }),
            row()
                .w_full()
                .gap(4.0)
                .child(toggle("set-guides", guides_label, s.config.indent_guides, &p, &sf, &|s: &mut App| {
                    s.config.indent_guides = !s.config.indent_guides;
                    s.persist("indent_guides", if s.config.indent_guides { "true" } else { "false" });
                }))
                .child(toggle("set-whitespace", ws_label, s.config.show_whitespace, &p, &sf, &|s: &mut App| {
                    s.config.show_whitespace = !s.config.show_whitespace;
                    s.persist("show_whitespace", if s.config.show_whitespace { "true" } else { "false" });
                })),
            text(s.t("settings.tab_width")).font(type_::SECTION).color(t.text).padding(2.0),
            tab_row,
        ];
        body = body.child(card(s.t("settings.editor"), s.t("settings.editor_desc"), parts));
    }

    // ------------------------------------------------------------ markdown
    if hit(
        SettingsCat::Markdown,
        &["settings.markdown", "markdown", "md", "预览", "preview", "双栏", "split", "live", "预览编辑", "mermaid", "latex", "公式", "图表"],
    ) {
        shown_any = true;
        let mut parts: Vec<El> = Vec::new();
        let modes = MarkdownMode::ALL;
        for chunk in modes.chunks(2) {
            let mut r = row().w_full().gap(4.0);
            for &mode in chunk {
                let title = theme::md_mode_label(s.lang, mode).to_string();
                let desc = tr(s.lang, match mode {
                    MarkdownMode::Preview => "md.mode_preview_desc",
                    MarkdownMode::Source => "md.mode_source_desc",
                    MarkdownMode::Live => "md.mode_live_desc",
                    MarkdownMode::Split => "md.mode_split_desc",
                })
                .to_string();
                r = r.child(choice(
                    format!("set-md-{}", mode.name()),
                    title,
                    desc,
                    s.md_mode == mode,
                    Box::new(move |s: &mut App| s.set_md_mode(mode)),
                ));
            }
            parts.push(r);
        }
        body = body.child(card(s.t("settings.markdown"), s.t("settings.md_hint"), parts));
    }

    // ------------------------------------------------------------ git & lsp
    if hit(
        SettingsCat::Git,
        &[
            "settings.git_lsp", "git", "blame", "gutter", "变更条", "lsp", "语言服务器", "服务器", "settings.git_blame",
            "settings.git_marks", "settings.lsp_enabled",
        ],
    ) {
        shown_any = true;
        let blame_label = format!("{}: {}", s.t("settings.git_blame"), s.t(if s.config.git_blame { "settings.on" } else { "settings.off" }));
        let marks_label = format!("{}: {}", s.t("settings.git_marks"), s.t(if s.config.git_gutter_marks { "settings.on" } else { "settings.off" }));
        let lsp_label = format!("{}: {}", s.t("settings.lsp_enabled"), s.t(if s.config.lsp_enabled { "settings.on" } else { "settings.off" }));
        let running = format!("{}: {}", s.t("settings.lsp_running"), s.lsp.len());
        let parts = vec![
            toggle("set-git-blame", blame_label, s.config.git_blame, &p, &sf, &|s: &mut App| {
                s.config.git_blame = !s.config.git_blame;
                s.persist("git_blame", if s.config.git_blame { "true" } else { "false" });
                s.blame_key = None;
            }),
            toggle("set-git-marks", marks_label, s.config.git_gutter_marks, &p, &sf, &|s: &mut App| {
                s.config.git_gutter_marks = !s.config.git_gutter_marks;
                s.persist("git_gutter_marks", if s.config.git_gutter_marks { "true" } else { "false" });
            }),
            toggle("set-lsp", lsp_label, s.config.lsp_enabled, &p, &sf, &|s: &mut App| {
                s.config.lsp_enabled = !s.config.lsp_enabled;
                s.persist("lsp_enabled", if s.config.lsp_enabled { "true" } else { "false" });
                if s.config.lsp_enabled {
                    s.lsp_tried.clear();
                }
            }),
            text(running).font(type_::SECTION).color(t.text_secondary),
        ];
        body = body.child(card(s.t("settings.git_lsp"), s.t("settings.git_desc"), parts));
    }

    // ------------------------------------------------------------ keys
    if hit(SettingsCat::Keys, &["settings.keys", "key", "键位", "快捷键", "keybinding", "help", "帮助", "settings.keyboard", "settings.keymap"]) {
        shown_any = true;
        let parts = vec![
            el()
                .key("set-keymap")
                .role("button")
                .label(s.t("settings.keymap"))
                .w_full()
                .h(26.0)
                .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                .child(text(s.t("settings.keymap")).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.key_map_open = true),
            el()
                .key("set-help")
                .role("button")
                .label(s.t("settings.keyboard"))
                .w_full()
                .h(26.0)
                .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                .child(text(s.t("settings.keyboard")).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.help_open = true),
        ];
        body = body.child(card(s.t("settings.keys"), s.t("settings.keymap_desc"), parts));
    }

    if !q.is_empty() && !shown_any {
        body = body.child(text(s.t("settings.no_match")).font(type_::SECTION).color(t.text_secondary).padding(8.0));
    }

    // Category chips
    let mut cats = row().w_full().gap(4.0);
    for cat in SettingsCat::ALL {
        let active = s.settings_cat == cat;
        let label = s.t(cat.label_key());
        cats = cats.child(
            el()
                .key(format!("set-cat-{}", cat.id()))
                .role("button")
                .label(label)
                .h(22.0)
                .padding(7.0)
                .radius(if sf.modern { 11.0 } else { 3.0 })
                .center()
                .fill(if active { p.accent } else if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                .child(text(label).font(type_::SECTION).color(if active { p.bg } else { t.text_secondary }))
                .on_press(move |s: &mut App| {
                    s.settings_cat = cat;
                    if !s.settings_search.text.is_empty() {
                        s.settings_search.set_selection(0, s.settings_search.text.len());
                        s.settings_search.insert("");
                    }
                }),
        );
    }

    let search = text_input(&s.settings_search, type_::MONO_CAPTION)
        .key("settings-search")
        .single_line()
        .w_full()
        .h(26.0)
        .color(t.text)
        .placeholder(s.t("settings.search_placeholder"), t.text_secondary)
        .on_edit(|s: &mut App| &mut s.settings_search);

    let mut panel = col().key("settings").w(SETTINGS_W).h_full().gap(7.0).padding(12.0);
    panel = if sf.modern {
        panel
            .fill(p.surface.alpha(0.72))
            .backdrop_blur(sf.blur)
            .border_sides([0.0, 0.0, 0.0, 1.0], p.text.alpha(0.08))
    } else {
        panel.fill(t.card)
    };
    panel
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text(s.t("settings.title")).font(type_::TITLE).color(t.text))
                .child(text(s.t("settings.persist_hint")).font(type_::SECTION).color(t.text_secondary.alpha(0.75)).grow(1.0).padding(7.0))
                .child(
                    el()
                        .key("settings-close")
                        .role("button")
                        .label(s.t("common.close"))
                        .size(24.0, 24.0)
                        .radius(if sf.modern { 12.0 } else { 5.0 })
                        .center()
                        .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                        .child(text("×").font(type_::LABEL).color(t.text_secondary))
                        .on_press(|s: &mut App| s.settings_open = false),
                ),
        )
        .child(search)
        .child(
            col()
                .key("settings-scroll")
                .w_full()
                .grow(1.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(col().w_full().gap(8.0).child(cats).child(body)),
        )
}
