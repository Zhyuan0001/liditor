//! Session restore, Hot Exit backups, reload and conflict handling

use super::*;

impl App {
    /// Replace the buffer with what is on disk, keeping the caret where it was (clamped).
    pub(crate) fn reload_from_disk(&mut self, i: usize) -> bool {
        let Some(path) = self.docs.get(i).and_then(|d| d.path.clone()) else { return false };
        let loaded = match read_buffer(&path) {
            Ok(v) => v,
            Err(e) => {
                self.note = format!("cannot read {}: {e}", name_of(&path));
                return false;
            }
        };
        let (text, eol, bom, read_only) = loaded;
        let doc = &mut self.docs[i];
        if text == doc.edit.text {
            doc.stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
            doc.conflict = false;
            doc.eol = eol;
            doc.bom = bom;
            doc.read_only = read_only;
            return false;
        }
        let caret = doc.edit.focus.min(text.len());
        let caret = text[..caret]
            .char_indices()
            .last()
            .map(|(bi, ch)| bi + ch.len_utf8())
            .unwrap_or(0);
        let mut edit = TextEdit::new(text.clone());
        edit.set_line_home_end(true);
        edit.set_caret(caret);
        doc.edit = edit;
        doc.saved = text;
        doc.dirty = false;
        doc.conflict = false;
        doc.eol = eol;
        doc.bom = bom;
        doc.read_only = read_only;
        doc.stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        self.note = format!("reloaded {}", self.docs[i].name);
        true
    }
}

impl App {
    pub(crate) fn session_root() -> (PathBuf, bool) {
        if let Ok(p) = std::env::var("EDITOR_STATE") {
            return (PathBuf::from(p), true);
        }
        let home = home_dir();
        (PathBuf::from(home).join(".local/state/editor-lite/session.json"), false)
    }
}

impl App {
    pub(crate) fn fingerprint(&self) -> String {
        let mut f = format!("{}|{}|{}|{}|{}|{}|{}|", self.look.name(), self.zoom, self.mono, self.wrap, self.aa, self.vim, self.active);
        for d in &self.docs {
            f.push_str(d.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default().as_str());
            f.push_str(&format!(":{}:{}:{}:{},", d.edit.focus, d.dirty, d.edit.text.len(), d.name));
        }
        f
    }
}

impl App {
    pub(crate) fn save_session(&self) {
        let (path, _) = Self::session_root();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let backups = path.parent().unwrap_or(Path::new(".")).join("backups");
        let _ = std::fs::create_dir_all(&backups);
        let mut buffers = Vec::new();
        for d in &self.docs {
            let key = d.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| d.name.clone());
            let base = d.path.as_deref().unwrap_or(Path::new(&d.name));
            let backup = if d.dirty {
                let b = backup_path(base, Some(&key));
                let _ = std::fs::write(&b, &d.edit.text);
                Some(b.to_string_lossy().to_string())
            } else {
                let b = backup_path(base, Some(&key));
                let _ = std::fs::remove_file(b);
                None
            };
            buffers.push(serde_json::json!({
                "path": d.path.as_ref().map(|p| p.to_string_lossy().to_string()),
                "name": d.name,
                "cursor": d.edit.focus,
                "dirty": d.dirty,
                "backup": backup,
                "eol": d.eol.label(),
                "bom": d.bom,
                "read_only": d.read_only,
            }));
        }
        let active = self.docs.get(self.active).map(|d| {
            d.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| d.name.clone())
        });
        let body = serde_json::json!({
            "root": self.root.to_string_lossy(),
            "active": active,
            "look": self.look.name(),
            "zh": self.zh,
            "zoom": self.zoom,
            "mono": self.mono,
            "aa": self.aa,
            "wrap": self.wrap,
            "vim": self.vim,
            "buffers": buffers,
        });
        let tmp = path.with_extension("json.tmp");
        let _ = std::fs::write(&tmp, body.to_string());
        let _ = std::fs::rename(tmp, &path);
    }
}

impl App {
    pub(crate) fn restore_session(&mut self) {
        let (path, _) = Self::session_root();
        let Ok(raw) = std::fs::read_to_string(&path) else { return };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return };
        let same_root = v.get("root").and_then(|r| r.as_str()).map(Path::new) == Some(self.root.as_path());
        if !same_root {
            return;
        }
        if let Some(name) = v.get("look").and_then(|x| x.as_str()) {
            self.look = match name {
                "daylight" => Look::Daylight,
                "sepia" => Look::Sepia,
                "ink" => Look::Ink,
                _ => Look::Nocturne,
            };
        }
        if let Some(z) = v.get("zoom").and_then(|x| x.as_f64()) {
            self.zoom = (z as f32).clamp(0.7, 2.0);
        }
        if let Some(zh) = v.get("zh").and_then(|x| x.as_bool()) {
            self.zh = zh;
        }
        if let Some(m) = v.get("mono").and_then(|x| x.as_u64()) {
            self.mono = (m as usize) % MONO_PICKS.len();
        }
        if let Some(a) = v.get("aa").and_then(|x| x.as_u64()) {
            self.aa = (a as usize) % AA_COUNT;
            self.aa_dirty = true;
        }
        if let Some(w) = v.get("wrap").and_then(|x| x.as_bool()) {
            self.wrap = w;
        }
        if let Some(vim) = v.get("vim").and_then(|x| x.as_bool()) {
            self.vim = vim;
            self.vim_mode = if vim { VimMode::Normal } else { VimMode::Insert };
        }
        let mut restored = 0usize;
        if let Some(list) = v.get("buffers").and_then(|x| x.as_array()) {
            for b in list {
                let path_s = b.get("path").and_then(|x| x.as_str());
                let name = b.get("name").and_then(|x| x.as_str()).unwrap_or("untitled.md").to_string();
                let cursor = b.get("cursor").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                let backup = b.get("backup").and_then(|x| x.as_str()).map(PathBuf::from);
                let eol = b.get("eol").and_then(|x| x.as_str());
                let bom = b.get("bom").and_then(|x| x.as_bool()).unwrap_or(false);
                let read_only = b.get("read_only").and_then(|x| x.as_bool()).unwrap_or(false);
                match path_s {
                    Some(p) if Path::new(p).is_file() => self.open(PathBuf::from(p)),
                    _ => {
                        let text = backup.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
                        self.new_doc_with(text, Some(name));
                    }
                }
                let idx = self.active;
                if let Some(text) = backup.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
                    let doc = &mut self.docs[idx];
                    let mut edit = TextEdit::new(text.clone());
                    edit.set_line_home_end(true);
                    doc.edit = edit;
                    doc.dirty = text != doc.saved;
                }
                let doc = &mut self.docs[idx];
                doc.edit.set_caret(cursor.min(doc.edit.text.len()));
                if let Some(e) = eol { doc.eol = if e == "CRLF" { Eol::Crlf } else { Eol::Lf }; }
                doc.bom = bom;
                doc.read_only = read_only || doc.read_only;
                restored += 1;
            }
        }
        if restored == 0 {
            if let Some(list) = v.get("files").and_then(|x| x.as_array()) {
                for f in list.iter().filter_map(|f| f.as_str()) {
                    let p = PathBuf::from(f);
                    if p.is_file() {
                        self.open(p);
                    }
                }
            }
        }
        if let Some(active) = v.get("active").and_then(|x| x.as_str()) {
            if let Some(i) = self.docs.iter().position(|d| {
                d.path.as_deref() == Some(Path::new(active)) || d.name == active
            }) {
                self.active = i;
            }
        }
        self.note.clear();
    }
}

/// Deterministic backup name, so a dirty file and an untitled draft never collide.
pub(crate) fn backup_path(base: &Path, key: Option<&str>) -> PathBuf {
    let state = if std::env::var("EDITOR_STATE").is_ok() {
        App::session_root().0
    } else {
        App::session_root().0
    };
    let dir = state.parent().unwrap_or(Path::new(".")).join("backups");
    let key = key.map(str::to_string).unwrap_or_else(|| base.to_string_lossy().to_string());
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    dir.join(format!("{hash:016x}.bak"))
}

impl App {
    pub(crate) fn reload_force(&mut self) {
        let i = self.active;
        let _ = self.reload_from_disk(i);
    }
}

impl App {
    pub(crate) fn overwrite_conflict(&mut self) {
        let i = self.active;
        if let Some(p) = self.docs.get(i).and_then(|d| d.path.clone()) {
            self.save_path(p);
            if let Some(d) = self.docs.get_mut(i) { d.conflict = false; }
        }
    }
}
