//! Application state, buffers, start-up and the buffer operations the other modules drive

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Eol {
    Lf,
    Crlf,
}

impl Eol {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Eol::Lf => "LF",
            Eol::Crlf => "CRLF",
        }
    }

    pub(crate) fn next(self) -> Eol {
        match self {
            Eol::Lf => Eol::Crlf,
            Eol::Crlf => Eol::Lf,
        }
    }
}

pub(crate) struct Doc {
    pub(crate) path: Option<PathBuf>,
    pub(crate) name: String,
    pub(crate) edit: TextEdit,
    pub(crate) lang: Option<&'static str>,
    pub(crate) saved: String,
    pub(crate) dirty: bool,
    /// mtime the buffer was last reconciled with; `None` before the first stat.
    pub(crate) stamp: Option<std::time::SystemTime>,
    pub(crate) eol: Eol,
    pub(crate) bom: bool,
    /// A file that is not valid UTF-8 opens lossily and refuses to write, so a legacy encoded
    /// file cannot be silently mangled.
    pub(crate) read_only: bool,
    /// Disk and buffer both moved since the last reconcile: the next save would clobber.
    pub(crate) conflict: bool,
}

pub(crate) struct App {
    pub(crate) root: PathBuf,
    pub(crate) files: Vec<PathBuf>,
    pub(crate) docs: Vec<Doc>,
    pub(crate) active: usize,
    /// Which top menu is open; only one at a time.
    pub(crate) menu: Option<Menu>,
    pub(crate) settings_open: bool,
    pub(crate) help_open: bool,
    pub(crate) preview: bool,
    pub(crate) palette: Option<Palette>,
    pub(crate) find: Option<Find>,
    pub(crate) search: Option<Search>,
    /// A dirty tab whose close was armed by the first `Ctrl+W`.
    pub(crate) close_armed: Option<usize>,
    pub(crate) look: Look,
    /// Interface language: false = English, true = Simplified Chinese.
    pub(crate) zh: bool,
    pub(crate) zoom: f32,
    pub(crate) mono: usize,
    pub(crate) wrap: bool,
    pub(crate) aa: usize,
    pub(crate) aa_dirty: bool,
    pub(crate) pending_command: Option<String>,
    pub(crate) vim: bool,
    pub(crate) vim_mode: VimMode,
    pub(crate) vim_count: usize,
    pub(crate) vim_pending: Option<char>,
    pub(crate) vim_op: Option<(char, usize)>,
    pub(crate) vim_obj_prefix: Option<char>,
    pub(crate) vim_repeat: Option<VimRepeat>,
    pub(crate) vim_yank: String,
    pub(crate) vim_yank_line: bool,
    pub(crate) vim_anchor: Option<usize>,
    pub(crate) goto: Option<TextEdit>,
    pub(crate) ex: Option<TextEdit>,
    pub(crate) vim_search: Option<String>,
    /// One server per language, started when that language's first file opens.
    pub(crate) lsp: Vec<lsp::Client>,
    /// Languages whose server start was already attempted, so a missing one is not retried
    /// on every frame.
    pub(crate) lsp_tried: Vec<String>,
    pub(crate) wake: Option<Waker>,
    pub(crate) problems_open: bool,
    /// Where F8 last landed; `None` before the first hop.
    pub(crate) problem_at: Option<usize>,
    /// Seconds of the last disk reconcile / session write, so both stay off the frame path.
    pub(crate) last_watch: f64,
    pub(crate) last_fingerprint: String,
    pub(crate) note: String,
    pub(crate) save_as: Option<TextEdit>,
    pub(crate) tree_expanded: HashSet<PathBuf>,
    pub(crate) tree_sel: Option<PathBuf>,
    pub(crate) fs_prompt: Option<FsPrompt>,
    pub(crate) lsp_events: Vec<(String, serde_json::Value)>,
    pub(crate) hover: Option<String>,
    pub(crate) completions: Vec<String>,
    pub(crate) completion_idx: usize,
    pub(crate) completion_open: bool,
    pub(crate) nav_back: Vec<Loc>,
    pub(crate) nav_forward: Vec<Loc>,
    pub(crate) preview_text: String,
    pub(crate) preview_blocks: Vec<String>,
    pub(crate) preview_doc: usize,
    pub(crate) preview_section: usize,
    pub(crate) preview_at: f64,
    pub(crate) preview_dirty: bool,
    /// Share of the editor row the preview takes; the divider between them drags it.
    pub(crate) preview_frac: f32,
    pub(crate) config: Config,
    pub(crate) split: Option<usize>,
}

impl App {
    /// Pick an English or Chinese label for the current interface language.
    pub(crate) fn tr<'a>(&self, en: &'a str, zh: &'a str) -> &'a str {
        if self.zh { zh } else { en }
    }
}

impl App {
    pub(crate) fn open(&mut self, path: PathBuf) {
        if let Some(i) = self
            .docs
            .iter()
            .position(|d| d.path.as_deref() == Some(path.as_path()))
        {
            self.active = i;
            self.palette = None;
            self.tree_sel = Some(path);
            return;
        }
        let (src, eol, bom, read_only) = match read_buffer(&path) {
            Ok(v) => v,
            Err(e) => {
                self.note = format!("cannot open {}: {e}", name_of(&path));
                return;
            }
        };
        let lang = doc_language(&path, &src);
        let mut edit = TextEdit::new(src);
        edit.set_line_home_end(true);
        edit.set_caret(0);
        let name = name_of(&path);
        let saved = edit.text.clone();
        let stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        self.docs.push(Doc {
            path: Some(path.clone()),
            name,
            edit,
            lang,
            saved,
            dirty: false,
            stamp,
            eol,
            bom,
            read_only,
            conflict: false,
        });
        self.active = self.docs.len() - 1;
        self.palette = None;
        self.tree_sel = Some(path);
        if read_only {
            self.note = "opened lossily: not valid UTF-8, read-only".into();
        }
    }
}

impl App {
    pub(crate) fn save(&mut self) {
        let Some(doc) = self.docs.get(self.active) else { return };
        let Some(path) = doc.path.clone() else {
            let mut input = TextEdit::new(self.root.join("untitled.md").to_string_lossy().to_string());
            input.set_single_line(true);
            self.save_as = Some(input);
            return;
        };
        self.save_path(path);
    }
}

impl App {
    /// Write the active buffer to `path`, honouring the document's EOL and BOM, then adopt the
    /// path and name so Save As turns an untitled buffer into a real file.
    pub(crate) fn save_path(&mut self, path: PathBuf) {
        let Some(doc) = self.docs.get(self.active) else { return };
        if doc.read_only {
            self.note = "read-only: refusing to overwrite a non-UTF-8 file".into();
            return;
        }
        let text = doc.edit.text.clone();
        let eol = doc.eol;
        let bom = doc.bom;
        let bytes = encode_buffer(&text, eol, bom);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&path, bytes) {
            Ok(()) => {
                let name = name_of(&path);
                let lang = doc_language(&path, &text);
                let doc = &mut self.docs[self.active];
                doc.path = Some(path.clone());
                doc.name = name;
                doc.lang = lang;
                doc.saved = text;
                doc.dirty = false;
                doc.conflict = false;
                doc.read_only = false;
                doc.stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
                self.note = format!("saved {}", self.docs[self.active].name);
                self.save_as = None;
                let backup = backup_path(&path, None);
                let _ = std::fs::remove_file(backup);
                self.save_session();
            }
            Err(e) => self.note = format!("save failed: {e}"),
        }
    }
}

impl App {
    pub(crate) fn close(&mut self, i: usize) {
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
        let doc = self.docs.remove(i);
        if let Some(path) = doc.path {
            let backup = backup_path(&path, None);
            let _ = std::fs::remove_file(backup);
        }
        if self.active >= self.docs.len() {
            self.active = self.docs.len() - 1;
        }
    }
}

impl App {
    pub(crate) fn new_doc(&mut self) {
        self.new_doc_with(String::new(), None);
    }
}

impl App {
    pub(crate) fn new_doc_with(&mut self, text: String, recovered_name: Option<String>) {
        let n = self.docs.len() + 1;
        let mut edit = TextEdit::new(text);
        edit.set_line_home_end(true);
        edit.set_caret(0);
        let saved = String::new();
        let dirty = !edit.text.is_empty();
        self.docs.push(Doc {
            path: None,
            name: recovered_name.unwrap_or_else(|| format!("untitled-{n}.md")),
            edit,
            lang: Some("markdown"),
            saved,
            dirty,
            stamp: None,
            eol: Eol::Lf,
            bom: false,
            read_only: false,
            conflict: false,
        });
        self.active = self.docs.len() - 1;
    }
}

impl App {
    pub(crate) fn caret(&self) -> (usize, usize) {
        let Some(d) = self.docs.get(self.active) else { return (1, 1) };
        let byte = d.edit.focus.min(d.edit.text.len());
        let line = d.edit.line_of_byte(byte);
        let start = d.edit.line_range(line).start;
        let col = d.edit.text[start..byte].chars().count() + 1;
        (line + 1, col)
    }
}

impl App {
    pub(crate) fn current_smoothing(&self) -> (FontSmoothing, &'static str) {
        if self.aa == 0 { system_smoothing() } else { SMOOTH_PICKS[self.aa - 1] }
    }
}

impl App {
    pub(crate) fn cycle_aa(&mut self) {
        self.aa = (self.aa + 1) % AA_COUNT;
        self.aa_dirty = true;
        let (_, label) = self.current_smoothing();
        self.note = format!("font smoothing: {}", if self.aa == 0 { format!("auto ({label})") } else { label.to_string() });
    }
}

pub(crate) fn init() -> App {
    let root = std::env::var("EDITOR_ROOT")
        .map(PathBuf::from)
        .or_else(|_| std::env::current_dir())
        .unwrap_or_else(|_| PathBuf::from("."));
    let mut files = Vec::new();
    scan(&root, 4, &mut files);
    let config = Config::load(&root);
    let mut app = App {
        root: root.clone(),
        files,
        docs: Vec::new(),
        active: 0,
        menu: None,
        settings_open: false,
        help_open: false,
        preview: false,
        palette: None,
        find: None,
        search: None,
        close_armed: None,
        look: Look::Nocturne,
        zh: false,
        zoom: 1.0,
        aa: 0,
        aa_dirty: true,
        pending_command: None,
        vim: false,
        vim_mode: VimMode::Insert,
        vim_count: 0,
        vim_pending: None,
        vim_op: None,
        vim_obj_prefix: None,
        vim_repeat: None,
        vim_yank: String::new(),
        vim_yank_line: false,
        vim_anchor: None,
        goto: None,
        ex: None,
        vim_search: None,
        mono: 0,
        wrap: false,
        lsp: Vec::new(),
        lsp_tried: Vec::new(),
        wake: None,
        problems_open: false,
        problem_at: None,
        last_watch: 0.0,
        last_fingerprint: String::new(),
        note: String::new(),
        save_as: None,
        tree_expanded: HashSet::from([root.clone()]),
        tree_sel: None,
        fs_prompt: None,
        lsp_events: Vec::new(),
        hover: None,
        completions: Vec::new(),
        completion_idx: 0,
        completion_open: false,
        nav_back: Vec::new(),
        nav_forward: Vec::new(),
        preview_text: String::new(),
        preview_blocks: Vec::new(),
        preview_doc: usize::MAX,
        preview_section: 0,
        preview_at: 0.0,
        preview_dirty: false,
        preview_frac: 0.38,
        config,
        split: None,
    };
    let first = app
        .files
        .iter()
        .find(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
        .or(app.files.first())
        .cloned();
    match first {
        Some(p) => app.open(p),
        None => app.new_doc(),
    }
    app.look = app.config.look;
    app.zh = app.config.zh;
    app.zoom = app.config.zoom;
    app.mono = app.config.mono;
    app.wrap = app.config.wrap;
    // `vim = true` in config.toml starts in normal mode; a restored session has the last word.
    app.vim = app.config.vim;
    app.vim_mode = if app.vim { VimMode::Normal } else { VimMode::Insert };
    app.restore_session();
    app.preview_text = app.docs.get(app.active).map(|d| d.edit.text.clone()).unwrap_or_default();
    app.preview_blocks = markdown_sections(&app.preview_text).into_iter().map(|(_, c)| c).collect();
    app.preview_doc = app.active;
    app
}

pub(crate) fn setup(s: &mut App, wake: Waker) {
    s.wake = Some(wake);
    s.ensure_lsp();
}

impl App {
    /// The server serving this file, if one is running for its language.
    pub(crate) fn lsp_for(&self, path: &Path) -> Option<&lsp::Client> {
        let lang = lsp::lang_of_path(path)?;
        self.lsp.iter().find(|c| c.lang == lang)
    }

    pub(crate) fn lsp_for_active_mut(&mut self) -> Option<&mut lsp::Client> {
        let path = self.docs.get(self.active)?.path.clone()?;
        let lang = lsp::lang_of_path(&path)?;
        self.lsp.iter_mut().find(|c| c.lang == lang)
    }

    /// Start the server for the active file's language, once. Which server that is, in order:
    /// `EDITOR_LSP` (a debugging override), the `[lsp]` entry for the language or its
    /// extension in `config.toml` (`off` turns it off), then the built-in candidates. A
    /// language with nothing installed is remembered as tried so it is not retried per frame.
    pub(crate) fn ensure_lsp(&mut self) {
        let Some(doc) = self.docs.get(self.active) else { return };
        let Some(path) = doc.path.clone() else { return };
        let Some(lang) = lsp::lang_of_path(&path) else { return };
        if self.lsp.iter().any(|c| c.lang == lang) || self.lsp_tried.iter().any(|l| l == lang) {
            return;
        }
        let Some(wake) = self.wake.clone() else { return };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_string();
        let cands: Vec<(String, Vec<String>)> = match std::env::var("EDITOR_LSP") {
            Ok(cmd) if cmd.trim() == "off" => return,
            Ok(cmd) if !cmd.trim().is_empty() => {
                let mut parts = cmd.split_whitespace();
                match parts.next() {
                    Some(prog) => vec![(prog.to_string(), parts.map(str::to_string).collect())],
                    None => return,
                }
            }
            _ => match self.config.lsp_entry(lang, &ext) {
                Some(None) => return,
                Some(Some(cmd)) => vec![cmd],
                None => lsp::default_servers(lang),
            },
        };
        self.lsp_tried.push(lang.to_string());
        let root_uri = lsp::uri_for(&self.root);
        let root_path = self.root.to_string_lossy().to_string();
        for (prog, args) in cands {
            let Some(bin) = lsp::resolve(&prog) else { continue };
            let name = bin.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| prog.clone());
            if let Some(mut client) = lsp::spawn(wake.clone(), root_uri.clone(), lang, &name, &bin, &args) {
                client.initialize(&root_path);
                self.note = format!("lsp: {name} ({lang})");
                self.lsp.push(client);
                return;
            }
        }
    }
}

/// Reconcile buffers with disk and keep the sidebar honest. Runs on a 1 s grid inside `poll`,
/// so a clean buffer picks up an outside edit within a second and an outside edit that would
/// clobber unsaved work only raises a note.
pub(crate) fn watch(s: &mut App, t: f64) -> bool {
    if t - s.last_watch < 1.0 {
        return false;
    }
    s.last_watch = t;
    let mut changed = false;
    for i in 0..s.docs.len() {
        let Some(path) = s.docs[i].path.clone() else { continue };
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        let stamp = meta.modified().ok();
        if s.docs[i].stamp == stamp {
            continue;
        }
        if s.docs[i].dirty {
            s.docs[i].stamp = stamp;
            s.docs[i].conflict = true;
            s.note = format!("{} changed on disk — reload or overwrite", s.docs[i].name);
        } else {
            changed |= s.reload_from_disk(i);
        }
    }
    let mut files = Vec::new();
    scan(&s.root, 4, &mut files);
    if files != s.files {
        s.files = files;
        changed = true;
    }
    changed
}

pub(crate) fn poll(s: &mut App, t: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(name) = s.pending_command.take() {
        s.palette = None;
        s.run_command(&name, tx);
        tx.focus("editor", false);
        changed = true;
    }
    if s.aa_dirty {
        tx.set_font_smoothing(s.current_smoothing().0);
        s.aa_dirty = false;
        changed = true;
    }
    let target = {
        let Some(doc) = s.docs.get(s.active) else { return false };
        match (doc.path.clone(), doc.lang) {
            (Some(path), Some(lang)) => Some((path, lang, doc.edit.text.clone())),
            _ => None,
        }
    };
    changed |= watch(s, t);
    let fingerprint = s.fingerprint();
    if fingerprint != s.last_fingerprint {
        s.last_fingerprint = fingerprint;
        s.save_session();
    }
    // The preview follows the buffer it is showing. It used to be rebuilt only when the active
    // tab changed (`preview_dirty` was never set), so editing left a stale page on screen.
    if s.preview_doc != s.active {
        s.preview_text = s.docs.get(s.active).map(|d| d.edit.text.clone()).unwrap_or_default();
        s.preview_blocks = markdown_sections(&s.preview_text).into_iter().map(|(_, c)| c).collect();
        s.preview_doc = s.active;
        s.preview_section = 0;
        s.preview_dirty = false;
        s.preview_at = t;
    } else if s.preview && t - s.preview_at > 0.18 {
        // One comparison per 0.18 s, then a rebuild only if the text really moved. Undo, a Vim
        // operator and an external reload all end up here, not just typing.
        s.preview_at = t;
        let stale = s.docs.get(s.active).map(|d| d.edit.text != s.preview_text).unwrap_or(false);
        if stale || s.preview_dirty {
            if let Some(d) = s.docs.get(s.active) {
                s.preview_text = d.edit.text.clone();
            }
            s.preview_blocks = markdown_sections(&s.preview_text).into_iter().map(|(_, c)| c).collect();
            s.preview_dirty = false;
            changed = true;
        }
    }
    if s.preview {
        if let Some(d) = s.docs.get(s.active) {
            let sec = section_at(&d.edit.text, d.edit.focus);
            if sec != s.preview_section {
                s.preview_section = sec;
                tx.scroll_into_view(format!("preview-sec-{sec}"));
                changed = true;
            }
        }
    }
    s.ensure_lsp();
    for client in s.lsp.iter_mut() {
        changed |= client.pump();
    }
    let lang = target.as_ref().and_then(|(p, _, _)| lsp::lang_of_path(p));
    let (defs, hover, comps) = {
        let client = match lang {
            Some(l) => s.lsp.iter_mut().find(|c| c.lang == l),
            None => None,
        };
        match client {
            Some(c) => {
                if let (Some((path, _, text)), Some(l)) = (&target, lang) {
                    c.sync(&lsp::uri_for(path), lsp::lang_id_of(l), text);
                }
                let defs = std::mem::take(&mut c.defs);
                let hover = c.hover.take();
                let comps = if c.completions.is_empty() {
                    Vec::new()
                } else {
                    std::mem::take(&mut c.completions)
                };
                (defs, hover, comps)
            }
            None => (Vec::new(), None, Vec::new()),
        }
    };
    if !defs.is_empty() {
        let locs: Vec<Loc> = defs.into_iter().map(|(uri, line, col)| Loc { path: path_from_uri(&uri), line, col }).collect();
        if let Some(first) = locs.first() {
            let first = first.clone();
            s.open_location(&first);
            s.note = format!("definition: {} location(s)", locs.len());
            changed = true;
        }
    }
    if let Some(h) = hover {
        s.hover = Some(h);
        changed = true;
    }
    if !comps.is_empty() {
        s.completions = comps;
        s.completion_open = true;
        s.completion_idx = 0;
        changed = true;
    }
    changed
}

impl App {
    /// Point the sidebar and the buffer list at another directory without restarting the window.
    /// The servers are dropped: each was initialized for the old root, and a server restarts with
    /// the new one on the next frame.
    pub(crate) fn switch_root(&mut self, dir: PathBuf) {
        if !dir.is_dir() {
            self.note = format!("not a folder: {}", dir.to_string_lossy());
            return;
        }
        self.root = dir;
        self.files.clear();
        scan(&self.root, 2, &mut self.files);
        self.docs.clear();
        self.active = 0;
        self.find = None;
        self.search = None;
        self.palette = None;
        self.close_armed = None;
        self.problems_open = false;
        self.lsp.clear();
        self.lsp_tried.clear();
        let first = self
            .files
            .iter()
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .or(self.files.first())
            .cloned();
        match first {
            Some(p) => self.open(p),
            None => self.new_doc(),
        }
        self.note = format!(
            "opened {} ({} text files)",
            self.root.file_name().and_then(|n| n.to_str()).unwrap_or("folder"),
            self.files.len()
        );
        self.save_session();
    }
}

pub(crate) fn read_buffer(path: &Path) -> Result<(String, Eol, bool, bool), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    let body = if bom { &bytes[3..] } else { &bytes[..] };
    let (text, read_only) = match std::str::from_utf8(body) {
        Ok(t) => (t.to_string(), false),
        Err(_) => (String::from_utf8_lossy(body).to_string(), true),
    };
    let eol = if text.contains("\r\n") { Eol::Crlf } else { Eol::Lf };
    let text = text.replace("\r\n", "\n");
    Ok((text, eol, bom, read_only))
}

pub(crate) fn encode_buffer(text: &str, eol: Eol, bom: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 3);
    if bom { out.extend_from_slice(&[0xEF, 0xBB, 0xBF]); }
    match eol {
        Eol::Lf => out.extend_from_slice(text.as_bytes()),
        Eol::Crlf => {
            for (i, part) in text.split('\n').enumerate() {
                if i > 0 { out.extend_from_slice(b"\r\n"); }
                out.extend_from_slice(part.as_bytes());
            }
        }
    }
    out
}

impl App {
    pub(crate) fn current_line_bounds(&self) -> (usize, usize, usize) {
        let d = &self.docs[self.active];
        let text = &d.edit.text;
        let caret = d.edit.focus.min(text.len());
        let line = d.edit.line_of_byte(caret);
        let range = d.edit.line_range(line);
        let mut end = range.end;
        if end < text.len() && text.as_bytes()[end] == b'\n' { end += 1; }
        (range.start, end, line)
    }
}

impl App {
    pub(crate) fn move_current_line(&mut self, delta: isize) {
        let text = self.docs[self.active].edit.text.clone();
        let (start, end, line) = self.current_line_bounds();
        let target_line = if delta < 0 { line.checked_sub(1) } else { Some(line + 1) };
        let Some(target) = target_line else { return };
        if target >= text.lines().count() { return; }
        let target_range = self.docs[self.active].edit.line_range(target);
        let target_start = target_range.start;
        let target_end = if target_range.end < text.len() && text.as_bytes()[target_range.end] == b'\n' { target_range.end + 1 } else { target_range.end };
        let block = text[start..end].to_string();
        let (lo, hi) = if delta < 0 { (target_start, end) } else { (start, target_end) };
        let replaced = if delta < 0 {
            format!("{block}{}", &text[target_start..start])
        } else {
            format!("{}{block}", &text[end..target_end])
        };
        let caret = self.docs[self.active].edit.focus;
        let offset = caret.saturating_sub(start);
        let doc = &mut self.docs[self.active];
        doc.edit.set_selection(lo, hi);
        doc.edit.insert(&replaced);
        // Moving down, the line begins where it used to plus whatever was placed before it.
        let new_start = if delta < 0 { target_start } else { start + (target_end - end) };
        doc.edit.set_caret((new_start + offset).min(doc.edit.text.len()));
        doc.dirty = doc.edit.text != doc.saved;
    }
}

impl App {
    pub(crate) fn duplicate_current_line(&mut self) {
        let (start, end, _) = self.current_line_bounds();
        let line = self.docs[self.active].edit.text[start..end].to_string();
        let d = &mut self.docs[self.active];
        d.edit.set_selection(end, end);
        d.edit.insert(&line);
        d.dirty = d.edit.text != d.saved;
    }
}

impl App {
    pub(crate) fn word_range_at(text: &str, at: usize) -> Option<(usize, usize)> {
        let mut start = at.min(text.len());
        let mut end = start;
        while start > 0 {
            let c = text[..start].chars().next_back()?;
            if !(c.is_alphanumeric() || c == '_') { break; }
            start -= c.len_utf8();
        }
        while end < text.len() {
            let c = text[end..].chars().next()?;
            if !(c.is_alphanumeric() || c == '_') { break; }
            end += c.len_utf8();
        }
        if start == end { None } else { Some((start, end)) }
    }
}

impl App {
    pub(crate) fn select_next_occurrence(&mut self) {
        let d = &mut self.docs[self.active];
        let (a, b) = d.edit.range();
        let (word_start, word_end) = if a == b {
            match Self::word_range_at(&d.edit.text, d.edit.focus) {
                Some(r) => r,
                None => return,
            }
        } else { (a.min(b), a.max(b)) };
        let word = d.edit.text[word_start..word_end].to_string();
        if word.is_empty() { return; }
        let search_from = if a == b { word_end } else { b.min(d.edit.text.len()) };
        if let Some(off) = d.edit.text[search_from..].find(&word) {
            let s = search_from + off;
            d.edit.set_selection(s, s + word.len());
        } else {
            d.edit.set_selection(word_start, word_end);
        }
    }
}

impl App {
    /// A text input owns the keyboard: the `:` line, find/replace, project search, the
    /// palette, go-to-line, save-as and the file-tree prompts.
    pub(crate) fn typing_in_overlay(&self) -> bool {
        self.ex.is_some()
            || self.find.is_some()
            || self.search.is_some()
            || self.palette.is_some()
            || self.goto.is_some()
            || self.save_as.is_some()
            || self.fs_prompt.is_some()
    }
}

impl App {
    pub(crate) fn toggle_split(&mut self) {
        if self.split.is_some() {
            self.split = None;
            self.note = "split closed".into();
            return;
        }
        let other = (0..self.docs.len()).find(|i| *i != self.active);
        match other {
            Some(i) => {
                self.split = Some(i);
                self.note = "split: side by side".into();
            }
            None => self.note = "need a second tab for split".into(),
        }
    }
}
