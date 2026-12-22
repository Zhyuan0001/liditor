//! Editor-side fallbacks that work without a language server: token-based definition and
//! usage lookup, plus whole-document formatting through external tools (rustfmt, ruff/black,
//! gofmt, prettier, clang-format).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use liditor_core::process::hidden_command;
use liditor_core::search::{find_definition, find_usages, looks_binary};
use liditor_core::text::word_range_at;

use crate::app::{App, Loc, LocationList};

fn resolve_tool(name: &str) -> Option<PathBuf> {
    let candidates = |dir: &Path| -> Option<PathBuf> {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
        #[cfg(windows)]
        for ext in ["exe", "cmd", "bat"] {
            let cand = dir.join(format!("{name}.{ext}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
        None
    };
    if let Some(home) = std::env::var_os("HOME") {
        for sub in [".cargo/bin", ".local/bin", "lsp/node_modules/.bin"] {
            if let Some(p) = candidates(&PathBuf::from(&home).join(sub)) {
                return Some(p);
            }
        }
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        if let Some(p) = candidates(&dir) {
            return Some(p);
        }
    }
    None
}

impl App {
    fn active_symbol(&self) -> Option<String> {
        let d = self.docs.get(self.active)?;
        let (a, b) = word_range_at(&d.edit.text, d.edit.focus.min(d.edit.text.len()))?;
        (b > a).then(|| d.edit.text[a..b].to_string())
    }

    fn read_for_scan(&self, path: &Path) -> Option<String> {
        if let Some(d) = self.docs.iter().find(|d| d.path.as_deref() == Some(path)) {
            return Some(d.edit.text.clone());
        }
        let meta = std::fs::metadata(path).ok()?;
        if meta.len() > 512 * 1024 {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        if looks_binary(&bytes) {
            return None;
        }
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Jump to a definition-looking occurrence of the symbol under the caret across the
    /// workspace without a language server. Returns false when no symbol or no hit.
    pub(crate) fn lightweight_definition(&mut self) -> bool {
        let Some(word) = self.active_symbol() else { return false };
        let files = self.files.clone();
        for path in files {
            let Some(text) = self.read_for_scan(&path) else { continue };
            if let Some((line, col)) = find_definition(&text, &word) {
                self.open_location(&Loc { path, line, col });
                self.note = format!("{}: {word}", self.t("msg.lightweight_definition"));
                return true;
            }
        }
        false
    }

    /// List whole-word usages of the symbol under the caret across the workspace.
    pub(crate) fn lightweight_references(&mut self) -> bool {
        let Some(word) = self.active_symbol() else { return false };
        let files = self.files.clone();
        let mut items = Vec::new();
        for path in files {
            let Some(text) = self.read_for_scan(&path) else { continue };
            let remaining = 200usize.saturating_sub(items.len());
            for (line, col) in find_usages(&text, &word, remaining) {
                items.push(Loc { path: path.clone(), line, col });
                if items.len() >= 200 {
                    break;
                }
            }
            if items.len() >= 200 {
                break;
            }
        }
        if items.is_empty() {
            self.note = format!("{}: {word}", self.t("lsp.no_references"));
            return false;
        }
        self.locations = Some(LocationList { title_key: "lsp.references", items, index: 0 });
        self.note = format!("{}: {word}", self.t("msg.lightweight_references"));
        true
    }

    /// Format the active buffer through an external formatter. `Some(true)` formatted,
    /// `Some(false)` unsupported language, `None` formatter missing or failed (note set).
    pub(crate) fn external_format_document(&mut self) -> Option<bool> {
        self.external_format_doc(self.active)
    }

    /// Format document `idx` through an external formatter (works for non-active documents too,
    /// so a deferred format-on-save timeout formats the right file).
    pub(crate) fn external_format_doc(&mut self, idx: usize) -> Option<bool> {
        let Some(d) = self.docs.get(idx) else { return Some(false) };
        let ext = d.path.as_ref().and_then(|p| p.extension()).and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let lang = d.lang.unwrap_or("");
        let text = d.edit.text.clone();
        let name = d.name.clone();
        let tools: Vec<(&str, Vec<String>)> = match (lang, ext.as_str()) {
            ("rust", _) | (_, "rs") => {
                vec![("rustfmt", vec!["--emit".into(), "stdout".into(), "--edition".into(), "2021".into()])]
            }
            ("python", _) | (_, "py") | (_, "pyi") => {
                vec![("ruff", vec!["format".into(), "-".into()]), ("black", vec!["-q".into(), "-".into()])]
            }
            (_, "go") => vec![("gofmt", vec![])],
            ("javascript", _) | ("typescript", _) | ("json", _) | (_, "js") | (_, "ts") | (_, "jsx")
            | (_, "tsx") | (_, "json") => vec![("prettier", vec!["--stdin-filepath".into(), name.clone()])],
            (_, "c") | (_, "h") | (_, "cpp") | (_, "cc") | (_, "hpp") => {
                vec![("clang-format", vec![format!("--assume-filename={name}")])]
            }
            _ => return Some(false),
        };
        let mut missing = Vec::new();
        for (prog, args) in tools {
            let Some(bin) = resolve_tool(prog) else {
                missing.push(prog);
                continue;
            };
            let mut cmd = hidden_command(&bin);
            cmd.args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            let Ok(mut child) = cmd.spawn() else {
                missing.push(prog);
                continue;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let Ok(out) = child.wait_with_output() else {
                missing.push(prog);
                continue;
            };
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("").trim().to_string();
                self.note = if err.is_empty() { format!("{prog}: failed") } else { format!("{prog}: {err}") };
                return None;
            }
            let formatted = String::from_utf8_lossy(&out.stdout).into_owned();
            if formatted.trim().is_empty() {
                self.note = format!("{prog}: empty output");
                return None;
            }
            if formatted != text {
                let d = &mut self.docs[idx];
                d.edit.set_selection(0, d.edit.text.len());
                d.edit.insert(&formatted);
                d.folds_dirty = true;
                d.dirty = true;
                self.preview_dirty = true;
            }
            self.note = format!("{}: {prog}", self.t("msg.formatted_external"));
            return Some(true);
        }
        self.note = format!("{}: {}", self.t("msg.formatter_missing"), missing.join(", "));
        None
    }
}
