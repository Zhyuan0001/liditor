//! Command palette, in-file find/replace and project search

use super::*;

pub(crate) struct Palette {
    pub(crate) input: TextEdit,
    pub(crate) index: usize,
    /// `true` 时输入过滤的是命令，不是文件。
    pub(crate) commands: bool,
}

pub(crate) struct Find {
    pub(crate) input: TextEdit,
    pub(crate) index: usize,
    pub(crate) matches: Vec<(usize, usize)>,
    /// `Ctrl+H` 打开时多一行替换输入；`Ctrl+F` 时为 `None`。
    pub(crate) replace: Option<TextEdit>,
    pub(crate) case: bool,
    pub(crate) word: bool,
    pub(crate) regex: bool,
}

impl Find {
    pub(crate) fn new(replace: bool) -> Find {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        let repl = if replace {
            let mut r = TextEdit::new(String::new());
            r.set_single_line(true);
            Some(r)
        } else {
            None
        };
        Find { input, index: 0, matches: Vec::new(), replace: repl, case: false, word: false, regex: false }
    }
}

#[derive(Clone)]
pub(crate) struct Hit {
    pub(crate) path: PathBuf,
    pub(crate) line: usize,
    pub(crate) col: usize,
    pub(crate) len: usize,
    pub(crate) text: String,
}

pub(crate) struct Search {
    pub(crate) input: TextEdit,
    pub(crate) index: usize,
    pub(crate) hits: Vec<Hit>,
    pub(crate) case: bool,
    pub(crate) word: bool,
    pub(crate) regex: bool,
}

impl Search {
    pub(crate) fn new() -> Search {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        Search { input, index: 0, hits: Vec::new(), case: false, word: false, regex: false }
    }
}

impl App {
    pub(crate) fn palette_rows(&self) -> usize {
        match self.palette.as_ref() {
            Some(p) if p.commands => self.command_hits().len(),
            Some(_) => self.palette_hits().len(),
            None => 0,
        }
    }
}

impl App {
    pub(crate) fn command_hits(&self) -> Vec<(&'static str, &'static str)> {
        let Some(p) = &self.palette else { return Vec::new() };
        let q = p.input.text.trim().to_ascii_lowercase();
        COMMANDS
            .iter()
            .filter(|(name, _)| {
                q.is_empty()
                    || name.contains(&q)
                    || (self.zh && command_zh(name).contains(p.input.text.trim()))
            })
            .copied()
            .collect()
    }
}

impl App {
    /// 命令面板选中的那条真的执行；输入框失焦由调用方负责。
    pub(crate) fn run_command(&mut self, name: &str, tx: &mut Tx) {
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
                self.find = Some(Find::new(false));
                tx.focus("find-input", false);
            }
            "replace in file" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                let mut repl = TextEdit::new(String::new());
                repl.set_single_line(true);
                self.find = Some(Find::new(true));
                tx.focus("find-input", false);
            }
            "search project" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                self.search = Some(Search::new());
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
            "save as" => open_save_as(self, tx),
            "go to definition" => self.request_definition(),
            "hover info" => self.request_hover(),
            "completion" => self.request_completion(),
            "toggle split" => self.toggle_split(),
            "server info" => {
                self.note = if self.lsp.is_empty() {
                    "lsp: none running".to_string()
                } else {
                    let list: Vec<String> = self.lsp.iter().map(|c| format!("{} ({})", c.name, c.lang)).collect();
                    format!("lsp: {}", list.join(", "))
                };
            }
            "move line up" => self.move_current_line(-1),
            "move line down" => self.move_current_line(1),
            "duplicate line" => self.duplicate_current_line(),
            "select next occurrence" => self.select_next_occurrence(),
            "toggle line endings" => {
                let d = &mut self.docs[self.active];
                d.eol = d.eol.next();
                d.dirty = true;
            }
            other => self.note = format!("unknown command: {other}"),
        }
    }
}

impl App {
    pub(crate) fn palette_ranked(&self) -> Vec<(PathBuf, Vec<usize>, i64)> {
        let Some(p) = &self.palette else { return Vec::new() };
        if p.commands { return Vec::new(); }
        let q = p.input.text.trim();
        let mut hits: Vec<(PathBuf, Vec<usize>, i64)> = self
            .files
            .iter()
            .filter_map(|f| {
                let text = pretty(f, &self.root);
                fuzzy_score(q, &text).map(|(score, pos)| (f.clone(), pos, score))
            })
            .collect();
        hits.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        hits.truncate(50);
        hits
    }
}

impl App {
    pub(crate) fn palette_hits(&self) -> Vec<PathBuf> {
        self.palette_ranked().into_iter().map(|(p, _, _)| p).collect()
    }
}

impl App {
    /// 把当前命中换成替换框里的文字，然后跳到下一个命中。
    pub(crate) fn replace_one(&mut self) {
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
}

impl App {
    /// 从后往前一次换掉全部命中，避免位移污染前面的区间。
    pub(crate) fn replace_all(&mut self) {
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
}

impl App {
    pub(crate) fn find_note(&self) -> String {
        let Some(f) = &self.find else { return String::new() };
        if f.input.text.is_empty() {
            return String::new();
        }
        if f.matches.is_empty() {
            return "no matches".into();
        }
        format!("{} / {}", f.index + 1, f.matches.len())
    }
}

impl App {
    /// Case-insensitive substring search across the sidebar's files, first hit per line.
    pub(crate) fn run_search(&mut self) {
        let Some(sr) = self.search.as_ref() else { return };
        let query = sr.input.text.clone();
        let case = sr.case;
        let word = sr.word;
        let regex = sr.regex;
        if let Some(s) = &mut self.search {
            s.hits.clear();
            s.index = 0;
        }
        if query.trim().is_empty() { return; }
        let mut hits: Vec<Hit> = Vec::new();
        for path in &self.files {
            if hits.len() >= 300 { break; }
            if gitignored(&self.root, path) { continue; }
            let Ok(meta) = std::fs::metadata(path) else { continue };
            if meta.len() > 2_000_000 { continue; }
            let Ok(text) = std::fs::read_to_string(path) else { continue };
            if text.as_bytes().first().is_some_and(|b| *b < 9) { continue; }
            for (n, line) in text.lines().enumerate() {
                let Some((col, end)) = find_one(line, &query, case, word, regex) else { continue };
                let mut snippet = line.trim().to_string();
                if snippet.chars().count() > 110 {
                    snippet = snippet.chars().take(110).collect::<String>() + "…";
                }
                hits.push(Hit { path: path.clone(), line: n + 1, col, len: end - col, text: snippet });
                if hits.len() >= 300 { break; }
            }
        }
        if let Some(s) = &mut self.search { s.hits = hits; }
    }
}

impl App {
    /// Opens the file behind a search hit and puts the caret on the match.
    pub(crate) fn open_hit(&mut self, i: usize) {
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
}

impl App {
    pub(crate) fn recompute_find(&mut self) {
        let text = self.docs.get(self.active).map(|d| d.edit.text.clone()).unwrap_or_default();
        let Some(f) = &mut self.find else { return };
        f.matches.clear();
        f.index = 0;
        if f.input.text.is_empty() { return; }
        f.matches = find_all(&text, &f.input.text, f.case, f.word, f.regex);
    }
}

impl App {
    pub(crate) fn jump_to_match(&mut self) {
        let Some((s, e)) = self.find.as_ref().and_then(|f| f.matches.get(f.index).copied()) else {
            return;
        };
        if let Some(d) = self.docs.get_mut(self.active) {
            d.edit.set_selection(s, e);
        }
    }
}

impl App {
    pub(crate) fn step_find(&mut self, delta: isize) {
        let Some(f) = &mut self.find else { return };
        if f.matches.is_empty() {
            return;
        }
        let len = f.matches.len() as isize;
        f.index = (f.index as isize + delta).rem_euclid(len) as usize;
        self.jump_to_match();
    }
}

pub(crate) fn find_bar(s: &App, t: &tok::Theme) -> El {
    let Some(f) = &s.find else { return el() };
    let note = s.find_note();
    let row1 = row()
        .key("find-bar")
        .w_full()
        .h(38.0)
        .items_center()
        .gap(10.0)
        .padding(10.0)
        .fill(t.card)
        .child(text("find").font(type_::SECTION).color(t.text_secondary))
        .child(
            text_input(&f.input, type_::MONO_CAPTION)
                .key("find-input")
                .single_line()
                .grow(1.0)
                .h(26.0)
                .color(t.text)
                .placeholder(s.tr("type to search this file", "在此文件中搜索"), t.text_secondary)
                .on_edit(|s: &mut App| &mut s.find.as_mut().unwrap().input)
                .on_input_change(|s: &mut App, _tx: &mut Tx| {
                    s.recompute_find();
                    s.jump_to_match();
                })
                .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                    Key::Tab if s.find.as_ref().map(|f| f.replace.is_some()).unwrap_or(false) => {
                        tx.focus("replace-input", false);
                        true
                    }
                    Key::Enter if s.find.as_ref().map(|f| f.replace.is_some()).unwrap_or(false) && ev.mods.shift => {
                        tx.focus("replace-input", false);
                        true
                    }
                    Key::Enter => {
                        s.step_find(if ev.mods.shift { -1 } else { 1 });
                        true
                    }
                    Key::Escape => {
                        if s.vim {
                            let q = s.find.as_ref().map(|f| f.input.text.clone()).unwrap_or_default();
                            if !q.is_empty() { s.vim_search = Some(q); }
                        }
                        s.find = None;
                        tx.focus("editor", false);
                        true
                    }
                    _ => false,
                }),
        )
        .child(text(note).font(type_::SECTION).color(t.text_secondary))
        .child(toggle_chip("find-case", "Aa", f.case, t))
        .child(toggle_chip("find-word", "ab", f.word, t))
        .child(toggle_chip("find-regex", ".*", f.regex, t))
        .child(
            el()
                .key("find-prev")
                .size(24.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("↑").color(t.text_secondary))
                .on_press(|s: &mut App| s.step_find(-1)),
        )
        .child(
            el()
                .key("find-next")
                .size(24.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("↓").color(t.text_secondary))
                .on_press(|s: &mut App| s.step_find(1)),
        )
        .child(text("esc").font(type_::SECTION).color(t.text_secondary));

    let Some(repl) = &f.replace else { return row1 };
    let row2 = row()
        .w_full()
        .h(38.0)
        .items_center()
        .gap(10.0)
        .padding(10.0)
        .fill(t.card)
        .child(text("with").font(type_::SECTION).color(t.text_secondary))
        .child(
            text_input(repl, type_::MONO_CAPTION)
                .key("replace-input")
                .single_line()
                .grow(1.0)
                .h(26.0)
                .color(t.text)
                .placeholder("replacement", t.text_secondary)
                .on_edit(|s: &mut App| s.find.as_mut().unwrap().replace.as_mut().unwrap())
                .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                    Key::Enter if ev.mods.shift => {
                        s.replace_all();
                        true
                    }
                    Key::Enter => {
                        s.replace_one();
                        true
                    }
                    Key::Escape => {
                        s.find = None;
                        tx.focus("editor", false);
                        true
                    }
                    _ => false,
                }),
        )
        .child(
            el()
                .key("replace-one")
                .size(66.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("replace").font(type_::SECTION).color(t.text_secondary))
                .on_press(|s: &mut App| s.replace_one()),
        )
        .child(
            el()
                .key("replace-all")
                .size(48.0, 20.0)
                .radius(4.0)
                .center()
                .child(text("all").font(type_::SECTION).color(t.text_secondary))
                .on_press(|s: &mut App| s.replace_all()),
        )
        .child(text("shift+enter = all").font(type_::SECTION).color(t.text_secondary));
    col().w_full().child(row1).child(row2)
}

pub(crate) fn palette_view(s: &App, t: &tok::Theme) -> El {
    let is_cmd = s.palette.as_ref().map(|p| p.commands).unwrap_or(false);
    let idx = s.palette.as_ref().map(|p| p.index).unwrap_or(0);
    let rows: Vec<(String, String, Option<String>)> = if is_cmd {
        s.command_hits()
            .iter()
            .map(|(name, key)| {
                let shown = if s.zh { command_zh(name) } else { *name };
                (shown.to_string(), format!("⌨ {key}"), Some(name.to_string()))
            })
            .collect()
    } else {
        s.palette_hits()
            .iter()
            .map(|p| (name_of(p), p.parent().map(|d| pretty(d, &s.root)).unwrap_or_default(), None))
            .collect()
    };
    let mut list = col().w_full().gap(2.0);
    if rows.is_empty() {
        list = list.child(
            row()
                .w_full()
                .h(30.0)
                .items_center()
                .padding(7.0)
                .child(text(s.tr("no match", "没有匹配")).font(type_::LABEL).color(t.text_secondary)),
        );
    }
    for (i, (label, sub, command)) in rows.iter().take(12).enumerate() {
        let on = i == idx;
        let path = s.palette_hits().get(i).cloned();
        let cmd = command.clone();
        let pth = path.clone();
        list = list.child(
            row()
                .w_full()
                .h(28.0)
                .items_center()
                .gap(10.0)
                .padding(7.0)
                .radius(5.0)
                .fill(if on { t.control_off } else { t.bg })
                .child(text(label).font(type_::LABEL).color(if on { t.text } else { t.text_secondary }).grow(1.0))
                .child(text(sub).font(type_::SECTION).color(oklcha(0.62, 0.0, 0.0, 0.7)))
                .on_press(move |s: &mut App| match (&cmd, &pth) {
                    (Some(name), _) => s.pending_command = Some(name.clone()),
                    (None, Some(p)) => s.open(p.clone()),
                    _ => {}
                }),
        );
    }
    col()
        .grow(1.0)
        .h_full()
        .fill(oklcha(0.0, 0.0, 0.0, 0.45))
        .padding(84.0)
        .items_center()
        .justify_start()
        .child(
            col()
                .w(620.0)
                .gap(8.0)
                .padding(12.0)
                .radius(10.0)
                .fill(t.card)
                .border(1.0, t.card_border)
                .shadow(16.0, 36.0, oklcha(0.0, 0.0, 0.0, 0.5))
                .child(
                    text(if is_cmd { s.tr("command palette", "命令面板") } else { s.tr("go to file", "转到文件") })
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                )
                .child(
                    text_input(&s.palette.as_ref().unwrap().input, type_::BODY)
                        .key("palette-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder(if is_cmd { s.tr("command", "命令名或中文名") } else { s.tr("file name", "文件名") }, t.text_secondary)
                        .on_edit(|s: &mut App| &mut s.palette.as_mut().unwrap().input)
                        .on_input_change(|s: &mut App, _tx: &mut Tx| {
                            if let Some(p) = &mut s.palette {
                                p.index = 0;
                            }
                        })
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let idx = s.palette.as_ref().map(|p| p.index).unwrap_or(0);
                                let cmd = s.palette.as_ref().map(|p| p.commands).unwrap_or(false);
                                if cmd {
                                    if let Some((name, _)) = s.command_hits().get(idx) {
                                        s.pending_command = Some((*name).to_string());
                                    }
                                } else {
                                    let hits: Vec<PathBuf> = s.palette_hits();
                                    if let Some(p) = hits.get(idx).cloned() {
                                        s.open(p);
                                    }
                                    tx.focus("editor", false);
                                }
                                true
                            }
                            Key::Escape => {
                                s.palette = None;
                                tx.focus("editor", false);
                                true
                            }
                            Key::Down => {
                                let last = s.palette_rows().saturating_sub(1);
                                if let Some(p) = &mut s.palette {
                                    p.index = (p.index + 1).min(last);
                                }
                                true
                            }
                            Key::Up => {
                                if let Some(p) = &mut s.palette {
                                    p.index = p.index.saturating_sub(1);
                                }
                                true
                            }
                            _ => false,
                        }),
                )
                .child(el().w_full().h(1.0).fill(t.card_border))
                .child(list),
        )
    }

pub(crate) fn search_view(s: &App, t: &tok::Theme) -> El {
    let sr = s.search.as_ref().unwrap();
    let idx = sr.index;
    let mut list = col().w_full().gap(1.0);
    for (i, h) in sr.hits.iter().take(12).enumerate() {
        let on = i == idx;
        let name = name_of(&h.path);
        let dir = h.path.parent().map(|d| pretty(d, &s.root)).unwrap_or_default();
        list = list.child(
            row()
                .key(format!("hit-{i}"))
                .w_full()
                .h(26.0)
                .items_center()
                .gap(8.0)
                .padding(6.0)
                .radius(5.0)
                .fill(if on { t.control_off } else { t.bg })
                .child(text(name).font(type_::LABEL).color(if on { t.text } else { t.text_secondary }))
                .child(text(format!("L{}", h.line)).font(type_::SECTION).color(oklcha(0.62, 0.0, 0.0, 0.7)))
                .child(text(&dir).font(type_::SECTION).color(oklcha(0.55, 0.0, 0.0, 0.55)))
                .child(text(&h.text).font(type_::SECTION).color(t.text_secondary))
                .on_press(move |s: &mut App| s.open_hit(i)),
        );
    }
    let total = sr.hits.len();
    let note = if sr.input.text.is_empty() { String::new() } else { format!("{total} hits") };
    col()
        .grow(1.0)
        .h_full()
        .fill(t.bg)
        .padding(56.0)
        .items_center()
        .child(
            col()
                .w(760.0)
                .gap(10.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .child(text("search project").font(type_::SECTION).color(t.text_secondary))
                        .child(text(note).font(type_::SECTION).color(t.text_secondary)),
                )
                .child(
                    text_input(&sr.input, type_::BODY)
                        .key("search-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder("text to find across the sidebar's files", t.text_secondary)
                        .on_edit(|s: &mut App| &mut s.search.as_mut().unwrap().input)
                        .on_input_change(|s: &mut App, _tx: &mut Tx| s.run_search())
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let idx = s.search.as_ref().map(|x| x.index).unwrap_or(0);
                                s.open_hit(idx);
                                s.search = None;
                                tx.focus("editor", false);
                                true
                            }
                            Key::Escape => {
                                s.search = None;
                                tx.focus("editor", false);
                                true
                            }
                            Key::Down => {
                                if let Some(x) = &mut s.search {
                                    x.index = (x.index + 1).min(x.hits.len().saturating_sub(1));
                                }
                                true
                            }
                            Key::Up => {
                                if let Some(x) = &mut s.search {
                                    x.index = x.index.saturating_sub(1);
                                }
                                true
                            }
                            _ => false,
                        }),
                )
                .child(
                    row().w_full().gap(4.0)
                        .child(toggle_chip("search-case", "Aa", sr.case, t))
                        .child(toggle_chip("search-word", "ab", sr.word, t))
                        .child(toggle_chip("search-regex", ".*", sr.regex, t)),
                )
                .child(list),
        )
}

pub(crate) fn open_find(s: &mut App, tx: &mut Tx, replace: bool) {
    s.find = Some(Find::new(replace));
    tx.focus("find-input", false);
}

/// Subsequence scoring for quick open: contiguous runs, word starts and the basename beat a
/// scattered match. Returns the score and the matched byte positions for highlighting.
pub(crate) fn fuzzy_score(query: &str, text: &str) -> Option<(i64, Vec<usize>)> {
    if query.is_empty() { return Some((0, Vec::new())); }
    let hay: Vec<char> = text.chars().collect();
    let needle: Vec<char> = query.chars().collect();
    let mut positions = Vec::new();
    let mut score = 0i64;
    let mut hi = 0usize;
    let mut last: Option<usize> = None;
    for nc in needle {
        let lower = nc.to_ascii_lowercase();
        let mut found = None;
        while hi < hay.len() {
            let hc = hay[hi].to_ascii_lowercase();
            if hc == lower {
                found = Some(hi);
                break;
            }
            hi += 1;
        }
        let at = found?;
        positions.push(at);
        if let Some(prev) = last {
            if at == prev + 1 { score += 6; } else if at <= prev + 3 { score += 2; }
        } else {
            score += 4;
        }
        let word_start = at == 0 || !hay[at - 1].is_alphanumeric();
        if word_start { score += 8; }
        let slash_start = at > 0 && (hay[at - 1] == '/' || hay[at - 1] == '\\' || hay[at - 1] == '_' || hay[at - 1] == '-' || hay[at - 1] == '.');
        if slash_start { score += 12; }
        last = Some(at);
        hi = at + 1;
    }
    if text.to_ascii_lowercase().contains(&query.to_ascii_lowercase()) { score += 20; }
    score -= (text.chars().count() as i64) / 8;
    Some((score, positions))
}

pub(crate) fn find_one(text: &str, query: &str, case: bool, word: bool, regex: bool) -> Option<(usize, usize)> {
    find_all_limited(text, query, case, word, regex, 1).into_iter().next()
}

pub(crate) fn find_all(text: &str, query: &str, case: bool, word: bool, regex: bool) -> Vec<(usize, usize)> {
    find_all_limited(text, query, case, word, regex, 5000)
}

pub(crate) fn find_all_limited(text: &str, query: &str, case: bool, word: bool, regex: bool, limit: usize) -> Vec<(usize, usize)> {
    if query.is_empty() { return Vec::new(); }
    let mut out = Vec::new();
    if regex {
        let pat = if word { format!(r"\b(?:{query})\b") } else { query.to_string() };
        let re = match regex::RegexBuilder::new(&pat).case_insensitive(!case).size_limit(1 << 20).build() {
            Ok(r) => r,
            Err(_) => return out,
        };
        for m in re.find_iter(text) {
            if m.start() == m.end() { continue; }
            out.push((m.start(), m.end()));
            if out.len() >= limit { break; }
        }
        return out;
    }
    let hay = if case { text.to_string() } else { text.to_ascii_lowercase() };
    let needle = if case { query.to_string() } else { query.to_ascii_lowercase() };
    let mut from = 0usize;
    while from + needle.len() <= hay.len() {
        let Some(off) = hay[from..].find(&needle) else { break };
        let s = from + off;
        if word && !is_word_boundary(text, s, s + needle.len()) {
            from = s + needle.len().max(1);
            continue;
        }
        out.push((s, s + needle.len()));
        if out.len() >= limit { break; }
        from = s + needle.len().max(1);
    }
    out
}

pub(crate) fn is_word_boundary(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    !word(before) && !word(after)
}

/// A deliberately narrow .gitignore reader: exact names, `*.ext` and `dir/` prefixes. It is
/// enough to keep project search from walking `target` and build output without a glob crate.
pub(crate) fn gitignored(root: &Path, path: &Path) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
    let Ok(raw) = std::fs::read_to_string(root.join(".gitignore")) else { return false };
    for line in raw.lines() {
        let pat = line.trim();
        if pat.is_empty() || pat.starts_with('#') { continue; }
        let pat = pat.trim_start_matches('/');
        if pat.ends_with('/') {
            if rel.starts_with(pat) || rel.contains(&format!("/{pat}")) { return true; }
        } else if let Some(ext) = pat.strip_prefix("*.") {
            if rel.ends_with(&format!(".{ext}")) { return true; }
        } else if rel == pat || rel.ends_with(&format!("/{pat}")) {
            return true;
        }
    }
    false
}
