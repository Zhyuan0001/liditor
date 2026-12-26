//! The root view and its layout: top bar, activity rail, tabs, sidebar, editor, overlays and status bar.
//!
//! 中文模块导读（界面渲染总装配车间：顶栏、标签栏、编辑区、侧栏、底栏、浮层、Toast 和毛玻璃背景如何拼成一个窗口）：
//! - 心智模型：**`App` 是数据，本模块的 `view(s: &App, cx: &mut Cx<App>) -> El` 是唯一的「总画图函数」**。它只读 `&App` 状态（或用 `Cell` 记录缩放等视图元信息），拼出一棵 Rune 声明式元素树 `El`；按钮点击时闭包里收到 `&mut App` 再反过来改状态，触发下一帧重新调用 `view`。
//! - 演示讲解快速定位：想看「顶栏六个菜单和标签栏」去 `shell.rs`；「代码编辑框与 Markdown 预览」去 `editor.rs`；「左边文件树 / 源码管理 / 大纲」去 `sidebar.rs`；「命令面板、搜索、设置、重命名等各种弹窗」去 `overlays/` 目录。
//! - 本文件最值得讲的两段：① `view()` 里的**布局计算与浮层层级**（帮助页 > Diff 页 > 主编辑器区，以及最上层的 `floating_layer` 模态浮窗叠放）；② `glass_card` / `glass_sheen` / `background_layers`（Liditor 主打的毛玻璃与 Modern 卡片视觉是怎么用多层半透明色 + backdrop blur + 高光描边叠出来的）。

pub(crate) mod binary;
pub(crate) mod editor;
pub(crate) mod image;
pub(crate) mod overlays;
pub(crate) mod shell;
pub(crate) mod sidebar;
pub(crate) mod table;

use rune::{Cx, El, col, el, row};

use crate::app::App;

/// Window layout constants (logical points at 100% zoom).
pub(crate) const TOP_H: f32 = 32.0;
pub(crate) const TAB_H: f32 = 34.0;
pub(crate) const STATUS_H: f32 = 24.0;
pub(crate) const PROBLEMS_H: f32 = 200.0;

/// The Rune view callback: chrome, the active body view, status bar and floating layers.
/// 整个窗口的根视图函数（挂在 `main.rs` 的 `AppSpec` 上，每次状态变化重绘时由 Rune 调用）：
/// 步骤拆解：① 读取窗口物理尺寸与 `ui_density`（界面密度档位）+ 用户缩放 `zoom` 算出总缩放 `scale` 并 `cx.zoom(scale)`，再同步系统深浅色偏好和当前渲染后端；② 判断系统级毛玻璃背景（Windows Acrylic/Mica 等窗口 backdrop）是否生效；③ 拼顶栏 `top_bar` 与底栏 `status_bar`；④ 主区域互斥分支：帮助面板 `help_open`、内嵌 Diff 视图 `diff_open`、普通工作区三选一；⑤ 根据 Markdown 预览模式 `md_mode`（源码 Source / 纯预览 Preview / 上下对照 Live / 左右分栏 Split）或普通代码分栏选择编辑区布局；⑥ 最后把顶部查找条、状态提示 Toast、命令/菜单浮层和模态浮层作为**绝对定位浮层叠在最上面**。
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
    // The full start page is only the initial welcome buffer of an empty workspace. Once the
    // workspace is in normal use, closing the last tab keeps the explorer and shows a right-pane
    // empty state instead (`editor::empty_editor`).
    let start_page = s.welcome_blank();

    let top = shell::top_bar(s, &t, insets);
    let status = shell::status_bar(s, &t, line, column, selected);

    let body = if s.help_open {
        overlays::help_panel(s, &t)
    } else if s.diff_open {
        overlays::diff_view(s, &k, &t)
    } else {
        let problems_h = if s.problems_open { PROBLEMS_H } else { 0.0 };
        let tabs_h = if start_page { 0.0 } else { TAB_H };
        let chrome = TOP_H + tabs_h + STATUS_H + problems_h;
        let pane_h = (view_h - chrome).max(180.0);
        let sidebar_visible = s.sidebar_open && !start_page;
        let sidebar_w = s.sidebar_w.clamp(160.0, 480.0);
        let resize_w = if sidebar_visible { 5.0 } else { 0.0 };
        // No persistent activity rail: a collapsed sidebar leaves zero left chrome, and the
        // editor column (with its sidebar toggle in the tab row) spans the whole window.
        let editor_origin_x = if sidebar_visible { sidebar_w + resize_w } else { 0.0 };
        let editor_w = (view_w - editor_origin_x).max(80.0);
        let find_w = (editor_w - 20.0).clamp(300.0, 460.0);
        let find_y = 6.0;
        let editor_origin_y = TOP_H + tabs_h;
        let area_h = (view_h - TOP_H - tabs_h - STATUS_H).max(120.0);
        // 光标位置追踪（给补全框和悬停提示找屏幕落点）：向 Rune 查询 key 为 `"editor"` 的文本框当前光标矩形 `r = [x, y, w, h]`，换算回编辑器面板内部的逻辑坐标 `(x, y, 行顶y)`，后面 `lsp_overlay` 就用这个锚点把补全列表贴在光标旁边（光标快碰到屏幕下沿时自动翻到光标上方！）。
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
        let image_mode = s.docs.get(s.active).is_some_and(|d| d.is_image());
        let binary_mode = s.docs.get(s.active).is_some_and(|d| d.binary);
        let table_mode = s.docs.get(s.active).is_some_and(|d| d.is_table()) && s.csv_table;
        let minimap_shown = matches!(md_mode, MarkdownMode::Source)
            && !table_mode
            && !image_mode
            && !binary_mode
            && !start_page
            && s.split.is_none()
            && s.split_extra.is_none()
            && s.config.show_minimap
            && editor_w > 520.0
            && s.docs.get(s.active).is_some_and(|d| d.edit.text.len() <= 512 * 1024);
        let main = if image_mode {
            row().w_full().grow(1.0).child(image::image_preview(s, &t, pane_h, editor_w))
        } else if binary_mode {
            row().w_full().grow(1.0).child(binary::binary_preview(s, &t, pane_h))
        } else if table_mode {
            row().w_full().grow(1.0).child(table::table_preview(s, &k, &t, pane_h, editor_w))
        } else {
        match md_mode {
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
                if start_page {
                    row().w_full().grow(1.0).child(editor::welcome(s, &t, pane_h))
                } else if s.docs.is_empty() {
                    row().w_full().grow(1.0).child(editor::empty_editor(s, &t, pane_h))
                } else if let Some(second) = s.split.filter(|i| *i < s.docs.len() && *i != s.active) {
                    use crate::app::SplitAxis;
                    let frac = s.split_frac.clamp(0.2, 0.8);
                    let third = s.split_extra.filter(|i| *i < s.docs.len() && *i != s.active && *i != second);
                    match s.split_axis {
                        SplitAxis::Right => {
                            let avail_w = (editor_w - 4.0).max(80.0);
                            let second_h = (pane_h - editor::PANE_HEADER_H).max(80.0);
                            if let Some(third) = third {
                                let frac = s.split_frac.clamp(0.3, 0.55);
                                let rest = ((1.0 - frac) * 0.5).max(0.1);
                                row()
                                    .w_full()
                                    .grow(1.0)
                                    .child(col().grow(frac).shrink().min_w(0.0).child(editor::editor_doc(s, s.active, &k, &t, pane_h, None)))
                                    .child(editor::split_divider_named(s, &t, SplitAxis::Right, avail_w, "split-divider"))
                                    .child(
                                        col()
                                            .grow(rest)
                                            .shrink()
                                            .min_w(0.0)
                                            .child(editor::pane_header_slot(s, second, &t, 1))
                                            .child(editor::editor_doc(s, second, &k, &t, second_h, None)),
                                    )
                                    .child(editor::split_divider_named(s, &t, SplitAxis::Right, avail_w, "split-divider-2"))
                                    .child(
                                        col()
                                            .grow(rest)
                                            .shrink()
                                            .min_w(0.0)
                                            .child(editor::pane_header_slot(s, third, &t, 2))
                                            .child(editor::editor_doc(s, third, &k, &t, second_h, None)),
                                    )
                            } else {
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
                                            .child(editor::pane_header_slot(s, second, &t, 1))
                                            .child(editor::editor_doc(s, second, &k, &t, second_h, None)),
                                    )
                            }
                        }
                        SplitAxis::Down => {
                            let usable = (pane_h - 4.0 - editor::PANE_HEADER_H).max(140.0);
                            if let Some(third) = third {
                                let each = ((pane_h - 8.0 - 2.0 * editor::PANE_HEADER_H) / 3.0).max(60.0);
                                let top_h = (pane_h - 8.0 - 2.0 * editor::PANE_HEADER_H - 2.0 * each).max(60.0);
                                col()
                                    .w_full()
                                    .grow(1.0)
                                    .child(col().w_full().h(top_h).shrink().child(editor::editor_doc(s, s.active, &k, &t, top_h, None)))
                                    .child(editor::split_divider_named(s, &t, SplitAxis::Down, usable, "split-divider"))
                                    .child(
                                        col()
                                            .w_full()
                                            .h(each + editor::PANE_HEADER_H)
                                            .shrink()
                                            .child(editor::pane_header_slot(s, second, &t, 1))
                                            .child(editor::editor_doc(s, second, &k, &t, each, None)),
                                    )
                                    .child(editor::split_divider_named(s, &t, SplitAxis::Down, usable, "split-divider-2"))
                                    .child(
                                        col()
                                            .w_full()
                                            .h(each + editor::PANE_HEADER_H)
                                            .shrink()
                                            .child(editor::pane_header_slot(s, third, &t, 2))
                                            .child(editor::editor_doc(s, third, &k, &t, each, None)),
                                    )
                            } else {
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
                                            .child(editor::pane_header_slot(s, second, &t, 1))
                                            .child(editor::editor_doc(s, second, &k, &t, bot_h, None)),
                                    )
                            }
                        }
                    }
                } else {
                    let ed = editor::editor_doc(s, s.active, &k, &t, pane_h, None);
                    if minimap_shown {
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
        }
        };

        let editor_col = col()
            .w_full()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .fill(if sf.modern && s.glass_on() { p.bg.alpha(s.editor_glass_alpha()) } else if sf.modern { p.bg } else { t.bg })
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
            .child(if !start_page && !table_mode && !image_mode && !binary_mode && s.split.is_none() && s.split_extra.is_none() && matches!(md_mode, MarkdownMode::Source) {
                let width = (editor_w - if minimap_shown { 74.0 } else { 0.0 }).max(120.0);
                editor::sticky_scroll(s, &t, width)
            } else {
                col().w(0.0).h(0.0)
            })
            .child(if minimap_shown {
                editor::minimap_preview(s, &t, pane_h, editor_w)
            } else {
                col().w(0.0).h(0.0)
            })
            .child(editor::lsp_overlay(s, &t, caret_anchor, editor_w, area_h))
            .child(if s.problems_open { overlays::problems_panel(s, &t) } else { col().w_full().h(0.0) })
            .child({
                let mut find_slot = el()
                    .key("find-overlay")
                    .transition(rune::Transition::none())
                    .instant_changes()
                    .instant_entrances();
                find_slot = if s.find.is_some() {
                    find_slot.pin(None, Some(find_y), Some(10.0), None).w(find_w).child(overlays::find_bar(s, &t))
                } else {
                    find_slot.w(0.0).h(0.0)
                };
                find_slot
            });

        let mut body_row = row().w_full().grow(1.0).h_full().instant_changes();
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
                    .transition(rune::Transition::none())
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
        // Tabs belong to the editor column (VSCode/Winc layout), not across the sidebar. A stable
        // key + instant changes keep the column's identity when the sidebar toggles: it lands at
        // its new width at once instead of the old unkeyed column fading out at the old offset.
        let main_col = col()
            .key("main-col")
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .instant_changes()
            .child(if start_page { el().w(0.0).h(0.0) } else { shell::tab_bar(s, &t) })
            .child(editor_col);
        body_row = body_row.child(main_col);
        body_row
    };

    let sf = s.surface_style();
    let p = s.palette_colors();
    let osg = s.os_glass.get();
    // With the OS backdrop active the root stays nearly transparent so the blurred desktop/windows
    // show through the app; otherwise the theme background sits under the chosen background layers.
    let mut root = col().w_full().h_full().fill(if osg && sf.modern && s.glass_on() { p.bg.alpha(0.10) } else { t.bg });
    if sf.modern && s.glass_on() {
        for layer in background_layers(s, &p, osg) {
            root = root.child(layer);
        }
    }
    let mut layers = Vec::new();
    field_menu_overlay(s, &k, scale, &mut layers);
    tree_menu_overlay(s, &k, scale, &mut layers);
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
                    .transition(rune::Transition::none())
                    .instant_entrances()
                    .on_press(|s: &mut App| s.settings_open = false),
            )
            .child(overlays::settings_panel(s, &t, view_w, view_h));
    }
    root = root.child(shell::path_menu_scrim(s)).child(shell::path_menu_overlay(s, &t));
    root = root.child(shell::menu_scrim(s)).child(shell::menu_overlay(s, &t, insets));
    for layer in layers {
        root = root.child(layer);
    }
    // Transient notes float above everything as a bottom-center glass pill toast.
    if !s.note.is_empty() {
        root = root.child(note_toast(s, &t, &p, view_w));
    }
    root
}

/// A floating, auto-dismissing notice pill (snackbar) above the status bar, used for save,
/// formatting, LSP, settings and "about" feedback instead of writing text into the status bar.
/// 把 `s.note` 渲染成屏幕底部居中悬浮的胶囊状临时通知（Toast）：Modern 毛玻璃开启时带背景模糊与高光线框；点击这条 Toast 会直接 `s.note.clear()` 立即关掉，不用等 3.5 秒自动消失。`role("status")` 与 `label` 是无障碍（Accessibility）标注，方便屏幕阅读器朗读提示。
fn note_toast(s: &App, t: &rune::tok::Theme, p: &liditor_ui::theme::Palette, view_w: f32) -> El {
    let max_w = (view_w - 48.0).clamp(220.0, 620.0);
    let radius = 18.0;
    let sf = s.surface_style();
    let mut pill = row()
        .key("note-toast")
        .role("status")
        .label(&s.note)
        .h(36.0)
        .max_w(max_w)
        .items_center()
        .gap(9.0)
        .pl(13.0)
        .pr(16.0)
        .radius(radius)
        .fill(if sf.modern { p.surface.alpha(0.94) } else { t.card })
        .border(1.0, if sf.modern { p.text.alpha(0.12) } else { t.card_border })
        .shadow(12.0, 32.0, liditor_ui::theme::shadow(p))
        .transition(rune::Transition::none())
        .instant_entrances()
        .child(el().size(7.0, 7.0).radius(3.5).fill(p.accent).shrink())
        .child(rune::text(&s.note).font(rune::tok::type_::SECTION).color(t.text).truncate().shrink().min_w(0.0))
        .help(s.note.clone())
        .on_press(|s: &mut App| s.note.clear());
    if sf.modern {
        pill = pill.continuous_corners();
        if s.glass_on() {
            let k = s.glass_highlight_k();
            let white = |a: f32| rune::oklcha(1.0, 0.0, 0.0, a.clamp(0.0, 0.85));
            pill = pill
                .backdrop_blur(s.glass_sigma(1.15))
                .border_gradient(1.0, white((0.32 + 0.22 * k).clamp(0.0, 0.7)), white(0.08))
                .child(glass_sheen(s, p, radius));
        }
    }
    row()
        .key("note-toast-layer")
        .pin(Some(0.0), None, Some(0.0), Some(STATUS_H + 14.0))
        .w_full()
        .justify_center()
        .transition(rune::Transition::none())
        .instant_entrances()
        .child(pill)
}

/// Picks the floating prompt/list overlay for the current state and wraps it in a layer that
/// sits over the editor and above the status bar (the page stays visible behind the scrim).
/// 模态浮层的「唯一占位路由表」：按优先级从高到低检查当前有哪些弹窗开着，**同一时刻只取第一个匹配的浮层显示**（避免多个输入弹窗叠在一起抢键盘焦点）。
/// 这个优先级顺序就是「弹窗模态层级」：跳行/Ex/另存为/文件树输入/重命名/编码/危险确认等**必须用户立即回答的小输入框**排在最前；代码操作、位置列表、Peek 预览、历史、分支选择居中；最下面是命令面板、替换预览和全局搜索面板。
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
    } else if s.about_open {
        about_view(s, t)
    // 从这一支起是「选择型列表弹窗」（代码操作、跳转位置列表、内联预览等），用户可以用方向键选择、Enter 确认、Esc 关闭，也可点击外部遮罩直接关闭。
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
    } else if s.replace_preview.is_some() {
        replace_preview_view(s, t)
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
            // The layer is the backdrop root for the glass card inside it: a default 0.3 s enter
            // fade would make the palette/prompt semi-transparent without blur while it fades and
            // re-blur the whole card every frame. Show floating layers whole on mount instead.
            .transition(rune::Transition::none())
            .instant_entrances()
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

/// In-window context menu for an explorer row (right click): open, new file/folder, rename,
/// delete, reveal, copy path and refresh.
fn tree_menu_overlay(s: &App, k: &rune_kit::Kit, scale: f32, layer: &mut Vec<El>) {
    let Some(m) = &s.tree_menu else { return };
    let (x, y) = (m.x / scale.max(0.1), m.y / scale.max(0.1));
    let path = m.path.clone();
    let is_dir = m.is_dir;
    let mut menu = rune_kit::Menu::new("tree-menu")
        .label(s.t("tree.menu_label"))
        .at(x, y)
        .open(true)
        .on_close(|s: &mut App| s.tree_menu = None);
    let mk = |id: &'static str, label: String| rune_kit::MenuItem::new(label).key(format!("tree-ctx-{id}"));
    if is_dir {
        let dir = path.clone();
        menu = menu.item(mk("new-file", s.t("sidebar.new_file").to_string()).on_select_tx(move |s: &mut App, tx: &mut rune::Tx| {
            s.tree_menu = None;
            s.open_fs_prompt(crate::files::FsKind::NewFile, dir.clone(), "untitled.md", tx);
        }));
        let dir = path.clone();
        menu = menu.item(mk("new-folder", s.t("sidebar.new_folder").to_string()).on_select_tx(move |s: &mut App, tx: &mut rune::Tx| {
            s.tree_menu = None;
            s.open_fs_prompt(crate::files::FsKind::NewDir, dir.clone(), "new-folder", tx);
        }));
        menu = menu.separator();
    } else {
        let p = path.clone();
        menu = menu.item(mk("open", s.t("tree.open").to_string()).on_select_tx(move |s: &mut App, _tx: &mut rune::Tx| {
            s.tree_menu = None;
            s.open(&p);
            s.pin_active();
        }));
        let p = path.clone();
        menu = menu.item(mk("reveal", s.t("tree.reveal").to_string()).on_select_tx(move |s: &mut App, _tx: &mut rune::Tx| {
            s.tree_menu = None;
            s.reveal_in_explorer(&p);
        }));
        menu = menu.separator();
    }
    let p = path.clone();
    menu = menu.item(mk("rename", s.t("sidebar.rename").to_string()).on_select_tx(move |s: &mut App, tx: &mut rune::Tx| {
        s.tree_menu = None;
        let name = crate::files::name_of(&p);
        s.open_fs_prompt(crate::files::FsKind::Rename, p.clone(), &name, tx);
    }));
    let p = path.clone();
    menu = menu.item(mk("delete", s.t("sidebar.delete").to_string()).on_select_tx(move |s: &mut App, tx: &mut rune::Tx| {
        s.tree_menu = None;
        s.open_fs_prompt(crate::files::FsKind::Delete, p.clone(), "", tx);
    }));
    menu = menu.separator();
    let full2 = path.to_string_lossy().to_string();
    menu = menu.item(mk("copy-path", s.t("tree.copy_path").to_string()).on_select_tx(move |s: &mut App, tx: &mut rune::Tx| {
        s.tree_menu = None;
        tx.copy(full2.clone());
        s.note = format!("{}: {}", s.t("tree.copy_path"), full2);
    }));
    if is_dir {
        menu = menu.item(mk("refresh", s.t("sidebar.refresh").to_string()).on_select_tx(|s: &mut App, _tx: &mut rune::Tx| {
            s.tree_menu = None;
            s.refresh_files();
            s.note = s.t("tree.refreshed").to_string();
        }));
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

/// The liquid-glass lighting layer laid over a frosted panel: a top-left specular bloom, a
/// diagonal sheen band, a soft accent caustic along the bottom edge and a crisp top rim. Its
/// strength is driven by `glass_highlight` so the settings slider tunes every menu and dialog.
pub(crate) fn glass_sheen(s: &App, p: &liditor_ui::theme::Palette, radius: f32) -> El {
    // Light themes are already bright: keep the gloss restrained so text contrast never drops.
    let k = s.glass_highlight_k() * if p.dark { 1.0 } else { 0.72 };
    if k <= 0.02 {
        return el().w(0.0).h(0.0);
    }
    let white = |a: f32| rune::oklcha(1.0, 0.0, 0.0, a.clamp(0.0, 0.9));
    let bloom = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .radial_gradient(
            [0.14, -0.08],
            [380.0, 210.0],
            [
                (0.0, white(0.30 * k)),
                (0.32, white(0.09 * k)),
                (0.68, white(0.02 * k)),
                (1.0, white(0.0)),
            ],
        );
    let streak = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .linear_gradient(
            2.35,
            [
                (0.0, white(0.20 * k)),
                (0.15, white(0.06 * k)),
                (0.34, white(0.0)),
                (0.72, white(0.0)),
                (0.90, white(0.055 * k)),
                (1.0, white(0.02 * k)),
            ],
        );
    // Liquid-glass "wave" caustics: several soft angular light bands sweeping around an
    // off-centre focus, reading as fluid refraction across the panel instead of a flat gloss.
    let waves = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .conic_gradient(
            [0.42, 0.28],
            0.65,
            [
                (0.0, white(0.0)),
                (0.07, white(0.10 * k)),
                (0.17, white(0.015 * k)),
                (0.30, white(0.0)),
                (0.45, white(0.06 * k)),
                (0.57, white(0.0)),
                (0.71, white(0.075 * k)),
                (0.83, white(0.0)),
                (0.93, white(0.035 * k)),
                (1.0, white(0.0)),
            ],
        );
    let caustic = el()
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(56.0)
        .radius(radius)
        .linear_gradient(0.0, [(0.0, p.accent.alpha((if p.dark { 0.16 } else { 0.10 }) * k)), (1.0, p.accent.alpha(0.0))]);
    col()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .a11y_hidden()
        .child(bloom)
        .child(streak)
        .child(waves)
        .child(caustic)
}

/// Dress a rounded floating surface (menu, dialog, card, popover) as liquid glass when glass is
/// on: backdrop blur, tinted fill, top-lit border gradient, inner highlight/depth and a soft
/// accent halo. Without glass it falls back to the opaque modern/classic surface.
#[allow(clippy::too_many_arguments)]
/// Liditor Modern 风格视觉的核心「配方函数」：把一个普通的布局容器 `el` 包装成一张有质感的毛玻璃卡片。
/// 三种外观分支：① Modern + 毛玻璃开启：使用半透明底色 `glass_fill_alpha` + `.backdrop_blur()` 背景高斯模糊 + 上亮下暗渐变边框 `border_gradient`（模拟玻璃顶缘反光）+ 两条内阴影 `box_shadow(inset: true)`（顶部内高光、底部内暗部，做出玻璃厚度感）+ 双层外投影 + 连续曲率圆角 `continuous_corners` + 表面流光 `glass_sheen`；② Modern 无毛玻璃（如软件渲染降级时）：实色填充 + 细边框 + 阴影；③ Classic 经典风格：纯色卡片边框。
/// 答辩一句话总结：毛玻璃不是靠一张静态贴图，而是用「背景模糊 + 半透明色调 + 渐变高光描边 + 内外双层阴影」四层材质参数实时组合出来的。
pub(crate) fn glass_card(
    mut el: El,
    s: &App,
    p: &liditor_ui::theme::Palette,
    radius: f32,
    base: rune::Color,
    alpha: f32,
    sigma_factor: f32,
    shadow_y: f32,
    shadow_blur: f32,
    fallback: rune::Color,
    fallback_border: rune::Color,
) -> El {
    let sf = s.surface_style();
    if sf.modern && s.glass_on() {
        let k = s.glass_highlight_k();
        let white = |a: f32| rune::oklcha(1.0, 0.0, 0.0, a.clamp(0.0, 0.85));
        let black = |a: f32| rune::oklcha(0.0, 0.0, 0.0, a.clamp(0.0, 0.85));
        let top_rim = (0.34 + 0.24 * k).clamp(0.0, 0.72);
        el = el
            .fill(base.alpha(s.glass_fill_alpha(alpha)))
            .backdrop_blur(s.glass_sigma(sigma_factor))
            .border_gradient(1.0, white(top_rim), white(0.07))
            .outline(1.0, -1.0, white(0.07 * k))
            .box_shadow(rune::Shadow { x: 0.0, y: 1.0, blur: 1.5, spread: 0.0, color: white(0.30 * k), inset: true })
            .box_shadow(rune::Shadow { x: 0.0, y: -2.0, blur: 6.0, spread: 0.0, color: black(0.14), inset: true })
            .shadow(shadow_y, shadow_blur, liditor_ui::theme::shadow(p))
            .shadow(shadow_y * 1.25, shadow_blur * 1.7, p.accent.alpha((if p.dark { 0.12 } else { 0.07 }) * k))
            .continuous_corners()
            .child(glass_sheen(s, p, radius));
    } else if sf.modern {
        el = el
            .fill(base)
            .border(1.0, p.text.alpha(0.10))
            .shadow(shadow_y, shadow_blur, liditor_ui::theme::shadow(p))
            .continuous_corners();
    } else {
        el = el.fill(fallback).border(1.0, fallback_border).shadow(shadow_y, shadow_blur, liditor_ui::theme::shadow(p));
    }
    // Panels are glass over a backdrop: fading their own opacity would hide the blur (Rune draws
    // a fading ancestor as one layer, so `backdrop_blur` only sees what that layer drew) and
    // re-blur the whole card every frame of the fade. Mount/remove overlays whole instead.
    el.transition(rune::Transition::none()).instant_entrances()
}

/// High-resolution Liditor brand mark in a soft rounded tile: 512px embedded art downscaled
/// crisply, with a translucent accent ring and gentle shadow for empty states and About.
/// 高分辨率 Liditor 品牌图标（512px 内嵌图 + 半透明强调环 + 柔和阴影），用于空白编辑区、设置与关于面板。
pub(crate) fn brand_mark(size: f32, s: &App) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let radius = if sf.modern { size * 0.27 } else { size * 0.16 };
    let inner = (size * 0.78).max(12.0);
    let mut tile = el()
        .a11y_hidden()
        .size(size, size)
        .radius(radius)
        .center()
        .fill(p.accent.alpha(if p.dark { 0.10 } else { 0.07 }))
        .border(1.0, p.accent.alpha(0.18))
        .shadow(8.0, 22.0, liditor_ui::theme::shadow(&p))
        .motion(rune::Spring::NONE)
        .child(el().size(inner, inner).radius(inner * 0.22).pixels(&crate::brand::logo()));
    if sf.modern {
        tile = tile.continuous_corners();
    }
    tile
}

/// A reusable centered modal card used by the overlay views.
/// 弹窗专用卡片构造器：内部调用 `glass_card` 并给定统一宽度、14 像素内边距、8 像素垂直间距和稍大的模糊系数（`1.55` 倍模糊让弹窗背后的代码虚得更明显、前景更聚焦）。
pub(crate) fn modal_card(width: f32, t: &rune::tok::Theme, s: &App) -> El {
    let sf = s.surface_style();
    let p = s.palette_colors();
    let radius = if sf.modern { sf.radius + 2.0 } else { 10.0 };
    let card = col().w(width).gap(8.0).padding(14.0).radius(radius);
    glass_card(card, s, &p, radius, p.surface, 0.72, 1.55, if sf.modern && s.glass_on() { 30.0 } else { 16.0 }, if sf.modern && s.glass_on() { 64.0 } else { 36.0 }, t.card, t.card_border)
}

/// Background layers behind the glass panels: colour-preset blobs (aurora / sunset / ocean), the
/// user wallpaper (`background = "image"`) or nothing (`solid`), plus an optional dim veil.
/// 绘制窗口最底层的背景图层（毛玻璃质感的效果底色）：支持纯色 `Solid`（返回空，直接用主题底色）、自定义壁纸 `BackgroundStyle::Image`（铺满 `pixels_fit(..., Fill)` 并叠一层可调透明度的暗色遮罩 `background_dim` 保证代码可读性）以及几种渐变氛围色背景（按 `glass_ambient` 参数调节环境光强度）。
fn background_layers(s: &App, p: &liditor_ui::theme::Palette, osg: bool) -> Vec<El> {
    use liditor_core::config::BackgroundStyle;
    let dim = s.config.background_dim.clamp(0.0, 0.85);
    let ambient = s.config.glass_ambient.clamp(0.0, 1.5);
    let mut out = Vec::new();
    match s.config.background {
        BackgroundStyle::Solid => return out,
        BackgroundStyle::Image => {
            // 自定义壁纸层：图片以 `Fill` 模式铺满窗口（等比放大填满、多余裁掉），上面盖一层主题背景色半透明遮罩，避免壁纸太花导致代码看不清。
            if let Some((_, img)) = &s.bg_image {
                out.push(
                    el()
                        .key("bg-image")
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
                );
                if dim > 0.005 {
                    out.push(el().key("bg-dim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(p.bg.alpha(dim)));
                }
            }
            return out;
        }
        style => {
            let hexc = |h: &str| rune::color::hex(h).unwrap_or(p.accent);
            // (colour, centre, radius, peak alpha) for both themes.
            let blobs: [((rune::Color, [f32; 2], [f32; 2], f32), (rune::Color, [f32; 2], [f32; 2], f32)); 4] = match style {
                BackgroundStyle::Sunset => [
                    ((hexc("#FF7A45"), [0.06, -0.10], [980.0, 760.0], 0.62), (hexc("#FF944D"), [0.06, -0.10], [980.0, 760.0], 0.44)),
                    ((hexc("#FF3D81"), [0.98, 1.05], [940.0, 740.0], 0.55), (hexc("#FF5C93"), [0.98, 1.05], [940.0, 740.0], 0.36)),
                    ((hexc("#8B5CF6"), [0.45, 1.22], [860.0, 640.0], 0.42), (hexc("#9B7BFA"), [0.45, 1.22], [860.0, 640.0], 0.26)),
                    ((hexc("#FFC145"), [0.82, -0.16], [720.0, 540.0], 0.34), (hexc("#FFD36B"), [0.82, -0.16], [720.0, 540.0], 0.20)),
                ],
                BackgroundStyle::Ocean => [
                    ((hexc("#22D3EE"), [0.08, -0.10], [1020.0, 780.0], 0.58), (hexc("#67E8F9"), [0.08, -0.10], [1020.0, 780.0], 0.40)),
                    ((hexc("#2563EB"), [0.98, 1.06], [960.0, 760.0], 0.56), (hexc("#60A5FA"), [0.98, 1.06], [960.0, 760.0], 0.36)),
                    ((hexc("#14B8A6"), [0.42, 1.20], [880.0, 640.0], 0.38), (hexc("#5EEAD4"), [0.42, 1.20], [880.0, 640.0], 0.24)),
                    ((hexc("#6366F1"), [0.84, -0.16], [760.0, 560.0], 0.34), (hexc("#818CF8"), [0.84, -0.16], [760.0, 560.0], 0.22)),
                ],
                _ => [
                    ((p.accent, [0.08, -0.12], [1050.0, 800.0], 0.60), (p.accent, [0.08, -0.12], [1050.0, 800.0], 0.40)),
                    ((p.control, [0.98, 1.08], [980.0, 760.0], 0.52), (p.control, [0.98, 1.08], [980.0, 760.0], 0.30)),
                    ((p.success, [0.40, 1.20], [880.0, 640.0], 0.32), (p.success, [0.40, 1.20], [880.0, 640.0], 0.16)),
                    ((p.warning, [0.82, -0.16], [760.0, 560.0], 0.26), (p.warning, [0.82, -0.16], [760.0, 560.0], 0.12)),
                ],
            };
            // While the OS backdrop already supplies blurred desktop colours, keep the in-app
            // blobs faint by default so the real desktop shows through; a custom image still wins.
            let gain = if osg { ambient * 0.22 } else { ambient };
            if gain > 0.005 {
                for (i, pair) in blobs.into_iter().enumerate() {
                    let (color, center, radius, peak) = if p.dark { pair.0 } else { pair.1 };
                    let top = (peak * gain).clamp(0.0, 0.92);
                    out.push(
                        el()
                            .key(format!("bg-blob-{i}"))
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .radial_gradient(
                                center,
                                radius,
                                [(0.0, color.alpha(top)), (0.48, color.alpha(top * 0.34)), (1.0, color.alpha(0.0))],
                            ),
                    );
                }
            }
            // A subtle diagonal light wash so even faint backgrounds read as a lit glass backing.
            if gain > 0.005 {
                out.push(
                    el()
                        .key("bg-wash")
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .linear_gradient(
                            0.8,
                            [
                                (0.0, p.accent.alpha((0.10 * gain).clamp(0.0, 0.3))),
                                (0.45, p.accent.alpha(0.0)),
                                (1.0, p.control.alpha((0.08 * gain).clamp(0.0, 0.25))),
                            ],
                        ),
                );
            }
            if dim > 0.005 {
                out.push(el().key("bg-dim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(p.bg.alpha(dim)));
            }
            out
        }
    }
}

/// Headless preview switch for the OS-backdrop styling (`LIDITOR_PREVIEW_OS_GLASS=1`), used by
/// snapshots on systems without a Windows 11 Desktop Acrylic window.
fn preview_os_glass() -> bool {
    static ONCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ONCE.get_or_init(|| {
        std::env::var("LIDITOR_PREVIEW_OS_GLASS").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
    })
}
