//! Top bar, tabs, status bar and the dropdown menus.

use liditor_ui::commands::primary_key;
use rune::tok::{self, type_};
use rune::{El, col, el, oklcha, row, text};

use crate::app::App;
use crate::menu::{self, Menu, Row};
use crate::views::{STATUS_H, TAB_H, TOP_H};

/// Brand width and the per-menu button widths (Chinese labels are all two characters; English
/// menu labels differ in length), so six menus plus the right-side chips still fit a 600 pt window.
const BRAND_W: f32 = 86.0;
const MENU_GAP: f32 = 3.0;
const SIDEBAR_BTN_W: f32 = 26.0;
const TOP_PAD_L: f32 = 6.0;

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
    let mut x = TOP_PAD_L + leading + SIDEBAR_BTN_W + 2.0 + BRAND_W + MENU_GAP;
    for m in Menu::ALL {
        if m == menu {
            break;
        }
        x += menu_width(m, lang) + MENU_GAP;
    }
    x
}

fn ghost_icon_button(
    key: &str,
    label: &str,
    glyph: &'static rune::Icon,
    active: bool,
    p: &liditor_ui::theme::Palette,
    t: &tok::Theme,
    sf: &liditor_ui::theme::Surface,
) -> El {
    let mut e = el()
        .key(key)
        .role("button")
        .label(label)
        .size(26.0, 26.0)
        .radius(if sf.modern { sf.radius_xs } else { 4.0 })
        .center()
        .fill(if active { p.text.alpha(0.10) } else { p.text.alpha(0.0) })
        .hover_fill(p.text.alpha(0.12))
        .motion(rune::Spring::NONE)
        .child(rune::icon(glyph, 15.0).color(if active { p.accent } else { t.text_secondary }));
    if sf.modern {
        e = e.continuous_corners();
    }
    e
}

fn menu_button(s: &App, menu: Menu, t: &tok::Theme) -> El {
    let label = s.t(menu.label_key());
    let open = s.menu == Some(menu);
    let sf = s.surface_style();
    let mut e = el()
        .key(format!("menu-{}", menu.id()))
        .role("button")
        .label(label)
        .w(menu_width(menu, s.lang))
        .h(26.0)
        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
        .center()
        .fill(if open {
            if sf.modern { t.text.alpha(0.10) } else { t.control_off }
        } else if sf.modern {
            t.text.alpha(0.0)
        } else {
            t.card
        })
        .hover_fill(t.control_off)
        .motion(rune::Spring::NONE)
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
        });
    if sf.modern {
        e = e.continuous_corners();
    }
    e
}

pub(crate) fn top_bar(s: &App, t: &tok::Theme, insets: rune::ChromeInsets) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut menu_row = row().items_center().gap(MENU_GAP);
    let brand = row()
        .w(BRAND_W)
        .items_center()
        .gap(6.0)
        .padding(2.0)
        .child(el().key("brand-logo").role("image").label("Liditor").size(20.0, 20.0).pixels(&crate::brand::logo()))
        .child(text("Liditor").font(type_::TITLE).color(p.accent));
    menu_row = menu_row.child(brand);
    for m in Menu::ALL {
        menu_row = menu_row.child(menu_button(s, m, t));
    }
    let sidebar_btn = ghost_icon_button("sidebar-toggle", s.t("top.sidebar"), &liditor_ui::icons::SIDEBAR, s.sidebar_open, &p, t, &sf)
        .on_press(|s: &mut App| s.sidebar_open = !s.sidebar_open);
    let settings_btn = ghost_icon_button("settings-toggle", s.t("top.settings"), &liditor_ui::icons::SETTINGS, s.settings_open, &p, t, &sf)
        .on_press(|s: &mut App| {
            s.settings_open = !s.settings_open;
            s.menu = None;
            s.help_open = false;
        });
    let left = row().items_center().gap(2.0).child(sidebar_btn).child(menu_row);

    let mut bar = row()
        .w_full()
        .h(TOP_H)
        .items_center()
        .justify_between()
        .pl(TOP_PAD_L + insets.leading)
        .pr(8.0 + insets.trailing)
        .window_drag();
    bar = if sf.modern && s.glass_on() {
        bar.fill(p.bg.alpha(0.62)).backdrop_blur(sf.blur).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.07))
    } else if sf.modern {
        bar.fill(p.surface).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.08))
    } else {
        bar.fill(t.card)
    };
    bar.child(left).child(settings_btn)
}

/// Right-side actions of the tab strip (split right / split down).
fn tab_bar_action(key: &str, label: &str, glyph: &'static rune::Icon, active: bool, p: &liditor_ui::theme::Palette, t: &tok::Theme, f: fn(&mut App)) -> El {
    el()
        .key(key)
        .role("button")
        .label(label)
        .size(24.0, 24.0)
        .radius(5.0)
        .center()
        .fill(if active { p.text.alpha(0.10) } else { p.text.alpha(0.0) })
        .hover_fill(p.text.alpha(0.12))
        .motion(rune::Spring::NONE)
        .child(rune::icon(glyph, 14.0).color(if active { p.accent } else { t.text_secondary }))
        .on_press(f)
}

fn tab(s: &App, i: usize, t: &tok::Theme) -> El {
    let d = &s.docs[i];
    let on = i == s.active;
    let p = s.palette_colors();
    let span = s.config.tab_width.max(1);
    let _ = span;
    let sf = s.surface_style();
    let mut dot = el()
        .size(6.0, 6.0)
        .radius(3.0)
        .motion(rune::Spring::NONE)
        .fill(if d.dirty { p.accent } else { p.accent.alpha(0.0) });
    if d.dirty {
        dot = dot.role("label").label(s.t("status.modified"));
    }
    let close = el()
        .key(format!("close-{i}"))
        .role("button")
        .label(s.t("tabs.close"))
        .size(16.0, 16.0)
        .radius(4.0)
        .center()
        .fill(p.text.alpha(0.0))
        .hover_fill(p.text.alpha(0.12))
        .motion(rune::Spring::NONE)
        .child(rune::icon(&rune_kit::glyphs::CLOSE, 11.0).color(t.text_secondary))
        .on_press(move |s: &mut App| s.close(i));
    let tab_fill = if on { p.bg } else { p.text.alpha(0.0) };
    let mut row_el = row()
        .h(TAB_H - 4.0)
        .items_center()
        .gap(6.0)
        .pl(9.0)
        .pr(5.0)
        .radius(if sf.modern { sf.radius_xs } else { 0.0 })
        .fill(tab_fill)
        .hover_fill(if on { p.bg } else { p.text.alpha(0.06) })
        .border_sides([2.0, 0.0, 0.0, 0.0], if on { p.accent } else { p.accent.alpha(0.0) })
        .motion(rune::Spring::NONE)
        .child(dot);
    if sf.modern {
        row_el = row_el.continuous_corners();
    }
    if let Some(b) = s.config.file_icons.then(|| crate::views::sidebar::file_badge(&d.name, &p, &sf)) {
        row_el = row_el.child(b);
    }
    // Preview tabs are italic (and replaced by the next single click); pinned/edited tabs upright.
    let title_font = if d.preview { type_::LABEL.italic() } else { type_::LABEL };
    row_el = row_el.child(text(&d.name).font(title_font).color(if on { t.text } else { t.text_secondary }));
    row_el = row_el.child(close);

    col()
        .key(format!("tab-{i}"))
        .role("tab")
        .label(&d.name)
        .h(TAB_H)
        .pt(3.0)
        .child(row_el)
        .on_press(move |s: &mut App| {
            s.activate(i);
            if !s.docs[i].preview {
                s.pin_active();
            }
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

/// The editor column's tab strip: open tabs on the left, split / new-tab actions on the right.
pub(crate) fn tab_bar(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut tabs = row().items_center().gap(1.0).grow(1.0).shrink().min_w(0.0);
    for i in 0..s.docs.len() {
        tabs = tabs.child(tab(s, i, t));
    }
    let active_axis = Some(s.split_axis);
    let split_right = tab_bar_action("split-right-btn", s.t("split editor right"), &liditor_ui::icons::SPLIT_RIGHT, s.split.is_some() && active_axis == Some(crate::app::SplitAxis::Right), &p, t, |s: &mut App| s.open_split(crate::app::SplitAxis::Right));
    let split_down = tab_bar_action("split-down-btn", s.t("split editor down"), &liditor_ui::icons::SPLIT_DOWN, s.split.is_some() && active_axis == Some(crate::app::SplitAxis::Down), &p, t, |s: &mut App| s.open_split(crate::app::SplitAxis::Down));
    let new_tab = el()
        .key("new-tab")
        .role("button")
        .label(s.t("tabs.new"))
        .size(24.0, 24.0)
        .radius(5.0)
        .center()
        .fill(p.text.alpha(0.0))
        .hover_fill(p.text.alpha(0.10))
        .motion(rune::Spring::NONE)
        .child(rune::icon(&rune_kit::glyphs::PLUS, 13.0).color(t.text_secondary))
        .on_press(|s: &mut App| {
            s.new_doc();
        });
    let mut bar = row().key("tab-bar").w_full().h(TAB_H).items_center().gap(2.0).padding(6.0);
    bar = if sf.modern {
        bar.fill(p.tab_bar).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.06))
    } else {
        bar.fill(p.tab_bar)
    };
    bar.child(tabs)
        .child(row().items_center().gap(1.0).child(new_tab).child(split_right).child(split_down))
}

fn status_chip_colored(key: &str, label: &str, color: rune::Color, t: &tok::Theme, f: fn(&mut App)) -> El {
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(18.0)
        .padding(4.0)
        .radius(4.0)
        .center()
        .fill(t.control_off.alpha(0.0))
        .hover_fill(t.control_off)
        .motion(rune::Spring::NONE)
        .child(text(label).font(type_::SECTION).color(color))
        .on_press(move |s: &mut App| f(s))
}

pub(crate) fn status_bar(s: &App, t: &tok::Theme, line: usize, column: usize, selected: usize) -> El {
    let sf = s.surface_style();
    let Some(d) = s.docs.get(s.active) else {
        return row().w_full().h(STATUS_H).fill(t.card);
    };
    let p = s.palette_colors();
    let (errors, warnings) = s.problems_counts();
    let problems_label = format!("{} {} {} {}", errors, s.t("status.errors"), warnings, s.t("status.warnings"));
    let problems_color = if errors > 0 { p.error } else if warnings > 0 { p.warning } else { t.text_secondary.alpha(0.75) };
    let mut left = row().items_center().gap(4.0)
        .child(status_chip_colored("status-problems", &problems_label, problems_color, t, |s: &mut App| s.problems_open = !s.problems_open));
    if s.git.is_repo {
        if let Some(branch) = &s.git.branch {
            left = left.child(status_chip_colored("status-branch", &format!("⎇ {branch}"), t.text_secondary, t, |s: &mut App| { s.sidebar_tab = crate::views::sidebar::SidebarTab::SourceControl; s.sidebar_open = true; }));
        }
    }
    if !s.note.is_empty() {
        left = left.child(text(&s.note).font(type_::SECTION).color(p.info));
    }

    let mut right = row().items_center().gap(2.0);
    if s.vim {
        right = right.child(text(s.vim_label()).font(type_::SECTION).color(p.accent).padding(4.0));
    }
    if d.conflict {
        right = right
            .child(status_chip_colored("reload-disk", s.t("status.reload_disk"), p.warning, t, |s: &mut App| s.reload_force()))
            .child(status_chip_colored("overwrite-disk", s.t("status.overwrite_disk"), p.warning, t, |s: &mut App| s.overwrite_conflict()));
    }
    let pos_core = if s.is_zh() {
        format!("{} {line}，{} {column}", s.t("status.ln"), s.t("status.col"))
    } else {
        format!("{} {line}, {} {column}", s.t("status.ln"), s.t("status.col"))
    };
    let pos_text = if selected > 0 { format!("{pos_core}  ({selected})") } else { pos_core };
    right = right.child(text(pos_text).font(type_::SECTION).color(t.text).padding(4.0));
    right = right
        .child(status_chip_colored("status-indent", &format!("{}: {}", s.t("status.spaces"), s.config.tab_width.max(1)), t.text_secondary, t, |s: &mut App| {
            s.settings_open = true;
            s.settings_cat = crate::app::SettingsCat::Editor;
        }))
        .child(status_chip_colored("encoding", d.encoding.label(), t.text_secondary, t, |s: &mut App| {
            s.encoding_prompt = Some(crate::app::EncodingPrompt { reopen: true });
        }))
        .child(status_chip_colored("eol", d.eol.label(), t.text_secondary, t, |s: &mut App| {
            if let Some(d) = s.docs.get_mut(s.active) {
                d.eol = d.eol.next();
                d.dirty = true;
                let label = d.eol.label();
                let note = if s.is_zh() { format!("换行符：{label}") } else { format!("line endings: {label}") };
                s.note = note;
            }
        }))
        .child(status_chip_colored("bom", if d.bom { "BOM" } else { s.t("status.no_bom") }, t.text_secondary, t, |s: &mut App| {
            if let Some(d) = s.docs.get_mut(s.active) {
                d.bom = !d.bom;
                d.dirty = true;
                let on = d.bom;
                let note = if s.is_zh() { format!("BOM：{}", if on { "开" } else { "关" }) } else { format!("BOM: {}", if on { "on" } else { "off" }) };
                s.note = note;
            }
        }));
    if d.read_only {
        right = right.child(status_chip_colored("readonly", s.t("status.read_only"), p.warning, t, |s: &mut App| {
            s.note = s.t("msg.read_only_non_utf8").to_string();
        }));
    }
    let cursors = s.cursor_count();
    if cursors > 1 {
        right = right.child(text(format!("{cursors} {}", s.t("status.cursors"))).font(type_::SECTION).color(p.accent).padding(4.0));
    }
    let lang = d.lang.unwrap_or_else(|| s.t("status.plain")).to_string();
    right = right.child(text(lang).font(type_::SECTION).color(t.text).padding(4.0));

    let mut bar = row().w_full().h(STATUS_H).items_center().justify_between().padding(6.0).gap(4.0);
    bar = if sf.modern {
        bar.fill(p.surface).border_sides([1.0, 0.0, 0.0, 0.0], p.text.alpha(0.06))
    } else {
        bar.fill(t.card).border_sides([1.0, 0.0, 0.0, 0.0], t.card_border)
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
        .shadow(12.0, 28.0, liditor_ui::theme::shadow(&p))
        .instant_changes();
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
                        .fill(t.card.alpha(0.0))
                        .hover_fill(t.control_off)
                        .motion(rune::Spring::NONE)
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
