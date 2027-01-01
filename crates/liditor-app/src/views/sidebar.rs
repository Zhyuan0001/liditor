//! The primary side bar: Explorer (file tree), Outline and Source Control.
//!
//! 中文模块导读（左侧边栏：文件资源管理器 Explorer、源码管理 Source Control、符号大纲 Outline 三大标签页，以及彩色文件类型小图标 `file_badge`）：
//! - 三大面板入口：`sidebar()` 是外壳，里面用 `SidebarTab` 枚举切换下面的 `explorer()`（文件树）、`source_control()`（Git 面板）与 `outline()`（当前文件符号大纲）。
//! - 演示讲解亮点：① 文件树既可以用鼠标单击预览、双击正式打开、右键弹出新建/重命名/删除菜单，也可以用**纯键盘** `tree_key` 上下左右导航（→ 展开目录，← 折叠或跳到父目录，Enter 正式打开，空格预览打开）；② 文件树顶部有过滤输入框，输入文字时从目录树模式切换为全工作区相对路径包含匹配列表；③ Git 面板把文件分为 Staged Changes（已暂存）与 Changes（未暂存）两组，每行有 Diff、暂存/取消暂存、放弃更改（带确认）按钮。

use std::path::{Path, PathBuf};

use rune::tok::{self, type_};
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text, text_input};
use rune_kit::glyphs;

use liditor_ui::theme;

use crate::app::App;
use crate::files::{FileKind, FsKind, file_kind, name_of, size_label, sort_tree_entries};

/// Colored 16 px file-type badge: a two-letter language mark on a tinted chip, so C, H, C++,
/// Python, Rust, JS/TS, Markdown, JSON or TOML files are told apart at a glance.
/// 按文件扩展名生成彩色字母小徽标（如 `.rs` 橙色 RS、`.py` 黄色 Py、`.md` 蓝色 M↓、`.toml` 灰 T 等，配圆角底衬），同时用于文件树和顶部标签栏（受配置项 `file_icons` 开关控制）。
pub(crate) fn file_badge(name: &str, p: &theme::Palette, sf: &theme::Surface) -> El {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    if matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "svg" | "svgz" | "webp" | "bmp" | "ico" | "avif" | "jxl" | "tif" | "tiff") {
        return el().size(16.0, 16.0).center().child(rune::icon(&glyphs::FILE_IMAGE, 15.0).color(p.control));
    }
    let hue = |l_dark: f32, l_light: f32, c: f32, h: f32| rune::oklcha(if p.dark { l_dark } else { l_light }, c, h, 1.0);
    let blue = hue(0.78, 0.56, 0.15, 255.0);
    let cyan = hue(0.80, 0.58, 0.12, 205.0);
    let green = hue(0.80, 0.56, 0.15, 145.0);
    let amber = hue(0.83, 0.60, 0.14, 85.0);
    let orange = hue(0.78, 0.58, 0.16, 50.0);
    let red = hue(0.72, 0.55, 0.17, 25.0);
    let pink = hue(0.75, 0.55, 0.17, 350.0);
    let magenta = hue(0.74, 0.54, 0.17, 325.0);
    let purple = hue(0.74, 0.54, 0.16, 295.0);
    let teal = hue(0.80, 0.56, 0.12, 170.0);
    let (label, color): (&str, rune::Color) = match ext {
        "c" => ("C", blue),
        "h" => ("H", cyan),
        "cpp" | "cc" | "cxx" | "c++" => ("C+", magenta),
        "hpp" | "hh" | "hxx" => ("H+", purple),
        "py" | "pyi" => ("Py", green),
        "rs" => ("Rs", orange),
        "js" | "mjs" | "cjs" | "jsx" => ("Js", amber),
        "ts" | "tsx" => ("Ts", blue),
        "go" => ("Go", cyan),
        "java" | "kt" | "kts" => ("Ja", red),
        "cs" => ("C#", purple),
        "swift" => ("Sw", orange),
        "m" | "mm" => ("Ob", cyan),
        "sh" | "bash" | "zsh" => ("Sh", green),
        "ps1" => ("PS", blue),
        "bat" | "cmd" => ("Bt", teal),
        "html" | "htm" => ("<>", orange),
        "css" | "scss" | "sass" | "less" => ("#", pink),
        "md" | "markdown" | "mdx" => ("Md", blue),
        "json" | "jsonc" => ("{}", amber),
        "toml" => ("Tm", orange),
        "yaml" | "yml" => ("Ym", red),
        "xml" => ("Xm", orange),
        "ini" | "cfg" | "conf" | "env" | "properties" => ("Cf", teal),
        "txt" | "log" => ("Tx", p.muted),
        "csv" | "tsv" => ("Cv", green),
        "lock" => ("Lk", p.muted),
        "cmake" | "uvprojx" | "uvoptx" | "uvproj" => ("CM", cyan),
        "ld" | "sct" | "icf" => ("Ld", cyan),
        "s" | "asm" => ("As", amber),
        "pdf" => ("Pd", red),
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" => ("Zp", amber),
        "exe" | "dll" | "so" | "a" | "lib" | "o" | "obj" | "bin" | "elf" | "hex" => ("Bn", p.muted),
        _ => ("Fl", p.muted),
    };
    let _ = teal;
    let _ = pink;
    let badge = el()
        .size(16.0, 16.0)
        .radius(if sf.modern { 4.0 } else { 2.5 })
        .center()
        .fill(color.alpha(if p.dark { 0.20 } else { 0.14 }))
        .border(1.0, color.alpha(0.45))
        .child(text(label).font(type_::MONO_CAPTION).color(color));
    if sf.modern { badge.continuous_corners() } else { badge }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SidebarTab {
    Explorer,
    Outline,
    SourceControl,
}

impl SidebarTab {
    pub(crate) const ALL: [SidebarTab; 3] = [SidebarTab::Explorer, SidebarTab::Outline, SidebarTab::SourceControl];

    pub(crate) fn label_key(self) -> &'static str {
        match self {
            SidebarTab::Explorer => "sidebar.tab_explorer",
            SidebarTab::Outline => "sidebar.tab_outline",
            SidebarTab::SourceControl => "sidebar.tab_scm",
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            SidebarTab::Explorer => "explorer",
            SidebarTab::Outline => "outline",
            SidebarTab::SourceControl => "scm",
        }
    }
}

fn tab_button(s: &App, tab: SidebarTab, t: &tok::Theme) -> El {
    let active = s.sidebar_tab == tab && s.sidebar_open;
    let p = s.palette_colors();
    let sf = s.surface_style();
    let label = s.t(tab.label_key());
    let mut e = col()
        .key(format!("side-tab-{}", tab.id()))
        .role("button")
        .label(label)
        .h(30.0)
        .justify_end()
        .gap(4.0)
        .px(7.0)
        .pt(5.0)
        .radius(if sf.modern { sf.radius_xs } else { 4.0 })
        .fill(p.text.alpha(0.0))
        .hover_fill(p.text.alpha(0.045))
        .motion(rune::Spring::NONE)
        .child(text(label).font(type_::SECTION).color(if active { p.accent } else { t.text_secondary }))
        .child(el().w_full().h(2.0).radius(1.0).fill(if active { p.accent } else { p.accent.alpha(0.0) }))
        .on_press(move |s: &mut App| {
            s.sidebar_tab = tab;
            s.sidebar_open = true;
        });
    if sf.modern {
        e = e.continuous_corners();
    }
    e
}

fn tree_button<F>(key: &str, label: &str, glyph: &'static rune::Icon, p: &theme::Palette, t: &tok::Theme, f: F) -> El
where
    F: Fn(&mut App, &mut Tx) + 'static,
{
    el()
        .key(key)
        .role("button")
        .label(label)
        .size(21.0, 21.0)
        .radius(4.0)
        .center()
        .fill(p.text.alpha(0.0))
        .hover_fill(p.text.alpha(0.10))
        .motion(rune::Spring::NONE)
        .child(rune::icon(glyph, 14.0).color(t.text_secondary))
        .help(label.to_string())
        .on_press_tx(f)
}

/// 侧边栏容器：根据 `s.sidebar_tab` 当前选中的标签页（资源管理器 / 源码管理 / 大纲）渲染对应面板内容，顶部是三个标签切换按钮和各自的工具小按钮（全部折叠、刷新文件列表等）。
pub(crate) fn sidebar(s: &App, t: &tok::Theme, width: f32) -> El {
    let mut tabs = row().key("sidebar-tabs").w_full().h(32.0).items_center().gap(2.0).px(7.0);
    for tab in SidebarTab::ALL {
        tabs = tabs.child(tab_button(s, tab, t));
    }
    tabs = tabs.child(el().grow(1.0));

    let content = match s.sidebar_tab {
        SidebarTab::Explorer => explorer(s, t),
        SidebarTab::Outline => outline(s, t),
        SidebarTab::SourceControl => source_control(s, t),
    };

    let sf = s.surface_style();
    let p = s.palette_colors();
    let mut panel = col()
        .key("sidebar")
        .w(width)
        .h_full()
        .transition(rune::Transition::none())
        .instant_changes();
    panel = if sf.modern && s.glass_on() {
        // File names and controls live here: keep the panel readable (high fill opacity by
        // default, user-tunable via `sidebar_opacity`) with only a light frost behind it.
        let a = s.sidebar_alpha();
        let mut pnl = panel.fill(p.surface.alpha(a)).border_sides([0.0, 0.0, 0.0, 1.0], p.text.alpha(0.14));
        if a < 0.985 {
            pnl = pnl.backdrop_blur(s.glass_sigma(1.05));
        }
        pnl
    } else if sf.modern {
        panel.fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.text.alpha(0.10))
    } else {
        panel.fill(t.card).border_sides([0.0, 0.0, 0.0, 1.0], t.card_border)
    };
    panel.child(tabs).child(content)
}

fn explorer(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let sel = s.tree_sel.clone();
    let root = s.root.clone();
    let new_target = sel.clone().filter(|p| p.is_dir()).unwrap_or_else(|| {
        sel.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| s.root.clone())
    });
    let target_file = new_target.clone();
    let target_dir = new_target;
    let rename_target = sel.clone().unwrap_or_else(|| s.root.clone());
    let delete_target = sel.clone().unwrap_or_else(|| s.root.clone());
    let folder_name = root.file_name().and_then(|n| n.to_str()).unwrap_or("workspace").to_string();

    let header = row()
        .w_full()
        .h(30.0)
        .items_center()
        .gap(1.0)
        .padding(8.0)
        .child(text(folder_name).font(type_::SECTION).color(t.text).grow(1.0))
        .child(
            el()
                .key("sidebar-file-count")
                .padding(4.0)
                .help(s.t("sidebar.file_count_tip").to_string())
                .child(text(format!("{}", s.files.len())).font(type_::SECTION).color(t.text_secondary.alpha(0.65))),
        )
        .child(tree_button("tree-new-file", s.t("sidebar.new_file"), &liditor_ui::icons::NEW_FILE, &p, t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::NewFile, target_file.clone(), "untitled.md", tx);
        }))
        .child(tree_button("tree-new-dir", s.t("sidebar.new_folder"), &liditor_ui::icons::NEW_FOLDER, &p, t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::NewDir, target_dir.clone(), "new-folder", tx);
        }))
        .child(tree_button("tree-rename", s.t("sidebar.rename"), &liditor_ui::icons::RENAME, &p, t, move |s: &mut App, tx: &mut Tx| {
            let name = name_of(&rename_target);
            s.open_fs_prompt(FsKind::Rename, rename_target.clone(), &name, tx);
        }))
        .child(tree_button("tree-delete", s.t("sidebar.delete"), &liditor_ui::icons::TRASH, &p, t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::Delete, delete_target.clone(), "", tx);
        }))
        .child(tree_button("tree-collapse", s.t("sidebar.collapse_all"), &liditor_ui::icons::COLLAPSE, &p, t, |s: &mut App, _tx: &mut Tx| {
            s.tree_expanded.retain(|p| p == &s.root);
        }))
        .child(tree_button("tree-filter-toggle", s.t("sidebar.filter_placeholder"), &glyphs::SEARCH, &p, t, |s: &mut App, _tx: &mut Tx| {
            s.tree_filter_open = !s.tree_filter_open;
            if s.tree_filter_open {
                s.pending_focus = Some("tree-filter".to_string());
            }
        }));

    let show_filter = s.tree_filter_open || !s.tree_filter.text.is_empty();
    let filter = text_input(&s.tree_filter, type_::MONO_CAPTION)
        .key("tree-filter")
        .single_line()
        .w_full()
        .h(24.0)
        .color(t.text)
        .placeholder(s.t("tree.filter_placeholder"), t.text_secondary)
        .on_edit(|s: &mut App| &mut s.tree_filter);
    let filter_row = if show_filter {
        row().w_full().padding(6.0).child(filter)
    } else {
        el().w(0.0).h(0.0)
    };

    let q = s.tree_filter.text.trim().to_lowercase();
    let tree = if s.files.is_empty() {
        let empty_action = |key: &'static str, label: String, f: &'static dyn Fn(&mut App, &mut Tx)| -> El {
            let label = label.clone();
            el()
                .key(key)
                .role("button")
                .label(&label)
                .w_full()
                .h(28.0)
                .padding(8.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .fill(p.text.alpha(0.07))
                .hover_fill(p.text.alpha(0.12))
                .motion(rune::Spring::NONE)
                .child(text(&label).font(type_::SECTION).color(t.text))
                .on_press_tx(move |s: &mut App, tx: &mut Tx| f(s, tx))
        };
        col()
            .w_full()
            .gap(6.0)
            .padding(10.0)
            .child(text(s.t("sidebar.no_files")).font(type_::SECTION).color(t.text_secondary))
            .child(empty_action("sidebar-open-folder", s.t("sidebar.open_folder").to_string(), &|s, tx| crate::files::pick_folder(s, tx)))
            .child(empty_action("sidebar-open-file", s.t("sidebar.open_file").to_string(), &|s, tx| crate::files::pick_file(s, tx)))
            .child(empty_action("sidebar-new-file", s.t("sidebar.new_file").to_string(), &|s, tx| {
                s.open_fs_prompt(FsKind::NewFile, s.root.clone(), "untitled.md", tx);
            }))
            .child(text(s.t("sidebar.empty_hint")).font(type_::SECTION).color(t.text_secondary.alpha(0.75)))
    } else if !q.is_empty() {
        filtered_tree(s, &q, t)
    } else {
        tree_dir(s, &root, t)
    };

    col()
        .w_full()
        .grow(1.0)
        .child(header)
        .child(filter_row)
        .child(
            col()
                .key("tree-scroll")
                .w_full()
                .grow(1.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .focusable(true)
                .focus_within_flat()
                .on_key(tree_key)
                .child(tree),
        )
}

/// Visible explorer rows (folder or file) in on-screen order for keyboard navigation, honoring
/// the open name filter. Returns `(path, is_dir)`.
/// 计算当前屏幕上「按顺序可见」的文件树行列表（键盘上下键导航就遍历这张列表）：若文件树过滤框非空，直接在工作区 `s.files` 里做路径子串过滤（最多 300 条）；否则从 `s.root` 调用 `collect_entries` 递归收集展开目录下的条目。
fn visible_tree_rows(s: &App) -> Vec<(PathBuf, bool)> {
    let q = s.tree_filter.text.trim().to_lowercase();
    if !q.is_empty() {
        return s
            .files
            .iter()
            .filter(|p| {
                let rel = p.strip_prefix(&s.root).unwrap_or(p).to_string_lossy().replace('\\', "/");
                rel.to_lowercase().contains(&q)
            })
            .take(300)
            .map(|p| (p.clone(), false))
            .collect();
    }
    let mut entries = Vec::new();
    collect_entries(s, &s.root, 0, &mut entries);
    entries.into_iter().map(|e| (e.path, e.dir)).collect()
}

fn tree_scroll_to(s: &App, path: &Path, tx: &mut Tx) {
    let rel = path.strip_prefix(&s.root).unwrap_or(path).to_string_lossy().replace('\\', "/");
    let kind = if path.is_dir() { "dir" } else { "file" };
    tx.scroll_into_view(format!("tree-{kind}-{rel}"));
}

/// Explorer keyboard navigation while the tree has focus: Up/Down move the selection, Right/Left
/// expand/collapse folders, Enter opens the file (or toggles the folder), Space previews a file.
/// 文件树的纯键盘导航处理器（讲「列表控件键盘可达性」时可展示）：↑/↓ 在 `visible_tree_rows` 里移动选中项并用 `scroll_into_view` 保证滚动可见；→ 对未展开目录执行展开（已展开则下移到第一个子项）；← 对已展开目录折叠（否则跳到父目录）；Enter 对目录切换展开、对文件 `open` 并 `pin_active` 正式打开；空格对目录切换展开、对文件 `open_preview` 预览打开。
/// 开头 `if ev.mods.primary() || ev.mods.alt { return false }`：带 Ctrl/Cmd 或 Alt 的组合键不拦截，放行给全局快捷键（如 Ctrl+P）。
fn tree_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.primary() || ev.mods.alt {
        return false;
    }
    let rows = visible_tree_rows(s);
    if rows.is_empty() {
        return false;
    }
    let cur = s.tree_sel.as_ref().and_then(|sel| rows.iter().position(|(p, _)| p == sel));
    match &ev.key {
        Key::Down => {
            let next = match cur {
                Some(i) => (i + 1).min(rows.len() - 1),
                None => 0,
            };
            s.tree_sel = Some(rows[next].0.clone());
            tree_scroll_to(s, &rows[next].0, tx);
            true
        }
        Key::Up => {
            let prev = match cur {
                Some(i) => i.saturating_sub(1),
                None => 0,
            };
            s.tree_sel = Some(rows[prev].0.clone());
            tree_scroll_to(s, &rows[prev].0, tx);
            true
        }
        Key::Right => {
            let Some((path, dir)) = rows.get(cur.unwrap_or(0)).cloned() else { return false };
            if dir && !s.tree_expanded.contains(&path) {
                s.tree_expanded.insert(path.clone());
                s.tree_sel = Some(path);
                return true;
            }
            false
        }
        Key::Left => {
            let Some((path, dir)) = rows.get(cur.unwrap_or(0)).cloned() else { return false };
            if dir && s.tree_expanded.contains(&path) {
                s.tree_expanded.remove(&path);
                s.tree_sel = Some(path);
                return true;
            }
            if let Some(parent) = path.parent().filter(|p| p.starts_with(&s.root) && *p != s.root) {
                let parent = parent.to_path_buf();
                s.tree_sel = Some(parent.clone());
                tree_scroll_to(s, &parent, tx);
                return true;
            }
            false
        }
        Key::Enter => {
            let Some((path, dir)) = rows.get(cur.unwrap_or(0)).cloned() else { return false };
            s.tree_sel = Some(path.clone());
            if dir {
                if !s.tree_expanded.remove(&path) {
                    s.tree_expanded.insert(path);
                }
            } else {
                s.open(&path);
                s.pin_active();
            }
            true
        }
        Key::Text(t) if t == " " => {
            let Some((path, dir)) = rows.get(cur.unwrap_or(0)).cloned() else { return false };
            s.tree_sel = Some(path.clone());
            if dir {
                if !s.tree_expanded.remove(&path) {
                    s.tree_expanded.insert(path);
                }
            } else {
                s.open_preview(&path);
            }
            true
        }
        _ => false,
    }
}

/// One visible explorer row in the flattened, uniformly spaced tree.
struct TreeEntry {
    path: PathBuf,
    name: String,
    depth: usize,
    dir: bool,
    expanded: bool,
    open: bool,
    selected: bool,
    kind: FileKind,
}

/// Icon / badge for an explorer file row: image files get the picture glyph, known text files
/// keep their coloured language badge, and other/binary files get a muted generic file icon.
pub(crate) fn file_badge_for_kind(kind: FileKind, name: &str, p: &theme::Palette, sf: &theme::Surface, t: &tok::Theme, icons: bool) -> El {
    match kind {
        FileKind::Other => el().size(16.0, 16.0).center().child(rune::icon(&glyphs::FILE, 15.0).color(t.text_secondary.alpha(0.5))),
        _ => if icons { file_badge(name, p, sf) } else { el().size(16.0, 16.0) },
    }
}

/// 递归收集文件树条目生成扁平化的 `Vec<TreeEntry>`（每个条目记录 `path`、是否目录、层级深度 `depth`、是否展开、是否被选中/已打开）：只把**展开目录**的子项继续递归收进来，缩进由 `8 + depth * 12` 像素在 `tree_row` 里画出来——这是扁平列表模拟树形控件的经典高效做法（不用嵌套一堆可伸缩布局容器）。
fn collect_entries(s: &App, dir: &Path, depth: usize, out: &mut Vec<TreeEntry>) {
    if depth > 12 || out.len() >= 2000 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    sort_tree_entries(&mut entries, s.config.tree_sort);
    let mut shown = 0usize;
    for p in entries {
        if shown >= 300 || out.len() >= 2000 {
            break;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name == ".git" {
            continue;
        }
        let dir_flag = p.is_dir();
        let expanded = dir_flag && s.tree_expanded.contains(&p);
        let open = !dir_flag && s.docs.iter().any(|d| d.path.as_deref() == Some(p.as_path()));
        out.push(TreeEntry {
            path: p.clone(),
            name,
            depth,
            dir: dir_flag,
            expanded,
            open,
            selected: s.tree_sel.as_deref() == Some(p.as_path()),
            kind: if dir_flag { FileKind::Text } else { file_kind(&p) },
        });
        shown += 1;
        if expanded {
            collect_entries(s, &p, depth + 1, out);
        }
    }
}

fn tree_dir(s: &App, root: &Path, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut entries = Vec::new();
    collect_entries(s, root, 0, &mut entries);
    let mut list = col().w_full().gap(0.0);
    for e in &entries {
        list = list.child(tree_row(s, e, t, &p, &sf));
    }
    list
}

/// 渲染文件树的一行：行高 22 像素，左侧按层级缩进 `8 + depth * 12` 像素放折叠小箭头、文件夹开合图标或文件类型彩色徽标，中间文件名，右侧在开启 `tree_details` 时显示文件大小 `size_label`。
/// 交互：单击目录切换展开/收起，单击文件调用 `open_preview` 预览打开（双击文件转正为普通标签），右键弹出文件树右键菜单（新建文件/文件夹、重命名、删除、复制路径等）。
fn tree_row(s: &App, e: &TreeEntry, t: &tok::Theme, p: &theme::Palette, sf: &theme::Surface) -> El {
    let pad_l = 8.0 + e.depth as f32 * 12.0;
    let rel = e.path.strip_prefix(&s.root).unwrap_or(&e.path).to_string_lossy().replace('\\', "/");
    let mut r = row()
        .key(format!("tree-{}-{}", if e.dir { "dir" } else { "file" }, rel))
        .role("treeitem")
        .label(&e.name)
        .w_full()
        .h(22.0)
        .items_center()
        .gap(4.0)
        .pl(pad_l)
        .pr(8.0)
        .fill(if e.selected || e.open { p.text.alpha(0.08) } else { p.text.alpha(0.0) })
        .hover_fill(p.text.alpha(0.06))
        .motion(rune::Spring::NONE);
    if sf.modern {
        r = r.continuous_corners();
    }
    if e.dir {
        r = r.child(el().size(14.0, 14.0).center().child(
            rune::icon(if e.expanded { &glyphs::CHEVRON_DOWN } else { &glyphs::CHEVRON_RIGHT }, 12.0)
                .color(t.text_secondary.alpha(0.85)),
        ));
        r = r.child(el().size(16.0, 16.0).center().child(
            rune::icon(if e.expanded { &glyphs::FOLDER_OPEN } else { &glyphs::FOLDER }, 15.0)
                .color(if e.expanded { p.accent } else { t.text_secondary.alpha(0.9) }),
        ));
    } else {
        r = r.child(el().size(14.0, 14.0));
        r = r.child(file_badge_for_kind(e.kind, &e.name, p, sf, t, s.config.file_icons));
    }
    let is_other = !e.dir && e.kind == FileKind::Other;
    let name_color = if is_other {
        if e.selected || e.open { t.text_secondary } else { t.text_secondary.alpha(0.55) }
    } else if e.selected || e.open {
        t.text
    } else {
        t.text_secondary
    };
    r = r.child(text(&e.name).font(type_::LABEL).color(name_color).grow(1.0));
    if is_other {
        r = r.help(s.t("tree.other_hint").to_string());
    }
    if s.config.tree_details && !e.dir {
        if let Ok(m) = std::fs::metadata(&e.path) {
            if m.is_file() {
                r = r.child(text(size_label(m.len())).font(type_::SECTION).color(t.text_secondary.alpha(0.65)));
            }
        }
    }
    let path = e.path.clone();
    let ctx_dir = e.dir;
    let ctx_path = e.path.clone();
    let r = r.on_secondary_press(move |s: &mut App, p: rune::PointerPress, _tx: &mut Tx| {
        s.tree_sel = Some(ctx_path.clone());
        s.tree_menu = Some(crate::app::TreeMenu { path: ctx_path.clone(), x: p.x, y: p.y, is_dir: ctx_dir });
    });
    if e.dir {
        r.on_press(move |s: &mut App| {
            s.tree_sel = Some(path.clone());
            if s.tree_expanded.contains(&path) {
                s.tree_expanded.remove(&path);
            } else {
                s.tree_expanded.insert(path.clone());
            }
        })
    } else {
        let path2 = e.path.clone();
        r.on_press(move |s: &mut App| {
            s.tree_sel = Some(path.clone());
            s.open_preview(&path);
        })
        .on_double_press(move |s: &mut App| {
            s.tree_sel = Some(path2.clone());
            s.open(&path2);
            s.pin_active();
        })
    }
}

/// Flat list of workspace files whose relative path contains `q` (case-insensitive).
fn filtered_tree(s: &App, q: &str, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let mut list = col().w_full().gap(0.0);
    let mut shown = 0usize;
    for path in &s.files {
        let rel = path.strip_prefix(&s.root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        if !rel.to_lowercase().contains(q) {
            continue;
        }
        if shown >= 300 {
            break;
        }
        shown += 1;
        let name = name_of(path);
        let open = s.docs.iter().any(|d| d.path.as_deref() == Some(path.as_path()));
        let selected = s.tree_sel.as_deref() == Some(path.as_path());
        let mut r = row()
            .key(format!("tree-file-{rel}"))
            .role("treeitem")
            .label(&name)
            .w_full()
            .h(22.0)
            .items_center()
            .gap(4.0)
            .pl(8.0)
            .pr(8.0)
            .fill(if selected || open { p.text.alpha(0.08) } else { p.text.alpha(0.0) })
            .hover_fill(p.text.alpha(0.06))
            .motion(rune::Spring::NONE);
        if sf.modern {
            r = r.continuous_corners();
        }
        r = r.child(el().size(14.0, 14.0));
        let kind = file_kind(path);
        r = r.child(file_badge_for_kind(kind, &name, &p, &sf, t, s.config.file_icons));
        let name_color = if kind == FileKind::Other {
            if selected || open { t.text_secondary } else { t.text_secondary.alpha(0.55) }
        } else if selected || open {
            t.text
        } else {
            t.text_secondary
        };
        r = r.child(text(&rel).font(type_::LABEL).color(name_color));
        if kind == FileKind::Other {
            r = r.help(s.t("tree.other_hint").to_string());
        }
        let p1 = path.clone();
        let p2 = path.clone();
        let p3 = path.clone();
        list = list.child(
            r.on_press(move |s: &mut App| {
                s.tree_sel = Some(p1.clone());
                s.open_preview(&p1);
            })
            .on_double_press(move |s: &mut App| {
                s.tree_sel = Some(p2.clone());
                s.open(&p2);
                s.pin_active();
            })
            .on_secondary_press(move |s: &mut App, p: rune::PointerPress, _tx: &mut Tx| {
                s.tree_sel = Some(p3.clone());
                s.tree_menu = Some(crate::app::TreeMenu { path: p3.clone(), x: p.x, y: p.y, is_dir: false });
            }),
        );
    }
    if shown == 0 {
        list = list.child(col().w_full().padding(12.0).child(text(s.t("sidebar.no_files")).font(type_::SECTION).color(t.text_secondary)));
    }
    list
}

fn outline(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let caret_line = s.docs.get(s.active).map(|d| d.edit.line_of_byte(d.edit.focus.min(d.edit.text.len())) as u32);
    let mut list = col().w_full().gap(1.0);
    if s.outline.is_empty() {
        list = list.child(
            col().w_full().padding(12.0).child(text(s.t("sidebar.outline_empty")).font(type_::SECTION).color(t.text_secondary)),
        );
    }
    let q = s.outline_filter.trim().to_lowercase();
    let mut shown = 0usize;
    for (i, item) in s.outline.iter().enumerate() {
        if !q.is_empty() && !item.name.to_lowercase().contains(&q) {
            continue;
        }
        shown += 1;
        if shown > 400 {
            break;
        }
        let on = caret_line == Some(item.line);
        let badge = outline_badge(item.kind);
        let name = item.name.clone();
        let line = item.line as usize + 1;
        let indent = 6.0 + item.depth as f32 * 12.0;
        list = list.child(
            row()
                .key(format!("outline-item-{i}"))
                .role("button")
                .label(&item.name)
                .w_full()
                .h(24.0)
                .items_center()
                .gap(6.0)
                .padding(indent)
                .radius(4.0)
                .fill(if on { p.accent.alpha(0.16) } else { t.card })
                .child(text(badge).font(type_::SECTION).color(p.accent))
                .child(text(&name).font(type_::LABEL).color(if on { t.text } else { t.text_secondary }).grow(1.0))
                .child(text(format!("{line}")).font(type_::SECTION).color(t.text_secondary.alpha(0.7)))
                .on_press(move |s: &mut App| {
                    s.goto_line_col(line, 1);
                }),
        );
    }
    col()
        .w_full()
        .grow(1.0)
        .child(
            row().w_full().h(28.0).items_center().justify_between().padding(10.0)
                .child(text(s.t("sidebar.outline")).font(type_::SECTION).color(t.text_secondary))
                .child(text(format!("{}", s.outline.len())).font(type_::SECTION).color(t.text_secondary)),
        )
        .child(col().key("outline-scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(list))
}

fn outline_badge(kind: u32) -> &'static str {
    match kind {
        0 => "#",
        5 => "C",
        6 | 12 => "ƒ",
        10 => "E",
        11 => "I",
        13 => "v",
        14 => "c",
        23 => "S",
        _ => "•",
    }
}

/// Source Control 面板渲染（源码管理）：
/// 未初始化 Git 仓库时优雅显示空态提示；是仓库时顶部渲染：分支与更多操作行（切换分支 `branches`、刷新、提交弹窗开关）、**提交说明输入框**（按 Enter 直接触发 `git_commit_now()`，点右侧主按钮提交；「Amend」按钮切换 `--amend` 修补上次提交模式；输入框聚焦时若 `git_prompt` 浮层打开则只显示占位提示避免两个输入框同时绑定同一缓冲区 `git_commit`！）。
/// 下方分两个分组列出文件：「已暂存更改 Staged Changes」与「未暂存更改 Changes」，同一文件如果两边都有改动会同时出现两行（对应 git index 的两列状态）。
fn source_control(s: &App, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    if !s.git.is_repo {
        return col()
            .w_full()
            .grow(1.0)
            .child(
                row().w_full().h(28.0).items_center().padding(10.0)
                    .child(text(s.t("sidebar.scm")).font(type_::SECTION).color(t.text_secondary)),
            )
            .child(col().w_full().padding(12.0).child(text(s.t("sidebar.scm_no_repo")).font(type_::SECTION).color(t.text_secondary)));
    }
    // 保留原数组下标 `enumerate()` 的过滤结果：后续 `git_stage_index(index, ...)` / `open_git_diff(index, ...)` 需要用原始 `s.git.files` 下标定位文件，所以遍历的是 `(下标, 引用)` 元组。
    let staged: Vec<(usize, &crate::git::GitFile)> = s.git.files.iter().enumerate().filter(|(_, f)| f.staged()).collect();
    let unstaged: Vec<(usize, &crate::git::GitFile)> = s.git.files.iter().enumerate().filter(|(_, f)| f.unstaged()).collect();

    // While the floating commit prompt owns `git_commit`, keep the sidebar from mounting a
    // second text field over the same buffer (two live inputs would fight over focus).
    let commit_input = if s.git_prompt {
        el()
            .key("scm-commit-idle")
            .w_full()
            .h(24.0)
            .items_center()
            .padding(4.0)
            .child(text(s.t("sidebar.scm_commit_placeholder")).font(type_::SECTION).color(t.text_secondary))
    } else {
        // 提交说明输入框绑定 `App.git_commit` 字符串缓冲区：按 Enter 在 `.on_input_key` 里调 `s.git_commit_now()` 提交，提交成功事件回来后由 `apply_git_event` 清空 `git_commit`。
        text_input(&s.git_commit, type_::MONO_CAPTION)
            .key("scm-commit-input")
            .single_line()
            .grow(1.0)
            .h(24.0)
            .color(t.text)
            .placeholder(s.t("git.commit_placeholder"), t.text_secondary)
            .on_edit(|s: &mut App| &mut s.git_commit)
            .on_input_key(|s: &mut App, ev: &KeyEvent, _tx: &mut Tx| match ev.key {
                Key::Enter => {
                    s.git_commit_now();
                    true
                }
                _ => false,
            })
    };
    let commit_box = col()
        .w_full()
        .gap(4.0)
        .padding(6.0)
        .child(commit_input)
        .child(
            row()
                .w_full()
                .gap(4.0)
                .items_center()
                .child(
                    el()
                        .key("git-commit")
                        .role("button")
                        .label(s.t("sidebar.scm_commit"))
                        .h(22.0)
                        .padding(8.0)
                        .radius(4.0)
                        .center()
                        .fill(if staged.is_empty() { t.control_off } else { p.accent })
                        .child(text(s.t("sidebar.scm_commit")).font(type_::SECTION).color(if staged.is_empty() { t.text_secondary } else { p.bg }))
                        .on_press(|s: &mut App| {
                            s.git_commit_now();
                        }),
                )
                .child(
                    el()
                        .key("git-amend-toggle")
                        .role("button")
                        .label(s.t("git.amend"))
                        .h(22.0)
                        .padding(8.0)
                        .radius(4.0)
                        .center()
                        .fill(if s.git_amend { p.accent } else { t.control_off })
                        .child(text(s.t("git.amend")).font(type_::SECTION).color(if s.git_amend { p.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| s.git_amend = !s.git_amend),
                )
                .child(
                    el()
                        .key("git-diff-all")
                        .role("button")
                        .label(s.t("sidebar.scm_diff_all"))
                        .h(22.0)
                        .padding(8.0)
                        .radius(4.0)
                        .center()
                        .fill(t.control_off)
                        .child(text(s.t("sidebar.scm_diff_all")).font(type_::SECTION).color(t.text_secondary))
                        .on_press(|s: &mut App| s.open_all_git_diffs()),
                ),
        );

    let mut body = col().w_full().gap(1.0);
    if s.git.files.is_empty() {
        body = body.child(col().w_full().padding(12.0).child(text(s.t("sidebar.scm_clean")).font(type_::SECTION).color(t.text_secondary)));
    }
    if !staged.is_empty() {
        body = body.child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .padding(8.0)
                .child(text(s.t("sidebar.scm_staged")).font(type_::SECTION).color(p.success))
                .child(
                    el()
                        .key("git-unstage-all")
                        .role("button")
                        .label(s.t("sidebar.scm_unstage_all"))
                        .h(18.0)
                        .padding(4.0)
                        .radius(3.0)
                        .center()
                        .fill(t.control_off)
                        .child(text(s.t("sidebar.scm_unstage_all")).font(type_::SECTION).color(t.text_secondary))
                        .on_press(|s: &mut App| s.git_unstage_everything()),
                ),
        );
        for (i, f) in staged {
            body = body.child(git_row(s, i, f, true, t));
        }
    }
    if !unstaged.is_empty() {
        body = body.child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .padding(8.0)
                .child(text(s.t("sidebar.scm_changes")).font(type_::SECTION).color(p.warning))
                .child(
                    row()
                        .gap(4.0)
                        .child(
                            el()
                                .key("git-discard-all")
                                .role("button")
                                .label(s.t("sidebar.scm_discard_all"))
                                .h(18.0)
                                .padding(4.0)
                                .radius(3.0)
                                .center()
                                .fill(t.control_off)
                                .child(text(s.t("sidebar.scm_discard_all")).font(type_::SECTION).color(p.error))
                                .on_press(|s: &mut App| s.git_ask_discard_all()),
                        )
                        .child(
                            el()
                                .key("git-stage-all")
                                .role("button")
                                .label(s.t("sidebar.scm_stage_all"))
                                .h(18.0)
                                .padding(4.0)
                                .radius(3.0)
                                .center()
                                .fill(t.control_off)
                                .child(text(s.t("sidebar.scm_stage_all")).font(type_::SECTION).color(t.text_secondary))
                                .on_press(|s: &mut App| s.git_stage_everything()),
                        ),
                ),
        );
        for (i, f) in unstaged {
            body = body.child(git_row(s, i, f, false, t));
        }
    }
    // Recent commits: filterable, paginated list; click opens a read-only patch tab.
    let mut history = col().w_full().gap(1.0).padding(4.0);
    if !s.git_log.is_empty() {
        let q = s.git_log_filter.text.trim().to_lowercase();
        let filtered: Vec<&crate::git::GitLogEntry> = s
            .git_log
            .iter()
            .filter(|e| q.is_empty() || format!("{} {} {}", e.hash, e.author, e.subject).to_lowercase().contains(&q))
            .collect();
        let limit = s.git_log_limit.max(8);
        let head = row()
            .w_full()
            .items_center()
            .gap(6.0)
            .padding(4.0)
            .child(text(s.t("sidebar.scm_history")).font(type_::SECTION).color(t.text_secondary).grow(1.0))
            .child(
                text(format!("{}/{}", filtered.len().min(limit), filtered.len()))
                    .font(type_::MONO_CAPTION)
                    .color(t.text_secondary.alpha(0.7)),
            );
        history = history
            .child(head)
            .child(
                text_input(&s.git_log_filter, type_::MONO_CAPTION)
                    .key("git-log-filter")
                    .single_line()
                    .w_full()
                    .h(22.0)
                    .color(t.text)
                    .placeholder(s.t("git.log_filter_ph"), t.text_secondary)
                    .on_edit(|s: &mut App| &mut s.git_log_filter),
            );
        if filtered.is_empty() {
            history = history.child(text(s.t("git.log_none")).font(type_::SECTION).color(t.text_secondary).padding(6.0));
        }
        let lane_colors = [p.accent, p.control, p.type_, p.success, p.warning];
        for (i, entry) in filtered.iter().take(limit).enumerate() {
            let h = entry.hash.clone();
            let subj = entry.subject.clone();
            let full = format!("{} — {}", entry.subject, entry.author);
            let mut graph = row().items_center().gap(0.0).h(18.0);
            if entry.graph.is_empty() {
                graph = graph.child(text("●").font(type_::MONO_CAPTION).color(p.accent));
            } else {
                for cell in &entry.graph {
                    let col = lane_colors[cell.lane % lane_colors.len()];
                    graph = graph.child(text(cell.glyph.to_string()).font(type_::MONO_CAPTION).color(col));
                }
            }
            history = history.child(
                row()
                    .key(format!("git-log-{i}"))
                    .role("button")
                    .label(&full)
                    .w_full()
                    .h(22.0)
                    .items_center()
                    .gap(6.0)
                    .padding(6.0)
                    .radius(4.0)
                    .fill(t.card)
                    .hover_fill(t.control_off)
                    .child(graph)
                    .child(text(h.clone()).font(type_::MONO_CAPTION).color(p.accent))
                    .child(text(&full).font(type_::LABEL).color(t.text).grow(1.0))
                    .on_press(move |s: &mut App| s.open_commit_patch(&h, &subj)),
            );
        }
        if filtered.len() > limit {
            history = history.child(
                el()
                    .key("git-log-more")
                    .role("button")
                    .label(s.t("git.log_more"))
                    .w_full()
                    .h(22.0)
                    .center()
                    .radius(4.0)
                    .fill(t.control_off)
                    .hover_fill(t.hover)
                    .child(text(s.t("git.log_more")).font(type_::SECTION).color(p.text))
                    .on_press(|s: &mut App| s.git_log_limit = s.git_log_limit.saturating_add(20)),
            );
        }
    }
    if !s.git_log.is_empty() {
        body = body.child(el().w_full().h(1.0).fill(t.control_off)).child(history);
    }
    let mut scm_head = row()
        .w_full()
        .h(28.0)
        .items_center()
        .justify_between()
        .padding(10.0)
        .child(text(s.t("sidebar.scm")).font(type_::SECTION).color(t.text_secondary));
    if let Some(branch) = &s.git.branch {
        let sf = s.surface_style();
        scm_head = scm_head.child(
            el()
                .key("branch-switch")
                .role("button")
                .label(s.t("branches.title"))
                .h(20.0)
                .padding(6.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .center()
                .fill(t.control_off)
                .hover_fill(t.hover)
                .child(text(format!("⎇ {branch}")).font(type_::SECTION).color(p.accent))
                .on_press(|s: &mut App| s.open_branches()),
        );
    }
    col()
        .key("scm-panel")
        .w_full()
        .grow(1.0)
        .child(scm_head)
        .child(commit_box)
        .child(col().key("scm-scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(body))
}

/// 渲染 Git 变更列表中的一行：左侧彩色状态字母（`M` 修改黄、A/?/U 新增绿、`D` 删除红、`R` 重命名蓝）、文件名（点文件名本身直接打开该文件），右侧三个操作按钮：「Diff」查看改动对比（传 `staged_section` 决定对比 HEAD↔index 还是 index↔worktree）、「暂存/取消暂存」切换按钮、仅未暂存区多出的「放弃更改」按钮（点击设置 `git_discard` 弹出危险确认框，绝不一点就删！）。
fn git_row(s: &App, index: usize, f: &crate::git::GitFile, staged_section: bool, t: &tok::Theme) -> El {
    let p = s.palette_colors();
    let name = f.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.path.to_string_lossy().to_string());
    let color = match f.badge() {
        'M' => p.warning,
        'A' | '?' | 'U' => p.success,
        'D' => p.error,
        'R' => p.info,
        _ => p.error,
    };
    let full = s.root.join(&f.path);
    let small = |key: String, label: &str, primary: bool| {
        el()
            .key(key)
            .role("button")
            .label(label)
            .h(18.0)
            .padding(4.0)
            .radius(3.0)
            .center()
            .fill(if primary { p.accent } else { t.control_off })
            .child(text(label).font(type_::SECTION).color(if primary { p.bg } else { t.text_secondary }))
    };
    let diff_key = if staged_section { format!("git-diff-staged-{index}") } else { format!("git-diff-{index}") };
    let toggle_label = if staged_section { s.t("sidebar.scm_unstage") } else { s.t("sidebar.scm_stage") };
    let toggle_key = if staged_section { format!("git-unstage-{index}") } else { format!("git-stage-{index}") };
    let diff_btn = small(diff_key, s.t("sidebar.scm_diff"), false).on_press(move |s: &mut App| s.open_git_diff(index, staged_section));
    let toggle_btn = small(toggle_key, toggle_label, !staged_section).on_press(move |s: &mut App| s.git_stage_index(index, staged_section));
    let open_btn = row()
        .key(format!("git-open-{index}"))
        .role("button")
        .label(&name)
        .grow(1.0)
        .h(22.0)
        .items_center()
        .gap(4.0)
        .fill(t.card.alpha(0.0))
        .hover_fill(t.control_off)
        .child(text(f.badge().to_string()).font(type_::MONO_CAPTION).color(color))
        .child(text(&name).font(type_::LABEL).color(t.text).grow(1.0))
        .on_press(move |s: &mut App| {
            if full.is_file() {
                s.open(&full);
            }
        });
    let mut r = row()
        .key(format!("git-file-{index}"))
        .role("group")
        .label(&name)
        .w_full()
        .h(24.0)
        .items_center()
        .gap(4.0)
        .padding(6.0)
        .radius(4.0)
        .fill(t.card)
        .hover_fill(t.control_off)
        .child(open_btn)
        .child(diff_btn)
        .child(toggle_btn);
    if !staged_section {
        r = r.child(small(format!("git-discard-{index}"), s.t("sidebar.scm_discard"), false).on_press(move |s: &mut App| s.git_ask_discard(index)));
    }
    r
}
