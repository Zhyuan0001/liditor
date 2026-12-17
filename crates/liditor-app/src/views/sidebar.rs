//! The left sidebar: Explorer (file tree), Outline and a Source Control placeholder.

use std::path::{Path, PathBuf};

use rune::tok::{self, type_};
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text, text_input};

use liditor_ui::theme;

use crate::app::App;
use crate::files::{FsKind, is_text_file, name_of};

/// Small colored file-type badge (letter/glyph in a tinted rounded square).
pub(crate) fn file_badge(name: &str, p: &theme::Palette, sf: &theme::Surface) -> El {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let (glyph, color): (&str, rune::Color) = match ext.as_str() {
        "rs" => ("R", p.warning),
        "md" | "markdown" => ("M", p.info),
        "toml" => ("T", p.warning),
        "json" | "jsonc" => ("{}", p.warning),
        "py" | "pyi" => ("Py", p.success),
        "c" | "h" => ("C", p.info),
        "cpp" | "cc" | "cxx" | "hpp" | "hh" => ("C+", p.info),
        "js" | "mjs" | "cjs" | "jsx" => ("JS", p.warning),
        "ts" | "tsx" => ("TS", p.info),
        "go" => ("Go", p.info),
        "yaml" | "yml" => ("Y", p.control),
        "sh" | "bash" | "zsh" => ("$", p.success),
        "html" | "htm" => ("<>", p.error),
        "css" | "scss" => ("#", p.accent),
        "txt" | "log" | "lock" => ("≡", p.muted),
        _ => ("•", p.muted),
    };
    el()
        .size(16.0, 16.0)
        .radius(if sf.modern { 4.5 } else { 2.0 })
        .fill(color.alpha(0.18))
        .center()
        .child(text(glyph).font(type_::MONO_CAPTION).color(color))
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
    let active = s.sidebar_tab == tab;
    let p = s.palette_colors();
    let sf = s.surface_style();
    let label = s.t(tab.label_key());
    el()
        .key(format!("side-tab-{}", tab.id()))
        .role("button")
        .label(label)
        .h(24.0)
        .grow(1.0)
        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
        .center()
        .fill(if active {
            p.accent
        } else if sf.modern {
            p.text.alpha(0.05)
        } else {
            t.bg
        })
        .child(text(label).font(type_::SECTION).color(if active { p.bg } else { t.text_secondary }))
        .on_press(move |s: &mut App| {
            if s.sidebar_tab == tab && s.sidebar_open {
                s.sidebar_tab = tab;
            } else {
                s.sidebar_tab = tab;
                s.sidebar_open = true;
            }
        })
}

fn tree_button<F>(key: &str, label: &str, glyph: &str, t: &tok::Theme, f: F) -> El
where
    F: Fn(&mut App, &mut Tx) + 'static,
{
    el()
        .key(key)
        .role("button")
        .label(label)
        .size(22.0, 22.0)
        .radius(4.0)
        .center()
        .fill(t.control_off)
        .hover_fill(t.card)
        .child(text(glyph).font(type_::SECTION).color(t.text_secondary))
        .on_press_tx(f)
}

pub(crate) fn sidebar(s: &App, t: &tok::Theme) -> El {
    let mut tabs = row().w_full().h(28.0).gap(2.0).padding(4.0);
    for tab in SidebarTab::ALL {
        tabs = tabs.child(tab_button(s, tab, t));
    }

    let content = match s.sidebar_tab {
        SidebarTab::Explorer => explorer(s, t),
        SidebarTab::Outline => outline(s, t),
        SidebarTab::SourceControl => source_control(s, t),
    };

    let sf = s.surface_style();
    let p = s.palette_colors();
    let mut panel = col().key("sidebar").w(crate::views::SIDEBAR_W).h_full();
    panel = if sf.modern && s.glass_on() {
        panel
            .fill(p.surface.alpha(0.62))
            .backdrop_blur(sf.blur)
            .border_sides([0.0, 0.0, 0.0, 1.0], p.text.alpha(0.07))
    } else if sf.modern {
        panel.fill(p.surface).border_sides([0.0, 0.0, 0.0, 1.0], p.text.alpha(0.07))
    } else {
        panel.fill(t.card)
    };
    panel.child(tabs).child(content)
}

fn explorer(s: &App, t: &tok::Theme) -> El {
    let sel = s.tree_sel.clone();
    let root = s.root.clone();
    let new_target = sel.clone().filter(|p| p.is_dir()).unwrap_or_else(|| {
        sel.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| s.root.clone())
    });
    let target_file = new_target.clone();
    let target_dir = new_target;
    let rename_target = sel.clone().unwrap_or_else(|| s.root.clone());
    let delete_target = sel.clone().unwrap_or_else(|| s.root.clone());

    let toolbar = row()
        .w_full()
        .h(28.0)
        .gap(2.0)
        .padding(4.0)
        .child(tree_button("tree-new-file", s.t("sidebar.new_file"), "新", t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::NewFile, target_file.clone(), "untitled.md", tx);
        }))
        .child(tree_button("tree-new-dir", s.t("sidebar.new_folder"), "夹", t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::NewDir, target_dir.clone(), "new-folder", tx);
        }))
        .child(tree_button("tree-rename", s.t("sidebar.rename"), "改", t, move |s: &mut App, tx: &mut Tx| {
            let name = name_of(&rename_target);
            s.open_fs_prompt(FsKind::Rename, rename_target.clone(), &name, tx);
        }))
        .child(tree_button("tree-delete", s.t("sidebar.delete"), "删", t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::Delete, delete_target.clone(), "", tx);
        }));

    let header = row()
        .w_full()
        .h(28.0)
        .items_center()
        .justify_between()
        .padding(10.0)
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(text(s.t("sidebar.files")).font(type_::SECTION).color(t.text_secondary))
                .child(
                    text(s.root.file_name().and_then(|n| n.to_str()).unwrap_or(""))
                        .font(type_::SECTION)
                        .color(t.text_secondary.alpha(0.75)),
                ),
        )
        .child(text(format!("{}", s.files.len())).font(type_::SECTION).color(t.text_secondary.alpha(0.8)));

    let q = s.tree_filter.text.trim().to_lowercase();
    let tree = if s.files.is_empty() {
        col().w_full().padding(12.0).child(text(s.t("sidebar.no_files")).font(type_::SECTION).color(t.text_secondary))
    } else if !q.is_empty() {
        filtered_tree(s, &q, t)
    } else {
        tree_dir(s, &root, t, 0)
    };
    let filter = text_input(&s.tree_filter, type_::MONO_CAPTION)
        .key("tree-filter")
        .single_line()
        .w_full()
        .h(24.0)
        .color(t.text)
        .placeholder(s.t("tree.filter_placeholder"), t.text_secondary)
        .on_edit(|s: &mut App| &mut s.tree_filter);

    col()
        .w_full()
        .grow(1.0)
        .child(header)
        .child(row().w_full().padding(4.0).child(filter))
        .child(toolbar)
        .child(col().key("tree-scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(tree.grow(1.0)))
}

/// Flat list of workspace files whose relative path contains `q` (case-insensitive).
fn filtered_tree(s: &App, q: &str, t: &tok::Theme) -> El {
    let mut list = col().w_full().gap(1.0);
    let mut shown = 0usize;
    for p in &s.files {
        let rel = p.strip_prefix(&s.root).unwrap_or(p).to_string_lossy().to_string();
        if !rel.to_lowercase().contains(q) {
            continue;
        }
        if shown >= 300 {
            break;
        }
        shown += 1;
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let open = s.docs.iter().any(|d| d.path.as_deref() == Some(p.as_path()));
        let path = p.clone();
        let pal = s.palette_colors();
        let sf = s.surface_style();
        let mark = if s.config.file_icons {
            file_badge(&name, &pal, &sf)
        } else {
            text("·").font(type_::SECTION).color(t.text_secondary)
        };
        list = list.child(
            row()
                .key(format!("tree-file-{}", p.to_string_lossy()))
                .role("treeitem")
                .label(&name)
                .w_full()
                .h(24.0)
                .items_center()
                .gap(4.0)
                .padding(8.0)
                .radius(4.0)
                .fill(if open { t.control_off } else { t.card })
                .child(mark)
                .child(text(rel).font(type_::LABEL).color(if open { t.text } else { t.text_secondary }))
                .on_press(move |s: &mut App| {
                    s.tree_sel = Some(path.clone());
                    s.open_preview(&path);
                }),
        );
    }
    if shown == 0 {
        list = list.child(col().w_full().padding(12.0).child(text(s.t("sidebar.no_files")).font(type_::SECTION).color(t.text_secondary)));
    }
    list
}

/// Lazy file tree: each directory is read only when it is expanded. Hidden entries, `target`,
/// `node_modules` and `.git` are skipped; at most 300 entries per directory and depth 12.
pub(crate) fn tree_dir(s: &App, dir: &Path, t: &tok::Theme, depth: usize) -> El {
    let mut list = col().w_full().gap(1.0);
    if depth > 12 {
        return list;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return list };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    crate::files::sort_tree_entries(&mut entries, s.config.tree_sort);
    let mut shown = 0usize;
    for p in entries {
        if shown >= 300 {
            break;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        let selected = s.tree_sel.as_deref() == Some(p.as_path());
        let indent = 4.0 + depth as f32 * 10.0;
        if p.is_dir() {
            let expanded = s.tree_expanded.contains(&p);
            let mark = if expanded { "▾" } else { "▸" };
            let path = p.clone();
            let row_el = row()
                .key(format!("tree-dir-{}", p.to_string_lossy()))
                .role("treeitem")
                .label(&name)
                .w_full()
                .h(24.0)
                .items_center()
                .gap(4.0)
                .padding(indent)
                .radius(4.0)
                .fill(if selected { t.control_off } else { t.card })
                .child(text(mark).font(type_::SECTION).color(t.text_secondary))
                .child(text(&name).font(type_::LABEL).color(if selected { t.text } else { t.text_secondary }))
                .on_press(move |s: &mut App| {
                    s.tree_sel = Some(path.clone());
                    if s.tree_expanded.contains(&path) {
                        s.tree_expanded.remove(&path);
                    } else {
                        s.tree_expanded.insert(path.clone());
                    }
                });
            list = list.child(row_el);
            if expanded {
                list = list.child(tree_dir(s, &p, t, depth + 1));
            }
            shown += 1;
        } else if is_text_file(&p) {
            let path = p.clone();
            let open = s.docs.iter().any(|d| d.path.as_deref() == Some(path.as_path()));
            let pal = s.palette_colors();
            let sf = s.surface_style();
            let mark = if s.config.file_icons {
                file_badge(&name, &pal, &sf)
            } else {
                text("·").font(type_::SECTION).color(t.text_secondary)
            };
            let detail = if s.config.tree_details {
                std::fs::metadata(&p).ok().filter(|m| m.is_file()).map(|m| crate::files::size_label(m.len()))
            } else {
                None
            };
            let mut row_el = row()
                .key(format!("tree-file-{}", p.to_string_lossy()))
                .role("treeitem")
                .label(&name)
                .w_full()
                .h(24.0)
                .items_center()
                .gap(4.0)
                .padding(indent)
                .radius(4.0)
                .fill(if selected || open { t.control_off } else { t.card })
                .child(mark)
                .child(text(&name).font(type_::LABEL).color(if open { t.text } else { t.text_secondary }).grow(1.0));
            if let Some(detail) = detail {
                row_el = row_el.child(text(detail).font(type_::SECTION).color(t.text_secondary.alpha(0.7)));
            }
            list = list.child(row_el.on_press(move |s: &mut App| {
                s.tree_sel = Some(path.clone());
                s.open_preview(&path);
            }));
            shown += 1;
        }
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
    let staged: Vec<(usize, &crate::git::GitFile)> = s.git.files.iter().enumerate().filter(|(_, f)| f.staged()).collect();
    let unstaged: Vec<(usize, &crate::git::GitFile)> = s.git.files.iter().enumerate().filter(|(_, f)| f.unstaged()).collect();

    let commit_input = text_input(&s.git_commit, type_::MONO_CAPTION)
        .key("git-commit-input")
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
        });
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
    // Recent commits: click opens a read-only patch tab.
    let mut history = col().w_full().gap(1.0).padding(4.0);
    if !s.git_log.is_empty() {
        history = history.child(text(s.t("sidebar.scm_history")).font(type_::SECTION).color(t.text_secondary).padding(4.0));
        for (i, (hash, author, subject)) in s.git_log.iter().enumerate() {
            let h = hash.clone();
            let subj = subject.clone();
            let full = format!("{subject} — {author}");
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
                    .child(text(hash.clone()).font(type_::MONO_CAPTION).color(p.accent))
                    .child(text(&full).font(type_::LABEL).color(t.text).grow(1.0))
                    .on_press(move |s: &mut App| s.open_commit_patch(&h, &subj)),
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
