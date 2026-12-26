//! Top bar, tabs, status bar and the dropdown menus.
//!
//! 中文模块导读（窗口「外壳」视图：顶部品牌与菜单栏 `top_bar`、标签栏 `tab_bar` 与单个标签 `tab`、底部状态栏 `status_bar`、下拉菜单及其背景点击遮罩 `menu_overlay`/`menu_scrim`）：
//! - 顶栏集成了自绘窗口标题栏（`TOP_H` 高度）：左边品牌 Logo 与六个主菜单按钮，中间空白处可作为窗口拖拽区（并兼容系统窗口按钮 `insets`），右边放窗口操作按钮。
//! - 底部状态栏从左到右：错误/警告计数（点击切换 Problems 面板）、Git 分支（点击弹分支切换列表）、完整文件路径按钮（点击弹路径操作菜单：复制路径、在文件夹中显示、以终端打开所在目录等）；右侧：Vim 模式指示、外部冲突处理按钮（重载磁盘/覆盖磁盘）、行列号、缩进空格数、编码（点击重选编码打开）、换行符 LF/CRLF（点击切换）、语言与自动保存指示等。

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
const TOP_PAD_L: f32 = 8.0;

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
    let mut x = TOP_PAD_L + leading + BRAND_W + MENU_GAP;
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
        .child(rune::icon(glyph, 15.0).color(if active { p.accent } else { t.text_secondary }))
        .help(label.to_string());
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
            let hovered_here = s.menu_hover == Some(menu);
            s.menu_hover = None;
            if !(hovered_here && s.menu == Some(menu)) {
                s.menu = if s.menu == Some(menu) { None } else { Some(menu) };
            }
            s.settings_open = false;
        })
        .on_hover(move |s: &mut App| {
            // Once a menu is open, sliding along the bar switches menus without a click.
            if s.menu.is_some() && s.menu != Some(menu) {
                s.menu = Some(menu);
                s.menu_hover = Some(menu);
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
    let settings_btn = ghost_icon_button("settings-toggle", s.t("top.settings"), &liditor_ui::icons::SETTINGS, s.settings_open, &p, t, &sf)
        .help(format!("{} (Ctrl+,)", s.t("top.settings")))
        .on_press(|s: &mut App| {
            let opening = !s.settings_open;
            s.settings_open = opening;
            s.menu = None;
            s.help_open = false;
            s.path_menu = false;
            if opening {
                s.request_focus("settings-search");
            }
        });
    let left = row().items_center().gap(2.0).child(menu_row);

    let mut bar = row()
        .w_full()
        .h(TOP_H)
        .items_center()
        .justify_between()
        .pl(TOP_PAD_L + insets.leading)
        .pr(8.0 + insets.trailing)
        .window_drag();
    bar = if sf.modern && s.glass_on() {
        bar.fill(p.bg.alpha(s.glass_fill_alpha(0.42))).backdrop_blur(s.glass_sigma(1.35)).border_sides([0.0, 1.0, 1.0, 1.0], p.text.alpha(0.16))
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
        .help(label.to_string())
        .on_press(f)
}

/// 渲染标签栏里的第 `i` 个标签页：
/// 细节交互都在这段：① 左侧小圆点（脏文件显示主题强调色，干净时透明度设为 0 占位不跳动）与文件图标 `file_badge`；② **预览标签文字显示斜体**（`d.preview` → `.italic()`，对应单击预览未固定的文件）；③ 标签顶部 2px 高亮色条表示当前激活标签；④ 点击标签 `activate(i)`，若点的是预览标签顺带 `pin_active()` 把它钉住转正式标签；**双击标签关闭**（与单击区分靠 Rune 的双击判定），右侧 `×` 调 `s.close(i)` 走未保存两段确认；⑤ 拖拽 `on_drag` 按下阶段先激活并固定当前标签，拖动阶段配合 `move_tab` 实现拖拽重排顺序。
fn tab(s: &App, i: usize, t: &tok::Theme) -> El {
    let d = &s.docs[i];
    let on = i == s.active;
    let p = s.palette_colors();
    let sf = s.surface_style();
    let active_fill = if sf.modern && s.glass_on() { p.bg.alpha(s.glass_fill_alpha(0.68)) } else { p.bg };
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
        .size(18.0, 18.0)
        .radius(4.0)
        .center()
        .fill(p.text.alpha(0.0))
        .hover_fill(p.text.alpha(0.14))
        .motion(rune::Spring::NONE)
        .child(rune::icon(&rune_kit::glyphs::CLOSE, 11.0).color(t.text_secondary))
        .help(s.t("tabs.close").to_string())
        .on_press(move |s: &mut App| s.close(i));
    // Flush VS Code-style tabs: full tab-bar height, no rounded capsule or left gap, active tab
    // fills with the editor background and shows a 2pt accent strip along its top edge.
    let mut row_el = row()
        .h(TAB_H)
        .items_center()
        .gap(6.0)
        .pl(10.0)
        .pr(6.0)
        .fill(if on { active_fill } else { p.text.alpha(0.0) })
        .hover_fill(if on { active_fill } else { p.text.alpha(0.06) })
        .border_sides([0.0, 0.0, 1.0, 0.0], if on { active_fill } else { p.text.alpha(0.05) })
        .motion(rune::Spring::NONE)
        .child(dot);
    if on {
        row_el = row_el.child(el().pin(Some(0.0), Some(0.0), Some(0.0), None).h(2.0).fill(p.accent));
    }
    if let Some(b) = s.config.file_icons.then(|| crate::views::sidebar::file_badge(&d.name, &p, &sf)) {
        row_el = row_el.child(b);
    }
    // Preview tabs are italic (and replaced by the next single click); pinned/edited tabs upright.
    // 斜体预览标签的视觉标识：和 VS Code 一致，单击文件树打开的临时预览标签用斜体字提示「这个标签可以被下一次单击复用」。
    let title_font = if d.preview { type_::LABEL.italic() } else { type_::LABEL };
    row_el = row_el.child(text(&d.name).font(title_font).color(if on { t.text } else { t.text_secondary }));
    row_el = row_el.child(close);

    col()
        .key(format!("tab-{i}"))
        .role("tab")
        .label(&d.name)
        .h(TAB_H)
        .shrink()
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

/// The editor column's tab strip: flush tabs on the left, Markdown view buttons (for Markdown
/// buffers), split / new-tab actions on the right.
/// 标签栏整体容器：左边是侧栏开关按钮与所有标签 `tab(s, i, ...)` 横向排列；右边是新建标签按钮（+）、向右/向下分栏按钮，以及仅当当前是 Markdown 文件时才出现的预览模式切换图标组（源码/纯预览/上下分屏/左右分屏）。
pub(crate) fn tab_bar(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut tabs = row().items_center().gap(0.0).grow(1.0).shrink().min_w(0.0);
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
        .help(format!("{} (Ctrl+N)", s.t("tabs.new")))
        .on_press(|s: &mut App| {
            s.new_doc();
        });
    let mut actions = row().items_center().gap(2.0);
    if s.docs.get(s.active).is_some_and(|d| d.is_markdown()) {
        actions = actions
            .child(crate::views::editor::md_view_icons(s, t))
            .child(el().w(1.0).h(18.0).fill(p.text.alpha(0.08)));
    } else if s.docs.get(s.active).is_some_and(|d| d.is_table()) {
        actions = actions
            .child(crate::views::editor::table_view_icons(s, t))
            .child(el().w(1.0).h(18.0).fill(p.text.alpha(0.08)));
    }
    actions = actions.child(new_tab).child(split_right).child(split_down);
    // Sidebar expand/collapse lives in the tab row (Winc layout): when the sidebar is closed no
    // chrome remains on the left, and this button stays put to bring it back.
    let sidebar_label = s.t(if s.sidebar_open { "sidebar.collapse" } else { "sidebar.expand" });
    let sidebar_tip = s.t(if s.sidebar_open { "sidebar.collapse_tip" } else { "sidebar.expand_tip" });
    let sidebar_toggle = el()
        .key("sidebar-toggle")
        .role("button")
        .label(sidebar_label)
        .size(26.0, 26.0)
        .radius(if sf.modern { sf.radius_xs } else { 4.0 })
        .center()
        .fill(if s.sidebar_open { p.text.alpha(0.08) } else { p.text.alpha(0.0) })
        .hover_fill(p.text.alpha(0.13))
        .motion(rune::Spring::NONE)
        .child(rune::icon(&liditor_ui::icons::SIDEBAR, 15.0).color(if s.sidebar_open { p.accent } else { t.text_secondary }))
        .help(sidebar_tip.to_string())
        .on_press(|s: &mut App| s.sidebar_open = !s.sidebar_open);
    let mut bar = row().key("tab-bar").w_full().h(TAB_H).items_center().gap(3.0).pl(4.0).pr(6.0)
        .child(sidebar_toggle)
        .child(el().w(1.0).h(18.0).fill(p.text.alpha(0.06)));
    bar = if sf.modern && s.glass_on() {
        bar.fill(p.tab_bar.alpha(s.glass_fill_alpha(0.42))).backdrop_blur(s.glass_sigma(1.35)).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.12))
    } else if sf.modern {
        bar.fill(p.tab_bar).border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.06))
    } else {
        bar.fill(p.tab_bar)
    };
    bar.child(tabs).child(actions)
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

/// A status-bar chip with a reserved width, so its value changing (language, encoding, line
/// length) never shifts its neighbours around.
fn status_slot(key: &str, label: &str, color: rune::Color, t: &tok::Theme, width: f32, f: fn(&mut App)) -> El {
    el()
        .key(key)
        .role("button")
        .label(label)
        .w(width)
        .h(18.0)
        .px(4.0)
        .radius(4.0)
        .items_center()
        .justify_end()
        .fill(t.control_off.alpha(0.0))
        .hover_fill(t.control_off)
        .motion(rune::Spring::NONE)
        .child(text(label).font(type_::SECTION).color(color).truncate())
        .on_press(move |s: &mut App| f(s))
}

/// Breadcrumb-style path of the active buffer: workspace › folders › file › symbol trail.
pub(crate) fn path_display(s: &App) -> String {
    let Some(d) = s.docs.get(s.active) else {
        return s.t("status.no_file").to_string();
    };
    let mut crumbs: Vec<String> = Vec::new();
    if let Some(path) = d.path.as_ref() {
        let ws = s.root.file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty()).unwrap_or("workspace");
        crumbs.push(ws.to_string());
        let rel = crate::files::pretty(path, &s.root);
        for part in rel.split('/').filter(|x| !x.is_empty()) {
            crumbs.push(part.to_string());
        }
    } else {
        crumbs.push(d.name.clone());
    }
    crumbs.extend(s.symbol_trail());
    crumbs.join(" › ")
}

/// 底部状态栏渲染：左侧放错误警告计数（点击开关底部 Problems 面板）、Git 当前分支（点击弹分支选择器 `branches`）和文件路径按钮；右侧放一组 `status_slot` / `status_chip_colored` 小按钮，**每个状态指示器本身都是可点击的快捷入口**（比如点编码弹「按指定编码重新打开」、点换行符循环切换 LF/CRLF、点问题计数展开 Problems 面板）。
pub(crate) fn status_bar(s: &App, t: &tok::Theme, line: usize, column: usize, selected: usize) -> El {
    let sf = s.surface_style();
    let p = s.palette_colors();
    let (errors, warnings) = s.problems_counts();
    let problems_label = format!("{} {} {} {}", errors, s.t("status.errors"), warnings, s.t("status.warnings"));
    let problems_color = if errors > 0 { p.error } else if warnings > 0 { p.warning } else { t.text_secondary.alpha(0.75) };
    let mut left = row().items_center().gap(4.0).grow(1.0).shrink().min_w(0.0)
        .child(status_chip_colored("status-problems", &problems_label, problems_color, t, |s: &mut App| s.problems_open = !s.problems_open));
    if s.git.is_repo {
        if let Some(branch) = &s.git.branch {
            left = left.child(status_chip_colored("status-branch", &format!("⎇ {branch}"), t.text_secondary, t, |s: &mut App| { s.sidebar_tab = crate::views::sidebar::SidebarTab::SourceControl; s.sidebar_open = true; }));
        }
    }
    let Some(d) = s.docs.get(s.active) else {
        let mut bar = row().w_full().h(STATUS_H).items_center().justify_between().padding(6.0).gap(4.0);
        bar = if sf.modern && s.glass_on() {
            bar.fill(p.surface.alpha(s.glass_fill_alpha(0.72))).border_sides([1.0, 0.0, 0.0, 0.0], p.text.alpha(0.14))
        } else if sf.modern {
            bar.fill(p.surface).border_sides([1.0, 0.0, 0.0, 0.0], p.text.alpha(0.06))
        } else {
            bar.fill(t.card).border_sides([1.0, 0.0, 0.0, 0.0], t.card_border)
        };
        return bar.child(left).child(row().items_center().gap(2.0));
    };
    // Interactive path chip: click opens the breadcrumb/path popover above the status bar.
    let path_text = path_display(s);
    let path_chip = row()
        .key("status-path")
        .role("button")
        .label(&path_text)
        .h(18.0)
        .padding(4.0)
        .gap(4.0)
        .radius(4.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .items_center()
        .fill(p.text.alpha(if s.path_menu { 0.08 } else { 0.0 }))
        .hover_fill(p.text.alpha(0.08))
        .motion(rune::Spring::NONE)
        .child(text(&path_text).font(type_::SECTION).color(t.text_secondary).truncate().grow(1.0).min_w(0.0))
        .help(s.t("status.path_tip").to_string())
        .on_press(|s: &mut App| {
            s.path_menu = !s.path_menu;
            s.menu = None;
            s.settings_open = false;
        });
    left = left.child(path_chip);

    let mut right = row().items_center().gap(2.0);
    if s.vim {
        right = right.child(el().w(54.0).h(18.0).items_center().justify_end().child(text(s.vim_label()).font(type_::SECTION).color(p.accent)));
    }
    // 磁盘冲突一键解决按钮：当 `watch_disk` 检测到文件在编辑器外部被修改且本地也有未保存修改（`d.conflict`）时，状态栏醒目出现「重载磁盘」和「覆盖磁盘」两个按钮，由用户决定保留哪一份。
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
    if !d.is_image() && !d.binary {
        right = right.child(el().w(if s.is_zh() { 92.0 } else { 92.0 }).h(18.0).px(4.0).items_center().justify_end().child(text(&pos_text).font(type_::SECTION).color(t.text).truncate()));
        right = right
            .child(status_slot("status-indent", &format!("{}: {}", s.t("status.spaces"), s.config.tab_width.max(1)), t.text_secondary, t, 60.0, |s: &mut App| {
                s.settings_open = true;
                s.settings_cat = crate::app::SettingsCat::Editor;
            }))
            .child(status_slot("encoding", d.encoding.label(), t.text_secondary, t, 62.0, |s: &mut App| {
                s.encoding_prompt = Some(crate::app::EncodingPrompt { reopen: true });
            }))
            .child(status_slot("eol", d.eol.label(), t.text_secondary, t, 36.0, |s: &mut App| {
                if let Some(d) = s.docs.get_mut(s.active) {
                    d.eol = d.eol.next();
                    d.dirty = true;
                    let label = d.eol.label();
                    let note = if s.is_zh() { format!("换行符：{label}") } else { format!("line endings: {label}") };
                    s.note = note;
                }
            }))
            .child(status_slot("bom", if d.bom { "BOM" } else { s.t("status.no_bom") }, t.text_secondary, t, 50.0, |s: &mut App| {
                if let Some(d) = s.docs.get_mut(s.active) {
                    d.bom = !d.bom;
                    d.dirty = true;
                    let on = d.bom;
                    let note = if s.is_zh() { format!("BOM：{}", if on { "开" } else { "关" }) } else { format!("BOM: {}", if on { "on" } else { "off" }) };
                    s.note = note;
                }
            }));
    }
    if d.read_only {
        let read_only_note = if d.is_image() {
            s.t("image.readonly")
        } else if d.binary {
            s.t("binary.readonly")
        } else {
            s.t("msg.read_only_non_utf8")
        };
        right = right.child(el().w(58.0).h(18.0).px(4.0).radius(4.0).items_center().justify_end().child(text(s.t("status.read_only")).font(type_::SECTION).color(p.warning).truncate()).on_press(move |s: &mut App| {
            s.note = read_only_note.to_string();
        }));
    }
    let cursors = s.cursor_count();
    if cursors > 1 {
        right = right.child(el().w(58.0).h(18.0).items_center().justify_end().child(text(format!("{cursors} {}", s.t("status.cursors"))).font(type_::SECTION).color(p.accent).truncate()));
    }
    // Fixed slot for the language label so a change of document never shifts the other chips.
    let lang = if d.is_image() {
        s.t("status.image")
    } else if d.binary {
        s.t("status.binary")
    } else {
        d.lang.unwrap_or_else(|| s.t("status.plain"))
    }
    .to_string();
    right = right.child(el().key("status-lang").w(72.0).h(18.0).px(4.0).items_center().justify_end().child(text(&lang).font(type_::SECTION).color(t.text).truncate()));

    let mut bar = row().w_full().h(STATUS_H).items_center().justify_between().padding(6.0).gap(4.0);
    bar = if sf.modern && s.glass_on() {
        bar.fill(p.surface.alpha(s.glass_fill_alpha(0.72))).border_sides([1.0, 0.0, 0.0, 0.0], p.text.alpha(0.14))
    } else if sf.modern {
        bar.fill(p.surface).border_sides([1.0, 0.0, 0.0, 0.0], p.text.alpha(0.06))
    } else {
        bar.fill(t.card).border_sides([1.0, 0.0, 0.0, 0.0], t.card_border)
    };
    bar.child(left).child(right)
}

/// Invisible click-catcher that closes the path popover.
pub(crate) fn path_menu_scrim(s: &App) -> El {
    if !s.path_menu {
        return el().key("path-menu-scrim-idle").w(0.0).h(0.0).transition(rune::Transition::none());
    }
    el()
        .key("path-menu-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(oklcha(0.0, 0.0, 0.0, 0.001))
        .transition(rune::Transition::none())
        .on_press(|s: &mut App| s.path_menu = false)
}

/// The path popover opened from the status-bar path chip: clickable breadcrumb segments
/// (workspace, folders, file, current symbol) and path actions.
pub(crate) fn path_menu_overlay(s: &App, t: &tok::Theme) -> El {
    if !s.path_menu {
        return el().key("path-menu-idle").w(0.0).h(0.0).transition(rune::Transition::none());
    }
    let Some(d) = s.docs.get(s.active) else {
        return el().key("path-menu-idle").w(0.0).h(0.0).transition(rune::Transition::none());
    };
    let p = s.palette_colors();
    let sf = s.surface_style();
    let radius = if sf.modern { sf.radius } else { 8.0 };
    let mut panel = col()
        .key("path-menu")
        .w(400.0)
        .padding(7.0)
        .gap(1.0)
        .radius(radius);
    panel = crate::views::glass_card(panel, s, &p, radius, p.surface, 0.70, 1.5, 22.0, 48.0, t.card, t.card_border).instant_changes();
    panel = panel.child(
        row().w_full().justify_between().items_center().padding(4.0)
            .child(text(s.t("status.path_label")).font(type_::SECTION).color(t.text_secondary))
            .child(text(format!("{}  ·  Esc", s.t("status.path_quick_open"))).font(type_::SECTION).color(t.text_secondary.alpha(0.7))),
    );
    // Breadcrumb segments with the filesystem target each one reveals.
    let mut crumbs: Vec<(String, std::path::PathBuf, bool)> = Vec::new();
    if let Some(path) = d.path.clone() {
        let ws = s.root.file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty()).unwrap_or("workspace").to_string();
        crumbs.push((ws, s.root.clone(), false));
        let rel = crate::files::pretty(&path, &s.root);
        let parts: Vec<&str> = rel.split('/').filter(|x| !x.is_empty()).collect();
        let mut acc = s.root.clone();
        for (i, part) in parts.iter().enumerate() {
            acc = acc.join(part);
            let last = i + 1 == parts.len();
            crumbs.push(((*part).to_string(), acc.clone(), last));
        }
    } else {
        crumbs.push((d.name.clone(), std::path::PathBuf::new(), true));
    }
    let trail = s.symbol_trail();
    let total = crumbs.len() + trail.len();
    let mut idx = 0usize;
    for (i, (name, target, is_file)) in crumbs.into_iter().enumerate() {
        let last = idx + 1 == total;
        let mut row_el = row()
            .key(format!("path-crumb-{i}"))
            .role("button")
            .label(&name)
            .w_full()
            .h(26.0)
            .items_center()
            .gap(8.0)
            .padding(6.0)
            .radius(4.0)
            .fill(p.accent.alpha(0.0))
            .hover_fill(p.accent.alpha(0.14))
            .motion(rune::Spring::NONE)
            .child(el().w(16.0).h(16.0).center().child(if is_file && s.config.file_icons {
                crate::views::sidebar::file_badge(&d.name, &p, &sf)
            } else {
                rune::icon(if last { &rune_kit::glyphs::FILE } else { &rune_kit::glyphs::FOLDER }, 14.0).color(t.text_secondary)
            }))
            .child(text(&name).font(type_::SECTION).color(if last { t.text } else { t.text_secondary }).grow(1.0))
            .on_press(move |s: &mut App| {
                if target.as_os_str().is_empty() {
                    s.path_menu = false;
                } else if is_file {
                    s.path_menu = false;
                    s.reveal_in_explorer(&target);
                } else {
                    s.reveal_in_explorer(&target);
                }
            });
        if !last {
            row_el = row_el.child(text("›").font(type_::SECTION).color(p.accent.alpha(0.7)));
        }
        panel = panel.child(row_el);
        idx += 1;
    }
    // Symbol trail: clicking a symbol jumps to its outline entry.
    for (j, sym) in trail.iter().enumerate() {
        let last = idx + 1 == total;
        let target_line = s.outline.iter().rev().find(|item| &item.name == sym).map(|item| item.line as usize);
        let mut row_el = row()
            .key(format!("path-sym-{j}"))
            .role("button")
            .label(sym)
            .w_full()
            .h(24.0)
            .items_center()
            .gap(8.0)
            .padding(6.0)
            .radius(4.0)
            .fill(p.accent.alpha(0.0))
            .hover_fill(p.accent.alpha(0.14))
            .motion(rune::Spring::NONE)
            .child(el().w(16.0).h(16.0).center().child(text("§").font(type_::SECTION).color(p.accent)))
            .child(text(sym).font(type_::SECTION).color(if last { p.accent } else { t.text_secondary }).grow(1.0));
        if !last {
            row_el = row_el.child(text("›").font(type_::SECTION).color(p.accent.alpha(0.7)));
        }
        panel = panel.child(row_el.on_press(move |s: &mut App| {
            s.path_menu = false;
            if let Some(line) = target_line {
                s.goto_line_col(line + 1, 1);
            }
        }));
        idx += 1;
    }
    panel = panel.child(el().w_full().h(1.0).fill(p.text.alpha(0.08)));
    let full = d.path.clone().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| d.name.clone());
    let rel = d.path.as_ref().map(|p| crate::files::pretty(p, &s.root)).unwrap_or_else(|| d.name.clone());
    let rel_for_note = rel.clone();
    panel = panel.child(
        row()
            .key("path-copy")
            .role("button")
            .label(s.t("status.path_copy"))
            .w_full()
            .h(26.0)
            .items_center()
            .gap(8.0)
            .padding(6.0)
            .radius(4.0)
            .fill(p.accent.alpha(0.0))
            .hover_fill(p.accent.alpha(0.14))
            .motion(rune::Spring::NONE)
            .child(text(s.t("status.path_copy")).font(type_::SECTION).color(t.text).grow(1.0))
            .child(text(if full.chars().count() > 34 { format!("…{}", full.chars().rev().take(33).collect::<String>().chars().rev().collect::<String>()) } else { full.clone() }).font(type_::SECTION).color(t.text_secondary))
            .on_press_tx(move |s: &mut App, tx: &mut rune::Tx| {
                tx.copy(full.clone());
                s.path_menu = false;
                s.note = format!("{}: {}", s.t("status.path_copy"), rel_for_note.clone());
            }),
    );
    let rel_copy = rel.clone();
    panel = panel.child(
        row()
            .key("path-copy-rel")
            .role("button")
            .label(s.t("status.path_copy_rel"))
            .w_full()
            .h(26.0)
            .items_center()
            .gap(8.0)
            .padding(6.0)
            .radius(4.0)
            .fill(p.accent.alpha(0.0))
            .hover_fill(p.accent.alpha(0.14))
            .motion(rune::Spring::NONE)
            .child(text(s.t("status.path_copy_rel")).font(type_::SECTION).color(t.text).grow(1.0))
            .child(text(&rel_copy).font(type_::SECTION).color(t.text_secondary).truncate())
            .on_press_tx(move |s: &mut App, tx: &mut rune::Tx| {
                tx.copy(rel_copy.clone());
                s.path_menu = false;
                s.note = format!("{}: {}", s.t("status.path_copy_rel"), rel_copy.clone());
            }),
    );
    if let Some(path) = d.path.clone() {
        panel = panel.child(
            row()
                .key("path-reveal")
                .role("button")
                .label(s.t("status.path_reveal"))
                .w_full()
                .h(26.0)
                .items_center()
                .gap(8.0)
                .padding(6.0)
                .radius(4.0)
                .fill(p.accent.alpha(0.0))
                .hover_fill(p.accent.alpha(0.14))
                .motion(rune::Spring::NONE)
                .child(rune::icon(&liditor_ui::icons::REVEAL, 14.0).color(t.text_secondary))
                .child(text(s.t("status.path_reveal")).font(type_::SECTION).color(t.text).grow(1.0))
                .on_press(move |s: &mut App| s.reveal_in_explorer(&path)),
        );
    }
    panel = panel.child(
        row()
            .key("path-quick-open")
            .role("button")
            .label(s.t("status.path_quick_open"))
            .w_full()
            .h(26.0)
            .items_center()
            .gap(8.0)
            .padding(6.0)
            .radius(4.0)
            .fill(p.accent.alpha(0.0))
            .hover_fill(p.accent.alpha(0.14))
            .motion(rune::Spring::NONE)
            .child(rune::icon(&rune_kit::glyphs::SEARCH, 14.0).color(t.text_secondary))
            .child(text(s.t("status.path_quick_open")).font(type_::SECTION).color(t.text).grow(1.0))
            .child(text("Ctrl+P").font(type_::SECTION).color(t.text_secondary))
            .on_press_tx(|s: &mut App, tx: &mut rune::Tx| {
                s.path_menu = false;
                s.palette = Some(crate::search_ops::Palette::new(false));
                tx.focus("palette-input", false);
            }),
    );
    panel.pin(Some(8.0), None, None, Some(STATUS_H + 6.0))
}

// ---------------------------------------------------------------- menus

/// The open menu as a floating vertical panel under its button.
pub(crate) fn menu_overlay(s: &App, t: &tok::Theme, insets: rune::ChromeInsets) -> El {
    let Some(menu) = s.menu else {
        return el().key("menu-overlay-idle").w(0.0).h(0.0).transition(rune::Transition::none());
    };
    let x = menu_x(menu, s.lang, insets.leading);
    menu_panel(s, t).absolute(x, TOP_H)
}

/// An open menu swallows the next click outside itself. The wash is a tenth of a percent so it
/// stays invisible while still being hit-tested.
/// 下拉菜单背后的「隐形点击遮罩」：打开顶部菜单时，在菜单下层铺一层几乎全透明（alpha = 0.001，视觉上看不见但鼠标点得到！）的全屏区域；用户点击菜单外的任何地方，这一层收到点击并执行 `s.menu = None` 关闭菜单。
/// 为什么要 `0.001` 而不是 `0.0`？某些渲染/命中测试实现里 alpha 为 0 的像素会被优化跳过或不参与混合，用极小的非零透明度可稳妥保证遮罩可见性与点击捕获行为一致。
pub(crate) fn menu_scrim(s: &App) -> El {
    if s.menu.is_none() {
        return el().key("menu-scrim-idle").w(0.0).h(0.0).transition(rune::Transition::none());
    }
    el()
        .key("menu-scrim")
        .absolute(0.0, TOP_H)
        .w_full()
        .h_full()
        .fill(oklcha(0.0, 0.0, 0.0, 0.001))
        .transition(rune::Transition::none())
        .on_press(|s: &mut App| s.menu = None)
}

/// 下拉菜单面板渲染：遍历 `menu::rows(menu)` 画出分隔线或命令行——每行左侧是国际化后的动态文案（`dynamic_label` 处理开/关状态切换文本），右侧自动显示该命令的默认主快捷键提示 `primary_key(command)`；点击菜单项**先关掉菜单本身**（`s.menu = None`）再把命令 ID 塞进 `pending_command` 交给 `poll` 执行。
fn menu_panel(s: &App, t: &tok::Theme) -> El {
    let Some(menu) = s.menu else { return el().w(0.0).h(0.0) };
    let sf = s.surface_style();
    let p = s.palette_colors();
    let radius = if sf.modern { sf.radius } else { 8.0 };
    let mut panel = col()
        .key("menu-panel")
        .w(252.0)
        .padding(if sf.modern { 7.0 } else { 5.0 })
        .radius(radius);
    panel = crate::views::glass_card(panel, s, &p, radius, p.surface, 0.70, 1.5, 22.0, 48.0, t.card, t.card_border).instant_changes();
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
                        .radius(5.0)
                        .fill(p.accent.alpha(0.0))
                        .hover_fill(p.accent.alpha(0.14))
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
