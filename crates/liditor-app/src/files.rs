//! Workspace scanning, file pickers and the new/rename/delete prompts.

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

/// Which files the explorer lists: every language the highlighter knows, plus common plain-text
/// extensions. `.m` is read to tell MATLAB from Objective-C; `.mat` is binary data.
pub(crate) fn is_text_file(p: &Path) -> bool {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("m") {
        let small = std::fs::metadata(p).map(|m| m.len() < 2 << 20).unwrap_or(false);
        return small && std::fs::read_to_string(p).is_ok();
    }
    if ext.eq_ignore_ascii_case("mat") {
        return false;
    }
    if matches!(ext, "txt" | "lock" | "mermaid" | "csv" | "log" | "env" | "md" | "json" | "toml" | "yml" | "yaml") {
        return true;
    }
    rune_kit::syntax::lang_for_path(&p.to_string_lossy()).is_some()
}

/// Order explorer entries: directories first, then by name ascending or newest modified first.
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

/// Scan the workspace for text files (capped at 600, hidden/gitignored paths skipped).
pub(crate) fn scan_files(root: &Path) -> Vec<PathBuf> {
    walk_files(root, 600, Some(5)).into_iter().filter(|p| is_text_file(p)).collect()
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
            FsKind::Rename => {
                if let Some(parent) = p.target.parent() {
                    let path = parent.join(&name);
                    match std::fs::rename(&p.target, &path) {
                        Ok(()) => {
                            for d in &mut self.docs {
                                if d.path.as_deref() == Some(p.target.as_path()) {
                                    d.path = Some(path.clone());
                                    d.name = name.clone();
                                }
                            }
                            self.tree_sel = Some(path);
                            self.refresh_files();
                            self.save_session();
                            self.note = format!("{} {name}", self.t("fs.renamed"));
                        }
                        Err(e) => self.note = format!("{}: {e}", self.t("fs.rename_failed")),
                    }
                }
            }
            FsKind::Delete => {
                let res = if p.target.is_dir() { std::fs::remove_dir_all(&p.target) } else { std::fs::remove_file(&p.target) };
                match res {
                    Ok(()) => {
                        self.docs.retain(|d| d.path.as_deref() != Some(p.target.as_path()));
                        if self.docs.is_empty() {
                            self.new_doc();
                        }
                        self.active = self.active.min(self.docs.len().saturating_sub(1));
                        self.tree_sel = None;
                        self.refresh_files();
                        self.save_session();
                        self.note = self.t("fs.deleted").to_string();
                    }
                    Err(e) => self.note = format!("{}: {e}", self.t("fs.delete_failed")),
                }
            }
        }
        tx.focus("editor", false);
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
