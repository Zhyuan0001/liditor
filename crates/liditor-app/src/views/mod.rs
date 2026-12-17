//! The root view and its layout: top bar, activity rail, tabs, sidebar, editor, overlays and status bar.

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
pub(crate) const PROBLEMS_H: f32 = 200.0;
/// Width of the vertical activity rail (Explorer / Outline / Source Control) at the far left.
pub(crate) const RAIL_W: f32 = 36.0;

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
    // OS-level glass: Windows 11 Desktop Acrylic (or a headless preview of it) while glass is on.
    let os_glass = (cx.window_backdrop().is_active() || preview_os_glass()) && s.glass_on();
    if s.os_glass.replace(os_glass) != os_glass && crate::diag::enabled() {
        crate::diag::log(format!("window backdrop os_glass={os_glass} backdrop={:?}", cx.window_backdrop()));
    }
    let t = s.tokens();
    let k = s.kit();
    let insets = cx.chrome_insets();
    let view_h = window.1 / scale;
    let view_w = window.0 / scale;
    s.view_w.set(view_w);
    s.view_h.set(view_h);
    let (line, column) = s.caret();
    let selected = s.docs.get(s.active).map(|d| d.edit.selected().chars().count()).unwrap_or(0);
    // No buffers at all (every tab closed, or an empty start): the Liditor start/empty surface.
    let welcome = s.welcome_blank() || s.docs.is_empty();

    let top = shell::top_bar(s, &t, insets);
    let status = shell::status_bar(s, &t, line, column, selected);

    let body = if s.help_open {
        overlays::help_panel(s, &t)
    } else if s.diff_open {
        overlays::diff_view(s, &k, &t)
    } else {
        let problems_h = if s.problems_open { PROBLEMS_H } else { 0.0 };
        let tabs_h = if welcome { 0.0 } else { TAB_H };
        let chrome = TOP_H + tabs_h + STATUS_H + problems_h;
        let pane_h = (view_h - chrome).max(180.0);
        let sidebar_visible = s.sidebar_open && !welcome;
        let rail_w = if welcome { 0.0 } else { RAIL_W };
        let sidebar_w = s.sidebar_w.clamp(160.0, 480.0);
        let resize_w = if sidebar_visible { 5.0 } else { 0.0 };
        let editor_origin_x = rail_w + if sidebar_visible { sidebar_w + resize_w } else { 0.0 };
        let editor_w = (view_w - editor_origin_x).max(80.0);
        let find_w = (editor_w - 20.0).clamp(300.0, 460.0);
        let find_y = 6.0;
        let editor_origin_y = TOP_H + tabs_h;
        let area_h = (view_h - TOP_H - tabs_h - STATUS_H).max(120.0);
        let caret_anchor = cx.caret("editor").map(|r| {
            let top = r[1] / scale - editor_origin_y;
            (r[0] / scale - editor_origin_x + 2.0, (r[1] + r[3]) / scale - editor_origin_y + 2.0, top)
        });

        use liditor_core::config::MarkdownMode;
        let sf = s.surface_style();
        let p = s.palette_colors();
        // Markdown layouts (preview / live / split) only apply to Markdown buffers; source code
        // always renders in the plain code editor.
        let active_md = s.docs.get(s.active).is_some_and(|d| d.is_markdown());
        let md_mode = if active_md { s.md_mode } else { MarkdownMode::Source };
        let main = match md_mode {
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
                if welcome {
                    row().w_full().grow(1.0).child(editor::welcome(s, &t, pane_h))
                } else if let Some(second) = s.split.filter(|i| *i < s.docs.len() && *i != s.active) {
                    use crate::app::SplitAxis;
                    let frac = s.split_frac.clamp(0.2, 0.8);
                    match s.split_axis {
                        SplitAxis::Right => {
                            let avail_w = (editor_w - 4.0).max(80.0);
                            let second_h = (pane_h - editor::PANE_HEADER_H).max(80.0);
                            row()
                                .w_full()
                                .grow(1.0)
                                .child(col().grow(frac).shrink().min_w(0.0).child(editor::editor_doc(s, s.active, &k, &t, pane_h, None)))
                                .child(editor::split_divider(s, &t, SplitAxis::Right, avail_w))
                                .child(
                                    col()
                                        .grow(1.0 - frac)
                                        .shrink()
                                        .min_w(0.0)
                                        .child(editor::pane_header(s, second, &t))
                                        .child(editor::editor_doc(s, second, &k, &t, second_h, None)),
                                )
                        }
                        SplitAxis::Down => {
                            let usable = (pane_h - 4.0 - editor::PANE_HEADER_H).max(140.0);
                            let top_h = (usable * frac).max(60.0);
                            let bot_h = (usable - top_h).max(60.0);
                            col()
                                .w_full()
                                .grow(1.0)
                                .child(col().w_full().h(top_h).shrink().child(editor::editor_doc(s, s.active, &k, &t, top_h, None)))
                                .child(editor::split_divider(s, &t, SplitAxis::Down, usable))
                                .child(
                                    col()
                                        .w_full()
                                        .h(bot_h + editor::PANE_HEADER_H)
                                        .shrink()
                                        .child(editor::pane_header(s, second, &t))
                                        .child(editor::editor_doc(s, second, &k, &t, bot_h, None)),
                                )
                        }
                    }
                } else {
                    let ed = editor::editor_doc(s, s.active, &k, &t, pane_h, None);
                    let small_enough = s.docs.get(s.active).is_some_and(|d| d.edit.text.len() <= 512 * 1024);
                    if s.config.show_minimap && editor_w > 520.0 && small_enough {
                        row()
                            .w_full()
                            .grow(1.0)
                            .child(col().grow(1.0).shrink().min_w(0.0).child(ed))
                            .child(editor::minimap(s, &t, pane_h))
                    } else {
                        row().w_full().grow(1.0).child(ed)
                    }
                }
            }
        };

        let editor_col = col()
            .w_full()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .fill(if sf.modern && s.glass_on() { p.bg.alpha(if s.os_glass.get() { 0.58 } else { 0.66 }) } else if sf.modern { p.bg } else { t.bg })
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
            .child(main)
            .child(editor::lsp_overlay(s, &t, caret_anchor, editor_w, area_h))
            .child(if s.problems_open { overlays::problems_panel(s, &t) } else { col().w_full().h(0.0) })
            .child(if s.find.is_some() {
                el().key("find-overlay").pin(None, Some(find_y), Some(10.0), None).w(find_w).child(overlays::find_bar(s, &t))
            } else {
                el().w(0.0).h(0.0)
            });

        let mut body_row = row().w_full().grow(1.0).h_full();
        if !welcome {
            body_row = body_row.child(sidebar::activity_rail(s, &t));
        }
        if sidebar_visible {
            body_row = body_row.child(sidebar::sidebar(s, &t, sidebar_w));
            body_row = body_row.child(
                el()
                    .key("sidebar-resize")
                    .w(resize_w)
                    .h_full()
                    .fill(p.text.alpha(0.0))
                    .hover_fill(p.accent.alpha(0.35))
                    .motion(rune::Spring::NONE)
                    .on_drag(|s: &mut App, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                        let sc = s.view_scale.get().max(0.01);
                        match d.phase {
                            rune::Phase::Down => d.data = s.sidebar_w,
                            rune::Phase::Move => s.sidebar_w = (d.data + d.dx / sc).clamp(170.0, 460.0),
                            rune::Phase::Up => s.persist("sidebar_width", &format!("{:.0}", s.sidebar_w)),
                        }
                    }),
            );
        }
        // Tabs belong to the editor column (VSCode/Winc layout), not across the sidebar.
        let main_col = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .child(if welcome { el().w(0.0).h(0.0) } else { shell::tab_bar(s, &t) })
            .child(editor_col);
        body_row = body_row.child(main_col);
        body_row
    };

    let sf = s.surface_style();
    let p = s.palette_colors();
    let osg = s.os_glass.get();
    // With the OS backdrop active the root stays translucent so the blurred desktop/windows show
    // through every glass surface; otherwise the theme background sits under the aurora.
    let mut root = col().w_full().h_full().fill(if osg { p.bg.alpha(0.16) } else { t.bg });
    if sf.modern && s.glass_on() {
        // Vivid ambient aurora layers under the frosted panels: blurred glass picks these colours up.
        let boost = if p.dark { 1.0 } else { 0.8 };
        root = root
            .child(
                el()
                    .key("ambient-a")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(if osg { p.bg.alpha(0.0) } else { p.bg })
                    .radial_gradient(
                        [0.08, -0.12],
                        [1050.0, 800.0],
                        [(0.0, p.accent.alpha(if p.dark { 0.58 * boost } else { 0.40 * boost })), (0.45, p.accent.alpha(0.20)), (1.0, p.accent.alpha(0.0))],
                    ),
            )
            .child(
                el()
                    .key("ambient-b")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radial_gradient(
                        [0.98, 1.08],
                        [980.0, 760.0],
                        [(0.0, p.control.alpha(if p.dark { 0.50 * boost } else { 0.30 * boost })), (0.5, p.type_.alpha(0.16)), (1.0, p.type_.alpha(0.0))],
                    ),
            )
            .child(
                el()
                    .key("ambient-c")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radial_gradient(
                        [0.40, 1.20],
                        [880.0, 640.0],
                        [(0.0, p.success.alpha(if p.dark { 0.30 } else { 0.16 })), (0.55, p.success.alpha(0.08)), (1.0, p.success.alpha(0.0))],
                    ),
            )
            .child(
                el()
                    .key("ambient-d")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radial_gradient(
                        [0.82, -0.16],
                        [760.0, 560.0],
                        [(0.0, p.warning.alpha(if p.dark { 0.24 } else { 0.12 })), (0.5, p.warning.alpha(0.05)), (1.0, p.warning.alpha(0.0))],
                    ),
            );
    }
    let mut layers = Vec::new();
    field_menu_overlay(s, &k, scale, &mut layers);
    let mut root = root.child(top).child(body).child(status);
    if let Some(layer) = floating_layer(s, &t, view_w, view_h) {
        root = root.child(layer);
    }
    if s.settings_open {
        // Settings is a centered modal dialog over a scrim (glassy in modern style), not a drawer.
        root = root
            .child(
                el()
                    .key("settings-scrim")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .fill(if sf.modern { liditor_ui::theme::scrim_soft(&p) } else { liditor_ui::theme::scrim(&p) })
                    .on_press(|s: &mut App| s.settings_open = false),
            )
            .child(overlays::settings_panel(s, &t, view_w, view_h));
    }
    root = root.child(shell::path_menu_scrim(s)).child(shell::path_menu_overlay(s, &t));
    root = root.child(shell::menu_scrim(s)).child(shell::menu_overlay(s, &t, insets));
    for layer in layers {
        root = root.child(layer);
    }
    root
}

/// Picks the floating prompt/list overlay for the current state and wraps it in a layer that
/// sits over the editor and above the status bar (the page stays visible behind the scrim).
fn floating_layer(s: &App, t: &rune::tok::Theme, view_w: f32, view_h: f32) -> Option<El> {
    use overlays::*;
    let content = if s.goto.is_some() {
        goto_view(s, t)
    } else if s.ex.is_some() {
        ex_view(s, t)
    } else if s.save_as.is_some() {
        save_as_view(s, t)
    } else if s.fs_prompt.is_some() {
        fs_prompt_view(s, t)
    } else if s.rename_prompt.is_some() {
        rename_prompt_view(s, t)
    } else if s.encoding_prompt.is_some() {
        encoding_view(s, t)
    } else if s.git_discard.is_some() {
        git_discard_view(s, t)
    } else if s.git_prompt {
        git_commit_view(s, t)
    } else if s.key_map_open {
        keymap_view(s, t)
    } else if s.code_actions.is_some() {
        code_actions_view(s, t)
    } else if s.locations.is_some() {
        locations_view(s, t)
    } else if s.peek.is_some() {
        peek_view(s, t)
    } else if s.history.is_some() {
        history_view(s, t)
    } else if s.branches.is_some() {
        branches_view(s, t)
    } else if s.palette.is_some() {
        palette_view(s, t)
    } else if s.search.is_some() {
        search_view(s, t)
    } else {
        return None;
    };
    Some(
        el()
            .key("overlay-layer")
            .absolute(0.0, TOP_H)
            .w(view_w)
            .h((view_h - TOP_H - STATUS_H).max(120.0))
            .child(content),
    )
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

/// A subtle top-down highlight laid over frosted panels so the glass reads as a lit surface.
pub(crate) fn glass_sheen(p: &liditor_ui::theme::Palette, radius: f32) -> El {
    el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .linear_gradient(
            165.0,
            [
                (0.0, rune::oklcha(1.0, 0.0, 0.0, if p.dark { 0.18 } else { 0.32 })),
                (0.40, rune::oklcha(1.0, 0.0, 0.0, if p.dark { 0.05 } else { 0.08 })),
                (1.0, rune::oklcha(1.0, 0.0, 0.0, 0.0)),
            ],
        )
        .a11y_hidden()
}

/// A reusable centered modal card used by the overlay views.
pub(crate) fn modal_card(width: f32, t: &rune::tok::Theme, s: &App) -> El {
    let sf = s.surface_style();
    let p = s.palette_colors();
    let glass = sf.modern && s.glass_on();
    let osg = s.os_glass.get();
    let mut card = col()
        .w(width)
        .gap(8.0)
        .padding(14.0)
        .radius(if sf.modern { sf.radius + 2.0 } else { 10.0 })
        .fill(if glass { p.surface.alpha(if osg { 0.56 } else { 0.66 }) } else if sf.modern { p.surface } else { t.card })
        .border(1.0, if sf.modern { p.text.alpha(if glass { 0.22 } else { 0.10 }) } else { t.card_border })
        .shadow(if glass { 30.0 } else { 16.0 }, if glass { 64.0 } else { 36.0 }, liditor_ui::theme::shadow(&p));
    if sf.modern {
        card = card.continuous_corners();
        if glass {
            card = card.backdrop_blur(sf.blur * 1.55).child(glass_sheen(&p, sf.radius + 2.0));
        }
    }
    card
}

/// Headless preview switch for the OS-backdrop styling (`LIDITOR_PREVIEW_OS_GLASS=1`), used by
/// snapshots on systems without a Windows 11 Desktop Acrylic window.
fn preview_os_glass() -> bool {
    static ONCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ONCE.get_or_init(|| {
        std::env::var("LIDITOR_PREVIEW_OS_GLASS").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
    })
}
