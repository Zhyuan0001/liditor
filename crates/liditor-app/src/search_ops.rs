//! Find/replace, project search, quick open and the command palette.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use liditor_core::glob::{GlobFilter, walk_files};
use liditor_core::search::{self, FindOptions, fuzzy_score};
use liditor_lsp::protocol::WorkspaceSymbol;
use liditor_ui::commands::{COMMANDS, CommandDef};
use liditor_ui::i18n::tr;
use rune::{TextEdit, Tx};

use crate::app::App;
use crate::files::pretty;

/// Command / quick-open overlay. The first character of the input selects the mode, like VS Code:
/// `>` commands, `:` line, `@` file symbols, `#` workspace symbols, `?` help.
pub(crate) struct Palette {
    pub input: TextEdit,
    pub index: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaletteMode {
    Files,
    Commands,
    Line,
    FileSymbols,
    WorkspaceSymbols,
    Help,
}

impl Palette {
    pub(crate) fn new(commands: bool) -> Palette {
        Palette::with_prefix(if commands { ">" } else { "" })
    }

    /// A palette that starts in the mode selected by `prefix` (`">"`, `":"`, `"@"`, `"#"`, `"?"`).
    pub(crate) fn with_prefix(prefix: &str) -> Palette {
        let mut input = TextEdit::new(prefix);
        input.set_single_line(true);
        input.set_caret(input.text.len());
        Palette { input, index: 0 }
    }

    pub(crate) fn mode(&self) -> PaletteMode {
        match self.input.text.trim_start().chars().next() {
            Some('>') => PaletteMode::Commands,
            Some(':') => PaletteMode::Line,
            Some('@') => PaletteMode::FileSymbols,
            Some('#') => PaletteMode::WorkspaceSymbols,
            Some('?') => PaletteMode::Help,
            _ => PaletteMode::Files,
        }
    }

    /// The query without its mode prefix.
    pub(crate) fn query(&self) -> &str {
        let t = self.input.text.trim_start();
        match t.chars().next() {
            Some('>') | Some(':') | Some('@') | Some('#') | Some('?') => t[1..].trim_start(),
            _ => t,
        }
    }
}

pub(crate) struct Find {
    pub input: TextEdit,
    pub index: usize,
    pub matches: Vec<(usize, usize)>,
    /// `Some` when opened for replace (`Ctrl+H`).
    pub replace: Option<TextEdit>,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    /// When set, only matches inside these byte bounds are considered.
    pub selection: Option<(usize, usize)>,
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
        Find { input, index: 0, matches: Vec::new(), replace: repl, case: false, word: false, regex: false, selection: None }
    }

    pub(crate) fn options(&self) -> FindOptions {
        FindOptions { case: self.case, word: self.word, regex: self.regex }
    }
}

/// One changed line previewed before a project-wide replace is applied.
#[derive(Clone)]
pub(crate) struct ReplacePreviewRow {
    pub rel: String,
    pub line: usize,
    pub before: String,
    pub after: String,
}

/// Preview of a project-wide replace: which lines would change and how, before writing.
#[derive(Clone)]
pub(crate) struct ReplacePreview {
    pub rows: Vec<ReplacePreviewRow>,
    pub matches: usize,
    pub files: usize,
}

#[derive(Clone)]
pub(crate) struct Hit {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
    pub len: usize,
    pub text: String,
}

pub(crate) struct Search {
    pub input: TextEdit,
    pub include: TextEdit,
    pub exclude: TextEdit,
    pub replace: Option<TextEdit>,
    pub index: usize,
    pub hits: Vec<Hit>,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub searching: bool,
    pub files_scanned: usize,
    pub job: Option<SearchJob>,
}

/// A running background search. Dropping the job's receiver does not stop the thread; setting
/// `cancel` does (checked between files and before reporting results).
pub(crate) struct SearchJob {
    pub cancel: Arc<AtomicBool>,
    pub rx: Receiver<SearchMessage>,
}

pub(crate) enum SearchMessage {
    Progress { files: usize },
    Done { hits: Vec<Hit>, files: usize },
}

fn single_line(text: &str) -> TextEdit {
    let mut e = TextEdit::new(text);
    e.set_single_line(true);
    e
}

impl Search {
    pub(crate) fn new() -> Search {
        Search::with_replace(false)
    }

    pub(crate) fn with_replace(replace: bool) -> Search {
        Search {
            input: single_line(""),
            include: single_line(""),
            exclude: single_line(""),
            replace: replace.then(|| single_line("")),
            index: 0,
            hits: Vec::new(),
            case: false,
            word: false,
            regex: false,
            searching: false,
            files_scanned: 0,
            job: None,
        }
    }

    pub(crate) fn options(&self) -> FindOptions {
        FindOptions { case: self.case, word: self.word, regex: self.regex }
    }
}

impl App {
    // ---------------------------------------------------------------- palette

    /// The number of selectable rows in the palette for its current input.
    pub(crate) fn palette_rows(&self) -> usize {
        let Some(p) = &self.palette else { return 0 };
        match p.mode() {
            PaletteMode::Commands => self.palette_command_hits().len(),
            PaletteMode::Files => self.palette_file_hits().len(),
            PaletteMode::Line => usize::from(self.palette_line_target().is_some()),
            PaletteMode::FileSymbols => self.palette_symbol_hits().len(),
            PaletteMode::WorkspaceSymbols => self.palette_workspace_symbol_hits().len(),
            PaletteMode::Help => 0,
        }
    }

    /// Commands whose Chinese or English label (or id) fuzzy-matches the query; recently used
    /// commands float to the top when the query is empty.
    pub(crate) fn palette_command_hits(&self) -> Vec<&'static CommandDef> {
        let Some(p) = &self.palette else { return Vec::new() };
        let query = p.query().trim().to_lowercase();
        let mut scored: Vec<(&'static CommandDef, i64)> = COMMANDS
            .iter()
            .filter_map(|cmd| {
                let zh = tr(liditor_core::config::Language::Zh, cmd.id);
                let en = tr(liditor_core::config::Language::En, cmd.id);
                let recent_bonus = self
                    .recent_commands
                    .iter()
                    .position(|r| r == cmd.id)
                    .map(|i| 400 - i as i64 * 10)
                    .unwrap_or(0);
                if query.is_empty() {
                    return Some((cmd, recent_bonus));
                }
                let best = [cmd.id, zh, en]
                    .iter()
                    .filter_map(|hay| {
                        let len = hay.chars().count() as i64;
                        fuzzy_score(&query, hay).map(|(s, _)| {
                            if hay.to_lowercase().starts_with(&query) {
                                // Prefix matches win, and among them the shortest label is first.
                                s + 80 - len * 6
                            } else {
                                s - len
                            }
                        })
                    })
                    .max()?;
                Some((cmd, best + recent_bonus.max(0) / 4))
            })
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.id.cmp(b.0.id)));
        scored.into_iter().map(|(c, _)| c).collect()
    }

    /// Files whose relative path fuzzy-matches the query, best first.
    pub(crate) fn palette_file_hits(&self) -> Vec<(PathBuf, Vec<usize>, i64)> {
        let Some(p) = &self.palette else { return Vec::new() };
        let q = p.query().trim();
        let mut hits: Vec<(PathBuf, Vec<usize>, i64)> = self
            .files
            .iter()
            .filter_map(|f| {
                let text = pretty(f, &self.root);
                fuzzy_score(q, &text).map(|(score, pos)| (f.clone(), pos, score))
            })
            .collect();
        hits.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        hits.truncate(200);
        hits
    }

    pub(crate) fn palette_symbol_hits(&self) -> Vec<crate::app::OutlineItem> {
        let Some(p) = &self.palette else { return Vec::new() };
        let q = p.query().trim().to_lowercase();
        self.outline.iter().filter(|item| q.is_empty() || item.name.to_lowercase().contains(&q)).cloned().collect()
    }

    pub(crate) fn palette_workspace_symbol_hits(&self) -> Vec<WorkspaceSymbol> {
        let Some(p) = &self.palette else { return Vec::new() };
        let q = p.query().trim().to_lowercase();
        self.workspace_symbols.iter().filter(|item| q.is_empty() || item.name.to_lowercase().contains(&q)).cloned().collect()
    }

    /// Parse `:line` / `:line:col` into 1-based `(line, col)`.
    pub(crate) fn palette_line_target(&self) -> Option<(usize, usize)> {
        let p = self.palette.as_ref()?;
        if p.mode() != PaletteMode::Line {
            return None;
        }
        let q = p.query().trim();
        if q.is_empty() {
            return None;
        }
        let mut parts = q.split(':');
        let line: usize = parts.next()?.trim().parse().ok()?;
        let col: usize = parts.next().and_then(|c| c.trim().parse().ok()).unwrap_or(1);
        Some((line.max(1), col.max(1)))
    }

    pub(crate) fn palette_changed(&mut self) {
        if let Some(p) = &mut self.palette {
            p.index = 0;
            if p.mode() == PaletteMode::WorkspaceSymbols {
                let q = p.query().trim().to_string();
                self.workspace_symbols.clear();
                if !q.is_empty() {
                    self.request_workspace_symbols(&q);
                }
            }
        }
    }

    /// Run whatever the palette row `i` stands for.
    pub(crate) fn palette_accept(&mut self, i: usize, tx: &mut Tx) {
        let Some(p) = &self.palette else { return };
        let mode = p.mode();
        match mode {
            PaletteMode::Commands => {
                if let Some(cmd) = self.palette_command_hits().get(i).copied() {
                    let id = cmd.id.to_string();
                    self.palette = None;
                    self.pending_command = Some(id);
                }
            }
            PaletteMode::Files => {
                if let Some((path, _, _)) = self.palette_file_hits().get(i).cloned() {
                    self.palette = None;
                    self.open(&path);
                    tx.focus("editor", false);
                }
            }
            PaletteMode::Line => {
                if let Some((line, col)) = self.palette_line_target() {
                    self.palette = None;
                    self.goto_line_col(line, col);
                    tx.focus("editor", false);
                }
            }
            PaletteMode::FileSymbols => {
                if let Some(item) = self.palette_symbol_hits().get(i).cloned() {
                    self.palette = None;
                    let line = item.line as usize + 1;
                    self.goto_line_col(line, 1);
                    tx.focus("editor", false);
                }
            }
            PaletteMode::WorkspaceSymbols => {
                if let Some(ws) = self.palette_workspace_symbol_hits().get(i).cloned() {
                    self.palette = None;
                    let path = liditor_lsp::protocol::uri_to_path(&ws.location.uri);
                    let loc = crate::app::Loc { path, line: ws.location.range.start.line, col: ws.location.range.start.character };
                    self.open_location(&loc);
                    tx.focus("editor", false);
                }
            }
            PaletteMode::Help => {}
        }
    }

    /// Jump to a 1-based line and column in the active buffer.
    pub(crate) fn goto_line_col(&mut self, line: usize, col: usize) {
        let total = self.docs.get(self.active).map(|d| liditor_core::text::line_count(&d.edit.text)).unwrap_or(1);
        let line_idx = line.saturating_sub(1).min(total.saturating_sub(1));
        self.unfold_for_line(line_idx as u32);
        let Some(d) = self.docs.get_mut(self.active) else { return };
        let starts = liditor_core::text::line_starts(&d.edit.text);
        let at = liditor_core::text::pos_byte(&d.edit.text, &starts, line_idx as u32, col.saturating_sub(1) as u32);
        d.edit.set_selection(at, at);
    }

    // ---------------------------------------------------------------- find

    pub(crate) fn open_find(&mut self, replace: bool, tx: &mut Tx) {
        let mut f = Find::new(replace);
        // Prefill from the selection when it is a single line.
        if let Some(d) = self.docs.get(self.active) {
            let (a, b) = d.edit.range();
            let text = &d.edit.text;
            if b > a && !text[a..b].contains('\n') {
                f.input.set_selection(0, 0);
                f.input.text = text[a..b].to_string();
                f.input.set_caret(f.input.text.len());
            }
        }
        self.find = Some(f);
        self.recompute_find();
        self.jump_to_match();
        tx.focus("find-input", false);
    }

    pub(crate) fn recompute_find(&mut self) {
        let text = self.docs.get(self.active).map(|d| d.edit.text.clone()).unwrap_or_default();
        let Some(f) = &mut self.find else { return };
        let old_index = f.index;
        f.matches.clear();
        if f.input.text.is_empty() {
            f.index = 0;
            return;
        }
        let opts = FindOptions { case: f.case, word: f.word, regex: f.regex };
        f.matches = match f.selection {
            Some((a, b)) if a < b && b <= text.len() => {
                search::find_all_limited(&text[a..b], &f.input.text, opts, search::DEFAULT_FIND_LIMIT)
                    .into_iter()
                    .map(|(s, e)| (s + a, e + a))
                    .collect()
            }
            _ => search::find_all(&text, &f.input.text, opts),
        };
        if !f.matches.is_empty() {
            f.index = old_index.min(f.matches.len() - 1);
        } else {
            f.index = 0;
        }
    }

    pub(crate) fn jump_to_match(&mut self) {
        let Some((s, e)) = self.find.as_ref().and_then(|f| f.matches.get(f.index).copied()) else { return };
        if let Some(line) = self.docs.get(self.active).map(|d| liditor_core::text::byte_line_col(&d.edit.text, s).0) {
            self.unfold_for_line(line);
        }
        if let Some(d) = self.docs.get_mut(self.active) {
            d.edit.set_selection(s, e);
        }
    }

    pub(crate) fn step_find(&mut self, delta: isize) {
        let Some(f) = &mut self.find else { return };
        if f.matches.is_empty() {
            return;
        }
        let len = f.matches.len() as isize;
        f.index = (f.index as isize + delta).rem_euclid(len) as usize;
        self.jump_to_match();
    }

    /// Remember the current find query for the Up/Down history in the find bar.
    pub(crate) fn remember_find_query(&mut self) {
        if let Some(f) = &self.find {
            let q = f.input.text.clone();
            if !q.is_empty() {
                self.find_history.retain(|x| x != &q);
                self.find_history.insert(0, q);
                self.find_history.truncate(20);
            }
        }
    }

    /// Step through previous find queries: `delta = 1` older, `-1` newer.
    pub(crate) fn find_history_step(&mut self, delta: isize) {
        if self.find_history.is_empty() {
            return;
        }
        let Some(f) = self.find.as_ref() else { return };
        let cur = f.input.text.clone();
        let len = self.find_history.len() as isize;
        let pos = self.find_history.iter().position(|x| *x == cur);
        let next = match (pos, delta > 0) {
            (Some(i), true) => ((i as isize + 1).rem_euclid(len)) as usize,
            (Some(i), false) => ((i as isize - 1).rem_euclid(len)) as usize,
            (None, _) => 0,
        };
        let q = self.find_history[next].clone();
        if let Some(f) = self.find.as_mut() {
            f.input.text = q;
            f.input.set_caret(f.input.text.len());
        }
        self.recompute_find();
        self.jump_to_match();
    }

    pub(crate) fn find_note(&self) -> String {
        let Some(f) = &self.find else { return String::new() };
        if f.input.text.is_empty() {
            return String::new();
        }
        if f.matches.is_empty() {
            return self.t("find.no_matches").to_string();
        }
        format!("{} / {}", f.index + 1, f.matches.len())
    }

    /// Replace the current match and move to the next one.
    pub(crate) fn replace_one(&mut self) {
        let Some(f) = self.find.as_ref() else { return };
        let Some(repl) = f.replace.as_ref() else { return };
        let query = f.input.text.clone();
        let opts = f.options();
        let replacement = repl.text.clone();
        let Some((a, b)) = f.matches.get(f.index).copied() else { return };
        let text = self.docs[self.active].edit.text.clone();
        let mut all = search::find_all_replacements(&text, &query, opts, &replacement, search::DEFAULT_FIND_LIMIT);
        if let Some(sel) = f.selection {
            all.retain(|(s, e, _)| *s >= sel.0 && *e <= sel.1);
        }
        let Some((_, _, with)) = all.into_iter().find(|(s, e, _)| *s == a && *e == b) else { return };
        let doc = &mut self.docs[self.active];
        doc.edit.set_selection(a, b);
        doc.edit.insert(&with);
        doc.dirty = doc.edit.text != doc.saved;
        doc.folds_dirty = true;
        self.mark_edited();
        self.recompute_find();
        self.jump_to_match();
    }

    /// Replace every match in one undo step, back to front so earlier ranges stay valid.
    pub(crate) fn replace_all(&mut self) {
        let Some(f) = self.find.as_ref() else { return };
        let Some(repl) = f.replace.as_ref() else { return };
        let query = f.input.text.clone();
        let opts = f.options();
        let replacement = repl.text.clone();
        let text = self.docs[self.active].edit.text.clone();
        let mut items = search::find_all_replacements(&text, &query, opts, &replacement, search::DEFAULT_FIND_LIMIT);
        if let Some(sel) = f.selection {
            items.retain(|(s, e, _)| *s >= sel.0 && *e <= sel.1);
        }
        if items.is_empty() {
            return;
        }
        let n = items.len();
        let doc = &mut self.docs[self.active];
        doc.edit.undo_group(|edit| {
            for (a, b, with) in items.iter().rev() {
                edit.set_selection(*a, *b);
                edit.insert(with);
            }
        });
        let doc = &mut self.docs[self.active];
        doc.dirty = doc.edit.text != doc.saved;
        doc.folds_dirty = true;
        self.mark_edited();
        self.recompute_find();
        if let Some(f) = &mut self.find {
            f.index = 0;
        }
        self.jump_to_match();
        let mut note = self.t("find.replaced").to_string();
        note.push_str(&format!(" {n}"));
        self.note = note;
    }

    // ---------------------------------------------------------------- project search

    /// Start (or restart) a background project search. Files come from the `.gitignore`-aware
    /// walker; include/exclude globs filter relative paths. The UI thread only polls messages.
    pub(crate) fn start_project_search(&mut self) {
        let Some(sr) = self.search.as_mut() else { return };
        if let Some(job) = sr.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        sr.hits.clear();
        sr.index = 0;
        sr.searching = false;
        sr.files_scanned = 0;
        let query = sr.input.text.clone();
        if query.trim().is_empty() {
            return;
        }
        let opts = sr.options();
        let root = self.root.clone();
        let filter = GlobFilter::new(&sr.include.text, &sr.exclude.text);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = cancel.clone();
        let (tx, rx) = channel::<SearchMessage>();
        std::thread::spawn(move || {
            let mut hits: Vec<Hit> = Vec::new();
            let mut files_seen = 0usize;
            for path in walk_files(&root, 20_000, Some(12)) {
                if cancel_bg.load(Ordering::Relaxed) {
                    return;
                }
                files_seen += 1;
                if files_seen % 100 == 0 {
                    if tx.send(SearchMessage::Progress { files: files_seen }).is_err() {
                        return;
                    }
                }
                let rel = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                if !filter.matches(&rel) {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(&path) else { continue };
                if meta.len() > 2_000_000 {
                    continue;
                }
                let Ok(bytes) = std::fs::read(&path) else { continue };
                if search::looks_binary(&bytes) {
                    continue;
                }
                let Ok(text) = String::from_utf8(bytes) else { continue };
                let remaining = search::DEFAULT_HIT_LIMIT - hits.len();
                for m in search::search_text(&text, &query, opts, remaining) {
                    hits.push(Hit { path: path.clone(), line: m.line, col: m.col, len: m.len, text: m.preview });
                    if hits.len() >= search::DEFAULT_HIT_LIMIT {
                        break;
                    }
                }
                if hits.len() >= search::DEFAULT_HIT_LIMIT {
                    break;
                }
            }
            if !cancel_bg.load(Ordering::Relaxed) {
                let _ = tx.send(SearchMessage::Done { hits, files: files_seen });
            }
        });
        if let Some(sr) = self.search.as_mut() {
            sr.job = Some(SearchJob { cancel, rx });
            sr.searching = true;
        }
    }

    /// Stop the running project search (if any) and drop its channel.
    pub(crate) fn cancel_project_search(&mut self) {
        if let Some(sr) = self.search.as_mut() {
            if let Some(job) = sr.job.take() {
                job.cancel.store(true, Ordering::Relaxed);
            }
            sr.searching = false;
        }
    }

    /// Drain background search messages into the search panel. Returns true when the visible
    /// state changed.
    pub(crate) fn poll_search(&mut self) -> bool {
        let mut messages: Vec<SearchMessage> = Vec::new();
        let mut disconnected = false;
        {
            let Some(sr) = self.search.as_ref() else { return false };
            let Some(job) = sr.job.as_ref() else { return false };
            loop {
                match job.rx.try_recv() {
                    Ok(m) => messages.push(m),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if messages.is_empty() && !disconnected {
            return false;
        }
        let Some(sr) = self.search.as_mut() else { return false };
        let mut finished = disconnected;
        for m in messages {
            match m {
                SearchMessage::Progress { files } => sr.files_scanned = files,
                SearchMessage::Done { hits, files } => {
                    sr.hits = hits;
                    sr.files_scanned = files;
                    sr.index = 0;
                    sr.searching = false;
                    finished = true;
                }
            }
        }
        if finished {
            sr.job = None;
            sr.searching = false;
        }
        true
    }

    /// Replace every match across the files of the current hit list. Open buffers change in
    /// memory (marked dirty, one undo step); closed files are rewritten on disk. Returns
    /// `(matches, files)`.
    pub(crate) fn replace_in_project(&mut self) -> (usize, usize) {
        let Some(sr) = self.search.as_ref() else { return (0, 0) };
        let find = sr.input.text.clone();
        let repl = sr.replace.as_ref().map(|r| r.text.clone()).unwrap_or_default();
        if find.is_empty() {
            return (0, 0);
        }
        let opts = sr.options();
        let paths: Vec<PathBuf> = sr.hits.iter().map(|h| h.path.clone()).collect();
        let mut uniq: Vec<PathBuf> = Vec::new();
        for p in paths {
            if !uniq.contains(&p) {
                uniq.push(p);
            }
        }

        let mut total_matches = 0usize;
        let mut total_files = 0usize;
        for path in uniq {
            let open_idx = self.docs.iter().position(|d| d.path.as_deref() == Some(path.as_path()));
            if let Some(i) = open_idx {
                // Open buffers change in memory only (stay dirty, one undo step); a read-only
                // buffer is never edited in memory nor bypassed on disk.
                if self.docs[i].read_only {
                    continue;
                }
                let text = self.docs[i].edit.text.clone();
                let hits = search::find_all_replacements(&text, &find, opts, &repl, search::DEFAULT_FIND_LIMIT);
                if hits.is_empty() {
                    continue;
                }
                let mut out = String::with_capacity(text.len());
                let mut last = 0usize;
                for (a, b, with) in &hits {
                    out.push_str(&text[last..*a]);
                    out.push_str(with);
                    last = *b;
                }
                out.push_str(&text[last..]);
                if out != text {
                    let len = text.len();
                    self.docs[i].edit.undo_group(|e| {
                        e.set_selection(0, len);
                        e.insert(&out);
                    });
                    let new_len = self.docs[i].edit.text.len();
                    let mut caret = self.docs[i].edit.focus.min(new_len);
                    while !self.docs[i].edit.text.is_char_boundary(caret) {
                        caret -= 1;
                    }
                    self.docs[i].edit.set_caret(caret);
                    self.after_editor_change(i);
                    self.sync_doc_lsp(i);
                    total_matches += hits.len();
                    total_files += 1;
                }
                continue;
            }

            // Closed files: decode with encoding detection so UTF-16/BOM/CRLF survive; never
            // write back a lossy decode (that would corrupt non-UTF-8 bytes). Atomic write keeps
            // permissions and avoids half-written files on crash.
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let dec = liditor_core::encoding::decode(&bytes, None);
            if dec.lossy {
                continue;
            }
            let hits = search::find_all_replacements(&dec.text, &find, opts, &repl, search::DEFAULT_FIND_LIMIT);
            if hits.is_empty() {
                continue;
            }
            let mut out = String::with_capacity(dec.text.len());
            let mut last = 0usize;
            for (a, b, with) in &hits {
                out.push_str(&dec.text[last..*a]);
                out.push_str(with);
                last = *b;
            }
            out.push_str(&dec.text[last..]);
            if out == dec.text {
                continue;
            }
            let encoded = liditor_core::encoding::encode(&out, dec.eol, dec.bom, dec.encoding);
            if liditor_core::encoding::write_bytes_atomic(&path, &encoded).is_ok() {
                total_matches += hits.len();
                total_files += 1;
            }
        }

        if total_files > 0 {
            self.mark_edited();
            self.start_project_search();
        }
        (total_matches, total_files)
    }

    /// Text source for project search/replace preview: live buffer text for an editable open
    /// buffer (`None` for read-only open buffers so preview and apply agree), and decoded disk
    /// text (skipping lossy decodes) for closed files.
    fn replace_source_text(&self, path: &Path) -> Option<String> {
        if let Some(d) = self.docs.iter().find(|d| d.path.as_deref() == Some(path)) {
            return if d.read_only { None } else { Some(d.edit.text.clone()) };
        }
        let bytes = std::fs::read(path).ok()?;
        let dec = liditor_core::encoding::decode(&bytes, None);
        if dec.lossy { None } else { Some(dec.text) }
    }

    /// Build a diff-like preview of `replace_in_project` without touching any file: one row per
    /// affected line with the old line and the line after all replacements on it. Capped at 120
    /// rows / 40 files; totals still count every match.
    pub(crate) fn build_replace_preview(&self) -> Option<ReplacePreview> {
        let sr = self.search.as_ref()?;
        let repl = sr.replace.as_ref()?;
        let query = sr.input.text.clone();
        let opts = sr.options();
        let replacement = repl.text.clone();
        if query.trim().is_empty() {
            return None;
        }
        let mut paths: Vec<PathBuf> = sr.hits.iter().map(|h| h.path.clone()).collect();
        paths.sort();
        paths.dedup();
        let mut rows: Vec<ReplacePreviewRow> = Vec::new();
        let mut matches = 0usize;
        let mut files = 0usize;
        for path in paths {
            let Some(text) = self.replace_source_text(&path) else { continue };
            let items = search::find_all_replacements(&text, &query, opts, &replacement, search::DEFAULT_FIND_LIMIT);
            if items.is_empty() {
                continue;
            }
            let rel = pretty(&path, &self.root);
            let starts = liditor_core::text::line_starts(&text);
            // Group replacements by line so each previewed line reflects all edits on it.
            let mut by_line: Vec<(usize, Vec<(usize, usize, &str)>)> = Vec::new();
            for (a, b, with) in &items {
                let line = starts.partition_point(|&st| st <= *a).saturating_sub(1);
                let ls = starts.get(line).copied().unwrap_or(0);
                let entry = match by_line.last_mut() {
                    Some((l, v)) if *l == line => v,
                    _ => {
                        by_line.push((line, Vec::new()));
                        &mut by_line.last_mut().unwrap().1
                    }
                };
                entry.push((a.saturating_sub(ls), b.saturating_sub(ls), with.as_str()));
            }
            let mut file_changed = false;
            for (line, mut edits) in by_line {
                let ls = starts.get(line).copied().unwrap_or(0);
                let le = starts.get(line + 1).copied().map(|n| n.saturating_sub(1)).unwrap_or(text.len());
                let raw = &text[ls..le.min(text.len())];
                let before = raw.trim_end_matches(['\r', '\n']).to_string();
                edits.sort_by(|a, b| b.0.cmp(&a.0));
                let mut after = before.clone();
                for (a, b, with) in edits {
                    let a = a.min(after.len());
                    let b = b.min(after.len()).max(a);
                    if after.is_char_boundary(a) && after.is_char_boundary(b) {
                        after.replace_range(a..b, with);
                    }
                }
                file_changed = true;
                if rows.len() < 120 {
                    rows.push(ReplacePreviewRow { rel: rel.clone(), line: line + 1, before, after });
                }
            }
            if file_changed {
                files += 1;
                matches += items.len();
            }
        }
        Some(ReplacePreview { rows, matches, files })
    }

    /// Open the file behind a search hit and select the matched text.
    pub(crate) fn open_hit(&mut self, i: usize) {
        let Some(hit) = self.search.as_ref().and_then(|s| s.hits.get(i).cloned()) else { return };
        let path = hit.path.clone();
        self.open(&path);
        self.unfold_for_line((hit.line.saturating_sub(1)) as u32);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{SESSION_IO_LOCK, test_app};
    use liditor_core::encoding::{TextEncoding, decode, encode};
    use liditor_core::text::Eol;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let d = std::env::temp_dir().join(format!("liditor-w3-replace-{tag}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn search_state(find: &str, repl: &str, paths: &[PathBuf]) -> Search {
        let mut sr = Search::with_replace(true);
        sr.case = true;
        sr.input = single_line(find);
        sr.replace = Some(single_line(repl));
        sr.hits = paths
            .iter()
            .map(|p| Hit { path: p.clone(), line: 1, col: 0, len: find.len(), text: find.to_string() })
            .collect();
        sr
    }

    #[test]
    fn project_replace_uses_open_buffer_text_keeps_dirty_and_one_undo_step() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("dirty");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        let ro = dir.join("ro.txt");
        std::fs::write(&a, "rune disk\n").unwrap();
        std::fs::write(&b, "rune closed\n").unwrap();
        std::fs::write(&ro, "rune readonly\n").unwrap();

        let mut app = test_app(&dir);
        app.open(&a);
        app.open(&ro);
        let a_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(a.as_path())).unwrap();
        let ro_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(ro.as_path())).unwrap();

        app.docs[a_idx].edit.undo_group(|e| {
            let len = e.text.len();
            e.set_selection(0, len);
            e.insert("unsaved rune alpha\nsecond rune beta\n");
        });
        app.after_editor_change(a_idx);
        app.docs[ro_idx].read_only = true;

        app.search = Some(search_state("rune", "RUNE", &[a.clone(), b.clone(), ro.clone()]));
        let pv = app.build_replace_preview().expect("preview");
        assert_eq!(pv.matches, 3, "2 in open buffer + 1 in closed b.txt; read-only skipped");
        assert_eq!(pv.files, 2);
        assert!(pv.rows.iter().any(|r| r.after.contains("unsaved RUNE alpha")), "preview shows unsaved buffer text");
        assert!(pv.rows.iter().any(|r| r.after.contains("second RUNE beta")), "preview includes second unsaved line");

        let (m, f) = app.replace_in_project();
        assert_eq!((m, f), (3, 2));
        assert_eq!(app.docs[a_idx].edit.text, "unsaved RUNE alpha\nsecond RUNE beta\n");
        assert!(app.docs[a_idx].dirty, "open buffer stays dirty after in-memory replace");
        assert_eq!(
            std::fs::read_to_string(&a).unwrap(),
            "rune disk\n",
            "open buffer is NOT written to disk on replace-all (existing contract)"
        );
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "RUNE closed\n", "closed file updated on disk");
        assert_eq!(app.docs[ro_idx].edit.text, "rune readonly\n", "read-only buffer untouched");
        assert_eq!(std::fs::read_to_string(&ro).unwrap(), "rune readonly\n", "read-only disk file untouched");

        app.docs[a_idx].edit.undo();
        assert_eq!(
            app.docs[a_idx].edit.text,
            "unsaved rune alpha\nsecond rune beta\n",
            "single undo reverts the whole cross-file replace in the open buffer"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_replace_closed_files_preserve_utf16_bom_and_crlf_and_skip_lossy() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("enc");
        let u16_path = dir.join("u16.txt");
        let bom_crlf = dir.join("bom_crlf.txt");
        let lossy_path = dir.join("lossy.bin");
        std::fs::write(&u16_path, encode("rune u16\nkeep rune\n", Eol::Crlf, true, TextEncoding::Utf16Le)).unwrap();
        std::fs::write(&bom_crlf, encode("rune a\nrune b\n", Eol::Crlf, true, TextEncoding::Utf8)).unwrap();
        let lossy_bytes = b"rune\xff\xfe broken byte\n".to_vec();
        std::fs::write(&lossy_path, &lossy_bytes).unwrap();
        let dec_lossy = decode(&lossy_bytes, None);
        assert!(dec_lossy.lossy, "fixture must exercise lossy decode path");

        let mut app = test_app(&dir);
        app.search = Some(search_state("rune", "RUNE", &[u16_path.clone(), bom_crlf.clone(), lossy_path.clone()]));
        let (m, f) = app.replace_in_project();
        assert_eq!((m, f), (4, 2));

        let u16_bytes = std::fs::read(&u16_path).unwrap();
        let dec_u16 = decode(&u16_bytes, None);
        assert_eq!(dec_u16.text, "RUNE u16\nkeep RUNE\n", "inner text is LF-normalized by decode");
        assert!(dec_u16.bom, "UTF-16 BOM preserved");
        assert!(u16_bytes.starts_with(&[0xFF, 0xFE]), "UTF-16LE BOM bytes preserved");
        let u16_units: Vec<u16> = u16_bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let raw_utf16_str = String::from_utf16(&u16_units).unwrap();
        assert_eq!(raw_utf16_str, "RUNE u16\r\nkeep RUNE\r\n", "CRLF line endings preserved on disk for UTF-16");

        let crlf_bytes = std::fs::read(&bom_crlf).unwrap();
        assert!(crlf_bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "UTF-8 BOM preserved");
        assert_eq!(&crlf_bytes[3..], b"RUNE a\r\nRUNE b\r\n", "CRLF preserved without BOM loss");
        assert_eq!(std::fs::read(&lossy_path).unwrap(), lossy_bytes, "lossy-decodable binary left untouched");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
