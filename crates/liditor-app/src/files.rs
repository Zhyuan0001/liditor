//! Workspace scanning, file pickers and the new/rename/delete prompts.
//!
//! 中文模块导读（工作区文件扫描、字体列表探测、系统文件对话框与文件树增删改）：
//! - 两大职责：① 纯函数与配置辅助（文件分类 `file_kind` 与二进制嗅探 `looks_binary`、目录遍历 `scan_files`、排序 `sort_tree_entries`、字体栈拼装 `mono_stack` 与系统已装字体枚举 `discover_local_fonts`）；② 与 `App` 交互的文件操作（打开文件/文件夹系统对话框、另存为、左侧文件树的右键新建/重命名/删除及对应的小输入框 `FsPrompt`）。

use std::path::{Path, PathBuf};

use liditor_core::glob::walk_files;
use liditor_ui::i18n::tr;
use rune::{FileDialogOptions, TextEdit, Tx};

use crate::app::App;

/// UI sans font stack handed back whenever a monospace pick is applied.
#[cfg(windows)]
pub(crate) const SANS_FONTS: &str = "\"Segoe UI\", \"Microsoft YaHei UI\", \"Microsoft YaHei\", sans-serif";
#[cfg(not(windows))]
pub(crate) const SANS_FONTS: &str = "Ubuntu, \"Noto Sans CJK SC\", \"Noto Sans\", \"DejaVu Sans\", \"Liberation Sans\", sans-serif";

const SYSTEM_MONO: &str = if cfg!(windows) {
    "\"Cascadia Mono\", \"Consolas\", \"Microsoft YaHei UI\", monospace"
} else {
    "ui-monospace, \"DejaVu Sans Mono\", monospace"
};

/// Monospace picks in the same order as `liditor_core::config::MONO_NAMES`.
pub(crate) const MONO_FAMILIES: [(&str, &str); 9] = [
    ("system", SYSTEM_MONO),
    ("dejavu", "\"DejaVu Sans Mono\", monospace"),
    ("liberation", "\"Liberation Mono\", monospace"),
    ("noto", "\"Noto Sans Mono\", monospace"),
    ("lmmono", "\"Latin Modern Mono\", monospace"),
    ("jetbrains", "\"JetBrains Mono\", \"DejaVu Sans Mono\", monospace"),
    ("fira", "\"Fira Code\", \"DejaVu Sans Mono\", monospace"),
    ("cascadia", "\"Cascadia Code\", \"Cascadia Mono\", monospace"),
    ("sfmono", "\"SF Mono\", \"Menlo\", \"DejaVu Sans Mono\", monospace"),
];

pub(crate) fn mono_family(i: usize) -> &'static str {
    MONO_FAMILIES[i % MONO_FAMILIES.len()].1
}

fn push_font_list(parts: &mut Vec<String>, raw: &str) {
    for name in raw.split(',') {
        let n = name.trim().trim_matches('"').trim_matches('\'');
        if !n.is_empty() {
            parts.push(format!("\"{}\"", n.replace('"', "")));
        }
    }
}

/// Compose the editor font stack: a custom primary list (Latin/monospace first), then a custom
/// CJK/fallback list (or a sensible platform default), then generic `monospace`. With neither
/// custom field set the preset stack is returned unchanged.
/// 拼装 CSS 风格的字体回退栈字符串（如 `"JetBrains Mono", "Microsoft YaHei UI", monospace`）：用户自定义主字体优先，缺省回落预设字体，再补上中文字体回退（Windows 用微软雅黑，Linux 用 Noto Sans CJK）——**西文代码用等宽编程字体渲染、汉字自动回退到中文字体**，不会出现中文方块豆腐块。
pub(crate) fn mono_stack(preset: usize, primary: Option<&str>, fallback: Option<&str>) -> String {
    let primary = primary.map(str::trim).filter(|s| !s.is_empty());
    let fallback = fallback.map(str::trim).filter(|s| !s.is_empty());
    if primary.is_none() && fallback.is_none() {
        return mono_family(preset).to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    match primary {
        Some(p) => push_font_list(&mut parts, p),
        None => parts.push(mono_family(preset).trim_end_matches(", monospace").to_string()),
    }
    match fallback {
        Some(f) => push_font_list(&mut parts, f),
        None if cfg!(windows) => {
            parts.push("\"Microsoft YaHei UI\", \"Microsoft YaHei\"".to_string());
        }
        None => {
            parts.push("\"Noto Sans CJK SC\", \"Noto Sans CJK TC\"".to_string());
        }
    }
    parts.push("monospace".to_string());
    parts.join(", ")
}

/// Local font families offered in Settings: `fc-list` on Unix, the Registry on Windows, with a
/// curated fallback list when neither is available.
/// 枚举操作系统里已安装的字体名称（供设置页字体下拉选择）：
/// Windows 下查询注册表 `HKLM\SOFTWARE\...\Fonts` 并剥掉名字尾巴的 `(TrueType)` 等后缀；Linux/macOS 下执行 `fc-list : family` 取逗号前第一个家族名。最后排序、去重、截断到最多 160 个，查不到时给一份常见编程字体兜底列表。它在后台线程执行（见 `app::setup`），不卡首屏。
pub(crate) fn discover_local_fonts() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(out) = liditor_core::process::hidden_command("reg")
            .args(["query", "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts"])
            .output()
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some((name, _)) = line.split_once("REG_SZ") {
                    let mut n = name.trim().to_string();
                    for suffix in [" (TrueType)", " (OpenType)", " (All res)", " (TrueType Collection)"] {
                        if let Some(stripped) = n.strip_suffix(suffix) {
                            n = stripped.trim().to_string();
                        }
                    }
                    if !n.is_empty() && n.len() < 80 {
                        names.push(n);
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(out) = liditor_core::process::hidden_command("fc-list").args([":", "family"]).output() {
            if out.status.success() {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    if let Some(first) = line.split(',').next() {
                        let n = first.trim();
                        if !n.is_empty() && n.len() < 80 {
                            names.push(n.to_string());
                        }
                    }
                }
            }
        }
    }
    names.sort_by(|a, b| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()));
    names.dedup();
    if names.is_empty() {
        names = ["Cascadia Code", "Consolas", "JetBrains Mono", "Fira Code", "DejaVu Sans Mono", "Liberation Mono",
            "Noto Sans Mono", "Noto Sans CJK SC", "Microsoft YaHei UI", "SF Mono", "Menlo", "Source Code Pro"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    }
    names.truncate(160);
    names
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn rename_dir_updates_descendant_tabs_and_keeps_dirty_buffers() {
        let _io = crate::app::SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("liditor-fs-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub/nested")).unwrap();
        std::fs::create_dir_all(dir.join("sub-other")).unwrap();
        std::fs::write(dir.join("sub/a.txt"), "clean a\n").unwrap();
        std::fs::write(dir.join("sub/nested/b.txt"), "dirty b disk\n").unwrap();
        std::fs::write(dir.join("sub-other/trap.txt"), "sibling\n").unwrap();
        std::fs::write(dir.join("existing.txt"), "do not overwrite me\n").unwrap();

        let mut app = crate::app::test_app(&dir);
        app.open(&dir.join("sub/a.txt"));
        app.open(&dir.join("sub/nested/b.txt"));
        app.open(&dir.join("sub-other/trap.txt"));
        // Dirty the b.txt tab's buffer in memory.
        let b_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(dir.join("sub/nested/b.txt").as_path())).unwrap();
        { let e = &mut app.docs[b_idx].edit; let n = e.text.len(); e.set_selection(0, n); }
        app.docs[b_idx].edit.insert("unsaved memory text");
        app.docs[b_idx].dirty = true;
        app.tree_expanded.insert(dir.join("sub"));
        app.tree_expanded.insert(dir.join("sub/nested"));

        app.rename_fs_entry(&dir.join("sub"), "renamed");

        assert!(dir.join("renamed/a.txt").is_file() && dir.join("renamed/nested/b.txt").is_file());
        assert!(dir.join("sub-other/trap.txt").is_file(), "sibling folder with shared string prefix must not be touched");
        assert!(app.docs.iter().any(|d| d.path.as_deref() == Some(dir.join("renamed/a.txt").as_path())));
        let b_doc = app.docs.iter().find(|d| d.path.as_deref() == Some(dir.join("renamed/nested/b.txt").as_path())).expect("renamed descendant path in open tabs");
        assert!(b_doc.dirty && b_doc.edit.text == "unsaved memory text", "in-memory unsaved text must survive rename");
        assert!(app.tree_expanded.contains(&dir.join("renamed")) && app.tree_expanded.contains(&dir.join("renamed/nested")));
        assert!(!app.tree_expanded.iter().any(|p| p.starts_with(dir.join("sub"))), "old expanded prefix removed");

        // Existing destination must never be clobbered on Unix.
        let a_tab_before = dir.join("renamed/a.txt");
        std::fs::write(dir.join("renamed/existing.txt"), "sibling name collision\n").unwrap();
        app.rename_fs_entry(&a_tab_before, "existing.txt");
        assert!(a_tab_before.is_file());
        assert_eq!(std::fs::read_to_string(dir.join("existing.txt")).unwrap(), "do not overwrite me\n");

        // Path separators / traversal in typed name are rejected.
        app.rename_fs_entry(&a_tab_before, "../escape.txt");
        assert!(a_tab_before.is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_dir_closes_clean_descendants_but_keeps_dirty_tabs() {
        let _io = crate::app::SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("liditor-fs-delete-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/clean.txt"), "clean\n").unwrap();
        std::fs::write(dir.join("sub/dirty.txt"), "dirty disk\n").unwrap();
        std::fs::write(dir.join("other.txt"), "other\n").unwrap();

        let mut app = crate::app::test_app(&dir);
        app.open(&dir.join("sub/clean.txt"));
        app.open(&dir.join("sub/dirty.txt"));
        app.open(&dir.join("other.txt"));
        let dirty_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(dir.join("sub/dirty.txt").as_path())).unwrap();
        { let e = &mut app.docs[dirty_idx].edit; let n = e.text.len(); e.set_selection(0, n); }
        app.docs[dirty_idx].edit.insert("keep my unsaved edits");
        app.docs[dirty_idx].dirty = true;
        app.active = dirty_idx;
        app.split = Some(dirty_idx);
        app.split_extra = Some(app.docs.iter().position(|d| d.path.as_deref() == Some(dir.join("sub/clean.txt").as_path())).unwrap());

        app.delete_fs_entry(&dir.join("sub"));

        assert!(!dir.join("sub").exists(), "directory deleted on disk");
        assert!(app.docs.iter().all(|d| d.path.as_deref() != Some(dir.join("sub/clean.txt").as_path())), "clean child tab closed");
        let kept = app.docs.iter().find(|d| d.path.as_deref() == Some(dir.join("sub/dirty.txt").as_path())).expect("dirty buffer must be kept open");
        assert!(kept.dirty && kept.edit.text == "keep my unsaved edits");
        assert!(app.docs.iter().any(|d| d.path.as_deref() == Some(dir.join("other.txt").as_path())));
        assert!(app.active < app.docs.len());
        if let Some(sp) = app.split {
            assert!(sp < app.docs.len() && sp != app.active);
        }
        if let Some(ex) = app.split_extra {
            assert!(ex < app.docs.len() && Some(ex) != app.split && ex != app.active);
        }
        assert_eq!(app.split_extra, None, "split_extra pointed at removed clean tab -> None");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mono_stack_composes_primary_fallback_and_preset() {
        assert_eq!(mono_stack(0, None, None), mono_family(0));
        let s = mono_stack(0, Some("JetBrains Mono, Fira Code"), Some("Microsoft YaHei UI"));
        assert!(s.starts_with("\"JetBrains Mono\", \"Fira Code\", \"Microsoft YaHei UI\""));
        assert!(s.ends_with(", monospace"));
        let only_primary = mono_stack(1, Some("Fira Code"), None);
        assert!(only_primary.starts_with("\"Fira Code\""));
        assert!(only_primary.contains("Noto Sans CJK") || only_primary.contains("Microsoft YaHei"));
    }
}

/// Well-known extensionless / dot-prefixed text files that editors should treat as text.
const KNOWN_TEXT_NAMES: &[&str] = &[
    "makefile", "dockerfile", "containerfile", "justfile", "procfile", "gemfile", "rakefile", "vagrantfile", "license",
    "licence", "copying", "readme", "changelog", "authors", "notice", ".gitignore", ".gitattributes", ".editorconfig",
    ".env", ".npmrc", ".prettierrc", ".eslintrc", ".babelrc", ".dockerignore",
];

fn is_text_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt" | "lock" | "mermaid" | "csv" | "tsv" | "log" | "env" | "md" | "markdown" | "json" | "jsonc" | "toml"
            | "yml" | "yaml" | "ini" | "cfg" | "conf" | "properties" | "xml" | "html" | "htm" | "css" | "scss" | "less"
            | "m" | "mm"
    )
}

/// Image formats the built-in image viewer can decode (PNG/JPEG/GIF/WebP/BMP/ICO/AVIF/JXL/SVG).
pub(crate) fn is_image_file(p: &Path) -> bool {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" | "svgz" | "avif" | "jxl")
}

/// Coarse file category used by the explorer (badges and row styling) and by `App::open`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileKind {
    /// Known text / source file (editable in the code editor).
    Text,
    /// Decodable image shown by the read-only image viewer.
    Image,
    /// Everything else: opaque/binary files (shown read-only) or unknown text formats.
    Other,
}

/// Classify a file by name/extension only (no content read) so tree rows can call it every frame.
pub(crate) fn file_kind(p: &Path) -> FileKind {
    if is_image_file(p) {
        return FileKind::Image;
    }
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    if KNOWN_TEXT_NAMES.contains(&name.as_str()) {
        return FileKind::Text;
    }
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    if is_text_extension(ext) || rune_kit::syntax::lang_for_path(&p.to_string_lossy()).is_some() {
        return FileKind::Text;
    }
    FileKind::Other
}

/// Heuristic binary sniff for files without a known text extension: NUL bytes or a high share of
/// control bytes in the first 8 KiB mean "do not decode as text".
pub(crate) fn looks_binary(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(8192)];
    if head.is_empty() {
        return false;
    }
    if head.contains(&0) {
        return true;
    }
    let control = head.iter().filter(|b| **b < 0x09 || (**b > 0x0D && **b < 0x20)).count();
    control * 10 > head.len()
}

/// Read up to 8 KiB of `path` and run [`looks_binary`].
pub(crate) fn file_looks_binary(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 8192];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    looks_binary(&head[..n])
}

/// Order explorer entries: directories first, then by name ascending or newest modified first.
/// 文件树排序：永远「目录排在文件前面」（`bd.cmp(&ad)` 降序布尔），同组内再按文件名或最后修改时间（新的在前）排。
pub(crate) fn sort_tree_entries(entries: &mut [PathBuf], sort: liditor_core::config::TreeSort) {
    entries.sort_by(|a, b| {
        let ad = a.is_dir();
        let bd = b.is_dir();
        bd.cmp(&ad).then_with(|| match sort {
            liditor_core::config::TreeSort::Name => a.file_name().cmp(&b.file_name()),
            liditor_core::config::TreeSort::Modified => {
                let am = std::fs::metadata(a).and_then(|m| m.modified()).ok();
                let bm = std::fs::metadata(b).and_then(|m| m.modified()).ok();
                bm.cmp(&am).then_with(|| a.file_name().cmp(&b.file_name()))
            }
        })
    });
}

/// Human-readable file size for the explorer's optional details ("N B", "N.N KB", "N.N MB").
pub(crate) fn size_label(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{:.1} MB", b / MB)
    }
}

/// Scan the workspace for files (capped at 600, hidden/gitignored paths skipped) for quick open,
/// the explorer count and default-file selection. The explorer tree itself reads directories
/// lazily and shows every entry except `.git`.
/// 递归扫描工作区收集文件列表：调用 `core::glob::walk_files`（遵循 `.gitignore`，跳过 `.git`/`target`/`node_modules` 与隐藏项，最多 600 个文件、最大深度 5 层），不再按扩展名白名单过滤。
pub(crate) fn scan_files(root: &Path) -> Vec<PathBuf> {
    walk_files(root, 600, Some(5)).into_iter().collect()
}

pub(crate) fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string_lossy().to_string())
}

pub(crate) fn pretty(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replacen('\\', "/", usize::MAX)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FsKind {
    NewFile,
    NewDir,
    Rename,
    Delete,
}

pub(crate) struct FsPrompt {
    pub kind: FsKind,
    pub input: TextEdit,
    pub target: PathBuf,
}

/// 弹出操作系统原生「打开文件」对话框（`tx.open_file` 异步回调）：回调里注意签名是闭包 `|s: &mut App, result, _|`，拿到结果时直接操作最新的 `&mut App` 调 `s.open(&path)`，天然线程安全。
pub(crate) fn pick_file(s: &mut App, tx: &mut Tx) {
    let title = s.t("menu.file.open_file").to_string();
    let options = FileDialogOptions { title, directory: Some(s.root.clone()), ..Default::default() };
    tx.open_file(options, |s: &mut App, result, _| match result {
        Ok(Some(path)) => {
            s.open(&path);
            s.note = format!("{} {}", s.t("msg.opened"), name_of(&path));
        }
        Ok(None) => {}
        Err(e) => s.note = format!("{}: {e}", s.t("msg.open_failed")),
    });
}

pub(crate) fn pick_theme_import(s: &mut App, tx: &mut Tx) {
    let title = s.t("settings.theme_import").to_string();
    let options = FileDialogOptions { title, directory: Some(s.root.clone()), ..Default::default() };
    tx.open_file(options, |s: &mut App, result, _| match result {
        Ok(Some(path)) => s.import_theme_file(&path),
        Ok(None) => {}
        Err(e) => s.note = format!("{}: {e}", s.t("settings.theme_import_failed")),
    });
}

/// 弹出系统「打开文件夹」对话框，选中后调用 `s.switch_root(dir)` 在当前窗口内无重启切换整个工作区。
pub(crate) fn pick_folder(s: &mut App, tx: &mut Tx) {
    let title = s.t("menu.file.open_folder").to_string();
    let options = FileDialogOptions { title, directory: Some(s.root.clone()), ..Default::default() };
    tx.open_folder(options, |s: &mut App, result, _| match result {
        Ok(Some(dir)) => s.switch_root(dir),
        Ok(None) => {}
        Err(e) => s.note = format!("{}: {e}", s.t("msg.open_folder_failed")),
    });
}

impl App {
    pub(crate) fn refresh_files(&mut self) {
        self.files = scan_files(&self.root);
    }

    pub(crate) fn open_fs_prompt(&mut self, kind: FsKind, target: PathBuf, default: &str, tx: &mut Tx) {
        let mut input = TextEdit::new(default.to_string());
        input.set_single_line(true);
        input.set_caret(default.len());
        self.fs_prompt = Some(FsPrompt { kind, input, target });
        tx.focus("fs-input", false);
    }

    pub(crate) fn close_fs_prompt(&mut self, tx: &mut Tx) {
        self.fs_prompt = None;
        tx.focus("editor", false);
    }

    /// 文件树新建/重命名/删除输入框的回车提交分发：校验非空后按 `FsKind` 分派到新建文件/目录、`rename_fs_entry` 或 `delete_fs_entry`，完成后把键盘焦点还给代码编辑器。
    pub(crate) fn apply_fs_prompt(&mut self, tx: &mut Tx) {
        let Some(p) = self.fs_prompt.take() else { return };
        let name = p.input.text.trim().to_string();
        if name.is_empty() {
            tx.focus("editor", false);
            return;
        }
        match p.kind {
            FsKind::NewFile | FsKind::NewDir => {
                let path = p.target.join(&name);
                let ok = if p.kind == FsKind::NewFile {
                    if path.exists() {
                        false
                    } else {
                        std::fs::write(&path, "").is_ok()
                    }
                } else {
                    std::fs::create_dir_all(&path).is_ok()
                };
                if ok {
                    self.tree_expanded.insert(p.target.clone());
                    self.refresh_files();
                    if p.kind == FsKind::NewFile {
                        self.open(&path);
                        self.tree_sel = Some(path);
                    }
                    self.note = format!("{} {name}", self.t("fs.created"));
                    self.save_session();
                } else {
                    self.note = self.t("fs.create_failed").to_string();
                }
            }
            FsKind::Rename => self.rename_fs_entry(&p.target, &name),
            FsKind::Delete => self.delete_fs_entry(&p.target),
        }
        tx.focus("editor", false);
    }

    /// Rename file or directory `target` to sibling `new_name`, keeping every open descendant
    /// buffer's path and LSP URI in sync (not just direct hits on the folder itself).
    /// 文件树内重命名文件或文件夹：
    /// 安全校验：禁止 `..`、含 `/` 或 `\` 的路径分隔符（防路径穿越写到别的目录去！），目标已存在且不是自身时拒绝覆盖。执行 `std::fs::rename` 成功后，用 `strip_prefix(old_root)` + `join` 的闭包 `remap` **同时重映射所有受影响的打开文档路径**（文件夹改名时内部所有开着的子文件路径也要跟着改！）和文件树展开状态 `tree_expanded`，并通知 LSP 关闭旧 URI 按新路径重新同步、刷新 Git 状态。
    fn rename_fs_entry(&mut self, target: &Path, new_name: &str) {
        let Some(parent) = target.parent() else {
            self.note = self.t("fs.rename_failed").to_string();
            return;
        };
        if new_name.is_empty() || new_name == "." || new_name == ".." || new_name.contains('/') || new_name.contains('\\') {
            self.note = self.t("fs.rename_failed").to_string();
            return;
        }
        let path = parent.join(new_name);
        // Never let std::fs::rename silently overwrite an existing file on Unix.
        if path != target && path.exists() {
            self.note = self.t("fs.rename_failed").to_string();
            return;
        }
        match std::fs::rename(target, &path) {
            Ok(()) => {
                let old_root = target.to_path_buf();
                let new_root = path.clone();
                // 路径重映射闭包：`strip_prefix(&old_root)` 判断路径 `p` 是否在旧文件/文件夹内部，是则拼上新前缀返回新路径（子文件如 `dir/a.rs` 在 `dir` 改名为 `src` 后映射为 `src/a.rs`），不在内部返回 `None` 不动。
                let remap = |p: &Path| -> Option<PathBuf> {
                    let rel = p.strip_prefix(&old_root).ok()?;
                    Some(if rel.as_os_str().is_empty() { new_root.clone() } else { new_root.join(rel) })
                };
                // Remap open tabs by component-aware prefix (strip_prefix("foo") does not match "foobar").
                let mut moved = Vec::new();
                for (i, d) in self.docs.iter().enumerate() {
                    if let Some(op) = d.path.as_ref()
                        && let Some(np) = remap(op)
                    {
                        moved.push((i, op.clone(), np));
                    }
                }
                for (i, op, np) in &moved {
                    if let Some(d) = self.docs.get_mut(*i) {
                        d.path = Some(np.clone());
                        d.name = name_of(np);
                        d.stamp = std::fs::metadata(np).ok().and_then(|m| m.modified().ok());
                        d.folds_dirty = true;
                    }
                    // Re-open under the new URI with the in-memory text (never reload from disk,
                    // which would wipe unsaved dirty edits).
                    self.notify_closed(op);
                    self.sync_doc_lsp(*i);
                }
                self.tree_expanded = self.tree_expanded.iter().map(|p| remap(p).unwrap_or_else(|| p.clone())).collect();
                self.expand_tree_to(&path);
                self.tree_sel = Some(path);
                self.refresh_files();
                self.save_session();
                self.force_git_refresh();
                self.note = format!("{} {new_name}", self.t("fs.renamed"));
            }
            Err(e) => self.note = format!("{}: {e}", self.t("fs.rename_failed")),
        }
    }

    /// Delete file/directory `target` from disk. Clean open buffers at or under it are closed
    /// (with LSP `didClose` and index/split remap); dirty buffers are kept open so unsaved edits
    /// are never silently lost.
    /// 文件树删除文件/目录的两大安全细节（很适合答辩讲「我们考虑过哪些坑」）：
    /// ① **符号链接防穿透**：用 `std::fs::symlink_metadata` 判断 `is_dir() && !file_type().is_symlink()`——如果 `target` 是一个指向外部某目录的软链接（symlink），只删链接本身（`remove_file`），绝不调用 `remove_dir_all` 把链接指向的真实目录里的文件全删了！
    /// ② **未保存修改不丢失**：删除磁盘目标后，遍历当前打开的文档，若其路径位于被删目标之内——干净的直接关闭标签，但**脏标签（有未保存编辑）保留打开**并在状态栏提示 `unsaved_kept`，用户仍然可以把里面的内容另存出来！
    fn delete_fs_entry(&mut self, target: &Path) {
        // 用 `symlink_metadata`（不跟随软链接本身）区分「真目录」与「指向目录的软链接」，防止顺着链接误删用户磁盘上别处的整个目录。
        let is_real_dir = std::fs::symlink_metadata(target)
            .map(|m| m.is_dir() && !m.file_type().is_symlink())
            .unwrap_or(false);
        let res = if is_real_dir { std::fs::remove_dir_all(target) } else { std::fs::remove_file(target) };
        match res {
            Ok(()) => {
                let mut to_remove = Vec::new();
                let mut kept_dirty = 0usize;
                for (i, d) in self.docs.iter().enumerate() {
                    let Some(p) = d.path.as_ref() else { continue };
                    if p.strip_prefix(target).is_ok() {
                        if d.dirty {
                            kept_dirty += 1;
                        } else {
                            to_remove.push(i);
                        }
                    }
                }
                self.remove_doc_indices(&to_remove, false);
                if self.docs.is_empty() {
                    self.new_doc();
                } else {
                    self.after_activate();
                }
                if self.tree_sel.as_ref().is_some_and(|p| p.strip_prefix(target).is_ok()) {
                    self.tree_sel = None;
                }
                self.refresh_files();
                self.force_git_refresh();
                self.save_session();
                self.note = if kept_dirty > 0 {
                    format!("{} — {}", self.t("fs.deleted"), self.t("msg.unsaved_kept"))
                } else {
                    self.t("fs.deleted").to_string()
                };
            }
            Err(e) => self.note = format!("{}: {e}", self.t("fs.delete_failed")),
        }
    }
}

pub(crate) fn open_save_as(s: &mut App, tx: &mut Tx) {
    let default = s
        .docs
        .get(s.active)
        .and_then(|d| d.path.as_ref())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| s.root.join("untitled.md").to_string_lossy().to_string());
    let mut input = TextEdit::new(default);
    input.set_single_line(true);
    input.set_caret(input.text.len());
    s.save_as = Some(input);
    tx.focus("save-as-input", false);
}

/// The translated title of a file-tree prompt kind.
pub(crate) fn fs_prompt_title(lang: liditor_core::config::Language, kind: FsKind) -> &'static str {
    tr(
        lang,
        match kind {
            FsKind::NewFile => "fs.new_file",
            FsKind::NewDir => "fs.new_folder",
            FsKind::Rename => "fs.rename",
            FsKind::Delete => "fs.delete",
        },
    )
}

#[cfg(test)]
mod kind_tests {
    use super::*;

    #[test]
    fn classifies_known_text_images_and_other_files() {
        assert_eq!(file_kind(Path::new("src/main.rs")), FileKind::Text);
        assert_eq!(file_kind(Path::new("README.md")), FileKind::Text);
        assert_eq!(file_kind(Path::new("Makefile")), FileKind::Text);
        assert_eq!(file_kind(Path::new(".gitignore")), FileKind::Text);
        assert_eq!(file_kind(Path::new("data.csv")), FileKind::Text);
        assert_eq!(file_kind(Path::new("logo.png")), FileKind::Image);
        assert_eq!(file_kind(Path::new("diagram.svg")), FileKind::Image);
        assert_eq!(file_kind(Path::new("archive.zip")), FileKind::Other);
        assert_eq!(file_kind(Path::new("notes.xyz")), FileKind::Other);
    }

    #[test]
    fn binary_sniff_flags_nul_and_control_bytes() {
        assert!(!looks_binary(b""));
        assert!(!looks_binary("fn main() {}\n你好\n".as_bytes()));
        assert!(looks_binary(b"PK\x03\x04\x14\x00\x00\x00"));
        assert!(looks_binary(&[1, 2, 3, 4, 5, 6, 7, 8, b'a']));
    }
}
