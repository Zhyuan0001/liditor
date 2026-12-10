//! The Language Server Protocol client, the diagnostics panel, hover and completion

use super::*;

#[derive(Clone)]
pub(crate) struct Loc {
    pub(crate) path: PathBuf,
    pub(crate) line: u32,
    pub(crate) col: u32,
}

/// A minimal LSP client: one language server per language, JSON-RPC over stdio.
///
/// It is read-only. It speaks `initialize`, `didOpen`, incremental range `didChange` and
/// `textDocument/publishDiagnostics`, and answers `definition`, `hover` and `completion`
/// requests into the slots `poll` drains. There is no rename, code action or workspace edit.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub struct Diag {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    /// LSP severity: 1 error, 2 warning, 3 information, 4 hint.
    pub severity: u8,
    pub message: String,
}

pub struct Client {
    /// What the status line calls this server (`pyright-langserver`, `clangd`, …).
    pub name: String,
    /// The language it serves. One server per language, started when its first file opens.
    pub lang: String,
    /// The server process. Dropping it drops the pipes and the server exits.
    _child: Child,
    out: Sender<Value>,
    inbox: Arc<Mutex<Vec<Value>>>,
    next_id: i64,
    /// uri → (version, the text the server has already seen).
    docs: HashMap<String, (i64, String)>,
    pub diags: HashMap<String, Vec<Diag>>,
    root_uri: String,
    pub pending: HashMap<i64, &'static str>,
    pub defs: Vec<(String, u32, u32)>,
    pub hover: Option<String>,
    pub completions: Vec<String>,
}

/// A language the editor can hand to a server: its LSP `languageId`, the extensions it owns,
/// and the servers to try, in order.
pub(crate) struct Lang {
    pub name: &'static str,
    pub id: &'static str,
    pub exts: &'static [&'static str],
    pub servers: &'static [(&'static str, &'static [&'static str])],
}

/// One entry per language. A server that is not installed is skipped, so the order in each row
/// is a preference, not a requirement. Adding a row is all a new language needs.
pub(crate) const LANGS: &[Lang] = &[
    Lang { name: "python", id: "python", exts: &["py", "pyi"],
           servers: &[("pyright-langserver", &["--stdio"]), ("basedpyright-langserver", &["--stdio"]), ("pylsp", &[])] },
    Lang { name: "c", id: "c", exts: &["c", "h"], servers: &[("clangd", &[])] },
    Lang { name: "cpp", id: "cpp", exts: &["cpp", "cc", "cxx", "hpp", "hxx", "hh"],
           servers: &[("clangd", &[])] },
    Lang { name: "rust", id: "rust", exts: &["rs"], servers: &[("rust-analyzer", &[])] },
    Lang { name: "javascript", id: "javascript", exts: &["js", "mjs", "cjs", "jsx"],
           servers: &[("typescript-language-server", &["--stdio"])] },
    Lang { name: "typescript", id: "typescript", exts: &["ts", "tsx"],
           servers: &[("typescript-language-server", &["--stdio"])] },
    Lang { name: "go", id: "go", exts: &["go"], servers: &[("gopls", &[])] },
    Lang { name: "lua", id: "lua", exts: &["lua"], servers: &[("lua-language-server", &[])] },
    Lang { name: "shellscript", id: "shellscript", exts: &["sh", "bash", "zsh"],
           servers: &[("bash-language-server", &["start"])] },
    Lang { name: "ruby", id: "ruby", exts: &["rb"], servers: &[("solargraph", &["stdio"])] },
    Lang { name: "matlab", id: "matlab", exts: &["m"], servers: &[("matlab-language-server", &["--stdio"])] },
];

/// The language a path belongs to, by extension.
pub(crate) fn lang_of_path(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    LANGS.iter().find(|l| l.exts.iter().any(|e| e.eq_ignore_ascii_case(ext))).map(|l| l.name)
}

/// The `languageId` a server wants in `didOpen`.
pub(crate) fn lang_id_of(lang: &str) -> &'static str {
    LANGS.iter().find(|l| l.name == lang).map(|l| l.id).unwrap_or("plaintext")
}

/// The extensions a language owns, so a config key may be either the name or one of them.
pub(crate) fn exts_of(lang: &str) -> &'static [&'static str] {
    LANGS.iter().find(|l| l.name == lang).map(|l| l.exts).unwrap_or(&[])
}

/// The servers to try for a language, in order.
pub(crate) fn default_servers(lang: &str) -> Vec<(String, Vec<String>)> {
    LANGS.iter().find(|l| l.name == lang)
        .map(|l| l.servers.iter()
            .map(|(p, a)| (p.to_string(), a.iter().map(|s| s.to_string()).collect()))
            .collect())
        .unwrap_or_default()
}

/// A program on `PATH`, in `~/lsp/node_modules/.bin`, in `~/.local/bin`, or a path the user
/// wrote out. npm installs servers as shims (`pyright-langserver.cmd` on Windows), so `.cmd`,
/// `.bat` and `.exe` are looked for as well.
pub(crate) fn resolve(prog: &str) -> Option<PathBuf> {
    let p = Path::new(prog);
    if p.components().count() > 1 {
        return p.is_file().then(|| p.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = std::env::var("PATH").unwrap_or_default()
        .split(if cfg!(windows) { ';' } else { ':' })
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect();
    let home = home_dir();
    if !home.is_empty() {
        dirs.push(Path::new(&home).join("lsp/node_modules/.bin"));
        dirs.push(Path::new(&home).join(".local/bin"));
    }
    for dir in dirs {
        for name in [prog.to_string(), format!("{prog}.exe"), format!("{prog}.cmd"), format!("{prog}.bat")] {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Start one server for one language. The opened folder is the workspace it is told about, so
/// clangd and rust-analyzer can index the whole project on their own.
pub fn spawn(wake: rune::Waker, root_uri: String, lang: &str, name: &str, prog: &Path, args: &[String]) -> Option<Client> {
    // A `.cmd`/`.bat` shim cannot be executed directly, on Windows or elsewhere.
    let shim = prog.extension().map(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat")).unwrap_or(false);
    let mut cmd = if shim { let mut c = Command::new("cmd"); c.arg("/c").arg(prog); c } else { Command::new(prog) };
    let Ok(mut child) = cmd
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return None;
    };
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return None;
    };
    let (out, rx) = channel::<Value>();
    let inbox = Arc::new(Mutex::new(Vec::<Value>::new()));
    std::thread::spawn(move || writer(stdin, rx));
    let inbox_bg = inbox.clone();
    std::thread::spawn(move || reader(stdout, inbox_bg, wake));
    Some(Client {
        name: name.to_string(),
        lang: lang.to_string(),
        _child: child,
        out,
        inbox,
        next_id: 0,
        docs: HashMap::new(),
        diags: HashMap::new(),
        root_uri,
        pending: HashMap::new(),
        defs: Vec::new(),
        hover: None,
        completions: Vec::new(),
    })
}

pub(crate) fn writer(mut w: impl Write, rx: Receiver<Value>) {
    for msg in rx {
        let body = msg.to_string();
        if write!(w, "Content-Length: {}\r\n\r\n{}", body.len(), body).is_err() {
            return;
        }
        let _ = w.flush();
    }
}

pub(crate) fn reader(r: impl Read, inbox: Arc<Mutex<Vec<Value>>>, wake: rune::Waker) {
    let mut r = BufReader::new(r);
    loop {
        let mut len = 0usize;
        let mut line = String::new();
        let mut saw_header = false;
        loop {
            line.clear();
            match r.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let trimmed = line.trim_end();
            if trimmed.is_empty() {
                if saw_header {
                    break;
                }
                continue;
            }
            if let Some(v) = trimmed.strip_prefix("Content-Length:") {
                len = v.trim().parse().unwrap_or(0);
                saw_header = true;
            }
        }
        if len == 0 {
            return;
        }
        let mut buf = vec![0u8; len];
        if r.read_exact(&mut buf).is_err() {
            return;
        }
        if let Ok(v) = serde_json::from_slice::<Value>(&buf) {
            if let Ok(mut q) = inbox.lock() {
                q.push(v);
            }
            wake();
        }
    }
}

impl Client {
    fn request(&mut self, method: &str, params: Value) {
        self.next_id += 1;
        let id = self.next_id;
        let _ = self.out.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }

    fn notify(&mut self, method: &str, params: Value) {
        let _ = self.out.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Handshake: the folder as the workspace, plus the reads we support, so clangd,
    /// rust-analyzer and friends index the whole project instead of a single buffer.
    pub fn initialize(&mut self, root_path: &str) {
        let root = self.root_uri.clone();
        let name = Path::new(root_path).file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "workspace".to_string());
        self.request(
            "initialize",
            json!({
                "processId": Value::Null,
                "clientInfo": {"name": "editor-lite", "version": env!("CARGO_PKG_VERSION")},
                "rootPath": root_path,
                "rootUri": root,
                "workspaceFolders": [{"uri": root, "name": name}],
                "capabilities": {
                    "workspace": {"configuration": true, "workspaceFolders": true},
                    "textDocument": {
                        "publishDiagnostics": {"relatedInformation": true, "versionSupport": true},
                        "definition": {"linkSupport": true},
                        "hover": {"contentFormat": ["plaintext", "markdown"]},
                        "completion": {"completionItem": {"snippetSupport": false}}
                    }
                }
            }),
        );
        self.notify("initialized", json!({}));
    }

    /// Open the document the first time, then push only the changed middle. Full-text
    /// didChange is quadratic on a large file; pyright and clangd both accept ranges.
    pub fn sync(&mut self, uri: &str, lang: &str, text: &str) -> bool {
        match self.docs.get(uri).cloned() {
            Some((_, seen)) if seen == text => false,
            Some((version, seen)) => {
                let v = version + 1;
                let (start, end, replacement) = super::text_diff(&seen, text);
                let (sl, sc) = super::byte_line_col(&seen, start);
                let (el, ec) = super::byte_line_col(&seen, end);
                self.notify(
                    "textDocument/didChange",
                    json!({
                        "textDocument": {"uri": uri, "version": v},
                        "contentChanges": [{
                            "range": {
                                "start": {"line": sl, "character": sc},
                                "end": {"line": el, "character": ec}
                            },
                            "text": replacement
                        }]
                    }),
                );
                self.docs.insert(uri.to_string(), (v, text.to_string()));
                true
            }
            None => {
                self.notify(
                    "textDocument/didOpen",
                    json!({
                        "textDocument": {"uri": uri, "languageId": lang, "version": 1, "text": text}
                    }),
                );
                self.docs.insert(uri.to_string(), (1, text.to_string()));
                true
            }
        }
    }

    pub fn ask(&mut self, method: &'static str, params: Value, kind: &'static str) {
        self.next_id += 1;
        let id = self.next_id;
        self.pending.insert(id, kind);
        let _ = self.out.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }

    pub fn definition(&mut self, uri: &str, line: u32, col: u32) {
        self.ask(
            "textDocument/definition",
            json!({"textDocument": {"uri": uri}, "position": {"line": line, "character": col}}),
            "definition",
        );
    }

    pub fn hover(&mut self, uri: &str, line: u32, col: u32) {
        self.ask(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": {"line": line, "character": col}}),
            "hover",
        );
    }

    pub fn completion(&mut self, uri: &str, line: u32, col: u32) {
        self.ask(
            "textDocument/completion",
            json!({"textDocument": {"uri": uri}, "position": {"line": line, "character": col}}),
            "completion",
        );
    }

    pub fn take_events(&mut self) -> (bool, bool, bool) {
        let d = !self.defs.is_empty();
        let h = self.hover.is_some();
        let c = !self.completions.is_empty();
        (d, h, c)
    }

    /// Drain notifications and responses. Diagnostics move `changed`; a definition, hover or
    /// completion response lands in the matching slot for `poll` to pull.
    pub fn pump(&mut self) -> bool {
        let messages: Vec<Value> = self
            .inbox
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        let mut changed = false;
        for m in messages {
            // A server may ask us something (`workspace/configuration` after `initialized`, a
            // progress token, a capability registration). Answering keeps it from waiting on a
            // request nobody reads; defaults are enough, we have no per-section settings.
            if let (Some(id), Some(method)) = (m.get("id").cloned(), m.get("method").and_then(Value::as_str)) {
                let result = match method {
                    "workspace/configuration" => {
                        let n = m.pointer("/params/items").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                        Value::Array(vec![Value::Null; n])
                    }
                    "workspace/workspaceFolders" => json!([{"uri": self.root_uri, "name": "workspace"}]),
                    _ => Value::Null,
                };
                let _ = self.out.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
                continue;
            }
            if let Some(id) = m.get("id").and_then(Value::as_i64) {
                if let Some(kind) = self.pending.remove(&id) {
                    let result = m.get("result").cloned().unwrap_or(Value::Null);
                    match kind {
                        "definition" => {
                            self.defs.clear();
                            let items = if result.is_array() { result.as_array().cloned().unwrap_or_default() } else { vec![result] };
                            for item in items {
                                let Some(uri) = item.get("uri").and_then(Value::as_str) else { continue };
                                let line = item.pointer("/range/start/line").and_then(Value::as_u64).unwrap_or(0) as u32;
                                let col = item.pointer("/range/start/character").and_then(Value::as_u64).unwrap_or(0) as u32;
                                self.defs.push((uri.to_string(), line, col));
                                if self.defs.len() >= 8 { break; }
                            }
                        }
                        "hover" => {
                            let text = if let Some(v) = result.get("contents") {
                                if let Some(s) = v.as_str() { s.to_string() }
                                else if let Some(s) = v.get("value").and_then(Value::as_str) { s.to_string() }
                                else if let Some(a) = v.as_array() {
                                    a.iter().filter_map(|x| x.get("value").and_then(Value::as_str).or_else(|| x.as_str())).collect::<Vec<_>>().join("\n")
                                } else { String::new() }
                            } else { String::new() };
                            self.hover = if text.is_empty() { None } else { Some(text) };
                        }
                        "completion" => {
                            self.completions.clear();
                            let items = result.get("items").and_then(Value::as_array).cloned()
                                .or_else(|| result.as_array().cloned()).unwrap_or_default();
                            for item in items {
                                if let Some(label) = item.get("label").and_then(Value::as_str) {
                                    if !self.completions.iter().any(|x| x == label) {
                                        self.completions.push(label.to_string());
                                    }
                                }
                                if self.completions.len() >= 40 { break; }
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
            let Some("textDocument/publishDiagnostics") = m.get("method").and_then(Value::as_str)
            else {
                continue;
            };
            let Some(params) = m.get("params") else { continue };
            let Some(uri) = params.get("uri").and_then(Value::as_str) else { continue };
            let list = params
                .get("diagnostics")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut diags = Vec::with_capacity(list.len());
            for d in list {
                let Some(range) = d.get("range") else { continue };
                let Some(message) = d.get("message").and_then(Value::as_str) else { continue };
                diags.push(Diag {
                    line: range.pointer("/start/line").and_then(Value::as_u64).unwrap_or(0) as u32,
                    col: range.pointer("/start/character").and_then(Value::as_u64).unwrap_or(0) as u32,
                    end_line: range.pointer("/end/line").and_then(Value::as_u64).unwrap_or(0) as u32,
                    end_col: range.pointer("/end/character").and_then(Value::as_u64).unwrap_or(0) as u32,
                    severity: d.get("severity").and_then(Value::as_u64).unwrap_or(1) as u8,
                    message: message.to_string(),
                });
            }
            self.diags.insert(uri.to_string(), diags);
            changed = true;
        }
        changed
    }

    pub fn counts(&self, uri: &str) -> (usize, usize) {
        let Some(diags) = self.diags.get(uri) else { return (0, 0) };
        let errors = diags.iter().filter(|d| d.severity == 1).count();
        let warnings = diags.iter().filter(|d| d.severity == 2).count();
        (errors, warnings)
    }

}

/// `file://` URI with the two characters that actually appear in paths escaped.
pub fn uri_for(path: &std::path::Path) -> String {
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut out = String::from("file://");
    for ch in abs.to_string_lossy().chars() {
        match ch {
            ' ' => out.push_str("%20"),
            '%' => out.push_str("%25"),
            other => out.push(other),
        }
    }
    out
}


impl App {
    pub(crate) fn diag_list(&self) -> Vec<lsp::Diag> {
        let Some(doc) = self.docs.get(self.active) else { return Vec::new() };
        let Some(path) = doc.path.as_ref() else { return Vec::new() };
        let Some(client) = self.lsp_for(path) else { return Vec::new() };
        let mut list = client.diags.get(&lsp::uri_for(path)).cloned().unwrap_or_default();
        list.sort_by_key(|d| (d.line, d.col));
        list
    }
}

impl App {
    /// Move the caret onto diagnostic `idx` (wrapping) and scroll it into view.
    pub(crate) fn goto_diag(&mut self, idx: usize) -> bool {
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
}

impl App {
    pub(crate) fn problems_note(&self) -> String {
        let Some(doc) = self.docs.get(self.active) else { return String::new() };
        let Some(path) = doc.path.as_ref() else { return String::new() };
        let Some(client) = self.lsp_for(path) else { return String::new() };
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
}

/// Which `languageId` to announce for a buffer, or `None` when the running server does not
/// speak that language (pyright only does Python, clangd only C-family).
pub(crate) fn doc_language(path: &Path, text: &str) -> Option<&'static str> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("m") && looks_like_matlab(text) {
        return Some("matlab");
    }
    rune_kit::syntax::lang_for_path(&path.to_string_lossy())
}

pub(crate) fn looks_like_matlab(text: &str) -> bool {
    let head: String = text.chars().take(4096).collect();
    if head.contains("#import") || head.contains("#include") || head.contains("@interface") || head.contains("@implementation") {
        return false;
    }
    head.lines().map(str::trim_start).any(|l| {
        let w = l.split_whitespace().next().unwrap_or("");
        w == "function" || w == "classdef" || w == "end" || w.starts_with('%') || l.ends_with("...")
    })
}

pub(crate) fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

/// LSP columns count UTF-16 code units; our buffer indexes bytes. Convert one position.
pub(crate) fn pos_byte(text: &str, starts: &[usize], line: u32, col: u32) -> usize {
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

pub(crate) fn diag_spans(text: &str, diags: &[lsp::Diag]) -> Vec<Span> {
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
            pos_byte(text, &starts, d.end_line, d.end_col).max(start)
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

pub(crate) fn problems_panel(s: &App, t: &tok::Theme) -> El {
    let list = s.diag_list();
    // Highlight by where the caret actually is, not by a stored index: it survives re-analysis.
    let caret_line = {
        let d = &s.docs[s.active];
        let caret = d.edit.focus.min(d.edit.text.len());
        d.edit.text[..caret].bytes().filter(|b| *b == b'\n').count() as u32
    };
    let shown = list.len();
    let mut rows = col().w_full().gap(1.0);
    if list.is_empty() {
        rows = rows.child(
            text(s.tr("no diagnostics", "没有诊断问题")).font(type_::SECTION).color(t.text_secondary).padding(6.0),
        );
    }
    for i in 0..shown {
        let d = &list[i];
        let on = d.line == caret_line;
        let color = match d.severity {
            1 => oklch(0.62, 0.19, 25.0),
            2 => oklch(0.74, 0.15, 70.0),
            _ => t.text_secondary,
        };
        let marker = if on { "▸" } else { " " };
        let label = format!(
            "{marker} {:>4}  {}",
            d.line + 1,
            d.message.lines().next().unwrap_or("")
        );
        rows = rows.child(
            el()
                .key(format!("prob-{i}"))
                .w_full()
                .h(22.0)
                .items_center()
                .padding(6.0)
                .radius(4.0)
                .child(text(label).font(type_::SECTION).color(color))
                .on_press(move |s: &mut App| {
                    s.goto_diag(i);
                }),
        );
    }
    col()
        .key("problems")
        .w_full()
        .gap(4.0)
        .padding(8.0)
        .fill(t.card)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(
                    text(if s.zh { format!("问题  {}", list.len()) } else { format!("PROBLEMS  {}", list.len()) })
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                )
                .child(
                    text(s.tr("F8 next · Shift+F8 prev · Esc close", "F8 下一个 · Shift+F8 上一个 · Esc 关闭"))
                        .font(type_::SECTION)
                        .color(t.text_secondary),
                ),
        )
        .child(rows.grow(1.0).scroll(ScrollSpec { stick_bottom: false }))
}

pub(crate) fn byte_line_col(text: &str, byte: usize) -> (u32, u32) {
    let byte = byte.min(text.len());
    let mut line = 0u32;
    let mut start = 0usize;
    for (i, b) in text.bytes().enumerate() {
        if i >= byte { break; }
        if b == b'\n' { line += 1; start = i + 1; }
    }
    let col = text[start..byte.min(text.len())].chars().map(|c| c.len_utf16() as u32).sum();
    (line, col)
}

/// The changed middle between two buffers, as byte offsets into the old text.
pub(crate) fn text_diff(old: &str, new: &str) -> (usize, usize, String) {
    let mut prefix = 0usize;
    for (a, b) in old.bytes().zip(new.bytes()) {
        if a != b { break; }
        prefix += 1;
    }
    while prefix > 0 && (!old.is_char_boundary(prefix) || !new.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let mut suffix = 0usize;
    let max = (old.len() - prefix).min(new.len() - prefix);
    while suffix < max {
        let a = old.as_bytes()[old.len() - 1 - suffix];
        let b = new.as_bytes()[new.len() - 1 - suffix];
        if a != b { break; }
        suffix += 1;
    }
    while suffix > 0 && (!old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix)) {
        suffix -= 1;
    }
    let end = old.len() - suffix;
    (prefix, end, new[prefix..new.len() - suffix].to_string())
}

pub(crate) fn path_from_uri(uri: &str) -> PathBuf {
    let raw = uri.strip_prefix("file://").unwrap_or(uri);
    let decoded = raw.replace("%20", " ").replace("%25", "%");
    PathBuf::from(decoded)
}

impl App {
    pub(crate) fn active_position(&self) -> Option<(String, u32, u32)> {
        let d = self.docs.get(self.active)?;
        let path = d.path.as_ref()?;
        let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
        Some((lsp::uri_for(path), line, col))
    }
}

impl App {
    pub(crate) fn request_definition(&mut self) {
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.defs.clear();
            c.definition(&uri, line, col);
            self.note = "definition…".into();
        }
    }
}

impl App {
    pub(crate) fn request_hover(&mut self) {
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.hover = None;
            c.hover(&uri, line, col);
            self.note = "hover…".into();
        }
    }
}

impl App {
    pub(crate) fn request_completion(&mut self) {
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.completions.clear();
            c.completion(&uri, line, col);
        }
        self.completion_open = true;
        self.completion_idx = 0;
    }
}

impl App {
    pub(crate) fn open_location(&mut self, loc: &Loc) {
        if let Some(d) = self.docs.get(self.active) {
            let here = d.path.clone();
            if let Some(p) = here {
                // Back returns to where the caret was, not to the top of the file.
                let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
                self.nav_back.push(Loc { path: p, line, col });
            }
        }
        self.open(loc.path.clone());
        if let Some(d) = self.docs.get_mut(self.active) {
            let starts = line_starts(&d.edit.text);
            let at = pos_byte(&d.edit.text, &starts, loc.line, loc.col);
            d.edit.set_selection(at, at);
        }
    }
}

impl App {
    pub(crate) fn nav_back(&mut self) {
        let Some(prev) = self.nav_back.pop() else { return };
        if let Some(d) = self.docs.get(self.active) {
            if let Some(p) = d.path.clone() {
                let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
                self.nav_forward.push(Loc { path: p, line, col });
            }
        }
        self.open(prev.path.clone());
        if let Some(d) = self.docs.get_mut(self.active) {
            let starts = line_starts(&d.edit.text);
            let at = pos_byte(&d.edit.text, &starts, prev.line, prev.col);
            d.edit.set_selection(at, at);
        }
    }
}

impl App {
    pub(crate) fn nav_forward(&mut self) {
        let Some(next) = self.nav_forward.pop() else { return };
        if let Some(d) = self.docs.get(self.active) {
            if let Some(p) = d.path.clone() {
                let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
                self.nav_back.push(Loc { path: p, line, col });
            }
        }
        self.open(next.path.clone());
        if let Some(d) = self.docs.get_mut(self.active) {
            let starts = line_starts(&d.edit.text);
            let at = pos_byte(&d.edit.text, &starts, next.line, next.col);
            d.edit.set_selection(at, at);
        }
    }
}

pub(crate) fn lsp_overlay(s: &App, t: &tok::Theme) -> El {
    if s.completion_open {
        let mut list = col().w_full().gap(2.0);
        for (i, item) in s.completions.iter().take(10).enumerate() {
            let on = i == s.completion_idx;
            list = list.child(
                row()
                    .key(format!("completion-{i}"))
                    .w_full()
                    .h(24.0)
                    .items_center()
                    .padding(6.0)
                    .radius(4.0)
                    .fill(if on { t.control_off } else { t.card })
                    .child(text(item).font(type_::MONO_CAPTION).color(if on { t.text } else { t.text_secondary }))
                    .on_press(move |s: &mut App| s.accept_completion(i)),
            );
        }
        return col()
            .key("completion")
            .w(320.0)
            .padding(6.0)
            .gap(4.0)
            .radius(8.0)
            .fill(t.card)
            .child(text(format!("COMPLETIONS  {}", s.completions.len())).font(type_::SECTION).color(t.text_secondary))
            .child(list);
    }
    let Some(h) = s.hover.as_ref() else { return el() };
    col()
        .key("hover")
        .w(420.0)
        .padding(9.0)
        .gap(4.0)
        .radius(8.0)
        .fill(t.card)
        .child(
            row().w_full().justify_between()
                .child(text("HOVER").font(type_::SECTION).color(t.text_secondary))
                .child(el().key("hover-close").size(18.0, 18.0).center().child(text("×").font(type_::LABEL).color(t.text_secondary)).on_press(|s: &mut App| s.hover = None)),
        )
        .child(text(h.lines().take(8).collect::<Vec<_>>().join("\n")).font(type_::SECTION).color(t.text))
}

impl App {
    pub(crate) fn accept_completion(&mut self, i: usize) {
        let Some(label) = self.completions.get(i).cloned() else { return };
        let d = &mut self.docs[self.active];
        let (a, b) = d.edit.range();
        let start = a.min(d.edit.text.len());
        let end = b.min(d.edit.text.len());
        d.edit.set_selection(start, end);
        d.edit.insert(&label);
        self.completion_open = false;
        self.completions.clear();
    }
}

impl App {
    pub(crate) fn move_completion(&mut self, delta: isize) {
        if self.completions.is_empty() { return; }
        let len = self.completions.len() as isize;
        self.completion_idx = ((self.completion_idx as isize + delta).rem_euclid(len)) as usize;
    }
}
