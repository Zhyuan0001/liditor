//! The Vim subset: modes, operators, motions, text objects and the `:` command line

use super::*;

#[derive(Clone, Copy)]
pub(crate) enum VimRepeat {
    Line(char, usize),
    Object(char, char, char, usize),
    Char(char, usize),
    Paste,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum VimMode { Normal, Insert, Visual }

impl App {
    // ---------------------------------------------------------------- vim
    pub(crate) fn vim_label(&self) -> &'static str {
        match self.vim_mode {
            VimMode::Normal => "NORMAL",
            VimMode::Insert => "INSERT",
            VimMode::Visual => "VISUAL",
        }
    }
}

impl App {
    pub(crate) fn vim_line_col(&self, pos: usize) -> (usize, usize) {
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
}

impl App {
    pub(crate) fn vim_line_start(&self, line: usize) -> usize {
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
}

impl App {
    pub(crate) fn vim_lines(&self) -> usize {
        self.docs[self.active].edit.text.lines().count().max(1)
    }
}

impl App {
    pub(crate) fn vim_put(&mut self, pos: usize, select: bool) {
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
}

impl App {
    pub(crate) fn vim_move_to(&mut self, pos: usize) {
        let visual = self.vim_mode == VimMode::Visual;
        self.vim_put(pos, visual);
        if !visual { self.vim_anchor = None; }
    }
}

impl App {
    pub(crate) fn vim_step_chars(&self, pos: usize, n: isize) -> usize {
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
}

impl App {
    pub(crate) fn vim_word_next(&self, pos: usize) -> usize {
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
}

impl App {
    pub(crate) fn vim_word_prev(&self, pos: usize) -> usize {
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
}

impl App {
    pub(crate) fn vim_line_end(&self, pos: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        match t[pos.min(t.len())..].find('\n') {
            Some(i) => pos + i,
            None => t.len(),
        }
    }
}

impl App {
    pub(crate) fn vim_search_step(&mut self, forward: bool, n: usize) {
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
}

impl App {
    pub(crate) fn vim_delete_range(&mut self, a: usize, b: usize) {
        let d = &mut self.docs[self.active];
        d.edit.set_selection(a, b);
        d.edit.insert("");
    }
}

impl App {
    pub(crate) fn vim_delete_line(&mut self, n: usize) {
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
}

impl App {
    pub(crate) fn vim_yank_line(&mut self, n: usize) {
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
}

impl App {
    pub(crate) fn vim_paste(&mut self) {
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
        self.vim_repeat = Some(VimRepeat::Paste);
    }
}

impl App {
    pub(crate) fn vim_cmd(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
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

        if let Some((op, n)) = self.vim_op {
            if let Key::Escape = k {
                self.vim_op = None;
                self.vim_obj_prefix = None;
                self.note = "operator cancelled".into();
                return true;
            }
            if let Key::Text(t) = k {
                if t == "i" || t == "a" {
                    self.vim_obj_prefix = Some(t.chars().next().unwrap());
                    return true;
                }
                if let Some(prefix) = self.vim_obj_prefix.take() {
                    let kind = t.chars().next().unwrap_or('w');
                    if let Some((a, b)) = self.vim_object_range(prefix, kind, n) {
                        self.vim_apply_op(op, a, b, false, tx);
                        self.vim_repeat = Some(VimRepeat::Object(op, prefix, kind, n));
                    } else {
                        self.note = format!("no text object {prefix}{kind}");
                    }
                    self.vim_op = None;
                    self.vim_count = 0;
                    return true;
                }
                if t.chars().next() == Some(op) {
                    let (start, end, _) = self.current_line_bounds();
                    let mut end2 = end;
                    for _ in 1..n {
                        end2 = self.vim_line_end(end2);
                        if end2 < self.docs[self.active].edit.text.len() { end2 += 1; }
                    }
                    self.vim_apply_op(op, start, end2.min(self.docs[self.active].edit.text.len()), true, tx);
                    self.vim_repeat = Some(VimRepeat::Line(op, n));
                    self.vim_op = None;
                    self.vim_count = 0;
                    return true;
                }
                let motion = t.chars().next().unwrap_or(' ');
                if let Some((a, b, linewise)) = self.vim_motion_range(motion, n) {
                    self.vim_apply_op(op, a, b, linewise, tx);
                    self.vim_repeat = Some(VimRepeat::Line(op, n));
                    self.vim_op = None;
                    self.vim_count = 0;
                    return true;
                }
            }
            if let Key::Text(t) = k {
                if t == "G" {
                    let last = self.vim_lines() - 1;
                    let start = self.vim_line_start(last);
                    self.vim_apply_op(op, self.docs[self.active].edit.focus, self.vim_line_end(start), true, tx);
                    self.vim_repeat = Some(VimRepeat::Line(op, n));
                    self.vim_op = None;
                    self.vim_count = 0;
                    return true;
                }
            }
            self.vim_op = None;
            self.vim_obj_prefix = None;
            self.note = "unknown operator target".into();
            return true;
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
                self.find = Some(Find::new(false));
                tx.focus("find-input", false);
            }
            Key::Text(t) if t == ":" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                self.ex = Some(input);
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
                let p = self.docs[self.active].edit.focus;
                let q = self.vim_step_chars(p, count as isize);
                self.vim_apply_op('d', p, q, false, tx);
                self.vim_repeat = Some(VimRepeat::Char('d', count));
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
                    self.vim_apply_op('d', lo, hi, false, tx);
                    self.vim_mode = VimMode::Normal;
                    self.vim_anchor = None;
                } else {
                    self.vim_op = Some(('d', count));
                }
            }
            Key::Text(t) if t == "y" => {
                if visual {
                    let a = self.vim_anchor.unwrap_or(caret);
                    let (lo, hi) = (a.min(caret), a.max(caret));
                    self.vim_apply_op('y', lo, hi, false, tx);
                    self.vim_mode = VimMode::Normal;
                    self.vim_anchor = None;
                } else {
                    self.vim_op = Some(('y', count));
                }
            }
            Key::Text(t) if t == "c" => {
                if visual {
                    let a = self.vim_anchor.unwrap_or(caret);
                    let (lo, hi) = (a.min(caret), a.max(caret));
                    self.vim_apply_op('c', lo, hi, false, tx);
                    self.vim_anchor = None;
                } else {
                    self.vim_op = Some(('c', count));
                }
            }
            Key::Text(t) if t == "." => {
                self.vim_repeat_apply(tx);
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
}

/// One squiggle per diagnostic, clipped to its first line: `Span` underline is a text decoration,
/// and ranges that cross lines are rare enough that a single line under it reads fine.
pub(crate) fn vim_cursor_spans(s: &App, text: &str, t: &tok::Theme) -> Vec<Span> {
    if !s.vim || s.vim_mode != VimMode::Normal { return Vec::new(); }
    let caret = s.docs[s.active].edit.focus.min(text.len());
    let mut start = caret;
    if text[start..].chars().next().map(|c| c == '\n').unwrap_or(true) {
        if start == 0 { return Vec::new(); }
        start -= text[..start].chars().next_back().map(|c| c.len_utf8()).unwrap_or(0);
    }
    let Some(c) = text[start..].chars().next() else { return Vec::new() };
    if c == '\n' { return Vec::new(); }
    let end = start + c.len_utf8();
    vec![Span::new(start, end).bg(t.text, 0.0).color(t.bg)]
}

pub(crate) fn ex_view(s: &App, t: &tok::Theme) -> El {
    let input = s.ex.as_ref().unwrap();
    col()
        .grow(1.0)
        .h_full()
        .fill(t.bg)
        .padding(60.0)
        .items_center()
        .child(
            col()
                .w(420.0)
                .gap(8.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
                .child(text(":").font(type_::SECTION).color(t.text_secondary))
                .child(
                    text_input(input, type_::MONO_CAPTION)
                        .key("ex-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder("w | q | wq | q! | line number", t.text_secondary)
                        .on_edit(|s: &mut App| s.ex.as_mut().unwrap())
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let cmd = s.ex.as_ref().map(|e| e.text.trim().to_string()).unwrap_or_default();
                                s.ex = None;
                                tx.focus("editor", false);
                                match cmd.as_str() {
                                    "w" => s.save(),
                                    "q" => s.close(s.active),
                                    "q!" => {
                                        let i = s.active;
                                        s.docs[i].dirty = false;
                                        s.close(i);
                                    }
                                    "wq" => {
                                        s.save();
                                        s.close(s.active);
                                    }
                                    _ => s.run_ex(&cmd),
                                }
                                true
                            }
                            Key::Escape => {
                                s.ex = None;
                                tx.focus("editor", false);
                                true
                            }
                            _ => false,
                        }),
                )
                .child(text("enter runs · esc cancels").font(type_::SECTION).color(t.text_secondary)),
        )
}

pub(crate) fn vim_editor_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    // The editor's own handler runs before Rune's built-in caret motions, which read
    // `Alt+Left` as "previous word" and `Alt+Up` as "line up" and never pass them on.
    if e.mods.alt && !e.mods.shift && !e.mods.ctrl && !e.mods.cmd && !e.mods.logo {
        match e.key {
            Key::Left => { s.nav_back(); return true; }
            Key::Right => { s.nav_forward(); return true; }
            Key::Up if !s.vim => { s.move_current_line(-1); return true; }
            Key::Down if !s.vim => { s.move_current_line(1); return true; }
            _ => {}
        }
    }
    if !s.vim { return false; }
    if s.vim_mode == VimMode::Insert && !matches!(e.key, Key::Escape) { return false; }
    s.vim_cmd(e, tx)
}

impl App {
    pub(crate) fn vim_object_range(&self, prefix: char, kind: char, count: usize) -> Option<(usize, usize)> {
        let text = &self.docs[self.active].edit.text;
        let caret = self.docs[self.active].edit.focus.min(text.len());
        if kind == 'w' {
            let mut start = caret;
            let mut end = caret;
            for _ in 0..count.max(1) {
                let (s, e) = Self::word_range_at(text, end)?;
                if start == caret { start = s; }
                end = e;
            }
            if prefix == 'a' {
                while end < text.len() {
                    let c = text[end..].chars().next()?;
                    if !c.is_whitespace() { break; }
                    end += c.len_utf8();
                }
            }
            return Some((start, end));
        }
        if matches!(kind, '"' | '\'' | '`') {
            let line = self.docs[self.active].edit.line_range(self.docs[self.active].edit.line_of_byte(caret));
            let quote = kind as u8;
            let mut a = None;
            let mut b = None;
            for i in line.clone() {
                if text.as_bytes()[i] == quote {
                    if i < caret { a = Some(i); }
                    if i >= caret { b = Some(i); break; }
                }
            }
            let (a, b) = (a?, b?);
            return Some(if prefix == 'i' { (a + 1, b) } else { (a, (b + 1).min(text.len())) });
        }
        let (open, close) = match kind {
            '(' | ')' => ('(', ')'),
            '[' | ']' => ('[', ']'),
            '{' | '}' => ('{', '}'),
            '<' | '>' => ('<', '>'),
            _ => return None,
        };
        let mut depth = 0usize;
        let mut a = None;
        for (i, c) in text[..caret].char_indices().rev() {
            if c == close { depth += 1; }
            if c == open {
                if depth == 0 { a = Some(i); break; }
                depth -= 1;
            }
        }
        let a = a?;
        let mut depth = 0usize;
        let mut b = None;
        for (i, c) in text[a..].char_indices() {
            let i = a + i;
            if c == open { depth += 1; }
            if c == close {
                depth -= 1;
                if depth == 0 { b = Some(i); break; }
            }
        }
        let b = b?;
        Some(if prefix == 'i' { ((a + 1).min(b), b) } else { (a, (b + 1).min(text.len())) })
    }
}

impl App {
    pub(crate) fn vim_motion_range(&self, motion: char, count: usize) -> Option<(usize, usize, bool)> {
        let caret = self.docs[self.active].edit.focus;
        match motion {
            'w' => { let mut p = caret; for _ in 0..count { p = self.vim_word_next(p); } Some((caret, p, false)) }
            'b' => { let mut p = caret; for _ in 0..count { p = self.vim_word_prev(p); } Some((p, caret, false)) }
            '$' => { let p = self.vim_line_end(caret); Some((caret, p, false)) }
            '0' => { let (line, _) = self.vim_line_col(caret); Some((self.vim_line_start(line), caret, false)) }
            'G' => {
                let last = self.vim_lines() - 1;
                Some((self.vim_line_start(last), self.vim_line_end(self.vim_line_start(last)), true))
            }
            _ => None,
        }
    }
}

impl App {
    pub(crate) fn vim_apply_op(&mut self, op: char, a: usize, b: usize, linewise: bool, tx: &mut Tx) {
        let (lo, hi) = (a.min(b), a.max(b));
        if lo == hi { return; }
        let yanked = self.docs[self.active].edit.text[lo..hi].to_string();
        self.vim_yank = yanked.clone();
        self.vim_yank_line = linewise;
        if self.config.vim_system_clipboard { tx.copy(yanked); }
        if op != 'y' {
            self.vim_delete_range(lo, hi);
        }
        self.vim_mode = if op == 'c' { VimMode::Insert } else { VimMode::Normal };
        self.vim_move_to(lo.min(self.docs[self.active].edit.text.len()));
    }
}

impl App {
    pub(crate) fn vim_repeat_apply(&mut self, tx: &mut Tx) {
        let Some(rep) = self.vim_repeat else { return };
        match rep {
            VimRepeat::Line(op, n) => {
                let (start, end, _line) = self.current_line_bounds();
                let mut end2 = end;
                for _ in 1..n {
                    end2 = self.vim_line_end(end2);
                    if end2 < self.docs[self.active].edit.text.len() { end2 += 1; }
                }
                self.vim_apply_op(op, start, end2.min(self.docs[self.active].edit.text.len()), true, tx);
                self.vim_repeat = Some(VimRepeat::Line(op, n));
            }
            VimRepeat::Object(op, prefix, kind, n) => {
                let caret = self.docs[self.active].edit.focus;
                if let Some((a, b)) = self.vim_object_range(prefix, kind, n) {
                    let _ = caret;
                    self.vim_apply_op(op, a, b, false, tx);
                    self.vim_repeat = Some(VimRepeat::Object(op, prefix, kind, n));
                }
            }
            VimRepeat::Char(op, n) => {
                let p = self.docs[self.active].edit.focus;
                let q = self.vim_step_chars(p, n as isize);
                self.vim_apply_op(op, p, q, false, tx);
                self.vim_repeat = Some(VimRepeat::Char(op, n));
            }
            VimRepeat::Paste => self.vim_paste(),
        }
        self.vim_mode = if matches!(rep, VimRepeat::Line('c', _) | VimRepeat::Object('c', _, _, _)) { VimMode::Insert } else { VimMode::Normal };
    }
}

impl App {
    pub(crate) fn current_line_bounds_at_line(&self, line: usize) -> (usize, usize, usize) {
        let text = &self.docs[self.active].edit.text;
        let line = line.min(self.vim_lines().saturating_sub(1));
        let start = self.vim_line_start(line);
        let mut end = self.vim_line_end(start);
        if end < text.len() && text.as_bytes()[end] == b'\n' { end += 1; }
        (start, end, line)
    }
}

impl App {
    pub(crate) fn run_ex(&mut self, cmd: &str) {
        if let Some(rest) = cmd.strip_prefix("e ") {
            let path = if Path::new(rest).is_absolute() { PathBuf::from(rest) } else { self.root.join(rest) };
            self.open(path);
            return;
        }
        if cmd == "bn" {
            if !self.docs.is_empty() { self.active = (self.active + 1) % self.docs.len(); }
            return;
        }
        if cmd == "bp" {
            if !self.docs.is_empty() { self.active = (self.active + self.docs.len() - 1) % self.docs.len(); }
            return;
        }
        if let Some(rest) = cmd.strip_prefix("%s/").or_else(|| cmd.strip_prefix("s/")) {
            let all = cmd.starts_with('%');
            let mut parts = rest.split('/');
            let old = parts.next().unwrap_or("");
            let new = parts.next().unwrap_or("");
            let flags = parts.next().unwrap_or("");
            if old.is_empty() { self.note = "empty substitute pattern".into(); return; }
            let whole = all;
            let global = flags.contains('g');
            let line_range = if whole { None } else { Some(self.current_line_bounds()) };
            let text = self.docs[self.active].edit.text.clone();
            let region = line_range.map(|(a, b, _)| (a, b)).unwrap_or((0, text.len()));
            let source = &text[region.0..region.1];
            let replaced = if global { source.replace(old, new) } else { source.replacen(old, new, 1) };
            if replaced == source { self.note = format!("no match: {old}"); return; }
            let caret = self.docs[self.active].edit.focus;
            let doc = &mut self.docs[self.active];
            doc.edit.set_selection(region.0, region.1);
            doc.edit.insert(&replaced);
            doc.edit.set_caret((region.0 + caret.saturating_sub(region.0).min(replaced.len())).min(doc.edit.text.len()));
            doc.dirty = doc.edit.text != doc.saved;
            self.note = format!("substituted {old} → {new}");
            return;
        }
        if let Ok(n) = cmd.parse::<usize>() {
            let line = n.saturating_sub(1).min(self.vim_lines().saturating_sub(1));
            let p = self.vim_line_start(line);
            let d = &mut self.docs[self.active];
            d.edit.set_selection(p, p);
            return;
        }
        self.note = format!("unknown ex: {cmd}");
    }
}
