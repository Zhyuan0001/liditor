                break;
            }
            from = s + needle.len().max(1);
        }
    }

    fn jump_to_match(&mut self) {
        let Some((s, e)) = self.find.as_ref().and_then(|f| f.matches.get(f.index).copied()) else {
            return;
        };
        if let Some(d) = self.docs.get_mut(self.active) {
            d.edit.set_selection(s, e);
        }
    }

    fn step_find(&mut self, delta: isize) {
        let Some(f) = &mut self.find else { return };
        if f.matches.is_empty() {
            return;
        }
        let len = f.matches.len() as isize;
        f.index = (f.index as isize + delta).rem_euclid(len) as usize;
        self.jump_to_match();
    }
}

fn init() -> App {
    let root = std::env::var("EDITOR_ROOT")
        .map(PathBuf::from)
        .or_else(|_| std::env::current_dir())
        .unwrap_or_else(|_| PathBuf::from("."));
    let mut files = Vec::new();
    scan(&root, 2, &mut files);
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
        zoom: 1.0,
        aa: 0,
        aa_dirty: true,
        pending_command: None,
        vim: false,
        vim_mode: VimMode::Insert,
        vim_count: 0,
        vim_pending: None,
        vim_yank: String::new(),
        vim_yank_line: false,
        vim_anchor: None,
        goto: None,
        ex: None,
        vim_search: None,
        mono: 0,
        wrap: false,
        lsp: None,
        problems_open: false,
        problem_at: None,
        last_watch: 0.0,
        last_fingerprint: String::new(),
        note: String::new(),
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
    app.restore_session();
    app
}


// ---------------------------------------------------------------- diagnostics

/// Which `languageId` to announce for a buffer, or `None` when the running server does not
/// speak that language (pyright only does Python, clangd only C-family).
fn lang_id(server: &str, lang: &str) -> Option<&'static str> {
    match (server, lang) {
        ("pyright", "python") => Some("python"),
        ("clangd", "c") => Some("c"),
        ("clangd", "cpp") => Some("cpp"),
        ("matlab", "matlab") => Some("matlab"),
        // `EDITOR_LSP` 指向自定义服务时，把已知语言名原样报过去；不认识就不发。
        ("custom", l) => match l {
            "python" => Some("python"),
            "c" => Some("c"),
            "cpp" => Some("cpp"),
            "matlab" => Some("matlab"),
            "rust" => Some("rust"),
            "javascript" => Some("javascript"),
            "typescript" => Some("typescript"),
            "go" => Some("go"),
            "lua" => Some("lua"),
            "ruby" => Some("ruby"),
            "shellscript" => Some("shellscript"),
            _ => None,
        },
        _ => None,
    }
}

/// `.m` 既是 Objective-C 也是 MATLAB，上游把扩展名直接判成纯文本了。这里按文件头几行认：
/// 以 `function` / `classdef` / `%` 注释开头，且没有 `#import` / `#include` / `@interface`，
/// 就当 MATLAB 送去高亮；认不出就维持原来的判断（纯文本）。
fn doc_language(path: &Path, text: &str) -> Option<&'static str> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("m") && looks_like_matlab(text) {
        return Some("matlab");
    }
    rune_kit::syntax::lang_for_path(&path.to_string_lossy())
}

fn looks_like_matlab(text: &str) -> bool {
    let head: String = text.chars().take(4096).collect();
    if head.contains("#import") || head.contains("#include") || head.contains("@interface") || head.contains("@implementation") {
        return false;
    }
    head.lines().map(str::trim_start).any(|l| {
        let w = l.split_whitespace().next().unwrap_or("");
        w == "function" || w == "classdef" || w == "end" || w.starts_with('%') || l.ends_with("...")
    })
}

fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

/// LSP columns count UTF-16 code units; our buffer indexes bytes. Convert one position.
fn pos_byte(text: &str, starts: &[usize], line: u32, col: u32) -> usize {
    let idx = line as usize;
    let Some(&start) = starts.get(idx) else { return text.len() };
    let end = starts.get(idx + 1).copied().unwrap_or(text.len());
    let slice = &text[start..end];
    let mut units = 0u32;
    let mut off = 0usize;
    for (bi, ch) in slice.char_indices() {
        if units >= col {
            off = bi;
            break;
        }
        units += ch.len_utf16() as u32;
        off = bi + ch.len_utf8();
    }
    (start + off).min(text.len())
}

/// One squiggle per diagnostic, clipped to its first line: `Span` underline is a text decoration,
/// and ranges that cross lines are rare enough that a single line under it reads fine.
fn vim_cursor_spans(s: &App, text: &str, t: &tok::Theme) -> Vec<Span> {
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

fn diag_spans(text: &str, diags: &[lsp::Diag]) -> Vec<Span> {
    if diags.is_empty() {
        return Vec::new();
    }
    let starts = line_starts(text);
    let mut out = Vec::with_capacity(diags.len());
    for d in diags {
        let start = pos_byte(text, &starts, d.line, d.col);
        let mut end = if d.end_line == d.line {
            pos_byte(text, &starts, d.end_line, d.end_col)
        } else {
            starts
                .get(d.line as usize + 1)
                .map(|next| next.saturating_sub(1))
                .unwrap_or(text.len())
                .max(start)
        };
        if end <= start {
            end = text[start..].chars().next().map(|c| start + c.len_utf8()).unwrap_or(start);
        }
        if end <= start {
            continue;
        }
        let color = match d.severity {
            1 => oklch(0.62, 0.19, 25.0),
            2 => oklch(0.74, 0.15, 70.0),
            _ => oklch(0.66, 0.03, 265.0),
        };
        out.push(Span::new(start, end).underline(color));
    }
    out
}

fn setup(s: &mut App, wake: Waker) {
    let root_uri = lsp::uri_for(&s.root);
    if let Some(mut client) = lsp::spawn(wake, root_uri) {
        client.initialize();
        s.note = format!("lsp: {}", client.name);
        s.lsp = Some(client);
    }
}


/// Reconcile buffers with disk and keep the sidebar honest. Runs on a 1 s grid inside `poll`,
/// so a clean buffer picks up an outside edit within a second and an outside edit that would
/// clobber unsaved work only raises a note.
fn watch(s: &mut App, t: f64) -> bool {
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
            s.note = format!("{} changed on disk (unsaved here)", s.docs[i].name);
        } else {
            changed |= s.reload_from_disk(i);
        }
    }
    let mut files = Vec::new();
    scan(&s.root, 2, &mut files);
    if files != s.files {
        s.files = files;
        changed = true;
    }
    changed
}

fn poll(s: &mut App, t: f64, tx: &mut Tx) -> bool {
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
    let Some(client) = s.lsp.as_mut() else { return changed };
    changed |= client.pump();
    if let Some((path, lang, text)) = target {
        if let Some(id) = lang_id(client.name, lang) {
            client.sync(&lsp::uri_for(&path), id, &text);
        }
    }
    changed
}

// ---------------------------------------------------------------- view

fn tab(s: &App, i: usize, t: &tok::Theme) -> El {
    let d = &s.docs[i];
    let on = i == s.active;
    let dot = if d.dirty { el().key(format!("dot-{i}")).size(6.0, 6.0).radius(3.0).fill(tok::accent(0, true)) } else { el() };
    let close = el()
        .key(format!("close-{i}"))
        .size(16.0, 16.0)
        .radius(4.0)
        .center()
