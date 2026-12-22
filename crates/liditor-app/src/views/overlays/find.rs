//! Inline find/replace bar above the editor.
//!
//! 中文模块导读（文件内查找与替换浮条 `find_bar`，对应 Ctrl+F / Ctrl+H）：
//! - 浮动定位在编辑器可视区右上角（宽度按编辑器宽度自适应 300~460px），不会把正在编辑的代码行往下挤。
//! - 交互逻辑集中在 `find_input` 的回调里：每次输入内容变化（`on_input_change`）立即调 `recompute_find()` 重算匹配并 `jump_to_match()` 跳到当前匹配；Tab 或 Shift+Enter 跳到替换输入框；Enter / Shift+Enter 跳到下一个/上一个匹配；↑/↓ 翻阅历史搜索词；Esc 关闭查找条并把键盘焦点交回编辑器（若开了 Vim 还会把查找词记进 `vim_search` 让 `n`/`N` 继续搜）。

use liditor_ui::widgets;
use rune::tok::{self, type_};
use rune::{El, Key, KeyEvent, Tx, col, el, row, text, text_input};

use crate::app::App;

// ---------------------------------------------------------------- find bar

/// 构建查找/替换工具条 UI：
/// `text_input(&f.input, ...)` 绑定查找输入缓冲区 `find.as_mut().unwrap().input`（有浮层存在时 `f` 必然为 `Some`，闭包内 unwrap 安全）；匹配计数标签 `find_note` 显示「第 x / 共 y 项」或「无结果」；工具条上的 Aa 大小写、Ab| 全词、`.*` 正则三个开关按钮切换 `Find` 里的选项并立即重算匹配；开启替换模式（`has_replace`）时下方多出替换输入框（key 为 `"replace-input"`，供 Tab 焦点切换定位）与「替换 / 全部替换」按钮。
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
    let card = col()
        .key("find-panel")
        .w_full()
        .gap(2.0)
        .padding(6.0)
        .radius(card_radius)
        .child(row1);
    let card = crate::views::glass_card(card, s, &p, card_radius, p.surface, 0.68, 1.5, if glass { 20.0 } else { 10.0 }, if glass { 42.0 } else { 24.0 }, t.card, t.card_border);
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
