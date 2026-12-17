//! The root view and its layout: top bar, tabs, sidebar, editor, overlays and status bar.

pub(crate) mod editor;
pub(crate) mod overlays;
pub(crate) mod shell;
pub(crate) mod sidebar;

use rune::{Cx, El, col, el, row};

use crate::app::App;

/// Window layout constants (logical points at 100% zoom).
pub(crate) const TOP_H: f32 = 32.0;
pub(crate) const TAB_H: f32 = 34.0;
pub(crate) const STATUS_H: f32 = 24.0;
pub(crate) const SIDEBAR_W: f32 = 226.0;
pub(crate) const SETTINGS_W: f32 = 344.0;
pub(crate) const PROBLEMS_H: f32 = 200.0;

/// The Rune view callback: chrome, the active body view, status bar and floating layers.
pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    // `Cx::window_size()` is the window divided by the previously committed zoom (1.0 on the
    // first frame); recover the real window size so density and the next zoom don't compound.
    let reported = cx.window_size();
    let prev = s.view_scale.get().max(0.01);
    let window = (reported.0 * prev, reported.1 * prev);
    let density = liditor_ui::theme::density_scale(s.config.ui_density, window.0);
    let scale = (s.zoom * density).clamp(0.5, 3.0);
    s.view_scale.set(scale);
    cx.zoom(scale);
    s.sync_system_dark(cx.system_dark());
    s.sync_renderer(cx.renderer_kind());
    let t = s.tokens();
    let k = s.kit();
    let insets = cx.chrome_insets();
    let view_h = window.1 / scale;
    let view_w = window.0 / scale;
    let (line, column) = s.caret();
    let selected = s.docs.get(s.active).map(|d| d.edit.selected().chars().count()).unwrap_or(0);
    let welcome = s.welcome_blank();

    let top = shell::top_bar(s, &t, insets);
    let tabs = if welcome { el().w(0.0).h(0.0) } else { shell::tab_bar(s, &t) };
    let status = shell::status_bar(s, &t, line, column, selected);

    let body = if s.help_open {
        overlays::help_panel(s, &t)
    } else if s.goto.is_some() {
        overlays::goto_view(s, &t)
    } else if s.ex.is_some() {
        overlays::ex_view(s, &t)
    } else if s.save_as.is_some() {
        overlays::save_as_view(s, &t)
    } else if s.fs_prompt.is_some() {
        overlays::fs_prompt_view(s, &t)
    } else if s.rename_prompt.is_some() {
        overlays::rename_prompt_view(s, &t)
    } else if s.encoding_prompt.is_some() {
        overlays::encoding_view(s, &t)
    } else if s.git_discard.is_some() {
        overlays::git_discard_view(s, &t)
    } else if s.git_prompt {
        overlays::git_commit_view(s, &t)
    } else if s.key_map_open {
        overlays::keymap_view(s, &t)
    } else if s.code_actions.is_some() {
        overlays::code_actions_view(s, &t)
    } else if s.locations.is_some() {
        overlays::locations_view(s, &t)
    } else if s.peek.is_some() {
        overlays::peek_view(s, &t)
    } else if s.diff_open {
        overlays::diff_view(s, &k, &t)
    } else if s.history.is_some() {
        overlays::history_view(s, &t)
    } else if s.branches.is_some() {
        overlays::branches_view(s, &t)
    } else if s.palette.is_some() {
        overlays::palette_view(s, &t)
    } else if s.search.is_some() {
        overlays::search_view(s, &t)
    } else {
        let problems_h = if s.problems_open { PROBLEMS_H } else { 0.0 };
        let crumbs_h = if !welcome && s.docs.get(s.active).is_some_and(|d| d.path.is_some() || d.is_markdown()) { 24.0 } else { 0.0 };
        let tabs_h = if welcome { 0.0 } else { TAB_H };
        let chrome = TOP_H + tabs_h + STATUS_H + problems_h + crumbs_h;
        let pane_h = (view_h - chrome).max(180.0);
        let editor_w = view_w
            - if s.sidebar_open && !welcome { SIDEBAR_W } else { 0.0 }
            - if s.settings_open { SETTINGS_W } else { 0.0 };
        let find_w = (editor_w - 20.0).clamp(300.0, 460.0);
        let find_y = crumbs_h + 6.0;
        let editor_origin_x = if s.sidebar_open && !welcome { SIDEBAR_W } else { 0.0 };
        let editor_origin_y = TOP_H + tabs_h;
        let area_h = (view_h - TOP_H - tabs_h - STATUS_H).max(120.0);
        let caret_anchor = cx.caret("editor").map(|r| {
            let top = r[1] / scale - editor_origin_y;
            (r[0] / scale - editor_origin_x + 2.0, (r[1] + r[3]) / scale - editor_origin_y + 2.0, top)
        });

        use liditor_core::config::MarkdownMode;
        let sf = s.surface_style();
        let p = s.palette_colors();
        let main = match s.md_mode {
            MarkdownMode::Preview => row()
                .w_full()
                .grow(1.0)
                .child(editor::preview_pane(s, &k, &t, pane_h, 1.0)),
            MarkdownMode::Live => {
                let top_h = ((pane_h - 2.0) * 0.5).max(120.0);
                let bot_h = (pane_h - top_h - 2.0).max(120.0);
                col()
                    .w_full()
                    .grow(1.0)
                    .gap(1.0)
                    .child(col().w_full().h(top_h).shrink().child(editor::editor_doc(s, s.active, &k, &t, top_h, None)))
                    .child(editor::preview_pane(s, &k, &t, bot_h, 1.0))
            }
            MarkdownMode::Split => {
                let frac = s.preview_frac.clamp(0.2, 0.75);
                row()
                    .w_full()
                    .grow(1.0)
                    .child(col().grow(1.0 - frac).shrink().h_full().child(editor::editor_doc(s, s.active, &k, &t, pane_h, None)))
                    .child(editor::preview_divider(&t, view_w))
                    .child(editor::preview_pane(s, &k, &t, pane_h, frac))
            }
            MarkdownMode::Source => {
                if let Some(second) = s.split.filter(|i| *i < s.docs.len() && *i != s.active) {
                    row()
                        .w_full()
                        .grow(1.0)
                        .gap(1.0)
                        .child(col().grow(1.0).shrink().h_full().child(editor::editor_doc(s, s.active, &k, &t, pane_h, None)))
                        .child(col().grow(1.0).shrink().h_full().child(editor::editor_doc(s, second, &k, &t, pane_h, None)))
                } else if s.welcome_blank() {
                    row().w_full().grow(1.0).child(editor::welcome(s, &t, pane_h))
                } else {
                    row().w_full().grow(1.0).child(editor::editor_doc(s, s.active, &k, &t, pane_h, None))
                }
            }
        };

        let editor_col = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .fill(if sf.modern && s.glass_on() { p.bg.alpha(0.68) } else if sf.modern { p.bg } else { t.bg })
            .on_wheel(|s: &mut App, ev: rune::WheelEvent, _tx: &mut rune::Tx| {
                if !ev.mods.primary() {
                    return false;
                }
                if ev.dy != 0.0 {
                    let step = if ev.dy < 0.0 { 0.1 } else { -0.1 };
                    let next = (s.zoom + step).clamp(0.7, 2.0);
                    if (next - s.zoom).abs() > 1e-4 {
                        s.zoom = next;
                        s.persist("zoom", &format!("{:.2}", s.zoom));
                    }
                }
                true
            })
            .child(if !welcome && s.docs.get(s.active).is_some_and(|d| d.path.is_some() || d.is_markdown()) { editor::breadcrumbs(s, &t) } else { col().w_full().h(0.0) })
            .child(main)
            .child(editor::lsp_overlay(s, &t, caret_anchor, editor_w, area_h))
            .child(if s.problems_open { overlays::problems_panel(s, &t) } else { col().w_full().h(0.0) })
            .child(if s.find.is_some() {
                el().key("find-overlay").pin(None, Some(find_y), Some(10.0), None).w(find_w).child(overlays::find_bar(s, &t))
            } else {
                el().w(0.0).h(0.0)
            });

        let mut body_row = row().w_full().grow(1.0).h_full();
        if s.sidebar_open && !welcome {
            body_row = body_row.child(sidebar::sidebar(s, &t));
        }
        body_row = body_row.child(editor_col);
        if s.settings_open {
            body_row = body_row.child(overlays::settings_panel(s, &t));
        }
        body_row
    };

    let sf = s.surface_style();
    let p = s.palette_colors();
    let mut root = col().w_full().h_full().fill(t.bg);
    if sf.modern && s.glass_on() {
        // Ambient aurora layers under the frosted panels: blurred panels pick these colours up.
        root = root
            .child(
                el()
                    .key("ambient-a")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(p.bg)
                    .radial_gradient(
                        [0.08, -0.08],
                        [680.0, 520.0],
                        [(0.0, p.accent.alpha(if p.dark { 0.24 } else { 0.18 })), (0.5, p.accent.alpha(0.05)), (1.0, p.accent.alpha(0.0))],
                    ),
            )
            .child(
                el()
                    .key("ambient-b")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radial_gradient(
                        [0.96, 1.04],
                        [620.0, 500.0],
                        [(0.0, p.control.alpha(if p.dark { 0.15 } else { 0.10 })), (0.55, p.type_.alpha(0.04)), (1.0, p.type_.alpha(0.0))],
                    ),
            );
    }
    let mut layers = Vec::new();
    field_menu_overlay(s, &k, scale, &mut layers);
    let mut root = root
        .child(top)
        .child(tabs)
        .child(body)
        .child(status)
        .child(shell::menu_scrim(s))
        .child(shell::menu_overlay(s, &t, insets));
    for layer in layers {
        root = root.child(layer);
    }
    root
}

/// Mounts Rune's pending field menu request (editor right-click) as an in-window
/// `rune_kit::Menu` on platforms without native pop-up menus.
fn field_menu_overlay(s: &App, k: &rune_kit::Kit, scale: f32, layer: &mut Vec<El>) {
    let Some(req) = &s.field_menu else { return };
    let (x, y) = (req.point().x / scale.max(0.1), req.point().y / scale.max(0.1));
    let mut menu = rune_kit::Menu::new("field-menu")
        .label("Context Menu")
        .at(x, y)
        .open(true)
        .on_close(|s: &mut App| {
            s.field_menu = None;
        });
    for entry in req.menu().entries() {
        match entry {
            rune::PopupEntry::Separator => {
                menu = menu.separator();
            }
            rune::PopupEntry::Item(item) => {
                let id = item.id().to_owned();
                let mut row = rune_kit::MenuItem::new(item.title().to_owned())
                    .key(format!("ctx-{}", item.id()))
                    .disabled(!item.is_enabled());
                if item.is_checked() {
                    row = row.checked(true);
                }
                if let Some(shortcut) = item.key_equivalent_shortcut() {
                    row = row.shortcut(pretty_shortcut(&shortcut.to_string()));
                }
                row = row.on_select_tx(move |s: &mut App, tx: &mut rune::Tx| {
                    s.field_menu = None;
                    tx.resolve_field_menu(Some(&id));
                });
                menu = menu.item(row);
            }
            _ => {}
        }
    }
    let _ = menu.build(k, layer);
}

fn pretty_shortcut(raw: &str) -> String {
    raw.split('+')
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "mod" | "cmd" | "command" => "Ctrl".to_string(),
            "shift" => "Shift".to_string(),
            "alt" | "option" => "Alt".to_string(),
            "meta" | "super" | "win" => "Super".to_string(),
            _ => part.to_ascii_uppercase(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// A reusable centered modal card used by the overlay views.
pub(crate) fn modal_card(width: f32, t: &rune::tok::Theme, s: &App) -> El {
    let sf = s.surface_style();
    let p = s.palette_colors();
    let mut card = col()
        .w(width)
        .gap(8.0)
        .padding(14.0)
        .radius(if sf.modern { sf.radius } else { 10.0 })
        .fill(if sf.modern && s.glass_on() { p.surface.alpha(0.88) } else if sf.modern { p.surface } else { t.card })
        .border(1.0, if sf.modern { p.text.alpha(0.10) } else { t.card_border })
        .shadow(16.0, 36.0, liditor_ui::theme::shadow(&p));
    if sf.modern {
        card = card.continuous_corners();
        if s.glass_on() {
            card = card.backdrop_blur(sf.blur);
        }
    }
    let _ = p;
    card
}
