//! Inline find/replace bar above the editor.

use liditor_ui::theme;
use liditor_ui::widgets;
use rune::tok::{self, type_};
use rune::{El, Key, KeyEvent, Tx, col, el, row, text, text_input};

use crate::app::App;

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

    let sf = s.surface_style();
    let glass = s.glass_on();
    let row1 = row()
        .key("find-bar")
        .w_full()
        .h(30.0)
        .items_center()
        .gap(6.0)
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
                .size(22.0, 20.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .center()
                .hover_fill(if sf.modern { p.text.alpha(0.08) } else { t.hover })
                .child(text("↑").color(t.text_secondary))
                .help(format!("{} (Shift+Enter)", s.t("find.prev")))
                .on_press(|s: &mut App| s.step_find(-1)),
        )
        .child(
            el()
                .key("find-next")
                .role("button")
                .label("↓")
                .size(22.0, 20.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .center()
                .hover_fill(if sf.modern { p.text.alpha(0.08) } else { t.hover })
                .child(text("↓").color(t.text_secondary))
                .help(format!("{} (Enter)", s.t("find.next")))
                .on_press(|s: &mut App| s.step_find(1)),
        )
        .child(
            el()
                .key("find-close")
                .role("button")
                .label(s.t("common.close"))
                .size(20.0, 20.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .center()
                .hover_fill(if sf.modern { p.text.alpha(0.08) } else { t.hover })
                .child(text("×").font(type_::LABEL).color(t.text_secondary))
                .help(format!("{} (Esc)", s.t("common.close")))
                .on_press_tx(|s: &mut App, tx: &mut rune::Tx| {
                    s.remember_find_query();
                    s.find = None;
                    tx.focus("editor", false);
                }),
        );

    let card_radius = if sf.modern { sf.radius_sm } else { 4.0 };
    let base_fill = if sf.modern && glass { p.surface.alpha(if s.os_glass.get() { 0.50 } else { 0.62 }) } else if sf.modern { p.surface } else { t.card };
    let mut card = col()
        .key("find-panel")
        .w_full()
        .gap(2.0)
        .padding(6.0)
        .radius(card_radius)
        .fill(base_fill)
        .border(1.0, if sf.modern { p.text.alpha(if glass { 0.22 } else { 0.10 }) } else { t.card_border })
        .shadow(if glass { 20.0 } else { 10.0 }, if glass { 42.0 } else { 24.0 }, theme::shadow(&p))
        .child(row1);
    if sf.modern {
        card = card.continuous_corners();
        if glass {
            card = card.backdrop_blur(sf.blur * 1.5).child(crate::views::glass_sheen(&p, card_radius));
        }
    }
    if !has_replace {
        return card;
    }
    let repl = f.replace.as_ref().unwrap();
    let row2 = row()
        .w_full()
        .h(30.0)
        .items_center()
        .gap(6.0)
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
                .padding(6.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                .child(text(s.t("find.replace")).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.replace_one()),
        )
        .child(
            el()
                .key("replace-all")
                .role("button")
                .label(s.t("find.replace_all"))
                .h(22.0)
                .padding(6.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .center()
                .fill(p.accent)
                .child(text(s.t("find.replace_all")).font(type_::SECTION).color(p.bg))
                .on_press(|s: &mut App| s.replace_all()),
        )
        ;
    card.child(row2)
}
