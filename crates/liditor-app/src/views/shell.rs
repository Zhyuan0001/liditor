//! Top bar, tabs, status bar and the dropdown menus.

use liditor_core::text::text_stats;
use liditor_ui::commands::primary_key;
use rune::tok::{self, type_};
use rune::{El, col, el, oklcha, row, text};

use crate::app::App;
use crate::editor_ops::active_line_count;
use crate::menu::{self, Menu, Row};
use crate::views::{STATUS_H, TAB_H, TOP_H};

/// Brand width and the per-menu button widths (Chinese labels are all two characters; English
/// menu labels differ in length), so six menus plus the right-side chips still fit a 600 pt window.
const BRAND_W: f32 = 96.0;
const MENU_GAP: f32 = 3.0;

fn menu_width(menu: Menu, lang: liditor_core::config::Language) -> f32 {
    if lang.is_zh() {
        return 46.0;
    }
    match menu {
        Menu::File => 44.0,
        Menu::Edit => 44.0,
        Menu::Selection => 78.0,
        Menu::View => 46.0,
        Menu::Go => 38.0,
        Menu::Help => 46.0,
    }
}

/// Left edge of menu `menu`'s button, matching the row layout built in [`top_bar`].
fn menu_x(menu: Menu, lang: liditor_core::config::Language, leading: f32) -> f32 {
    let mut x = 12.0 + leading + BRAND_W + MENU_GAP;
    for m in Menu::ALL {
        if m == menu {
            break;
        }
        x += menu_width(m, lang) + MENU_GAP;
    }
    x
}

fn menu_button(s: &App, menu: Menu, t: &tok::Theme) -> El {
    let label = s.t(menu.label_key());
    let open = s.menu == Some(menu);
    let sf = s.surface_style();
    el()
        .key(format!("menu-{}", menu.id()))
        .role("button")
        .label(label)
        .w(menu_width(menu, s.lang))
        .h(26.0)
        .radius(if sf.modern { sf.radius_sm } else { 5.0 })
        .center()
        .fill(if open {
            if sf.modern { t.text.alpha(0.10) } else { t.control_off }
        } else if sf.modern {
            t.text.alpha(0.0)
        } else {
            t.card
        })
        .hover_fill(t.control_off)
        .child(text(label).font(type_::LABEL).color(if open { t.text } else { t.text_secondary }))
        .on_press(move |s: &mut App| {
            s.menu = if s.menu == Some(menu) { None } else { Some(menu) };
            s.settings_open = false;
        })
        .on_hover(move |s: &mut App| {
            // Once a menu is open, sliding along the bar switches menus without a click.
            if s.menu.is_some() {
                s.menu = Some(menu);
            }
        })
}

pub(crate) fn top_bar(s: &App, t: &tok::Theme, insets: rune::ChromeInsets) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut menu_row = row().items_center().gap(3.0);
    let brand = row()
        .w(BRAND_W)
        .items_center()
        .gap(7.0)
        .padding(4.0)
        .child(el().key("brand-logo").role("image").label("Liditor").size(22.0, 22.0).pixels(&crate::brand::logo()))
        .child(text("Liditor").font(type_::TITLE).color(p.accent));
    menu_row = menu_row.child(brand);
    for m in Menu::ALL {
        menu_row = menu_row.child(menu_button(s, m, t));
    }

    let preview_on = s.md_mode.previews();
    let preview_w = if s.lang.is_zh() { 64.0 } else { 92.0 };
    let settings_w = if s.lang.is_zh() { 52.0 } else { 86.0 };
    let chip_radius = if sf.modern { sf.radius_sm } else { 6.0 };

    let glass = s.glass_on();
    let mut bar = row()
        .w_full()
        .h(TOP_H)
        .items_center()
        .justify_between()
        .pl(12.0 + insets.leading)
        .pr(8.0 + insets.trailing)
        .window_drag();
    bar = if sf.modern && glass {
        bar.fill(p.bg.alpha(0.60)).backdrop_blur(sf.blur).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.07))
    } else if sf.modern {
        bar.fill(p.surface).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.08))
    } else {
        bar.fill(t.card)
    };
    bar
        .child(menu_row)
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(
                    el()
                        .key("toggle-preview")
                        .role("button")
                        .label(s.t("top.preview"))
                        .w(preview_w)
                        .h(24.0)
                        .radius(chip_radius)
                        .fill(if preview_on { p.accent } else { p.text.alpha(0.08) })
                        .center()
                        .child(
                            row()
                                .items_center()
                                .gap(5.0)
                                .child(text(s.t("top.preview")).font(type_::SECTION).color(if preview_on { p.bg } else { t.text_secondary }))
                                .child(el().size(6.0, 6.0).radius(3.0).fill(if preview_on { p.bg } else { p.bg.alpha(0.0) })),
                        )
                        .on_press(|s: &mut App| s.toggle_md_preview()),
                )
                .child(
                    el()
                        .key("settings-toggle")
                        .role("button")
                        .label(s.t("top.settings"))
                        .w(settings_w)
                        .h(24.0)
                        .radius(chip_radius)
                        .fill(if s.settings_open { p.accent } else { p.text.alpha(0.08) })
                        .center()
                        .child(text(s.t("top.settings")).font(type_::SECTION).color(if s.settings_open { p.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.settings_open = !s.settings_open;
                            s.menu = None;
                            s.help_open = false;
                        }),
                ),
        )
}

fn tab(s: &App, i: usize, t: &tok::Theme) -> El {
    let d = &s.docs[i];
    let on = i == s.active;
    let p = s.palette_colors();
    let dot = if d.dirty {
        el().key(format!("dot-{i}")).size(6.0, 6.0).radius(3.0).fill(p.accent)
    } else {
        el().size(6.0, 6.0).radius(3.0).fill(p.accent.alpha(0.0))
    };
    let close = el()
        .key(format!("close-{i}"))
        .role("button")
        .label(s.t("tabs.close"))
        .size(16.0, 16.0)
        .radius(4.0)
        .center()
        .child(text("×").font(type_::LABEL).color(t.text_secondary))
        .on_press(move |s: &mut App| s.close(i));
    let preview_mark = if d.preview { "◌ " } else { "" };
    let pin_mark = if d.pinned { "◆ " } else { "" };
    let title = format!("{preview_mark}{pin_mark}{}", d.name);
    let sf = s.surface_style();
    let mut tab_col = col()
        .key(format!("tab-{i}"))
        .role("tab")
        .label(&d.name)
        .h(TAB_H);
    if !sf.modern {
        tab_col = tab_col.child(el().w_full().h(if on { 2.0 } else { 0.0 }).fill(p.accent));
    }
    let glass = s.glass_on();
    let tab_fill = if sf.modern {
        if on {
            if glass { p.surface.alpha(0.88) } else { p.surface }
        } else {
            p.text.alpha(0.0)
        }
    } else if on {
        t.bg
    } else {
        p.tab_bar
    };
    let mut inner = row()
        .h(TAB_H - 2.0)
        .items_center()
        .gap(6.0)
        .padding(8.0)
        .radius(if sf.modern { sf.radius_sm } else { 0.0 })
        .fill(tab_fill);
    if sf.modern && on {
        inner = inner.border(1.0, p.accent.alpha(0.45));
    }
    let badge = s.config.file_icons.then(|| crate::views::sidebar::file_badge(&d.name, &p, &sf));
    let mut inner = inner.child(dot);
    if let Some(b) = badge {
        inner = inner.child(b);
    }
    tab_col
        .child(
            inner
                .child(text(&title).font(if on { type_::BODY } else { type_::LABEL }).color(if on { t.text } else { t.text_secondary }))
                .child(close),
        )
        .on_press(move |s: &mut App| {
            s.activate(i);
            s.pin_active();
        })
        .on_double_press(move |s: &mut App| s.close(i))
        .on_drag(move |s: &mut App, d: &mut rune::Drag, _tx: &mut rune::Tx| match d.phase {
            rune::Phase::Down => {
                s.activate(i);
                s.pin_active();
                s.tab_drag = Some(crate::app::TabDrag { orig: i, cur: i, applied: 0.0 });
            }
            rune::Phase::Move => {
                const STEP: f32 = 88.0;
                loop {
                    let Some(drag) = s.tab_drag else { break };
                    let delta = d.dx - drag.applied;
                    let cur = drag.cur;
                    if delta > STEP && cur + 1 < s.docs.len() {
                        s.move_tab(cur, cur + 1);
                        if let Some(drag) = s.tab_drag.as_mut() {
                            drag.cur = cur + 1;
                            drag.applied += STEP;
                        }
                    } else if delta < -STEP && cur > 0 {
                        s.move_tab(cur, cur - 1);
                        if let Some(drag) = s.tab_drag.as_mut() {
                            drag.cur = cur - 1;
                            drag.applied -= STEP;
                        }
                    } else {
                        break;
                    }
                }
            }
            rune::Phase::Up => {
                let drag = s.tab_drag.take();
                if d.cancelled() {
                    if let Some(drag) = drag {
                        if drag.cur != drag.orig {
                            s.move_tab(drag.cur, drag.orig);
                        }
                    }
                }
            }
        })
}

pub(crate) fn tab_bar(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut bar = row().w_full().h(TAB_H).items_center().gap(2.0).padding(6.0);
    bar = if sf.modern && s.glass_on() {
        bar.fill(p.bg.alpha(0.35)).backdrop_blur(sf.blur * 0.7).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.05))
    } else if sf.modern {
        bar.fill(p.surface).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.06))
    } else {
        bar.fill(p.tab_bar)
    };
    let mut tabs = bar;
    for i in 0..s.docs.len() {
        tabs = tabs.child(tab(s, i, t));
    }
    tabs.child(
        el()
            .key("new-tab")
            .role("button")
            .label(s.t("tabs.new"))
            .size(24.0, 24.0)
            .radius(5.0)
            .center()
            .child(text("+").font(type_::LABEL).color(t.text_secondary))
            .on_press(|s: &mut App| {
                s.new_doc();
            }),
    )
}

/// The status bar text: Vim state, position, selection, language, counts, save state, look.
pub(crate) fn status_text(s: &App, line: usize, column: usize, selected: usize) -> String {
    let Some(d) = s.docs.get(s.active) else { return String::new() };
    let mut out = String::new();
    if s.vim {
        out.push_str(s.vim_label());
        out.push_str("  ");
    }
    if s.git.is_repo {
        if let Some(branch) = &s.git.branch {
            out.push_str(&format!("⎇ {branch}  "));
        }
    }
    let sep = if s.is_zh() { "，" } else { ", " };
    out.push_str(&format!("{} {line}{sep}{} {column}", s.t("status.ln"), s.t("status.col")));
    if selected > 0 {
        out.push_str(&format!("  ({selected})"));
    }
    let wrap_part = if s.wrap { format!("  {}", s.t("status.wrap")) } else { String::new() };
    let stats_part = if d.edit.text.len() <= 300 * 1024 {
        let (chars, words) = text_stats(&d.edit.text);
        format!("    {chars} {} · {words} {}", s.t("status.chars"), s.t("status.words"))
    } else {
        String::new()
    };
    out.push_str(&format!(
        "    {}    {} {}    {}{}{}    {}",
        d.lang.unwrap_or(s.t("status.plain")),
        active_line_count(s),
        s.t("status.lines"),
        if d.dirty { s.t("status.modified") } else { s.t("status.saved") },
        wrap_part,
        stats_part,
        s.theme_display_name(),
    ));
    let cursors = s.cursor_count();
    if cursors > 1 {
        out.push_str(&format!("  {cursors} {}", s.t("status.cursors")));
    }
    let problems = s.problems_note();
    if !problems.is_empty() {
        out.push_str("    ");
        out.push_str(&problems);
    }
    if let Some(blame) = &s.blame {
        out.push_str("    ");
        out.push_str(&blame.chars().take(46).collect::<String>());
    }
    out
}

fn status_chip(key: &str, label: &str, t: &tok::Theme, f: fn(&mut App)) -> El {
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(18.0)
        .padding(4.0)
        .radius(4.0)
        .center()
        .fill(t.control_off)
        .hover_fill(t.card)
        .child(text(label).font(type_::SECTION).color(t.text_secondary))
        .on_press(move |s: &mut App| f(s))
}

pub(crate) fn status_bar(s: &App, t: &tok::Theme, line: usize, column: usize, selected: usize) -> El {
    let sf = s.surface_style();
    let Some(d) = s.docs.get(s.active) else {
        return row().w_full().h(STATUS_H).fill(t.card);
    };
    let p = s.palette_colors();
    let left = row()
        .items_center()
        .gap(6.0)
        .child(text(status_text(s, line, column, selected)).font(type_::SECTION).color(t.text_secondary))
        .child(status_chip("eol", d.eol.label(), t, |s: &mut App| {
            if let Some(d) = s.docs.get_mut(s.active) {
                d.eol = d.eol.next();
                d.dirty = true;
                let label = d.eol.label();
                let note = if s.is_zh() { format!("换行符：{label}") } else { format!("line endings: {label}") };
                s.note = note;
            }
        }))
        .child(status_chip("bom", if d.bom { "BOM" } else { s.t("status.no_bom") }, t, |s: &mut App| {
            if let Some(d) = s.docs.get_mut(s.active) {
                d.bom = !d.bom;
                d.dirty = true;
                let on = d.bom;
                let note = if s.is_zh() { format!("BOM：{}", if on { "开" } else { "关" }) } else { format!("BOM: {}", if on { "on" } else { "off" }) };
                s.note = note;
            }
        }))
        .child(status_chip("encoding", d.encoding.label(), t, |s: &mut App| {
            s.encoding_prompt = Some(crate::app::EncodingPrompt { reopen: true });
        }))
        .child(if d.read_only {
            status_chip("readonly", s.t("status.read_only"), t, |s: &mut App| {
                s.note = s.t("msg.read_only_non_utf8").to_string();
            })
        } else {
            el().size(0.0, 0.0)
        });

    let mut right = row().items_center().gap(8.0);
    if d.conflict {
        right = right
            .child(status_chip("reload-disk", s.t("status.reload_disk"), t, |s: &mut App| s.reload_force()))
            .child(status_chip("overwrite-disk", s.t("status.overwrite_disk"), t, |s: &mut App| s.overwrite_conflict()));
    }
    right = right.child(
        text(if s.note.is_empty() { String::new() } else { s.note.clone() })
            .font(type_::SECTION)
            .color(if s.note.is_empty() { t.text_secondary } else { p.info }),
    );

    let _ = oklcha(0.0, 0.0, 0.0, 0.0);
    let mut bar = row().w_full().h(STATUS_H).items_center().justify_between().padding(8.0);
    bar = if sf.modern && s.glass_on() {
        bar.fill(p.bg.alpha(0.60)).backdrop_blur(sf.blur).border_sides([1.0, 0.0, 0.0, 0.0], p.text.alpha(0.06))
    } else if sf.modern {
        bar.fill(p.surface).border_sides([1.0, 0.0, 0.0, 0.0], p.text.alpha(0.06))
    } else {
        bar.fill(t.card)
    };
    bar.child(left).child(right)
}

// ---------------------------------------------------------------- menus

/// The open menu as a floating vertical panel under its button.
pub(crate) fn menu_overlay(s: &App, t: &tok::Theme, insets: rune::ChromeInsets) -> El {
    let Some(menu) = s.menu else {
        return el().w(0.0).h(0.0);
    };
    let x = menu_x(menu, s.lang, insets.leading);
    menu_panel(s, t).absolute(x, TOP_H)
}

/// An open menu swallows the next click outside itself. The wash is a tenth of a percent so it
/// stays invisible while still being hit-tested.
pub(crate) fn menu_scrim(s: &App) -> El {
    if s.menu.is_none() {
        return el().w(0.0).h(0.0);
    }
    el()
        .absolute(0.0, TOP_H)
        .w_full()
        .h_full()
        .fill(oklcha(0.0, 0.0, 0.0, 0.001))
        .on_press(|s: &mut App| s.menu = None)
}

fn menu_panel(s: &App, t: &tok::Theme) -> El {
    let Some(menu) = s.menu else { return el().w(0.0).h(0.0) };
    let sf = s.surface_style();
    let p = s.palette_colors();
    let mut panel = col()
        .key("menu-panel")
        .w(252.0)
        .padding(if sf.modern { 7.0 } else { 5.0 })
        .radius(if sf.modern { sf.radius } else { 8.0 })
        .fill(if sf.modern && s.glass_on() { p.surface.alpha(0.86) } else if sf.modern { p.surface } else { t.card })
        .border(1.0, if sf.modern { p.text.alpha(0.10) } else { t.card_border })
        .shadow(12.0, 28.0, liditor_ui::theme::shadow(&p));
    if sf.modern {
        panel = panel.continuous_corners();
        if s.glass_on() {
            panel = panel.backdrop_blur(sf.blur);
        }
    }
    for row_item in menu::rows(menu) {
        match row_item {
            Row::Sep => {
                panel = panel.child(el().w_full().h(1.0).fill(t.control_off));
            }
            Row::Action { label, command } => {
                let shown = s.t(menu::dynamic_label(s, label));
                let hint = primary_key(command);
                let id = command.replace(' ', "-");
                panel = panel.child(
                    row()
                        .key(format!("act-{id}"))
                        .role("button")
                        .label(shown)
                        .w_full()
                        .h(26.0)
                        .items_center()
                        .gap(12.0)
                        .padding(8.0)
                        .radius(4.0)
                        .fill(t.card)
                        .hover_fill(t.control_off)
                        .child(text(shown).font(type_::SECTION).color(t.text).grow(1.0))
                        .child(text(hint).font(type_::SECTION).color(t.text_secondary))
                        .on_press(move |s: &mut App| {
                            s.menu = None;
                            s.pending_command = Some(command.to_string());
                        }),
                );
            }
        }
    }
    panel
}
