        self.docs[self.active].edit.text.lines().count().max(1)
    }

    fn vim_put(&mut self, pos: usize, select: bool) {
        let t = &self.docs[self.active].edit.text;
        let mut p = pos.min(t.len());
        while p > 0 && !t.is_char_boundary(p) { p -= 1; }
        let d = &mut self.docs[self.active];
        if select {
            let a = self.vim_anchor.unwrap_or(p);
            d.edit.set_selection(a, p);
        } else {
            d.edit.set_selection(p, p);
        }
    }

    fn vim_move_to(&mut self, pos: usize) {
        let visual = self.vim_mode == VimMode::Visual;
        self.vim_put(pos, visual);
        if !visual { self.vim_anchor = None; }
    }

    fn vim_step_chars(&self, pos: usize, n: isize) -> usize {
        let t = &self.docs[self.active].edit.text;
        let mut p = pos.min(t.len());
        if n >= 0 {
            for _ in 0..n {
                match t[p..].chars().next() {
                    Some(c) => p += c.len_utf8(),
                    None => break,
                }
            }
        } else {
            for _ in 0..(-n) {
                match t[..p].chars().next_back() {
                    Some(c) => p -= c.len_utf8(),
                    None => break,
                }
            }
        }
        p
    }

    fn vim_word_next(&self, pos: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        let isw = |c: char| c.is_alphanumeric() || c == '_';
        let mut p = pos.min(t.len());
        // skip the word under the caret, then the gap after it
        while p < t.len() {
            let c = t[p..].chars().next().unwrap();
            if isw(c) { p += c.len_utf8(); } else { break; }
        }
        while p < t.len() {
            let c = t[p..].chars().next().unwrap();
            if isw(c) { break; }
            if c == '\n' { p += 1; break; }
            p += c.len_utf8();
        }
        p
    }

    fn vim_word_prev(&self, pos: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        let isw = |c: char| c.is_alphanumeric() || c == '_';
        let mut p = pos.min(t.len());
        while p > 0 {
            match t[..p].chars().next_back() {
                Some(c) if !isw(c) => p -= c.len_utf8(),
                _ => break,
            }
        }
        while p > 0 {
            match t[..p].chars().next_back() {
                Some(c) if isw(c) => p -= c.len_utf8(),
                _ => break,
            }
        }
        p
    }

    fn vim_line_end(&self, pos: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        match t[pos.min(t.len())..].find('\n') {
            Some(i) => pos + i,
            None => t.len(),
        }
    }

    fn vim_search_step(&mut self, forward: bool, n: usize) {
        let Some(q) = self.vim_search.as_ref().map(|q| q.to_ascii_lowercase()) else { return };
        if q.is_empty() { return; }
        let text = self.docs[self.active].edit.text.to_ascii_lowercase();
        let mut hits = Vec::new();
        let mut from = 0;
        while let Some(i) = text[from..].find(&q) {
            hits.push(from + i);
            from += i + q.len().max(1);
            if from >= text.len() { break; }
        }
        if hits.is_empty() {
            self.note = "no matches".into();
            return;
        }
        let caret = self.docs[self.active].edit.focus;
        let target = if forward {
            let start = hits.iter().position(|h| *h > caret).unwrap_or(0);
            hits[(start + n - 1) % hits.len()]
        } else {
            let start = hits.iter().rposition(|h| *h < caret).unwrap_or(hits.len() - 1);
            hits[(start + hits.len() - (n % hits.len())) % hits.len()]
        };
        self.vim_put(target, false);
        self.vim_mode = VimMode::Normal;
        self.note = format!("match {}", hits.iter().position(|h| *h == target).map(|i| i + 1).unwrap_or(0));
    }

    fn vim_delete_range(&mut self, a: usize, b: usize) {
        let d = &mut self.docs[self.active];
        d.edit.set_selection(a, b);
        d.edit.insert("");
    }

    fn vim_delete_line(&mut self, n: usize) {
        let (line, _) = self.vim_line_col(self.docs[self.active].edit.focus);
        let start = self.vim_line_start(line);
        let mut end = start;
        for _ in 0..n {
            end = self.vim_line_end(end);
            if end < self.docs[self.active].edit.text.len() { end += 1; }
        }
        self.vim_yank = self.docs[self.active].edit.text[start..end].to_string();
        self.vim_yank_line = true;
        self.vim_delete_range(start, end);
        self.vim_move_to(start.min(self.docs[self.active].edit.text.len()));
    }

    fn vim_yank_line(&mut self, n: usize) {
        let (line, _) = self.vim_line_col(self.docs[self.active].edit.focus);
        let start = self.vim_line_start(line);
        let mut end = start;
        for _ in 0..n {
            end = self.vim_line_end(end);
            if end < self.docs[self.active].edit.text.len() { end += 1; }
        }
        self.vim_yank = self.docs[self.active].edit.text[start..end].to_string();
        self.vim_yank_line = true;
        self.note = format!("yanked {} line(s)", n);
    }

    fn vim_paste(&mut self) {
        if self.vim_yank.is_empty() { return; }
        let text = self.vim_yank.clone();
        let linewise = self.vim_yank_line;
        let pos = self.docs[self.active].edit.focus;
        let at = if linewise {
            self.vim_line_end(pos)
        } else {
            self.vim_step_chars(pos, 1)
        };
        let d = &mut self.docs[self.active];
        let at = at.min(d.edit.text.len());
        d.edit.set_selection(at, at);
        if linewise {
            let ins = if text.ends_with('\n') { text } else { format!("{text}\n") };
            d.edit.insert(&ins);
            // leave the caret at the first pasted line's start
            let line = self.vim_line_col(at).0 + 1;
            let start = self.vim_line_start(line);
            let e = &mut self.docs[self.active];
            e.edit.set_selection(start, start);
        } else {
            d.edit.insert(&text);
            let p = at + text.len();
            let e = &mut self.docs[self.active];
            e.edit.set_selection(p, p);
        }
        self.vim_mode = VimMode::Normal;
    }

    fn vim_cmd(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let (k, mods) = (&e.key, e.mods);
        let visual = self.vim_mode == VimMode::Visual;
        let count = if self.vim_count == 0 { 1 } else { self.vim_count };
        let plain = !(mods.cmd || mods.ctrl || mods.alt || mods.logo);

        if let Key::Escape = k {
            self.vim_count = 0;
            self.vim_pending = None;
            if visual {
                self.vim_mode = VimMode::Normal;
                self.vim_anchor = None;
                let p = self.docs[self.active].edit.focus;
                self.vim_put(p, false);
            } else {
                self.vim_mode = VimMode::Normal;
            }
            return true;
        }
        if mods.ctrl && matches!(k, Key::Text(t) if t.eq_ignore_ascii_case("r")) {
            self.docs[self.active].edit.redo();
            return true;
        }
        if !plain {
            return false;
        }

        if let VimMode::Insert = self.vim_mode {
            return false;
        }

        // counts
        if let Key::Text(t) = k {
            if t.len() == 1 && t.chars().next().is_some_and(|c| c.is_ascii_digit()) && !(t == "0" && self.vim_count == 0) {
                let d = t.chars().next().unwrap().to_digit(10).unwrap() as usize;
                self.vim_count = self.vim_count * 10 + d;
                return true;
            }
        }

        let caret = self.docs[self.active].edit.focus;
        match k {
            Key::Text(t) if t == "h" => { let p = self.vim_step_chars(caret, -(count as isize)); self.vim_move_to(p); }
            Key::Text(t) if t == "l" => { let p = self.vim_step_chars(caret, count as isize); self.vim_move_to(p); }
            Key::Text(t) if t == "j" => {
                let (line, col) = self.vim_line_col(caret);
                let target = (line + count).min(self.vim_lines() - 1);
                let start = self.vim_line_start(target);
                let end = self.vim_line_end(start);
                let p = self.vim_step_chars(start, col.min(end - start) as isize).min(end);
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "k" => {
                let (line, col) = self.vim_line_col(caret);
                let target = line.saturating_sub(count);
                let start = self.vim_line_start(target);
                let end = self.vim_line_end(start);
                let p = self.vim_step_chars(start, col.min(end - start) as isize).min(end);
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "w" => { let mut p = caret; for _ in 0..count { p = self.vim_word_next(p); } self.vim_move_to(p); }
            Key::Text(t) if t == "b" => { let mut p = caret; for _ in 0..count { p = self.vim_word_prev(p); } self.vim_move_to(p); }
            Key::Text(t) if t == "0" => { let (line, _) = self.vim_line_col(caret); let p = self.vim_line_start(line); self.vim_move_to(p); }
            Key::Text(t) if t == "$" => { let p = self.vim_line_end(caret); self.vim_move_to(p); }
            Key::Text(t) if t == "G" => { let p = self.vim_line_start(self.vim_lines() - 1); self.vim_move_to(p); }
            Key::Text(t) if t == "g" => {
                if self.vim_pending == Some('g') {
                    self.vim_pending = None;
                    self.vim_move_to(0);
                } else {
                    self.vim_pending = Some('g');
                }
            }
            Key::Text(t) if t == "i" => { self.vim_mode = VimMode::Insert; self.vim_anchor = None; }
            Key::Text(t) if t == "a" => {
                let p = self.vim_step_chars(caret, 1);
                self.vim_put(p, false);
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "I" => {
                let (line, _) = self.vim_line_col(caret);
                let p = self.vim_line_start(line);
                self.vim_put(p, false);
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "A" => {
                let p = self.vim_line_end(caret);
                self.vim_put(p, false);
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "o" => {
                let p = self.vim_line_end(caret);
                let d = &mut self.docs[self.active];
                d.edit.set_selection(p, p);
                d.edit.insert("\n");
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "O" => {
                let (line, _) = self.vim_line_col(caret);
                let p = self.vim_line_start(line);
                let d = &mut self.docs[self.active];
                d.edit.set_selection(p, p);
                d.edit.insert("\n");
                let back = self.vim_step_chars(p, -(1));
                let e = &mut self.docs[self.active];
                e.edit.set_selection(back, back);
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "/" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                let mut repl = TextEdit::new(String::new());
                repl.set_single_line(true);
                let _ = repl;
                self.find = Some(Find { input, index: 0, matches: Vec::new(), replace: None });
                tx.focus("find-input", false);
            }
            Key::Text(t) if t == ":" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                self.ex = Some(input);

