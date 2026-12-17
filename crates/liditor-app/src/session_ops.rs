//! Session persistence, Hot Exit backups, local history, reload and conflict handling.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use liditor_core::config::Language;
use liditor_core::encoding::{self, TextEncoding};
use liditor_core::session::{self, SessionBuffer, SessionFile, backup_path, load_session_file, save_session_file};
use liditor_core::text::Eol;
use liditor_core::config::ThemeChoice;
use rune::TextEdit;

use crate::app::{App, Doc};

impl App {
    /// Where the session JSON lives (`LIDITOR_STATE` / `EDITOR_STATE` override the location).
    pub(crate) fn session_path(&self) -> PathBuf {
        liditor_core::config::state_file()
    }

    /// A compact string that changes whenever anything worth persisting changes.
    pub(crate) fn fingerprint(&self) -> String {
        let mut f = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|",
            self.active_theme().name(),
            self.lang.tag(),
            self.zoom,
            self.mono,
            self.wrap,
            self.aa,
            self.vim,
            self.active
        );
        for d in &self.docs {
            f.push_str(d.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default().as_str());
            f.push_str(&format!(":{}:{}:{}:{},", d.edit.focus, d.dirty, d.edit.text.len(), d.name));
        }
        f
    }

    /// Persist buffers, look, prefs and dirty-buffer backups. Called from `poll` when the
    /// fingerprint moves and after saves/renames/root switches.
    pub(crate) fn save_session(&self) {
        let path = self.session_path();
        let mut buffers = Vec::new();
        for d in &self.docs {
            let key = d.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| d.name.clone());
            let backup_file = backup_path(&path, &key);
            let backup = if d.dirty {
                if let Some(dir) = backup_file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(&backup_file, &d.edit.text);
                Some(backup_file.to_string_lossy().to_string())
            } else {
                let _ = std::fs::remove_file(&backup_file);
                None
            };
            let mut b = session::SessionBuffer {
                path: d.path.as_ref().map(|p| p.to_string_lossy().to_string()),
                name: d.name.clone(),
                cursor: d.edit.focus,
                dirty: d.dirty,
                backup,
                eol: Some(d.eol.label().to_string()),
                bom: d.bom,
                read_only: d.read_only,
            };
            if d.preview {
                b.name = d.name.clone();
            }
            buffers.push(b);
        }
        let active = self.docs.get(self.active).map(|d| {
            d.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| d.name.clone())
        });
        let file = SessionFile {
            root: self.root.to_string_lossy().to_string(),
            active,
            theme: Some(self.active_theme().name().to_string()),
            lang: Some(self.lang.tag().to_string()),
            zh: Some(self.lang.is_zh()),
            zoom: Some(self.zoom),
            mono: Some(self.mono),
            aa: Some(self.aa),
            wrap: Some(self.wrap),
            vim: Some(self.vim),
            buffers,
            files: Vec::new(),
            recent: self.recent_workspaces.iter().map(|p| p.to_string_lossy().to_string()).collect(),
        };
        let _ = save_session_file(&path, &file);
    }

    /// Restore the previous session for the same workspace root.
    pub(crate) fn restore_session(&mut self) {
        let primary = self.session_path();
        let file = load_session_file(&primary).or_else(|| {
            if liditor_core::config::legacy_fallback_allowed() {
                load_session_file(&liditor_core::config::legacy_state_file())
            } else {
                None
            }
        });
        let Some(v) = file else { return };
        self.recent_workspaces = v.recent.iter().map(PathBuf::from).collect();
        if v.root.is_empty() || Path::new(&v.root) != self.root.as_path() {
            return;
        }
        if let Some(theme) = &v.theme {
            let th = ThemeChoice::parse(theme);
            self.theme = th;
            if th.dark() {
                self.theme_dark = th;
            } else {
                self.theme_light = th;
            }
            self.sync_resolved();
        }
        if let Some(lang) = &v.lang {
            self.lang = Language::parse(lang);
        } else if let Some(zh) = v.zh {
            self.lang = if zh { Language::Zh } else { Language::En };
        }
        if let Some(z) = v.zoom {
            self.zoom = z.clamp(0.7, 2.0);
        }
        if let Some(m) = v.mono {
            self.mono = m % liditor_core::config::MONO_NAMES.len();
        }
        if let Some(a) = v.aa {
            self.aa = a % crate::app::AA_COUNT;
            self.aa_dirty = true;
        }
        if let Some(w) = v.wrap {
            self.wrap = w;
        }
        if let Some(vim) = v.vim {
            self.vim = vim;
            self.vim_mode = if vim { crate::vim_ops::VimMode::Normal } else { crate::vim_ops::VimMode::Insert };
        }
        self.docs.clear();
        let mut restored = 0usize;
        for b in &v.buffers {
            let path = b.path.as_ref().map(PathBuf::from);
            let backup_text = b.backup.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
            match &path {
                Some(p) if p.is_file() => {
                    self.open(p);
                    let idx = self.active;
                    if let Some(text) = backup_text {
                        let doc = &mut self.docs[idx];
                        let mut edit = TextEdit::new(text.clone());
                        edit.set_line_home_end(true);
                        doc.edit = edit;
                        doc.dirty = text != doc.saved;
                        doc.folds_dirty = true;
                        if doc.dirty {
                            let mut edit = doc.edit.clone();
                            edit.set_caret(b.cursor.min(edit.text.len()));
                            doc.edit = edit;
                        }
                    }
                    self.apply_restored_buffer(idx, b);
                }
                _ => {
                    let name = if b.name.is_empty() { "untitled-1.md".to_string() } else { b.name.clone() };
                    let text = backup_text.unwrap_or_default();
                    self.new_doc_with(text, Some(name));
                    let idx = self.active;
                    if let Some(d) = self.docs.get_mut(idx) {
                        if !d.edit.text.is_empty() {
                            d.dirty = true;
                        }
                        if let Some(e) = &b.eol {
                            d.eol = Eol::from_label(e);
                        }
                        d.bom = b.bom;
                        d.read_only = b.read_only;
                        let cursor = b.cursor.min(d.edit.text.len());
                        d.edit.set_caret(cursor);
                    }
                }
            }
            restored += 1;
        }
        if restored == 0 {
            for f in &v.files {
                let p = PathBuf::from(f);
                if p.is_file() {
                    self.open(&p);
                }
            }
        }
        if let Some(active) = &v.active {
            if let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(Path::new(active)) || &d.name == active) {
                self.active = i;
            }
        }
        self.note.clear();
    }

    fn apply_restored_buffer(&mut self, idx: usize, b: &SessionBuffer) {
        let Some(d) = self.docs.get_mut(idx) else { return };
        if let Some(e) = &b.eol {
            d.eol = Eol::from_label(e);
        }
        d.bom = b.bom || d.bom;
        d.read_only = b.read_only || d.read_only;
        let cursor = b.cursor.min(d.edit.text.len());
        d.edit.set_caret(cursor);
        d.folds_dirty = true;
    }

    /// Replace buffer `i` with what is on disk, keeping the caret where it was (clamped).
    pub(crate) fn reload_from_disk(&mut self, i: usize) -> bool {
        let Some(path) = self.docs.get(i).and_then(|d| d.path.clone()) else { return false };
        let decoded = match encoding::read_file(&path, None) {
            Ok(v) => v,
            Err(e) => {
                let name = self.docs.get(i).map(|d| d.name.clone()).unwrap_or_default();
                self.note = format!("{} {name}: {e}", self.t("msg.cannot_read"));
                return false;
            }
        };
        let doc = &mut self.docs[i];
        if decoded.text == doc.edit.text {
            doc.stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
            doc.conflict = false;
            doc.eol = decoded.eol;
            doc.bom = decoded.bom;
            doc.encoding = decoded.encoding;
            doc.read_only = decoded.lossy;
            return false;
        }
        let caret = liditor_core::text::clamp_char_boundary(&doc.edit.text, doc.edit.focus.min(doc.edit.text.len()));
        let mut edit = TextEdit::new(decoded.text.clone());
        edit.set_line_home_end(true);
        edit.set_caret(caret.min(edit.text.len()));
        doc.edit = edit;
        doc.saved = decoded.text;
        doc.dirty = false;
        doc.conflict = false;
        doc.eol = decoded.eol;
        doc.bom = decoded.bom;
        doc.encoding = decoded.encoding;
        doc.read_only = decoded.lossy;
        doc.folds_dirty = true;
        doc.stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        let name = self.docs[i].name.clone();
        self.note = format!("{} {name}", self.t("msg.reloaded"));
        true
    }

    pub(crate) fn reload_force(&mut self) {
        let i = self.active;
        let _ = self.reload_from_disk(i);
    }

    pub(crate) fn overwrite_conflict(&mut self) {
        let i = self.active;
        if let Some(p) = self.docs.get(i).and_then(|d| d.path.clone()) {
            self.save_path(p);
            if let Some(d) = self.docs.get_mut(i) {
                d.conflict = false;
            }
        }
    }

    /// Keep a small local history of saved snapshots under the state directory. The newest 20
    /// snapshots per file are kept; failures are ignored so history never blocks a save.
    pub(crate) fn save_local_history(&self, path: &Path, text: &str) {
        let key = path.to_string_lossy().to_string();
        let dir = self.session_path().parent().map(|p| p.join("history")).unwrap_or_else(|| PathBuf::from("history"));
        let file_hash = session::backup_file_name(&key);
        let file_hash = file_hash.trim_end_matches(".bak");
        let dir = dir.join(file_hash);
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let target = dir.join(format!("{millis}.txt"));
        if std::fs::write(&target, text).is_err() {
            return;
        }
        if let Ok(rd) = std::fs::read_dir(&dir) {
            let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            entries.sort();
            while entries.len() > 20 {
                if let Some(old) = entries.first().cloned() {
                    let _ = std::fs::remove_file(old);
                    entries.remove(0);
                } else {
                    break;
                }
            }
        }
    }

    /// Snapshot files for `path`, newest first, labelled with a time-of-day string.
    pub(crate) fn history_entries(&self, path: &Path) -> Vec<(String, PathBuf)> {
        let key = path.to_string_lossy().to_string();
        let parent = self.session_path().parent().map(|p| p.join("history")).unwrap_or_else(|| PathBuf::from("history"));
        let hash = session::backup_file_name(&key);
        let dir = parent.join(hash.trim_end_matches(".bak"));
        let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
        files.sort();
        files.reverse();
        files
            .into_iter()
            .map(|p| {
                let label = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<u128>().ok()).map(format_millis).unwrap_or_else(|| "—".to_string());
                (label, p)
            })
            .collect()
    }

    /// Open the active document's local history browser.
    pub(crate) fn open_local_history(&mut self) {
        let Some(path) = self.docs.get(self.active).and_then(|d| d.path.clone()) else {
            self.note = self.t("history.empty").to_string();
            return;
        };
        let entries = self.history_entries(&path);
        if entries.is_empty() {
            self.note = self.t("history.empty").to_string();
            return;
        }
        self.history = Some(crate::app::HistoryView { path, entries });
    }

    /// Show a diff between snapshot `i` and the current buffer text.
    pub(crate) fn history_compare(&mut self, i: usize) {
        let Some(view) = self.history.as_ref() else { return };
        let Some((_, file)) = view.entries.get(i).cloned() else { return };
        let Ok(snapshot) = std::fs::read_to_string(&file) else { return };
        let name = crate::files::name_of(&view.path);
        let current = self
            .docs
            .iter()
            .find(|d| d.path.as_deref() == Some(view.path.as_path()))
            .map(|d| d.edit.text.clone())
            .unwrap_or_default();
        if snapshot == current {
            self.note = self.t("diff.no_change").to_string();
            self.history = None;
            return;
        }
        let diff = rune_kit::diff::FileDiff::from_texts(format!("{name} · {} → 当前", view.entries[i].0), &snapshot, &current);
        self.diff_title = format!("{} — {name}", self.t("diff.title"));
        self.diff.set_files(vec![diff]);
        self.diff_open = true;
        self.history = None;
    }

    /// Replace the document's text with snapshot `i` (kept dirty; one undo step).
    pub(crate) fn history_restore(&mut self, i: usize) {
        let Some(view) = self.history.take() else { return };
        let Some((_, file)) = view.entries.get(i).cloned() else { return };
        let Ok(snapshot) = std::fs::read_to_string(&file) else { return };
        let Some(idx) = self.docs.iter().position(|d| d.path.as_deref() == Some(view.path.as_path())) else { return };
        self.active = idx;
        let d = &mut self.docs[idx];
        d.edit.set_selection(0, d.edit.text.len());
        d.edit.insert(&snapshot);
        d.dirty = d.edit.text != d.saved;
        d.folds_dirty = true;
        self.mark_edited();
        self.note = self.t("history.restored").to_string();
        self.after_activate();
    }

    /// Reopen the active file from disk with an explicitly chosen encoding.
    pub(crate) fn reopen_with_encoding(&mut self, encoding: TextEncoding) {
        let Some(path) = self.docs.get(self.active).and_then(|d| d.path.clone()) else { return };
        match encoding::read_file(&path, Some(encoding)) {
            Ok(decoded) => {
                let doc = &mut self.docs[self.active];
                let mut edit = TextEdit::new(decoded.text.clone());
                edit.set_line_home_end(true);
                doc.edit = edit;
                doc.saved = decoded.text;
                doc.dirty = false;
                doc.conflict = false;
                doc.eol = decoded.eol;
                doc.bom = decoded.bom;
                doc.encoding = decoded.encoding;
                doc.read_only = false;
                doc.folds_dirty = true;
                self.note = format!("{}: {}", self.t("msg.encoding_reopened"), decoded.encoding.label());
            }
            Err(e) => self.note = format!("{}: {e}", self.t("msg.cannot_read")),
        }
    }

    /// Change which encoding the next save writes, converting the buffer in memory.
    pub(crate) fn set_save_encoding(&mut self, encoding: TextEncoding) {
        if let Some(d) = self.docs.get_mut(self.active) {
            d.encoding = encoding;
            d.read_only = false;
            self.note = format!("{}: {}", self.t("msg.encoding_changed"), encoding.label());
        }
    }
}

/// A helper the app uses when restoring an untitled buffer: the saved text is empty.
#[allow(dead_code)]
pub(crate) fn restored_doc(path: Option<PathBuf>, name: String, text: String, lang: Option<&'static str>) -> Doc {
    Doc::new(path, name, text, lang, Eol::Lf, false, TextEncoding::Utf8, false)
}

/// Format milliseconds since the Unix epoch as `HH:MM:SS` (UTC).
fn format_millis(ms: u128) -> String {
    let secs = (ms / 1000) % 86_400;
    format!("{:02}:{:02}:{:02} UTC", secs / 3600, (secs % 3600) / 60, secs % 60)
}
