//! Command palette and quick-open overlay.
//!
//! 中文模块导读（顶部居中快速打开与命令面板 UI，对应 Ctrl+P / Ctrl+Shift+P）：
//! - 这个弹窗的灵魂是 `App.palette` 状态（见 `search_ops.rs`）与这里的展示映射：输入框文本第一个字符决定是搜文件、执行命令、跳行（`:`）、搜当前文件符号（`@`）还是工作区符号（`#`）。
//! - 命令列表项设计成**中英双语同屏对照**：主行显示当前界面语言的命令名（`tr(s.lang, cmd.id)`），旁边浅色小字显示**另一种语言**的命令名（`alt`）——这样中文用户记住英文命令名后切到英文界面也能无缝找到，命令面板也变成双语词汇表。

use liditor_ui::commands::group_i18n_key;
use liditor_ui::i18n::tr;
use rune::tok::{self, type_};
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text, text_input};

use crate::app::App;
use crate::files;
use crate::search_ops::PaletteMode;
use crate::views::modal_card;

// ---------------------------------------------------------------- palette

fn palette_row(s: &App, index: usize, leading: Option<El>, label: &str, alt: &str, sub: &str, active: bool, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let mut r = row()
        .key(format!("palette-row-{index}"))
        .role("button")
        .label(label)
        .w_full()
        .h(22.0)
        .items_center()
        .gap(10.0)
        .padding(5.0)
        .radius(4.0)
        .fill(if active { p.accent.alpha(0.18) } else { p.accent.alpha(0.0) })
        .hover_fill(p.accent.alpha(0.13))
        .motion(rune::Spring::NONE);
    if let Some(icon) = leading {
        r = r.child(icon);
    }
    r = r.child(text(label).font(type_::LABEL).color(if active { t.text } else { t.text_secondary }));
    if alt.is_empty() {
        r = r.child(el().grow(1.0));
    } else {
        r = r.child(text(alt).font(type_::SECTION).color(t.text_secondary.alpha(0.65)).grow(1.0));
    }
    r.child(text(sub).font(type_::SECTION).color(t.text_secondary))
}

/// 命令面板 / 快速打开弹窗视图：顶部输入框（key `"palette-input"`，自动聚焦，`on_input_change` 调 `palette_changed` 重置选中项并触发工作区符号请求，`on_input_key` 处理 ↑↓ 移动 `palette_move`、Enter 执行 `palette_accept`、Esc 关闭），下面按 `mode` 分支渲染候选列表（最多渲染前 `VISIBLE = 24` 行保证大列表也流畅）。
/// 文件模式下文件名加粗、右侧显示相对目录路径；命令模式下显示双语名称、所属分组和右侧快捷键提示；底部固定一条快捷键小提示（`↑↓` 选择、`Enter` 打开、`Esc` 关闭）。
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
    // Rows actually built per frame: the list viewport shows ~13 rows and scrolls; building far
    // more off-screen glass rows made the first palette frame hitch on slower GPUs.
    const VISIBLE: usize = 24;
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
                let other = if s.is_zh() { liditor_core::config::Language::En } else { liditor_core::config::Language::Zh };
                let alt = tr(other, cmd.id);
                let sub = if cmd.keys.is_empty() { group_label.to_string() } else { format!("{group_label}  ·  {}", cmd.keys.join(" ")) };
                let id = cmd.id.to_string();
                list = list.child(
                    palette_row(s, i, None, label, alt, &sub, on, t).on_press(move |s: &mut App| {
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
                let sub = files::pretty(path, &s.root);
                let p = s.palette_colors();
                let sf = s.surface_style();
                let icon = crate::views::sidebar::file_badge_for_kind(files::file_kind(path), &label, &p, &sf, t, s.config.file_icons);
                let pth = path.clone();
                list = list.child(palette_row(s, i, Some(icon), &label, "", &sub, on, t).on_press(move |s: &mut App| {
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
                list = list.child(palette_row(s, i, None, &item.name, "", &sub, on, t).on_press(move |s: &mut App| {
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
                list = list.child(palette_row(s, i, None, &ws.name, "", &sub, on, t).on_press(move |s: &mut App| {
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
            col().w_full().gap(4.0).child(palette_row(s, 0, None, &target, "", "Enter", true, t).on_press(|s: &mut App| {
                if let Some((line, col)) = s.palette_line_target() {
                    s.palette = None;
                    s.goto_line_col(line, col);
                }
            }))
        }
        _ => list,
    };

    let count_label = match mode {
        PaletteMode::Help => None,
        _ => Some(format!("{} {}", s.palette_rows(), s.t("palette.results"))),
    };
    let mut head = row()
        .key("palette-head")
        .w_full()
        .items_center()
        .justify_between()
        .child(text(s.t(title_key)).font(type_::SECTION).color(t.text_secondary));
    if let Some(count) = count_label {
        head = head.child(text(count).key("palette-count").font(type_::SECTION).color(t.text_secondary.alpha(0.75)));
    }

    let panel = modal_card(540.0, t, s)
        .key("palette-panel")
        .padding(10.0)
        .gap(6.0)
        .child(head)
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
        .child(
            col()
                .key("palette-list")
                .w_full()
                .h((s.view_h.get() - crate::views::TOP_H - crate::views::STATUS_H - 170.0).clamp(110.0, 300.0))
                .scroll(ScrollSpec { stick_bottom: false })
                .child(body),
        );

    crate::views::overlays::floating_layer(s, panel)
}

fn no_match_row(s: &App, t: &tok::Theme) -> El {
    row()
        .w_full()
        .h(30.0)
        .items_center()
        .padding(7.0)
        .child(text(s.t("palette.no_match")).font(type_::LABEL).color(t.text_secondary))
}
