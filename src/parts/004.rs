                tx.focus("ex-input", false);
            }
            Key::Text(t) if t == "v" => {
                if visual {
                    self.vim_mode = VimMode::Normal;
                    self.vim_anchor = None;
                } else {
                    self.vim_anchor = Some(caret);
                    self.vim_mode = VimMode::Visual;
                }
            }
            Key::Text(t) if t == "x" => {
                for _ in 0..count {
                    let p = self.docs[self.active].edit.focus;
                    let q = self.vim_step_chars(p, 1);
                    if q > p { self.vim_delete_range(p, q); }
                }
            }
            Key::Text(t) if t == "n" => {
                self.vim_search_step(true, count);
            }
            Key::Text(t) if t == "N" => {
                self.vim_search_step(false, count);
            }
            Key::Text(t) if t == "d" => {
                if visual {
                    let a = self.vim_anchor.unwrap_or(caret);
                    let (lo, hi) = (a.min(caret), a.max(caret));
                    self.vim_yank = self.docs[self.active].edit.text[lo..hi].to_string();
                    self.vim_yank_line = false;
                    self.vim_delete_range(lo, hi);
                    self.vim_mode = VimMode::Normal;
                    self.vim_anchor = None;
                    self.vim_move_to(lo);
                } else if self.vim_pending == Some('d') {
                    self.vim_pending = None;
                    let n = count;
                    self.vim_delete_line(n);
                } else {
                    self.vim_pending = Some('d');
                }
            }
            Key::Text(t) if t == "y" => {
                if visual {
                    let a = self.vim_anchor.unwrap_or(caret);
                    let (lo, hi) = (a.min(caret), a.max(caret));
                    self.vim_yank = self.docs[self.active].edit.text[lo..hi].to_string();
                    self.vim_yank_line = false;
                    self.vim_mode = VimMode::Normal;
                    self.vim_anchor = None;
                    self.vim_move_to(lo);
                } else if self.vim_pending == Some('y') {
                    self.vim_pending = None;
                    let n = count;
                    self.vim_yank_line(n);
                } else {
                    self.vim_pending = Some('y');
                }
            }
            Key::Text(t) if t == "p" || t == "P" => { self.vim_paste(); }
            Key::Text(t) if t == "u" => { self.docs[self.active].edit.undo(); }
            _ => {
                // Normal/Visual swallows typing so letters never reach the buffer.
                self.vim_count = 0;
                return true;
            }
        }
        self.vim_count = 0;
        true
    }
    fn current_smoothing(&self) -> (FontSmoothing, &'static str) {
        if self.aa == 0 { system_smoothing() } else { SMOOTH_PICKS[self.aa - 1] }
    }

    fn palette_rows(&self) -> usize {
        match self.palette.as_ref() {
            Some(p) if p.commands => self.command_hits().len(),
            Some(_) => self.palette_hits().len(),
            None => 0,
        }
    }

    fn command_hits(&self) -> Vec<(&'static str, &'static str)> {
        let Some(p) = &self.palette else { return Vec::new() };
        let q = p.input.text.to_ascii_lowercase();
        COMMANDS.iter().filter(|(name, _)| q.is_empty() || name.contains(&q)).copied().collect()
    }

    /// 命令面板选中的那条真的执行；输入框失焦由调用方负责。
    fn run_command(&mut self, name: &str, tx: &mut Tx) {
        match name {
            "toggle theme" => self.look = self.look.next(),
            "toggle word wrap" => self.wrap = !self.wrap,
            "zoom in" => self.zoom = (self.zoom + 0.1).clamp(0.7, 2.0),
            "zoom out" => self.zoom = (self.zoom - 0.1).clamp(0.7, 2.0),
            "reset zoom" => self.zoom = 1.0,
            "cycle mono font" => {
                self.mono = (self.mono + 1) % MONO_PICKS.len();
                tx.set_font_families(SANS, MONO_PICKS[self.mono].1);
            }
            "cycle antialiasing" => self.cycle_aa(),
            "find in file" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                self.find = Some(Find { input, index: 0, matches: Vec::new(), replace: None });
                tx.focus("find-input", false);
            }
            "replace in file" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                let mut repl = TextEdit::new(String::new());
                repl.set_single_line(true);
                self.find = Some(Find { input, index: 0, matches: Vec::new(), replace: Some(repl) });
                tx.focus("find-input", false);
            }
            "search project" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                self.search = Some(Search { input, index: 0, hits: Vec::new() });
                tx.focus("search-input", false);
            }
            "problems panel" => { self.problems_open = !self.problems_open; self.problem_at = None; }
            "reload from disk" => {
                let i = self.active;
                if self.docs.get(i).map(|d| d.dirty).unwrap_or(false) {
                    self.note = "unsaved changes; not reloading".into();
                } else {
                    self.reload_from_disk(i);
                }
            }
            "save" => self.save(),
            "close tab" => { let i = self.active; self.close(i); }
            "toggle vim mode" => {
                self.vim = !self.vim;
                self.vim_mode = if self.vim { VimMode::Normal } else { VimMode::Insert };
                self.vim_count = 0;
                self.vim_pending = None;
                self.note = format!("vim mode {}", if self.vim { "on" } else { "off" });
            }
            "go to line" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                self.goto = Some(input);
                tx.focus("goto-input", false);
            }
            other => self.note = format!("unknown command: {other}"),
        }
    }

    fn cycle_aa(&mut self) {
        self.aa = (self.aa + 1) % AA_COUNT;
        self.aa_dirty = true;
        let (_, label) = self.current_smoothing();
        self.note = format!("font smoothing: {}", if self.aa == 0 { format!("auto ({label})") } else { label.to_string() });
    }

    fn palette_hits(&self) -> Vec<&PathBuf> {
        let Some(p) = &self.palette else { return Vec::new() };
        if p.commands { return Vec::new(); }
        let q = p.input.text.to_ascii_lowercase();
        self.files
            .iter()
            .filter(|f| q.is_empty() || pretty(f, &self.root).to_ascii_lowercase().contains(&q))
            .take(40)
            .collect()
    }

    /// 把当前命中换成替换框里的文字，然后跳到下一个命中。
    fn replace_one(&mut self) {
        let Some(f) = self.find.as_ref() else { return };
        let Some(repl) = f.replace.as_ref() else { return };
        let Some((a, b)) = f.matches.get(f.index).copied() else { return };
        let text = repl.text.clone();
        let doc = &mut self.docs[self.active];
        doc.edit.set_selection(a, b);
        doc.edit.insert(&text);
        let i = self.active;
        self.docs[i].dirty = self.docs[i].edit.text != self.docs[i].saved;
        self.recompute_find();
        if let Some(f) = &mut self.find {
            if !f.matches.is_empty() {
                f.index = f.index.min(f.matches.len() - 1);
            }
        }
        self.jump_to_match();
    }

    /// 从后往前一次换掉全部命中，避免位移污染前面的区间。
    fn replace_all(&mut self) {
        let Some(f) = self.find.as_ref() else { return };
        let Some(repl) = f.replace.as_ref() else { return };
        let text = repl.text.clone();
        let matches = f.matches.clone();
        if matches.is_empty() {
            return;
        }
        let doc = &mut self.docs[self.active];
        doc.edit.undo_group(|edit| {
            for (a, b) in matches.iter().rev() {
                edit.set_selection(*a, *b);
                edit.insert(&text);
            }
        });
        let n = matches.len();
        let i = self.active;
        self.docs[i].dirty = self.docs[i].edit.text != self.docs[i].saved;
        self.recompute_find();
        if let Some(f) = &mut self.find {
            f.index = 0;
        }
        self.jump_to_match();
        self.note = format!("replaced {n}");
    }

    fn find_note(&self) -> String {
        let Some(f) = &self.find else { return String::new() };
        if f.input.text.is_empty() {
            return String::new();
        }
        if f.matches.is_empty() {
            return "no matches".into();
        }
        format!("{} / {}", f.index + 1, f.matches.len())
    }

    /// Case-insensitive substring search across the sidebar's files, first hit per line.
    fn run_search(&mut self) {
        let Some(query) = self.search.as_ref().map(|s| s.input.text.to_ascii_lowercase()) else {
            return;
        };
        if let Some(s) = &mut self.search {
            s.hits.clear();
            s.index = 0;
        }
        if query.is_empty() {
            return;
        }
        let mut hits: Vec<Hit> = Vec::new();
        for path in &self.files {
            if hits.len() >= 300 {
                break;
            }
            let Ok(meta) = std::fs::metadata(path) else { continue };
            if meta.len() > 2_000_000 {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(path) else { continue };
            for (n, line) in text.lines().enumerate() {
                let Some(col) = line.to_ascii_lowercase().find(&query) else { continue };
                let mut snippet = line.trim().to_string();
                if snippet.chars().count() > 110 {
                    snippet = snippet.chars().take(110).collect::<String>() + "…";
                }
                hits.push(Hit { path: path.clone(), line: n + 1, col, len: query.len(), text: snippet });
                if hits.len() >= 300 {
                    break;
                }
            }
        }
        if let Some(s) = &mut self.search {
            s.hits = hits;
        }
    }

    /// Opens the file behind a search hit and puts the caret on the match.
    fn open_hit(&mut self, i: usize) {
        let Some(hit) = self.search.as_ref().and_then(|s| s.hits.get(i).cloned()) else { return };
        let path = hit.path.clone();
        self.open(path);
        if let Some(doc) = self.docs.get_mut(self.active) {
            let mut offset = 0usize;
            let mut line_no = 1usize;
            for line in doc.edit.text.split_inclusive('\n') {
                if line_no == hit.line {
                    let at = (offset + hit.col).min(doc.edit.text.len());
                    doc.edit.set_selection(at, (at + hit.len).min(doc.edit.text.len()));
                    break;
                }
                offset += line.len();
                line_no += 1;
            }
        }
    }

    fn recompute_find(&mut self) {
        let text = self.docs.get(self.active).map(|d| d.edit.text.clone()).unwrap_or_default();
        let Some(f) = &mut self.find else { return };
        f.matches.clear();
        f.index = 0;
        if f.input.text.is_empty() {
            return;
        }
        let hay = text.to_ascii_lowercase();
        let needle = f.input.text.to_ascii_lowercase();
        let mut from = 0usize;
        while from + needle.len() <= hay.len() {
            let Some(off) = hay[from..].find(&needle) else { break };
            let s = from + off;
            f.matches.push((s, s + needle.len()));
            if f.matches.len() > 5000 {

