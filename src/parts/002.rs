        let Some(path) = self.docs.get(i).and_then(|d| d.path.clone()) else { return false };
        let Ok(text) = std::fs::read_to_string(&path) else {
            self.note = format!("cannot read {}", name_of(&path));
            return false;
        };
        let doc = &mut self.docs[i];
        if text == doc.edit.text {
            doc.stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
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
        doc.stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        self.note = format!("reloaded {}", self.docs[i].name);
        true
    }

    fn session_root() -> (PathBuf, bool) {
        if let Ok(p) = std::env::var("EDITOR_STATE") {
            return (PathBuf::from(p), true);
        }
        let home = std::env::var("HOME").unwrap_or_default();
        (PathBuf::from(home).join(".local/state/editor-lite/session.json"), false)
    }

    fn fingerprint(&self) -> String {
        let mut f = format!("{}|{}|{}|{}|{}|{}|{}|", self.look.name(), self.zoom, self.mono, self.wrap, self.aa, self.vim, self.active);
        for d in &self.docs {
            f.push_str(d.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default().as_str());
            f.push(',');
        }
        f
    }

    fn save_session(&self) {
        let (path, _) = Self::session_root();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let files: Vec<String> = self
            .docs
            .iter()
            .filter_map(|d| d.path.as_ref().map(|p| p.to_string_lossy().to_string()))
            .collect();
        let active = self
            .docs
            .get(self.active)
            .and_then(|d| d.path.as_ref().map(|p| p.to_string_lossy().to_string()));
        let body = serde_json::json!({
            "root": self.root.to_string_lossy(),
            "files": files,
            "active": active,
            "look": self.look.name(),
            "zoom": self.zoom,
            "mono": self.mono,
            "aa": self.aa,
            "wrap": self.wrap,
            "vim": self.vim,
        });
        let _ = std::fs::write(&path, body.to_string());
    }

    fn restore_session(&mut self) {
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
        if let Some(v) = v.get("vim").and_then(|x| x.as_bool()) {
            self.vim = v;
            self.vim_mode = if v { VimMode::Normal } else { VimMode::Insert };
        }
        if let Some(list) = v.get("files").and_then(|x| x.as_array()) {
            for f in list.iter().filter_map(|f| f.as_str()) {
                let p = PathBuf::from(f);
                if p.is_file() {
                    self.open(p);
                }
            }
        }
        if let Some(active) = v.get("active").and_then(|x| x.as_str()) {
            if let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(Path::new(active))) {
                self.active = i;
            }
        }
        self.note.clear();
    }

    fn diag_list(&self) -> Vec<lsp::Diag> {
        let Some(doc) = self.docs.get(self.active) else { return Vec::new() };
        let (Some(path), Some(client)) = (doc.path.as_ref(), self.lsp.as_ref()) else {
            return Vec::new();
        };
        let mut list = client.diags.get(&lsp::uri_for(path)).cloned().unwrap_or_default();
        list.sort_by_key(|d| (d.line, d.col));
        list
    }

    /// Move the caret onto diagnostic `idx` (wrapping) and scroll it into view.
    fn goto_diag(&mut self, idx: usize) -> bool {
        let list = self.diag_list();
        if list.is_empty() {
            return false;
        }
        let i = idx % list.len();
        let d = list[i].clone();
        let Some(doc) = self.docs.get_mut(self.active) else { return false };
        let text = doc.edit.text.clone();
        let starts = line_starts(&text);
        let start = pos_byte(&text, &starts, d.line, d.col);
        let end = if d.end_line == d.line {
            pos_byte(&text, &starts, d.end_line, d.end_col).max(start)
        } else {
            start
        };
        doc.edit.set_selection(start, end.max(start));
        self.problem_at = Some(i);
        true
    }

    fn problems_note(&self) -> String {
        let Some(doc) = self.docs.get(self.active) else { return String::new() };
        let (Some(path), Some(client)) = (doc.path.as_ref(), self.lsp.as_ref()) else {
            return String::new();
        };
        let uri = lsp::uri_for(path);
        let (errors, warnings) = client.counts(&uri);
        let mut label = match (errors, warnings) {
            (0, 0) => return String::new(),
            (e, 0) => format!("{e}E"),
            (0, w) => format!("{w}W"),
            (e, w) => format!("{e}E {w}W"),
        };
        // The message for the line the caret is on, so the count is actionable without a panel.
        let caret = doc.edit.focus.min(doc.edit.text.len());
        let line = doc.edit.text[..caret].bytes().filter(|b| *b == b'\n').count() as u32;
        let diag = client
            .diags
            .get(&uri)
            .and_then(|ds| ds.iter().find(|d| d.line == line).or_else(|| ds.iter().max_by_key(|d| (d.severity == 1, d.line))));
        if let Some(d) = diag {
            let msg: String = d.message.chars().take(46).collect();
            label.push_str("  ");
            label.push_str(&msg);
        }
        label
    }

    fn open(&mut self, path: PathBuf) {
        if let Some(i) = self
            .docs
            .iter()
            .position(|d| d.path.as_deref() == Some(path.as_path()))
        {
            self.active = i;
            self.palette = None;
            return;
        }
        let src = std::fs::read_to_string(&path).unwrap_or_default();
        let lang = doc_language(&path, &src);
        let mut edit = TextEdit::new(src);
        edit.set_line_home_end(true);
        edit.set_caret(0);
        let name = name_of(&path);
        let saved = edit.text.clone();
        let stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        self.docs.push(Doc { path: Some(path), name, edit, lang, saved, dirty: false, stamp });
        self.active = self.docs.len() - 1;
        self.palette = None;
    }

    fn save(&mut self) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let Some(path) = doc.path.clone() else {
            self.note = "untitled: no path".into();
            return;
        };
        match std::fs::write(&path, &doc.edit.text) {
            Ok(()) => {
                doc.saved = doc.edit.text.clone();
                doc.dirty = false;
                self.note = format!("saved {}", doc.name);
            }
            Err(e) => self.note = format!("save failed: {e}"),
        }
    }

    fn close(&mut self, i: usize) {
        if self.docs.len() <= 1 {
            self.note = "last tab".into();
            return;
        }
        if self.docs[i].dirty && self.close_armed != Some(i) {
            self.close_armed = Some(i);
            self.note = format!("{} unsaved — Ctrl+W again to discard", self.docs[i].name);
            return;
        }
        self.close_armed = None;
        self.docs.remove(i);
        if self.active >= self.docs.len() {
            self.active = self.docs.len() - 1;
        }
    }

    fn new_doc(&mut self) {
        let n = self.docs.len() + 1;
        let mut edit = TextEdit::new(format!("# untitled {n}\n"));
        edit.set_caret(0);
        let saved = edit.text.clone();
        self.docs.push(Doc {
            path: None,
            name: format!("untitled-{n}.md"),
            edit,
            lang: Some("markdown"),
            saved,
            dirty: false,
            stamp: None,
        });
        self.active = self.docs.len() - 1;
    }

    fn caret(&self) -> (usize, usize) {
        let Some(d) = self.docs.get(self.active) else { return (1, 1) };
        let byte = d.edit.focus.min(d.edit.text.len());
        let line = d.edit.line_of_byte(byte);
        let start = d.edit.line_range(line).start;
        let col = d.edit.text[start..byte].chars().count() + 1;
        (line + 1, col)
    }


    // ---------------------------------------------------------------- vim
    fn vim_label(&self) -> &'static str {
        match self.vim_mode {
            VimMode::Normal => "NORMAL",
            VimMode::Insert => "INSERT",
            VimMode::Visual => "VISUAL",
        }
    }

    fn vim_line_col(&self, pos: usize) -> (usize, usize) {
        let t = &self.docs[self.active].edit.text;
        let pos = pos.min(t.len());
        let mut line = 0;
        let mut start = 0;
        for (i, b) in t.bytes().enumerate() {
            if i >= pos { break; }
            if b == b'\n' { line += 1; start = i + 1; }
        }
        (line, pos - start)
    }

    fn vim_line_start(&self, line: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        let mut cur = 0;
        let mut start = 0;
        for (i, b) in t.bytes().enumerate() {
            if b == b'\n' {
                if cur == line { return start; }
                cur += 1;
                start = i + 1;
            }
        }
        start
    }

    fn vim_lines(&self) -> usize {

