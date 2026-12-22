//! Project-wide search and replace panel.
//!
//! 中文模块导读（跨文件项目搜索面板与「替换预览」确认弹窗 UI，对应 Ctrl+Shift+F）：
//! - `search_view`：顶部关键词输入框（边输入边触发 `start_project_search()` 异步后台搜索，不需要按回车才开始搜！），旁边大小写/全词/正则开关，下方 `include`（包含文件 glob，如 `*.rs`）和 `exclude`（排除 glob）过滤框，以及「替换」折叠区和「替换全部（先预览）」按钮。
//! - `replace_preview_view`：点击「替换全部」后不立即改文件，而是先弹出预览列表，红 `-` 行显示改前内容、绿 `+` 行显示改后内容，按文件分组展示受影响行，底部明确显示「共 N 处匹配、M 个文件」，用户确认后才调 `replace_in_project()` 真正执行——防止一键正则误伤全项目！

use liditor_ui::widgets;
use rune::tok::{self, type_};
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text, text_input};

use crate::app::App;
use crate::files;
use crate::views::modal_card;

// ---------------------------------------------------------------- project search

/// 项目全局搜索面板 UI：
/// 关键词输入框绑定 `sr.input`（`.on_input_change` 每次编辑直接调 `s.start_project_search()` 重启后台搜索线程——旧线程会被自动取消，新查询立即在后台跑）；状态栏在 `sr.searching` 时实时显示「正在搜索...（已扫描 X 个文件）」进度数字，搜完显示命中总数 `sr.hits.len()`。
/// 命中列表最多渲染前 300 条控件保证滚动丝滑；点击任意一条调用 `open_hit(i)` 跳转到对应文件和行（展开折叠、选中命中词），随后取消剩余搜索、关闭搜索浮层并把焦点交还编辑器。
pub(crate) fn search_view(s: &App, t: &tok::Theme) -> El {
    let Some(sr) = &s.search else { return el() };
    let p = s.palette_colors();
    let idx = sr.index;
    let mut list = col().w_full().gap(1.0);
    // 空态提示严格区分三种情况：查询为空时不显示「无结果」；正在搜索中显示进度而不显示「无结果」；只有**搜完了且关键词非空但一条命中都没有**才显示「未找到匹配结果」。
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
                        .key("search-preview-replace")
                        .role("button")
                        .label(s.t("search.preview_replace"))
                        .h(24.0)
                        .padding(9.0)
                        .radius(5.0)
                        .center()
                        .fill(p.text.alpha(0.08))
                        .hover_fill(p.text.alpha(0.14))
                        .child(text(s.t("search.preview_replace")).font(type_::SECTION).color(t.text))
                        .on_press(|s: &mut App| match s.build_replace_preview() {
                            Some(pv) if !pv.rows.is_empty() => s.replace_preview = Some(pv),
                            _ => s.note = s.t("search.preview_none").to_string(),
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

    panel = panel.child(
        col()
            .key("search-results")
            .w_full()
            .h((s.view_h.get() - crate::views::TOP_H - crate::views::STATUS_H - 300.0).clamp(72.0, 150.0))
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list),
    );
    crate::views::overlays::floating_layer(s, panel)
}

/// Diff-like preview of a project-wide replace: affected lines with old/new text, and
/// Apply / Cancel actions. Opened from the search panel's Preview button.
/// 跨文件替换确认预览弹窗：按 `item.rel`（文件相对路径）分组——遇到新文件先插一个文件标题行，下面每行列出 `文件名:行号` 以及红 `-` 原始文本行和绿 `+` 替换后文本行对照；底部按钮确认后执行 `s.replace_in_project()` 关闭预览并刷新搜索结果。
pub(crate) fn replace_preview_view(s: &App, t: &tok::Theme) -> El {
    let Some(pv) = &s.replace_preview else { return el() };
    let p = s.palette_colors();
    let mut list = col().w_full().gap(2.0);
    // Group rows by file with a small file header for readability.
    let mut last_file = String::new();
    for (i, item) in pv.rows.iter().enumerate() {
        if item.rel != last_file {
            last_file = item.rel.clone();
            list = list.child(
                row().key(format!("replace-preview-file-{i}")).w_full().items_center().gap(6.0).padding(4.0)
                    .child(text(&item.rel).font(type_::LABEL).color(t.text)),
            );
        }
        list = list.child(
            col()
                .key(format!("replace-preview-row-{i}"))
                .w_full()
                .gap(1.0)
                .padding(5.0)
                .radius(4.0)
                .fill(t.card.alpha(0.55))
                .child(text(format!("{}:{}", item.rel, item.line)).font(type_::MONO_CAPTION).color(p.accent))
                .child(
                    row().w_full().items_center().gap(6.0)
                        .child(text("-").font(type_::MONO_CAPTION).color(p.error))
                        .child(text(&item.before).font(type_::MONO_CAPTION).color(t.text_secondary)),
                )
                .child(
                    row().w_full().items_center().gap(6.0)
                        .child(text("+").font(type_::MONO_CAPTION).color(p.success))
                        .child(text(&item.after).font(type_::MONO_CAPTION).color(t.text)),
                ),
        );
    }
    let summary = format!("{} {} · {} {}", pv.matches, s.t("search.affected"), pv.files, s.t("search.files_replaced"));
    let list_h = (s.view_h.get() - 240.0).clamp(110.0, 300.0);
    let panel = modal_card(620.0, t, s)
        .key("replace-preview-panel")
        .padding(12.0)
        .gap(8.0)
        .child(
            row().w_full().items_center().justify_between()
                .child(text(s.t("search.preview_title")).font(type_::BODY).color(t.text))
                .child(text(summary).font(type_::SECTION).color(t.text_secondary)),
        )
        .child(
            col()
                .key("replace-preview-list")
                .w_full()
                .h(list_h)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(list),
        )
        .child(
            row().w_full().justify_end().gap(8.0)
                .child(
                    el()
                        .key("replace-preview-cancel")
                        .role("button")
                        .label(s.t("search.preview_cancel"))
                        .h(26.0)
                        .padding(12.0)
                        .radius(5.0)
                        .center()
                        .fill(p.text.alpha(0.07))
                        .hover_fill(p.text.alpha(0.13))
                        .child(text(s.t("search.preview_cancel")).font(type_::SECTION).color(t.text))
                        .on_press(|s: &mut App| s.replace_preview = None),
                )
                .child(
                    el()
                        .key("replace-preview-apply")
                        .role("button")
                        .label(s.t("search.preview_apply"))
                        .h(26.0)
                        .padding(12.0)
                        .radius(5.0)
                        .center()
                        .fill(p.accent)
                        .child(text(s.t("search.preview_apply")).font(type_::SECTION).color(p.bg))
                        .on_press(|s: &mut App| {
                            s.replace_preview = None;
                            let (m, f) = s.replace_in_project();
                            if m > 0 {
                                let note = format!("{} {m} {} · {f} {}", s.t("search.replaced"), s.t("search.affected"), s.t("search.files_replaced"));
                                s.note = note;
                            }
                        }),
                ),
        );
    crate::views::overlays::floating_layer(s, panel)
}
