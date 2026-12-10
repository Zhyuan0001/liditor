#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]


use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use regex::Regex;
use rune::tok::{self, type_};
use rune::{
    AppSpec, Cx, El, FileDialogOptions, FontSmoothing, Key, KeyEvent, ScrollSpec, Span, TextEdit, Tx, Waker, col, el, oklch,
    oklcha, row,
    text, text_input,
};
use rune_kit::{CodeEditor, Kit, Markdown, PaletteSeed};

/// 手动档位的循环顺序（`Ctrl+Alt+A`，`aa = 0` 是「跟随系统」）：灰度、CoreText 膨胀、RGB 子像素、关、Slug。
const SMOOTH_PICKS: [(FontSmoothing, &str); 5] = [
    (FontSmoothing::WindfoilChromium, "gray"),
    (FontSmoothing::Windfoil, "dilated"),
    (FontSmoothing::WindfoilRgb, "rgb"),
    (FontSmoothing::Off, "off"),
    (FontSmoothing::Slug, "slug"),
];
const AA_COUNT: usize = SMOOTH_PICKS.len() + 1;

/// 读一次系统偏好就缓存：X11 看 `Xft.rgba` / `Xft.hintstyle`，macOS 交给 CoreText 那档，
/// Windows 用 ClearType（系统/Chromium 那条路径）。读不到就退回灰度。
fn system_smoothing() -> (FontSmoothing, &'static str) {
    static ONCE: std::sync::OnceLock<(FontSmoothing, &'static str)> = std::sync::OnceLock::new();
    *ONCE.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            return (FontSmoothing::On, "system on");
        }
        #[cfg(target_os = "windows")]
        {
            return (FontSmoothing::ClearType, "system cleartype");
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Ok(out) = std::process::Command::new("xrdb").arg("-query").output() {
                let res = String::from_utf8_lossy(&out.stdout);
                let mut rgba = None;
                let mut hint = None;
                for line in res.lines() {
                    if let Some(v) = line.strip_prefix("Xft.rgba:") {
                        rgba = Some(v.trim().to_string());
                    }
                    if let Some(v) = line.strip_prefix("Xft.hintstyle:") {
                        hint = Some(v.trim().to_string());
                    }
                }
                if matches!(rgba.as_deref(), Some("rgb" | "bgr" | "vrgb" | "vbgr")) {
                    return (FontSmoothing::WindfoilRgb, "system rgb");
                }
                if matches!(hint.as_deref(), Some("hintslight")) {
                    return (FontSmoothing::Hinted, "system hinted");
                }
            }
        }
        (FontSmoothing::WindfoilChromium, "system gray")
    })
}

const SIDEBAR_W: f32 = 226.0;
const TAB_H: f32 = 34.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Eol {
    Lf,
    Crlf,
}

impl Eol {
    fn label(self) -> &'static str {
        match self {
            Eol::Lf => "LF",
            Eol::Crlf => "CRLF",
        }
    }

    fn next(self) -> Eol {
        match self {
            Eol::Lf => Eol::Crlf,
            Eol::Crlf => Eol::Lf,
        }
    }
}

struct Doc {
    path: Option<PathBuf>,
    name: String,
    edit: TextEdit,
    lang: Option<&'static str>,
    saved: String,
    dirty: bool,
    /// mtime the buffer was last reconciled with; `None` before the first stat.
    stamp: Option<std::time::SystemTime>,
    eol: Eol,
    bom: bool,
    /// A file that is not valid UTF-8 opens lossily and refuses to write, so a legacy encoded
    /// file cannot be silently mangled.
    read_only: bool,
    /// Disk and buffer both moved since the last reconcile: the next save would clobber.
    conflict: bool,
}

#[derive(Clone, Copy)]
enum VimRepeat {
    Line(char, usize),
    Object(char, char, char, usize),
    Char(char, usize),
    Paste,
}

#[derive(Clone, Copy, PartialEq)]
enum VimMode { Normal, Insert, Visual }

#[derive(Clone, Copy, PartialEq)]
enum FsKind { NewFile, NewDir, Rename, Delete }

struct FsPrompt {
    kind: FsKind,
    input: TextEdit,
    target: PathBuf,
}

#[derive(Clone)]
struct Loc {
    path: PathBuf,
    line: u32,
    col: u32,
}

struct Palette {
    input: TextEdit,
    index: usize,
    /// `true` 时输入过滤的是命令，不是文件。
    commands: bool,
}

struct Find {
    input: TextEdit,
    index: usize,
    matches: Vec<(usize, usize)>,
    /// `Ctrl+H` 打开时多一行替换输入；`Ctrl+F` 时为 `None`。
    replace: Option<TextEdit>,
    case: bool,
    word: bool,
    regex: bool,
}

impl Find {
    fn new(replace: bool) -> Find {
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

/// `Ctrl+Shift+P` 的命令表：名字 + 快捷键提示。
const COMMANDS: [(&str, &str); 26] = [
    ("toggle theme", "ctrl+t"),
    ("toggle word wrap", "alt+z"),
    ("zoom in", "ctrl+="),
    ("zoom out", "ctrl+-"),
    ("reset zoom", "ctrl+0"),
    ("cycle mono font", "ctrl+alt+f"),
    ("cycle antialiasing", "ctrl+alt+a"),
    ("find in file", "ctrl+f"),
    ("replace in file", "ctrl+h"),
    ("search project", "ctrl+shift+f"),
    ("problems panel", "ctrl+shift+m"),
    ("reload from disk", "ctrl+shift+r"),
    ("save", "ctrl+s"),
    ("close tab", "ctrl+w"),
    ("toggle vim mode", "ctrl+alt+v"),
    ("go to line", "ctrl+g"),
    ("save as", "ctrl+shift+s"),
    ("go to definition", "f12"),
    ("hover info", "ctrl+k"),
    ("completion", "ctrl+space"),
    ("toggle split", "ctrl+\\"),
    ("move line up", "alt+up"),
    ("move line down", "alt+down"),
    ("duplicate line", "shift+alt+down"),
    ("select next occurrence", "ctrl+d"),
    ("toggle line endings", "eol chip"),
];

/// Display names for the command palette; the English names stay the executable ids.
fn command_zh(name: &str) -> &'static str {
    match name {
        "toggle theme" => "切换主题",
        "toggle word wrap" => "切换自动换行",
        "zoom in" => "放大",
        "zoom out" => "缩小",
        "reset zoom" => "重置缩放",
        "cycle mono font" => "切换等宽字体",
        "cycle antialiasing" => "切换字体平滑",
        "find in file" => "在文件中查找",
        "replace in file" => "在文件中替换",
        "search project" => "项目搜索",
        "problems panel" => "问题面板",
        "reload from disk" => "从磁盘重载",
        "save" => "保存",
        "close tab" => "关闭标签页",
        "toggle vim mode" => "切换 Vim 模式",
        "go to line" => "转到行",
        "save as" => "另存为",
        "go to definition" => "转到定义",
        "hover info" => "悬停提示",
        "completion" => "代码补全",
        "toggle split" => "切换分屏",
        "move line up" => "上移行",
        "move line down" => "下移行",
        "duplicate line" => "复制当前行",
        "select next occurrence" => "选择下一个匹配",
        "toggle line endings" => "切换换行符",
        _ => "命令",
    }
}


/// Sans stack we hand back whenever a mono pick is applied (the picker swaps both slots,
/// so the sans slot must keep saying what it already said).
const SANS: &str = "Ubuntu, \"Noto Sans\", \"DejaVu Sans\", \"Liberation Sans\", sans-serif";

/// Monospace picks, in cycle order: label + CSS family list. Every entry names a family that is
/// installed on a stock Ubuntu/Debian box, and every list ends in `monospace`, so a machine
/// missing one degrades to the next instead of to whatever default the stack would pick.
const MONO_PICKS: [(&str, &str); 5] = [
    ("system", "ui-monospace, \"DejaVu Sans Mono\", monospace"),
    ("dejavu", "\"DejaVu Sans Mono\", monospace"),
    ("liberation", "\"Liberation Mono\", monospace"),
    ("noto", "\"Noto Sans Mono\", monospace"),
    ("lmmono", "\"Latin Modern Mono\", monospace"),
];


/// A minimal LSP client: one language server per app, JSON-RPC over stdio, diagnostics only.
///
/// It speaks the parts of the protocol a read-only gutter needs — `initialize`, `didOpen`,
/// full-text `didChange`, and `textDocument/publishDiagnostics` — and nothing else. Completion,
/// hover and go-to-definition are deliberately absent: they change how the editor is driven
/// (popups, modal navigation), and this round only proves the pipe works end to end.
mod lsp {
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
        pub name: &'static str,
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

    /// Servers we know how to start, in order. `EDITOR_LSP` wins so a user can point at a
    /// different server without rebuilding.
    fn candidates(extra: &[(String, String, Vec<String>)]) -> Vec<(&'static str, String, Vec<String>)> {
        let mut v = Vec::new();
        for (_, prog, args) in extra {
            v.push(("custom", prog.clone(), args.clone()));
        }
        if let Ok(cmd) = std::env::var("EDITOR_LSP") {
            if cmd.trim() == "off" {
                return Vec::new();
            }
            let mut parts = cmd.split_whitespace();
            if let Some(prog) = parts.next() {
                v.push(("custom", prog.to_string(), parts.map(str::to_string).collect()));
            }
        }
        v.push(("pyright", "pyright-langserver".to_string(), vec!["--stdio".to_string()]));
        let home = std::env::var("HOME").unwrap_or_default();
        if !home.is_empty() {
            v.push((
                "pyright",
                format!("{home}/lsp/node_modules/.bin/pyright-langserver"),
                vec!["--stdio".to_string()],
            ));
        }
        v.push(("clangd", "clangd".to_string(), Vec::new()));
        // MathWorks 的 matlab-language-server（npm 上没发布，只能从源码/github 装），
        // 以及社区给 Octave 用的同名入口；都没有就安静地不启动。
        v.push(("matlab", "matlab-language-server".to_string(), vec!["--stdio".to_string()]));
        if !home.is_empty() {
            v.push((
                "matlab",
                format!("{home}/lsp/node_modules/.bin/matlab-language-server"),
                vec!["--stdio".to_string()],
            ));
        }
        v
    }

    pub fn spawn(wake: rune::Waker, root_uri: String, extra: &[(String, String, Vec<String>)]) -> Option<Client> {
        for (name, prog, args) in candidates(extra) {
            let Ok(mut child) = Command::new(&prog)
                .args(&args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                continue;
            };
            let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
                continue;
            };
            let (out, rx) = channel::<Value>();
            let inbox = Arc::new(Mutex::new(Vec::<Value>::new()));
            std::thread::spawn(move || writer(stdin, rx));
            let inbox_bg = inbox.clone();
            std::thread::spawn(move || reader(stdout, inbox_bg, wake));
            return Some(Client {
                name,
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
            });
        }
        None
    }

    fn writer(mut w: impl Write, rx: Receiver<Value>) {
        for msg in rx {
            let body = msg.to_string();
            if write!(w, "Content-Length: {}\r\n\r\n{}", body.len(), body).is_err() {
                return;
            }
            let _ = w.flush();
        }
    }

    fn reader(r: impl Read, inbox: Arc<Mutex<Vec<Value>>>, wake: rune::Waker) {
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

        /// Handshake. Capabilities say "I want diagnostics and versioned pushes"; nothing else.
        pub fn initialize(&mut self) {
            let root = self.root_uri.clone();
            self.request(
                "initialize",
                json!({
                    "processId": Value::Null,
                    "clientInfo": {"name": "editor-lite", "version": "0.5"},
                    "rootUri": root,
                    "capabilities": {
                        "textDocument": {
                            "publishDiagnostics": {"relatedInformation": false, "versionSupport": true}
                        },
                        "workspace": {"configuration": false, "workspaceFolders": false}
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
                    let (start, end, replacement) = crate::text_diff(&seen, text);
                    let (sl, sc) = crate::byte_line_col(&seen, start);
                    let (el, ec) = crate::byte_line_col(&seen, end);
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
}

/// The editor's four looks. Each pairs a Kit (component palette + syntax colours) with the plain
/// token theme our own rows, tabs and status bar paint with, so nothing drifts apart.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Nocturne,
    Daylight,
    Sepia,
    Ink,
}

impl Look {
    fn next(self) -> Look {
        match self {
            Look::Nocturne => Look::Daylight,
            Look::Daylight => Look::Sepia,
            Look::Sepia => Look::Ink,
            Look::Ink => Look::Nocturne,
        }
    }

    fn dark(self) -> bool {
        matches!(self, Look::Nocturne | Look::Ink)
    }

    fn name(self) -> &'static str {
        match self {
            Look::Nocturne => "nocturne",
            Look::Daylight => "daylight",
            Look::Sepia => "sepia",
            Look::Ink => "ink",
        }
    }

    fn kit(self) -> Kit {
        match self {
            Look::Nocturne => Kit::neutral(true),
            Look::Daylight => Kit::neutral(false),
            Look::Sepia => Kit::from_palette(PaletteSeed {
                bg: oklch(0.945, 0.018, 85.0),
                fg: oklch(0.28, 0.02, 60.0),
                accent: oklch(0.55, 0.12, 45.0),
            }),
            Look::Ink => Kit::from_palette(PaletteSeed {
                bg: oklch(0.135, 0.008, 265.0),
                fg: oklch(0.94, 0.006, 265.0),
                accent: oklch(0.74, 0.13, 85.0),
            }),
        }
    }

    fn tokens(self) -> tok::Theme {
        let mut t = tok::theme(self.dark());
        match self {
            Look::Nocturne | Look::Daylight => t,
            Look::Sepia => {
                t.bg = oklch(0.945, 0.018, 85.0);
                t.card = oklch(0.975, 0.012, 85.0);
                t.text = oklch(0.28, 0.02, 60.0);
                t.text_secondary = oklch(0.5, 0.02, 62.0);
                t.separator = oklcha(0.28, 0.02, 60.0, 0.14);
                t.control_off = oklcha(0.28, 0.02, 60.0, 0.1);
                t
            }
            Look::Ink => {
                t.bg = oklch(0.135, 0.008, 265.0);
                t.card = oklch(0.175, 0.008, 265.0);
                t.text = oklch(0.94, 0.006, 265.0);
                t.text_secondary = oklch(0.66, 0.008, 265.0);
                t.separator = oklcha(1.0, 0.0, 0.0, 0.06);
                t.control_off = oklcha(1.0, 0.0, 0.0, 0.09);
                t
            }
        }
    }
}

#[derive(Clone)]
struct Hit {
    path: PathBuf,
    line: usize,
    col: usize,
    len: usize,
    text: String,
}

struct Search {
    input: TextEdit,
    index: usize,
    hits: Vec<Hit>,
    case: bool,
    word: bool,
    regex: bool,
}

impl Search {
    fn new() -> Search {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        Search { input, index: 0, hits: Vec::new(), case: false, word: false, regex: false }
    }
}

struct App {
    root: PathBuf,
    files: Vec<PathBuf>,
    docs: Vec<Doc>,
    active: usize,
    /// Which top menu is open; only one at a time.
    menu: Option<Menu>,
    settings_open: bool,
    help_open: bool,
    preview: bool,
    palette: Option<Palette>,
    find: Option<Find>,
    search: Option<Search>,
    /// A dirty tab whose close was armed by the first `Ctrl+W`.
    close_armed: Option<usize>,
    look: Look,
    /// Interface language: false = English, true = Simplified Chinese.
    zh: bool,
    zoom: f32,
    mono: usize,
    wrap: bool,
    aa: usize,
    aa_dirty: bool,
    pending_command: Option<String>,
    vim: bool,
    vim_mode: VimMode,
    vim_count: usize,
    vim_pending: Option<char>,
    vim_op: Option<(char, usize)>,
    vim_obj_prefix: Option<char>,
    vim_repeat: Option<VimRepeat>,
    vim_yank: String,
    vim_yank_line: bool,
    vim_anchor: Option<usize>,
    goto: Option<TextEdit>,
    ex: Option<TextEdit>,
    vim_search: Option<String>,
    lsp: Option<lsp::Client>,
    problems_open: bool,
    /// Where F8 last landed; `None` before the first hop.
    problem_at: Option<usize>,
    /// Seconds of the last disk reconcile / session write, so both stay off the frame path.
    last_watch: f64,
    last_fingerprint: String,
    note: String,
    save_as: Option<TextEdit>,
    tree_expanded: HashSet<PathBuf>,
    tree_sel: Option<PathBuf>,
    fs_prompt: Option<FsPrompt>,
    lsp_events: Vec<(String, serde_json::Value)>,
    hover: Option<String>,
    completions: Vec<String>,
    completion_idx: usize,
    completion_open: bool,
    nav_back: Vec<Loc>,
    nav_forward: Vec<Loc>,
    preview_text: String,
    preview_blocks: Vec<String>,
    preview_doc: usize,
    preview_section: usize,
    preview_at: f64,
    preview_dirty: bool,
    config: Config,
    split: Option<usize>,
}

/// 侧栏收哪些文件：凡 Highlighter 认识的语言都收，另加几个纯文本扩展名；
/// `.m` 要先读个头几 KB 判断是 MATLAB 还是 Objective-C。
fn is_text_file(p: &Path) -> bool {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("m") {
        // MATLAB 与 Objective-C 都会用 .m：能按 UTF-8 读出来就收进侧栏，语言再按内容认。
        let small = std::fs::metadata(p).map(|m| m.len() < 2 << 20).unwrap_or(false);
        return small && std::fs::read_to_string(p).is_ok();
    }
    if ext.eq_ignore_ascii_case("mat") {
        return false; // MAT 是二进制数据文件，不是源码
    }
    if matches!(ext, "txt" | "lock" | "mermaid" | "csv" | "log" | "env") {
        return true;
    }
    rune_kit::syntax::lang_for_path(&p.to_string_lossy()).is_some()
}

fn scan(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if depth == 0 || out.len() >= 600 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if out.len() >= 600 {
            return;
        }
        if p.is_dir() {
            let hidden = p
                .file_name()
                .map(|n| n.to_string_lossy().starts_with('.') || n == "target" || n == "node_modules" || n == ".git")
                .unwrap_or(true);
            if !hidden {
                scan(&p, depth - 1, out);
            }
        } else if is_text_file(&p) {
            out.push(p);
        }
    }
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

fn pretty(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

impl App {
    /// Pick an English or Chinese label for the current interface language.
    fn tr<'a>(&self, en: &'a str, zh: &'a str) -> &'a str {
        if self.zh { zh } else { en }
    }

    /// Replace the buffer with what is on disk, keeping the caret where it was (clamped).
    fn reload_from_disk(&mut self, i: usize) -> bool {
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
            f.push_str(&format!(":{}:{}:{}:{},", d.edit.focus, d.dirty, d.edit.text.len(), d.name));
        }
        f
    }

    fn save_session(&self) {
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

    fn save(&mut self) {
        let Some(doc) = self.docs.get(self.active) else { return };
        let Some(path) = doc.path.clone() else {
            let mut input = TextEdit::new(self.root.join("untitled.md").to_string_lossy().to_string());
            input.set_single_line(true);
            self.save_as = Some(input);
            return;
        };
        self.save_path(path);
    }

    /// Write the active buffer to `path`, honouring the document's EOL and BOM, then adopt the
    /// path and name so Save As turns an untitled buffer into a real file.
    fn save_path(&mut self, path: PathBuf) {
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
        let doc = self.docs.remove(i);
        if let Some(path) = doc.path {
            let backup = backup_path(&path, None);
            let _ = std::fs::remove_file(backup);
        }
        if self.active >= self.docs.len() {
            self.active = self.docs.len() - 1;
        }
    }

    fn new_doc(&mut self) {
        self.new_doc_with(String::new(), None);
    }

    fn new_doc_with(&mut self, text: String, recovered_name: Option<String>) {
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
        self.vim_repeat = Some(VimRepeat::Paste);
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

    fn cycle_aa(&mut self) {
        self.aa = (self.aa + 1) % AA_COUNT;
        self.aa_dirty = true;
        let (_, label) = self.current_smoothing();
        self.note = format!("font smoothing: {}", if self.aa == 0 { format!("auto ({label})") } else { label.to_string() });
    }

    fn palette_ranked(&self) -> Vec<(PathBuf, Vec<usize>, i64)> {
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

    fn palette_hits(&self) -> Vec<PathBuf> {
        self.palette_ranked().into_iter().map(|(p, _, _)| p).collect()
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
        if f.input.text.is_empty() { return; }
        f.matches = find_all(&text, &f.input.text, f.case, f.word, f.regex);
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
        lsp: None,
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
    app.restore_session();
    app.preview_text = app.docs.get(app.active).map(|d| d.edit.text.clone()).unwrap_or_default();
    app.preview_blocks = markdown_sections(&app.preview_text).into_iter().map(|(_, c)| c).collect();
    app.preview_doc = app.active;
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

fn setup(s: &mut App, wake: Waker) {
    let root_uri = lsp::uri_for(&s.root);
    let extra: Vec<(String, String, Vec<String>)> = s.config.lsp.clone();
    if let Some(mut client) = lsp::spawn(wake, root_uri, &extra) {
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
    if s.preview_doc != s.active {
        s.preview_text = s.docs.get(s.active).map(|d| d.edit.text.clone()).unwrap_or_default();
        s.preview_blocks = markdown_sections(&s.preview_text).into_iter().map(|(_, c)| c).collect();
        s.preview_doc = s.active;
        s.preview_section = 0;
        s.preview_dirty = false;
    }
    if s.preview_dirty && t - s.preview_at > 0.18 {
        if let Some(d) = s.docs.get(s.active) {
            s.preview_text = d.edit.text.clone();
            s.preview_blocks = markdown_sections(&s.preview_text).into_iter().map(|(_, c)| c).collect();
            s.preview_doc = s.active;
        }
        s.preview_dirty = false;
        s.preview_at = t;
        changed = true;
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
    let (defs, hover, comps) = {
        let Some(client) = s.lsp.as_mut() else { return changed };
        changed |= client.pump();
        if let Some((path, lang, text)) = &target {
            if let Some(id) = lang_id(client.name, lang) {
                client.sync(&lsp::uri_for(path), id, text);
            }
        }
        let defs = std::mem::take(&mut client.defs);
        let hover = client.hover.take();
        let comps = if client.completions.is_empty() {
            Vec::new()
        } else {
            std::mem::take(&mut client.completions)
        };
        (defs, hover, comps)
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
        .child(text("×").font(type_::LABEL).color(t.text_secondary))
        .on_press(move |s: &mut App| s.close(i));
    row()
        .key(format!("tab-{i}"))
        .role("tab")
        .label(&d.name)
        .h(TAB_H)
        .items_center()
        .gap(6.0)
        .padding(8.0)
        .radius(6.0)
        .fill(if on { t.card } else { t.bg })
        .child(dot)
        .child(text(&d.name).font(if on { type_::BODY } else { type_::LABEL }).color(if on { t.text } else { t.text_secondary }))
        .child(close)
        .on_press(move |s: &mut App| s.active = i)
}

fn sidebar(s: &App, t: &tok::Theme) -> El {
    let sel = s.tree_sel.clone();
    let root = s.root.clone();
    let tree = tree_dir(s, &root, t, 0);
    let new_target = sel.clone().filter(|p| p.is_dir()).unwrap_or_else(|| {
        sel.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| s.root.clone())
    });
    let target_file = new_target.clone();
    let target_dir = new_target;
    let rename_target = sel.clone().unwrap_or_else(|| s.root.clone());
    let delete_target = sel.clone().unwrap_or_else(|| s.root.clone());
    let toolbar = row()
        .w_full()
        .h(28.0)
        .gap(2.0)
        .padding(4.0)
        .child(tree_button("tree-new-file", "+f", t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::NewFile, target_file.clone(), "untitled.md", tx);
        }))
        .child(tree_button("tree-new-dir", "+d", t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::NewDir, target_dir.clone(), "new-folder", tx);
        }))
        .child(tree_button("tree-rename", "rename", t, move |s: &mut App, tx: &mut Tx| {
            let name = name_of(&rename_target);
            s.open_fs_prompt(FsKind::Rename, rename_target.clone(), &name, tx);
        }))
        .child(tree_button("tree-delete", "del", t, move |s: &mut App, tx: &mut Tx| {
            s.open_fs_prompt(FsKind::Delete, delete_target.clone(), "", tx);
        }));
    col()
        .w(SIDEBAR_W)
        .h_full()
        .fill(t.card)
        .child(
            row()
                .w_full()
                .h(30.0)
                .items_center()
                .justify_between()
                .padding(10.0)
                .child(
                    row()
                        .items_center()
                        .gap(6.0)
                        .child(text(s.tr("FILES", "文件")).font(type_::SECTION).color(t.text_secondary))
                        .child(
                            text(s.root.file_name().and_then(|n| n.to_str()).unwrap_or(""))
                                .font(type_::SECTION)
                                .color(oklcha(0.6, 0.0, 0.0, 0.55)),
                        ),
                )
                .child(text(format!("{}", s.files.len())).font(type_::SECTION).color(oklcha(0.6, 0.0, 0.0, 0.6))),
        )
        .child(toolbar)
        .child(tree.grow(1.0).scroll(ScrollSpec { stick_bottom: false }))
}

fn problems_panel(s: &App, t: &tok::Theme) -> El {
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

fn find_bar(s: &App, t: &tok::Theme) -> El {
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


fn editor_doc(s: &App, idx: usize, k: &Kit, t: &tok::Theme, height: f32, width: Option<f32>, split: bool) -> El {
    let d = &s.docs[idx];
    let diags: &[lsp::Diag] = d
        .path
        .as_ref()
        .and_then(|p| s.lsp.as_ref().map(|c| (p, c)))
        .and_then(|(p, c)| c.diags.get(&lsp::uri_for(p)))
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    let mut e = CodeEditor::new(&d.edit)
        .label(&d.name)
        .language_opt(d.lang.map(str::to_string))
        .line_numbers(true)
        .highlight_active_line(true)
        .highlight_matching_brackets(true)
        .auto_indent(true)
        .auto_close_pairs(true)
        .plain()
        .scroll_bar(true)
        .wrap(s.wrap)
        .height(height)
        .spans({
            let mut spans = diag_spans(&d.edit.text, diags);
            spans.extend(vim_cursor_spans(s, &d.edit.text, t));
            spans
        })
        .on_key(vim_editor_key)
        .on_edit(|s: &mut App| {
            let i = s.active;
            let changed = s.docs[i].edit.text != s.docs[i].saved;
            s.docs[i].dirty = changed;
            s.note.clear();
            &mut s.docs[i].edit
        })
        .build(k)
        .key("editor");
    if let Some(w) = width {
        e = e.w(w);
    } else {
        e = e.w_full();
    }
    e.fill(t.bg)
}

fn goto_view(s: &App, t: &tok::Theme) -> El {
    let input = s.goto.as_ref().unwrap();
    col()
        .grow(1.0)
        .h_full()
        .fill(t.bg)
        .padding(60.0)
        .items_center()
        .child(
            col()
                .w(360.0)
                .gap(8.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
                .child(text("go to line").font(type_::SECTION).color(t.text_secondary))
                .child(
                    text_input(input, type_::BODY)
                        .key("goto-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder("line number", t.text_secondary)
                        .on_edit(|s: &mut App| s.goto.as_mut().unwrap())
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let n: usize = s.goto.as_ref().map(|g| g.text.trim().parse().unwrap_or(1)).unwrap_or(1);
                                let line = n.saturating_sub(1).min(s.vim_lines().saturating_sub(1));
                                let p = s.vim_line_start(line);
                                let d = &mut s.docs[s.active];
                                d.edit.set_selection(p, p);
                                s.goto = None;
                                tx.focus("editor", false);
                                true
                            }
                            Key::Escape => {
                                s.goto = None;
                                tx.focus("editor", false);
                                true
                            }
                            _ => false,
                        }),
                ),
        )
}

fn ex_view(s: &App, t: &tok::Theme) -> El {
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

fn palette_view(s: &App, t: &tok::Theme) -> El {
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
    let mut list = col().w_full().gap(1.0);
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
                .child(text(label).font(type_::LABEL).color(if on { t.text } else { t.text_secondary }))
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
        .fill(t.bg)
        .padding(60.0)
        .items_center()
        .child(
            col()
                .w(560.0)
                .gap(10.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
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
                .child(list),
        )
    }

fn search_view(s: &App, t: &tok::Theme) -> El {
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

fn vim_editor_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.vim { return false; }
    if s.vim_mode == VimMode::Insert && !matches!(e.key, Key::Escape) { return false; }
    s.vim_cmd(e, tx)
}

fn status_text(s: &App, line: usize, column: usize, selected: usize) -> String {
    let mut out = String::new();
    if s.vim { out.push_str(&format!("{}  ", s.vim_label())); }
    let pos = if s.zh {
        format!("行 {line}，列 {column}")
    } else {
        format!("Ln {line}, Col {column}")
    };
    out.push_str(&format!(
        "{pos}{}    {}    {} {}    {}{}    {}    {}    aa {}    {}",
        if selected > 0 { if s.zh { format!("    已选 {selected}") } else { format!("    sel {selected}") } } else { String::new() },
        s.docs[s.active].lang.unwrap_or(if s.zh { "纯文本" } else { "plain" }),
        s.docs[s.active].edit.text.lines().count(),
        if s.zh { "行" } else { "lines" },
        if s.docs[s.active].dirty { s.tr("modified", "已修改") } else { s.tr("saved", "已保存") },
        if s.wrap { s.tr("  wrap", "  换行") } else { "" },
        s.look.name(),
        MONO_PICKS[s.mono].0,
        if s.aa == 0 { format!("auto ({})", s.current_smoothing().1) } else { s.current_smoothing().1.to_string() },
        s.problems_note()
    ));
    out
}

fn view(s: &App, cx: &mut Cx<App>) -> El {
    cx.zoom(s.zoom);
    let t = s.look.tokens();
    let k = s.look.kit();
    let window = cx.window_size();
    let view_h = window.1 / s.zoom;
    let (line, column) = s.caret();
    let selected = s.docs[s.active].edit.selected().chars().count();

    let top = row()
        .w_full()
        .h(40.0)
        .items_center()
        .justify_between()
        .padding(12.0)
        .fill(t.card)
        .child(
            row()
                .items_center()
                .gap(3.0)
                .child(text("editor-lite").font(type_::TITLE).color(t.text).padding(6.0))
                .child(top_menu_button("file", s.tr("File", "文件"), Menu::File, s.menu == Some(Menu::File), &t))
                .child(top_menu_button("edit", s.tr("Edit", "编辑"), Menu::Edit, s.menu == Some(Menu::Edit), &t))
                .child(top_menu_button("view", s.tr("View", "视图"), Menu::View, s.menu == Some(Menu::View), &t))
                .child(top_menu_button("help", s.tr("Help", "帮助"), Menu::Help, s.menu == Some(Menu::Help), &t)),
        )
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(
                    el()
                        .key("toggle-preview")
                        .role("button")
                        .label("Preview")
                        .h(24.0)
                        .padding(9.0)
                        .radius(6.0)
                        .fill(if s.preview { tok::accent(0, true) } else { t.control_off })
                        .center()
                        .child(text(s.tr(if cfg!(target_os = "macos") { "⌘E preview" } else { "Ctrl+E preview" }, "Ctrl+E 预览")).font(type_::SECTION).color(if s.preview { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| s.preview = !s.preview),
                )
                .child(
                    el()
                        .key("settings-toggle")
                        .role("button")
                        .label("Settings")
                        .h(24.0)
                        .padding(9.0)
                        .radius(6.0)
                        .fill(if s.settings_open { tok::accent(0, true) } else { t.control_off })
                        .center()
                        .child(text(s.tr("Settings", "设置")).font(type_::SECTION).color(if s.settings_open { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.settings_open = !s.settings_open;
                            s.menu = None;
                            s.help_open = false;
                        }),
                ),
        );

    let mut tabs = row().w_full().h(TAB_H).items_center().gap(2.0).padding(6.0).fill(t.bg);
    for i in 0..s.docs.len() {
        tabs = tabs.child(tab(s, i, &t));
    }
    tabs = tabs.child(
        el()
            .key("new-tab")
            .size(24.0, 24.0)
            .radius(5.0)
            .center()
            .child(text("+").font(type_::LABEL).color(t.text_secondary))
            .on_press(|s: &mut App| s.new_doc()),
    );

    let status = row()
        .w_full()
        .h(24.0)
        .items_center()
        .justify_between()
        .padding(12.0)
        .fill(t.card)
        .child(
            row().items_center().gap(8.0)
                .child(text(status_text(s, line, column, selected)).font(type_::SECTION).color(t.text_secondary))
                .child(status_chip("eol", s.docs[s.active].eol.label(), &t, |s: &mut App| {
                    let d = &mut s.docs[s.active];
                    d.eol = d.eol.next();
                    d.dirty = true;
                    s.note = if s.zh { format!("换行符：{}", d.eol.label()) } else { format!("line endings: {}", d.eol.label()) };
                }))
                .child(status_chip("bom", if s.docs[s.active].bom { "BOM" } else if s.zh { "无 BOM" } else { "no BOM" }, &t, |s: &mut App| {
                    let d = &mut s.docs[s.active];
                    d.bom = !d.bom;
                    d.dirty = true;
                    s.note = if s.zh { format!("BOM：{}", if d.bom { "开" } else { "关" }) } else { format!("BOM: {}", if d.bom { "on" } else { "off" }) };
                }))
                .child(if s.docs[s.active].read_only {
                    status_chip("readonly", s.tr("read-only", "只读"), &t, |s: &mut App| s.note = if s.zh { "文件不是有效 UTF-8".into() } else { "file is not valid UTF-8".into() })
                } else { el() }),
        )
        .child(
            row().items_center().gap(8.0)
                .child(if s.docs[s.active].conflict {
                    row().gap(4.0)
                        .child(status_chip("reload-disk", s.tr("disk changed: reload", "磁盘已变：重载"), &t, |s: &mut App| s.reload_force()))
                        .child(status_chip("overwrite-disk", s.tr("overwrite", "覆盖"), &t, |s: &mut App| s.overwrite_conflict()))
                } else { el() })
                .child(text(if s.note.is_empty() { String::new() } else { s.note.clone() })
                    .font(type_::SECTION)
                    .color(oklcha(0.72, 0.02, 265.0, 1.0))),
        );

    let body = if s.help_open {
        help_panel(s, &t)
    } else if s.goto.is_some() {
        goto_view(s, &t)
    } else if s.ex.is_some() {
        ex_view(s, &t)
    } else if s.save_as.is_some() {
        save_as_view(s, &t)
    } else if s.fs_prompt.is_some() {
        fs_prompt_view(s, &t)
    } else if s.palette.is_some() {
        palette_view(s, &t)
    } else if s.search.is_some() {
        search_view(s, &t)
    } else {
        let problems_h = if s.problems_open { 220.0 } else { 0.0 };
        let chrome = 40.0 + 34.0 + 24.0 + if s.menu.is_some() { 38.0 } else { 0.0 } + if s.find.as_ref().map(|f| f.replace.is_some()).unwrap_or(false) { 76.0 } else if s.find.is_some() { 38.0 } else { 0.0 } + problems_h;
        let pane_h = (view_h - chrome - 6.0).max(180.0);
        let blank_new = s.docs.get(s.active).map(|d| d.path.is_none() && d.edit.text.is_empty()).unwrap_or(false);
        let main = if s.preview {
            let d = &s.docs[s.active];
            row()
                .w_full()
                .grow(1.0)
                .child(col().grow(1.7).shrink().h_full().child(editor_doc(s, s.active, &k, &t, pane_h, None, false)))
                .child(preview_pane(s, &k, &t, pane_h))
        } else if let Some(second) = s.split.filter(|i| *i < s.docs.len()) {
            row().w_full().grow(1.0).gap(1.0)
                .child(col().grow(1.0).shrink().h_full().child(editor_doc(s, s.active, &k, &t, pane_h, None, false)))
                .child(col().grow(1.0).shrink().h_full().child(editor_doc(s, second, &k, &t, pane_h, None, true)))
        } else {
            row().w_full().grow(1.0).child(
                if blank_new {
                    welcome(s, &t, pane_h)
                } else {
                    editor_doc(s, s.active, &k, &t, pane_h, None, false)
                },
            )
        };
        row()
            .w_full()
            .grow(1.0)
            .h_full()
            .child(sidebar(s, &t))
            .child(
                col()
                    .grow(1.0)
                    .h_full()
                    .fill(t.bg)
                    .child(find_bar(s, &t))
                    .child(main)
                    .child(lsp_overlay(s, &t))
                    .child(if s.problems_open { problems_panel(s, &t) } else { col().w_full().h(0.0) }),
            )
            .child(if s.settings_open { settings_panel(s, &t) } else { col().w(0.0) })
    };

    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(top)
        .child(if s.menu.is_some() { menu_strip(s, &t) } else { col().h(0.0) })
        .child(tabs)
        .child(body)
        .child(status)
}

// ---------------------------------------------------------------- keys

fn key_matches(e: &KeyEvent, combo: &str) -> bool {
    let mut want = combo.split('+').map(|p| p.trim().to_ascii_lowercase()).collect::<Vec<_>>();
    let key = want.pop().unwrap_or_default();
    let ctrl = want.iter().any(|m| m == "ctrl");
    let shift = want.iter().any(|m| m == "shift");
    let alt = want.iter().any(|m| m == "alt");
    let name = match &e.key {
        Key::Text(t) => t.to_ascii_lowercase(),
        Key::Escape => "esc".into(),
        Key::Enter => "enter".into(),
        Key::Tab => "tab".into(),
        Key::Backspace => "backspace".into(),
        Key::Delete => "delete".into(),
        Key::Up => "up".into(),
        Key::Down => "down".into(),
        Key::Left => "left".into(),
        Key::Right => "right".into(),
        _ => return false,
    };
    let named = match name.as_str() {
        "esc" => key == "escape" || key == "esc",
        "enter" => key == "enter" || key == "return",
        _ => key == name,
    };
    named && e.mods.ctrl == ctrl && e.mods.shift == shift && e.mods.alt == alt
}

fn on_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    let mut custom = None;
    for (combo, action) in &s.config.keys {
        if key_matches(e, combo) { custom = Some(action.clone()); break; }
    }
    if let Some(action) = custom {
        s.run_command(&action, tx);
        return true;
    }
    if matches!(e.key, Key::Tab) && !e.mods.ctrl && !e.mods.alt && s.completion_open == false
        && s.find.is_none() && s.search.is_none() && s.palette.is_none() && s.goto.is_none()
        && s.save_as.is_none() && s.fs_prompt.is_none() && (!s.vim || s.vim_mode == VimMode::Insert) {
        let width = s.config.tab_width.max(1);
        let col = s.docs[s.active].edit.text[..s.docs[s.active].edit.focus.min(s.docs[s.active].edit.text.len())]
            .rsplit('\n').next().unwrap_or("").chars().count();
        if e.mods.shift {
            let d = &mut s.docs[s.active];
            let start = d.edit.text[..d.edit.focus].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let mut n = 0;
            while n < width && d.edit.text[start + n..].starts_with(' ') { n += 1; }
            if n > 0 { d.edit.set_selection(start, start + n); d.edit.insert(""); d.dirty = true; }
        } else {
            let spaces = width - col % width;
            let d = &mut s.docs[s.active];
            d.edit.insert(&" ".repeat(spaces));
            d.dirty = d.edit.text != d.saved;
        }
        return true;
    }
    let typed_v = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("v"));
    if (e.is_command('v') || typed_v) && e.mods.alt {
        s.vim = !s.vim;
        s.vim_mode = if s.vim { VimMode::Normal } else { VimMode::Insert };
        s.vim_count = 0;
        s.vim_pending = None;
        s.note = format!("vim mode {}", if s.vim { "on" } else { "off" });
        return true;
    }
    let typed_g = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("g"));
    if (e.is_command('g') || typed_g) && !e.mods.shift && !e.mods.alt {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        s.goto = Some(input);
        tx.focus("goto-input", false);
        return true;
    }
    if (e.mods.cmd || e.mods.ctrl || e.mods.logo) && e.mods.alt {
        let aa = e.is_command('a') || matches!(&e.key, Key::Text(t) if t.eq_ignore_ascii_case("a"));
        if aa {
            s.cycle_aa();
            return true;
        }
        let hit = e.is_command('f')
            || matches!(&e.key, Key::Text(t) if t.eq_ignore_ascii_case("f"));
        if hit {
            s.mono = (s.mono + 1) % MONO_PICKS.len();
            tx.set_font_families(SANS, MONO_PICKS[s.mono].1);
            return true;
        }
    }
    if let Key::Function(8) = e.key {
        let list = s.diag_list();
        if !list.is_empty() {
            let next = match (s.problem_at, e.mods.shift) {
                (None, false) => 0,
                (None, true) => list.len() - 1,
                (Some(cur), false) => (cur + 1) % list.len(),
                (Some(cur), true) => (cur + list.len() - 1) % list.len(),
            };
            s.goto_diag(next);
            tx.focus("editor", false);
        }
        return true;
    }
    if s.vim && s.vim_cmd(e, tx) {
        return true;
    }
    let typed_m = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("m"));
    if (e.is_command('m') || typed_m) && e.mods.shift {
        s.problems_open = !s.problems_open;
        s.problem_at = None;
        return true;
    }
    if e.is_command('r') && e.mods.shift {
        let i = s.active;
        if s.docs.get(i).map(|d| d.dirty).unwrap_or(false) {
            s.note = "unsaved changes; not reloading".into();
        } else {
            s.reload_from_disk(i);
        }
        return true;
    }
    if e.is_command('h') {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        let mut repl = TextEdit::new(String::new());
        repl.set_single_line(true);
        s.find = Some(Find::new(true));
        tx.focus("find-input", false);
        return true;
    }
    if e.is_command('p') {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        s.palette = Some(Palette { input, index: 0, commands: e.mods.shift });
        tx.focus("palette-input", false);
        return true;
    }
    let typed_f = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("f"));
    if (e.is_command('f') || typed_f) && !e.mods.alt {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        if e.mods.shift {
            s.search = Some(Search::new());
            tx.focus("search-input", false);
        } else {
            s.find = Some(Find::new(false));
            tx.focus("find-input", false);
        }
        return true;
    }
    if e.is_command('o') {
        if e.mods.shift {
            pick_folder(s, tx);
        } else {
            pick_file(s, tx);
        }
        return true;
    }
    if let Key::Function(1) = e.key {
        s.help_open = !s.help_open;
        return true;
    }
    if s.completion_open {
        match e.key {
            Key::Enter | Key::Tab => { s.accept_completion(s.completion_idx); return true; }
            Key::Up => { s.move_completion(-1); return true; }
            Key::Down => { s.move_completion(1); return true; }
            Key::Escape => { s.completion_open = false; s.completions.clear(); return true; }
            _ => {}
        }
    }
    if let Key::Escape = e.key {
        if s.hover.is_some() { s.hover = None; return true; }
    }
    if e.is_command('s') && e.mods.shift {
        open_save_as(s, tx);
        return true;
    }
    if let Key::Function(12) = e.key {
        s.request_definition();
        return true;
    }
    if e.is_command('k') && !e.mods.shift {
        s.request_hover();
        return true;
    }
    if e.is_command(' ') {
        s.request_completion();
        return true;
    }
    if e.is_command('v') && e.mods.shift && !e.mods.alt {
        tx.read_clipboard(|s: &mut App, content, _tx| {
            let text = content.text().to_string();
            if !text.is_empty() {
                let d = &mut s.docs[s.active];
                let (a, b) = d.edit.range();
                d.edit.set_selection(a.min(b), a.max(b));
                d.edit.insert(&text);
                d.dirty = d.edit.text != d.saved;
                s.note = "pasted from clipboard".into();
            }
        });
        return true;
    }
    if e.mods.alt && !e.mods.shift {
        if let Key::Left = e.key { s.nav_back(); return true; }
        if let Key::Right = e.key { s.nav_forward(); return true; }
        if let Key::Up = e.key { s.move_current_line(-1); return true; }
        if let Key::Down = e.key { s.move_current_line(1); return true; }
    }
    if e.mods.alt && e.mods.shift {
        if let Key::Down = e.key { s.duplicate_current_line(); return true; }
    }
    if e.is_command('d') && !e.mods.shift {
        s.select_next_occurrence();
        return true;
    }
    if e.is_command('\\') {
        s.toggle_split();
        return true;
    }
    if e.is_command('s') {
        s.save();
        return true;
    }
    if e.is_command('e') {
        s.preview = !s.preview;
        return true;
    }
    if e.is_command('t') {
        s.look = s.look.next();
        return true;
    }
    if e.is_command('=') || e.is_command('+') {
        s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0);
        return true;
    }
    if e.is_command('-') {
        s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0);
        return true;
    }
    if e.is_command('0') {
        s.zoom = 1.0;
        return true;
    }
    if e.mods.alt {
        if let Key::Text(t) = &e.key {
            if t.eq_ignore_ascii_case("z") {
                s.wrap = !s.wrap;
                return true;
            }
        }
    }
    if e.is_command('w') {
        let i = s.active;
        s.close(i);
        return true;
    }
    if e.is_command('n') {
        s.new_doc();
        return true;
    }
    false
}

fn main() {
    rune::run(AppSpec::<App> {
        scenes: &[],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("editor-lite", (1180.0, 900.0), init, view)
    });
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    File,
    Edit,
    View,
    Help,
}

fn top_menu_button(id: &str, label: &str, which: Menu, open: bool, t: &tok::Theme) -> El {
    el()
        .key(format!("menu-{id}"))
        .role("button")
        .label(label)
        .h(26.0)
        .padding(9.0)
        .radius(5.0)
        .center()
        .fill(if open { t.card } else { t.bg })
        .child(text(label).font(type_::LABEL).color(if open { t.text } else { t.text_secondary }))
        .on_press(move |s: &mut App| {
            s.menu = if s.menu == Some(which) { None } else { Some(which) };
            s.settings_open = false;
        })
}

fn slug(label: &str) -> String {
    label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn menu_action(id: &str, label: &str, f: fn(&mut App), t: &tok::Theme) -> El {
    el()
        .key(format!("act-{id}"))
        .role("button")
        .label(label)
        .h(26.0)
        .padding(9.0)
        .radius(5.0)
        .center()
        .fill(t.control_off)
        .child(text(label).font(type_::SECTION).color(t.text))
        .on_press(move |s: &mut App| {
            s.menu = None;
            f(s);
        })
}

fn menu_action_tx(id: &str, label: &str, f: fn(&mut App, &mut Tx), t: &tok::Theme) -> El {
    el()
        .key(format!("act-{id}"))
        .role("button")
        .label(label)
        .h(26.0)
        .padding(9.0)
        .radius(5.0)
        .center()
        .fill(t.control_off)
        .child(text(label).font(type_::SECTION).color(t.text))
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            s.menu = None;
            f(s, tx);
        })
}

fn menu_strip(s: &App, t: &tok::Theme) -> El {
    let mut bar = row().w_full().h(38.0).items_center().gap(4.0).padding(8.0).fill(t.card);
    match s.menu {
        Some(Menu::File) => {
            bar = bar
                .child(menu_action("new", s.tr("New", "新建"), act_new, t))
                .child(menu_action_tx("open-file", s.tr("Open file…", "打开文件…"), pick_file, t))
                .child(menu_action_tx("open-folder", s.tr("Open folder…", "打开文件夹…"), pick_folder, t))
                .child(menu_action("save", s.tr("Save", "保存"), act_save, t))
                .child(menu_action_tx("reload", s.tr("Reload from disk", "从磁盘重载"), act_reload, t))
                .child(menu_action_tx("save-as", s.tr("Save as…", "另存为…"), open_save_as, t))
                .child(menu_action("close-tab", s.tr("Close tab", "关闭标签页"), act_close_tab, t));
        }
        Some(Menu::Edit) => {
            bar = bar
                .child(menu_action_tx("find", s.tr("Find", "查找"), act_find, t))
                .child(menu_action_tx("replace", s.tr("Replace", "替换"), act_replace, t))
                .child(menu_action_tx("project-search", s.tr("Project search", "项目搜索"), act_project_search, t))
                .child(menu_action_tx("palette", s.tr("Command palette", "命令面板"), act_palette, t))
                .child(menu_action_tx("goto", s.tr("Go to line", "转到行"), act_goto, t))
                .child(menu_action("definition", s.tr("Go to definition", "转到定义"), act_definition, t))
                .child(menu_action("hover", s.tr("Hover", "悬停提示"), act_hover, t))
                .child(menu_action("complete", s.tr("Complete", "补全"), act_completion, t));
        }
        Some(Menu::View) => {
            bar = bar
                .child(menu_action("preview", s.tr(if s.preview { "Preview off" } else { "Preview on" }, if s.preview { "关闭预览" } else { "开启预览" }), act_preview, t))
                .child(menu_action("theme", s.tr("Next theme", "下一主题"), act_theme, t))
                .child(menu_action("zoom-out", s.tr("Zoom −", "缩小"), act_zoom_out, t))
                .child(menu_action("zoom-in", s.tr("Zoom +", "放大"), act_zoom_in, t))
                .child(menu_action("zoom-reset", "100%", act_zoom_reset, t))
                .child(menu_action("wrap", s.tr(if s.wrap { "Wrap off" } else { "Wrap on" }, if s.wrap { "关闭换行" } else { "开启换行" }), act_wrap, t))
                .child(menu_action("vim", s.tr(if s.vim { "Vim off" } else { "Vim on" }, if s.vim { "关闭 Vim" } else { "开启 Vim" }), act_vim, t))
                .child(menu_action("problems", s.tr(if s.problems_open { "Problems off" } else { "Problems" }, if s.problems_open { "关闭问题" } else { "问题" }), act_problems, t))
                .child(menu_action("split", s.tr(if s.split.is_some() { "Split off" } else { "Split" }, if s.split.is_some() { "关闭分屏" } else { "分屏" }), act_split, t));
        }
        Some(Menu::Help) => {
            bar = bar
                .child(menu_action("help", s.tr("Keyboard shortcuts", "键盘快捷键"), act_help, t))
                .child(menu_action("about", s.tr("About editor-lite", "关于 editor-lite"), act_about, t));
        }
        None => {}
    }
    bar
}

fn settings_panel(s: &App, t: &tok::Theme) -> El {
    let themes = [
        (Look::Nocturne, "nocturne"),
        (Look::Daylight, "daylight"),
        (Look::Sepia, "sepia"),
        (Look::Ink, "ink"),
    ];
    let mut chips = row().w_full().gap(3.0);
    for (look, name) in themes {
        let shown = match (s.zh, name) {
            (true, "nocturne") => "夜曲",
            (true, "daylight") => "日光",
            (true, "sepia") => "棕褐",
            (true, "ink") => "墨黑",
            _ => name,
        };
        chips = chips.child(
            el()
                .key(format!("set-theme-{name}"))
                .h(24.0)
                .grow(1.0)
                .radius(5.0)
                .center()
                .fill(if s.look == look { tok::accent(0, true) } else { t.control_off })
                .child(text(shown).font(type_::SECTION).color(if s.look == look { t.bg } else { t.text_secondary }))
                .on_press(move |s: &mut App| s.look = look),
        );
    }
    let mut fonts = col().w_full().gap(3.0);
    for chunk in (0..MONO_PICKS.len()).collect::<Vec<_>>().chunks(3) {
        let mut row_fonts = row().w_full().gap(3.0);
        for &i in chunk {
            let label = MONO_PICKS[i].0;
            row_fonts = row_fonts.child(
                el()
                    .key(format!("set-font-{label}"))
                    .h(24.0)
                    .grow(1.0)
                    .radius(5.0)
                    .center()
                    .fill(if s.mono == i { tok::accent(0, true) } else { t.control_off })
                    .child(text(label).font(type_::SECTION).color(if s.mono == i { t.bg } else { t.text_secondary }))
                    .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                        s.mono = i;
                        tx.set_font_families(SANS, MONO_PICKS[i].1);
                    }),
            );
        }
        fonts = fonts.child(row_fonts);
    }

    col()
        .key("settings")
        .w(252.0)
        .h_full()
        .gap(8.0)
        .padding(12.0)
        .fill(t.card)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text(s.tr("SETTINGS", "设置")).font(type_::SECTION).color(t.text_secondary))
                .child(
                    el()
                        .key("settings-close")
                        .size(22.0, 22.0)
                        .radius(5.0)
                        .center()
                        .child(text("×").font(type_::LABEL).color(t.text_secondary))
                        .on_press(|s: &mut App| s.settings_open = false),
                ),
        )
        .child(text(s.tr("Interface language", "界面语言")).font(type_::SECTION).color(t.text_secondary))
        .child(
            row()
                .w_full()
                .gap(3.0)
                .child(
                    el()
                        .key("set-lang-en")
                        .h(24.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if !s.zh { tok::accent(0, true) } else { t.control_off })
                        .child(text("English").font(type_::SECTION).color(if !s.zh { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.zh = false;
                            s.config.zh = false;
                            Config::save_lang(false);
                            s.note = "interface language: English".into();
                        }),
                )
                .child(
                    el()
                        .key("set-lang-zh")
                        .h(24.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if s.zh { tok::accent(0, true) } else { t.control_off })
                        .child(text("中文").font(type_::SECTION).color(if s.zh { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.zh = true;
                            s.config.zh = true;
                            Config::save_lang(true);
                            s.note = "界面语言：中文".into();
                        }),
                ),
        )
        .child(text(s.tr("Theme", "主题")).font(type_::SECTION).color(t.text_secondary))
        .child(chips)
        .child(text(s.tr("Monospace font", "等宽字体")).font(type_::SECTION).color(t.text_secondary))
        .child(fonts)
        .child(text(s.tr("Zoom", "缩放")).font(type_::SECTION).color(t.text_secondary))
        .child(
            row()
                .w_full()
                .gap(3.0)
                .items_center()
                .child(
                    el()
                        .key("set-zoom-out")
                        .size(30.0, 24.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .child(text("−").color(t.text))
                        .on_press(|s: &mut App| s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0)),
                )
                .child(text(format!("{:.0}%", s.zoom * 100.0)).font(type_::SECTION).color(t.text).grow(1.0).center())
                .child(
                    el()
                        .key("set-zoom-in")
                        .size(30.0, 24.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .child(text("+").color(t.text))
                        .on_press(|s: &mut App| s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0)),
                )
                .child(
                    el()
                        .key("set-zoom-reset")
                        .h(24.0)
                        .padding(8.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .child(text("100%").font(type_::SECTION).color(t.text_secondary))
                        .on_press(|s: &mut App| s.zoom = 1.0),
                ),
        )
        .child(text(s.tr("Behavior", "行为")).font(type_::SECTION).color(t.text_secondary))
        .child(
            row()
                .w_full()
                .gap(3.0)
                .child(
                    el()
                        .key("set-wrap")
                        .h(26.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if s.wrap { tok::accent(0, true) } else { t.control_off })
                        .child(text(s.tr(if s.wrap { "wrap: on" } else { "wrap: off" }, if s.wrap { "换行：开" } else { "换行：关" })).font(type_::SECTION).color(if s.wrap { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| s.wrap = !s.wrap),
                )
                .child(
                    el()
                        .key("set-vim")
                        .h(26.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if s.vim { tok::accent(0, true) } else { t.control_off })
                        .child(text(s.tr(if s.vim { "vim: on" } else { "vim: off" }, if s.vim { "Vim：开" } else { "Vim：关" })).font(type_::SECTION).color(if s.vim { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.vim = !s.vim;
                            s.vim_mode = if s.vim { VimMode::Normal } else { VimMode::Insert };
                        }),
                ),
        )
        .child(text(s.tr("Tab width (soft tabs)", "制表符宽度（软 Tab）")).font(type_::SECTION).color(t.text_secondary))
        .child(
            row().w_full().gap(3.0).children([2usize, 4, 8].into_iter().map(|w| {
                el()
                    .key(format!("set-tab-{w}"))
                    .h(24.0)
                    .grow(1.0)
                    .radius(5.0)
                    .center()
                    .fill(if s.config.tab_width == w { tok::accent(0, true) } else { t.control_off })
                    .child(text(format!("{w}")).font(type_::SECTION).color(if s.config.tab_width == w { t.bg } else { t.text_secondary }))
                    .on_press(move |s: &mut App| {
                        s.config.tab_width = w;
                        s.note = if s.zh { format!("制表符宽度：{w} 空格") } else { format!("tab width: {w} spaces") };
                    })
            })),
        )
        .child(text(s.tr("Font smoothing", "字体平滑")).font(type_::SECTION).color(t.text_secondary))
        .child(
            el()
                .key("set-aa")
                .w_full()
                .h(26.0)
                .radius(5.0)
                .center()
                .fill(t.control_off)
                .child(text(s.current_smoothing().1).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.cycle_aa()),
        )
        .child(
            el()
                .key("set-help")
                .w_full()
                .h(26.0)
                .radius(5.0)
                .center()
                .fill(t.control_off)
                .child(text(s.tr("Keyboard shortcuts", "键盘快捷键")).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.help_open = true),
        )
}

fn welcome(s: &App, t: &tok::Theme, pane_h: f32) -> El {
    col()
        .w_full()
        .h(pane_h)
        .grow(1.0)
        .center()
        .gap(10.0)
        .fill(t.bg)
        .child(text(s.tr("Open a file or a folder", "打开文件或文件夹")).font(type_::TITLE).color(t.text))
        .child(
            text(s.tr(
                "editor-lite has no project model: pick a folder and it lists the text files inside.",
                "editor-lite 没有项目模型：选择一个文件夹，它会列出里面的文本文件。",
            ))
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            row()
                .gap(8.0)
                .child(menu_action_tx("open-file", s.tr("Open file…", "打开文件…"), pick_file, t))
                .child(menu_action_tx("open-folder", s.tr("Open folder…", "打开文件夹…"), pick_folder, t))
                .child(menu_action("new", s.tr("New file", "新建文件"), act_new, t))
                .child(menu_action("settings", s.tr("Settings", "设置"), act_settings, t)),
        )
}

fn help_panel(s: &App, t: &tok::Theme) -> El {
    let rows: [(&str, &str, &str); 14] = [
        ("Ctrl+N / Ctrl+W / Ctrl+S", "new tab / close tab / save", "新建标签页 / 关闭标签页 / 保存"),
        ("Ctrl+O", "open a file", "打开文件"),
        ("Ctrl+Shift+O", "open a folder", "打开文件夹"),
        ("Ctrl+P", "quick open (files)", "快速打开文件"),
        ("Ctrl+Shift+P", "command palette", "命令面板"),
        ("Ctrl+F / Ctrl+H", "find / replace", "查找 / 替换"),
        ("Ctrl+Shift+F", "project search", "项目搜索"),
        ("Ctrl+E", "Markdown preview", "Markdown 预览"),
        ("Ctrl+T", "next theme", "切换下一主题"),
        ("Ctrl+= / Ctrl+- / Ctrl+0", "zoom in / out / reset", "放大 / 缩小 / 重置缩放"),
        ("Alt+Z", "toggle word wrap", "切换自动换行"),
        ("Ctrl+Alt+V", "toggle Vim mode", "切换 Vim 模式"),
        ("Ctrl+G", "go to line", "转到行"),
        ("F8 / Shift+F8", "next / previous diagnostic", "下一个 / 上一个诊断"),
    ];
    let mut list = col().w_full().gap(6.0);
    for (keys, en, zh) in rows {
        list = list.child(
            row()
                .w_full()
                .h(24.0)
                .items_center()
                .justify_between()
                .child(text(keys).font(type_::MONO_CAPTION).color(t.text))
                .child(text(s.tr(en, zh)).font(type_::SECTION).color(t.text_secondary)),
        );
    }
    col()
        .key("help")
        .w_full()
        .grow(1.0)
        .h_full()
        .padding(28.0)
        .gap(10.0)
        .fill(t.bg)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text(s.tr("KEYBOARD SHORTCUTS", "键盘快捷键")).font(type_::TITLE).color(t.text))
                .child(
                    el()
                        .key("help-close")
                        .size(24.0, 24.0)
                        .radius(5.0)
                        .center()
                        .child(text("×").font(type_::LABEL).color(t.text_secondary))
                        .on_press(|s: &mut App| s.help_open = false),
                ),
        )
        .child(list.grow(1.0).scroll(ScrollSpec { stick_bottom: false }))
}

// ---------------------------------------------------------------- menu actions

fn act_new(s: &mut App) { s.new_doc(); }
fn act_save(s: &mut App) { s.save(); }
fn act_reload(s: &mut App, tx: &mut Tx) { s.run_command("reload from disk", tx); }
fn act_goto(s: &mut App, tx: &mut Tx) { s.run_command("go to line", tx); }
fn act_close_tab(s: &mut App) { let i = s.active; s.close(i); }
fn act_preview(s: &mut App) { s.preview = !s.preview; }
fn act_theme(s: &mut App) { s.look = s.look.next(); }
fn act_zoom_in(s: &mut App) { s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0); }
fn act_zoom_out(s: &mut App) { s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0); }
fn act_zoom_reset(s: &mut App) { s.zoom = 1.0; }
fn act_wrap(s: &mut App) { s.wrap = !s.wrap; }
fn act_vim(s: &mut App) {
    s.vim = !s.vim;
    s.vim_mode = if s.vim { VimMode::Normal } else { VimMode::Insert };
}
fn act_help(s: &mut App) { s.help_open = true; }
fn act_about(s: &mut App) { s.note = if s.zh { "editor-lite 0.2.3 — MIT，无遥测".into() } else { "editor-lite 0.2.3 — MIT, no telemetry".into() }; }
fn act_settings(s: &mut App) { s.settings_open = true; s.help_open = false; }
fn act_definition(s: &mut App) { s.request_definition(); }
fn act_hover(s: &mut App) { s.request_hover(); }
fn act_completion(s: &mut App) { s.request_completion(); }
fn act_split(s: &mut App) { s.toggle_split(); }
fn act_problems(s: &mut App) { s.problems_open = !s.problems_open; s.problem_at = None; }

fn act_find(s: &mut App, tx: &mut Tx) { open_find(s, tx, false); }
fn act_replace(s: &mut App, tx: &mut Tx) { open_find(s, tx, true); }
fn act_project_search(s: &mut App, tx: &mut Tx) {
    let mut input = TextEdit::new(String::new());
    input.set_single_line(true);
    s.search = Some(Search::new());
    tx.focus("search-input", false);
}
fn act_palette(s: &mut App, tx: &mut Tx) {
    let mut input = TextEdit::new(String::new());
    input.set_single_line(true);
    s.palette = Some(Palette { input, index: 0, commands: true });
    tx.focus("palette-input", false);
}
fn open_find(s: &mut App, tx: &mut Tx, replace: bool) {
    s.find = Some(Find::new(replace));
    tx.focus("find-input", false);
}

fn pick_file(s: &mut App, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Open file".into(),
        directory: Some(s.root.clone()),
        ..Default::default()
    };
    tx.open_file(options, |s: &mut App, result, _| match result {
        Ok(Some(path)) => {
            s.open(path);
            s.note = "opened file".into();
        }
        Ok(None) => {}
        Err(e) => s.note = format!("open failed: {e}"),
    });
}

fn pick_folder(s: &mut App, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Open folder".into(),
        directory: Some(s.root.clone()),
        ..Default::default()
    };
    tx.open_folder(options, |s: &mut App, result, _| match result {
        Ok(Some(dir)) => s.switch_root(dir),
        Ok(None) => {}
        Err(e) => s.note = format!("open folder failed: {e}"),
    });
}

impl App {
    /// Point the sidebar and the buffer list at another directory without restarting the window.
    /// LSP is dropped: it was initialized for the old root, and silently feeding it paths from a
    /// different tree would be worse than running without diagnostics until the next launch.
    fn switch_root(&mut self, dir: PathBuf) {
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
        self.lsp = None;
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


// ---------------------------------------------------------------- config / disk helpers

#[derive(Clone)]
struct Config {
    look: Look,
    zh: bool,
    zoom: f32,
    mono: usize,
    wrap: bool,
    vim: bool,
    vim_system_clipboard: bool,
    tab_width: usize,
    keys: Vec<(String, String)>,
    /// `[lsp]` section: extension -> command line, externalized from the binary.
    lsp: Vec<(String, String, Vec<String>)>,
}

impl Default for Config {
    fn default() -> Self {
        Config { look: Look::Nocturne, zh: false, zoom: 1.0, mono: 0, wrap: false, vim: false, vim_system_clipboard: true, tab_width: 4, keys: Vec::new(), lsp: Vec::new() }
    }
}

impl Config {
    fn path() -> PathBuf {
        if let Ok(p) = std::env::var("EDITOR_CONFIG") {
            return PathBuf::from(p);
        }
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(home).join(".config/editor-lite/config.toml")
    }

    /// A deliberately small TOML reader: top-level `key = value` plus a `[lsp]` table whose
    /// values are command lines. It avoids a TOML dependency for five settings.
    fn load(_root: &Path) -> Config {
        let mut c = Config::default();
        let Ok(raw) = std::fs::read_to_string(Self::path()) else { return c };
        let mut section = "";
        for line in raw.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() { continue; }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let key = k.trim().trim_matches('"').trim_matches('\'');
            let val = v.trim().trim_matches('"').trim_matches('\'');
            match (section, key) {
                ("", "theme") => c.look = match val {
                    "daylight" => Look::Daylight,
                    "sepia" => Look::Sepia,
                    "ink" => Look::Ink,
                    _ => Look::Nocturne,
                },
                ("", "font") => {
                    c.mono = MONO_PICKS.iter().position(|(n, _)| *n == val).unwrap_or(0);
                }
                ("", "lang") => c.zh = val.eq_ignore_ascii_case("zh") || val == "中文",
                ("", "zoom") => c.zoom = val.parse::<f32>().unwrap_or(1.0).clamp(0.7, 2.0),
                ("", "wrap") => c.wrap = val == "true",
                ("", "vim") => c.vim = val == "true",
                ("", "vim_system_clipboard") => c.vim_system_clipboard = val != "false",
                ("", "tab_width") => c.tab_width = val.parse::<usize>().unwrap_or(4).clamp(1, 12),
                ("keys", combo) => c.keys.push((combo.to_string(), val.to_string())),
                ("lsp", ext) => {
                    let mut parts = val.split_whitespace();
                    if let Some(prog) = parts.next() {
                        c.lsp.push((ext.trim_start_matches('.').to_string(), prog.to_string(), parts.map(str::to_string).collect()));
                    }
                }
                _ => {}
            }
        }
        c
    }

    /// Persist just the interface language, leaving any user-written config lines untouched.
    fn save_lang(zh: bool) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let raw = std::fs::read_to_string(&path).unwrap_or_default();
        let mut out = String::new();
        let mut found = false;
        for line in raw.lines() {
            let key = line.split('=').next().unwrap_or("").trim().trim_matches('"');
            if key == "lang" {
                out.push_str(if zh { "lang = \"zh\"\n" } else { "lang = \"en\"\n" });
                found = true;
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        if !found {
            out.push_str(if zh { "lang = \"zh\"\n" } else { "lang = \"en\"\n" });
        }
        let _ = std::fs::write(path, out);
    }

    fn lsp_for_ext(&self, ext: &str) -> Option<(String, Vec<String>)> {
        self.lsp.iter().find(|(e, _, _)| e.eq_ignore_ascii_case(ext)).map(|(_, p, a)| (p.clone(), a.clone()))
    }
}

fn read_buffer(path: &Path) -> Result<(String, Eol, bool, bool), String> {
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

fn encode_buffer(text: &str, eol: Eol, bom: bool) -> Vec<u8> {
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

/// Deterministic backup name, so a dirty file and an untitled draft never collide.
fn backup_path(base: &Path, key: Option<&str>) -> PathBuf {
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

// ---------------------------------------------------------------- fuzzy path matching

/// Subsequence scoring for quick open: contiguous runs, word starts and the basename beat a
/// scattered match. Returns the score and the matched byte positions for highlighting.
fn fuzzy_score(query: &str, text: &str) -> Option<(i64, Vec<usize>)> {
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

// ---------------------------------------------------------------- file operations

impl App {
    fn refresh_files(&mut self) {
        let old = std::mem::take(&mut self.files);
        let mut fresh = Vec::new();
        scan(&self.root, 4, &mut fresh);
        if fresh != old {
            self.files = fresh;
        } else {
            self.files = old;
        }
    }

    fn open_fs_prompt(&mut self, kind: FsKind, target: PathBuf, default: &str, tx: &mut Tx) {
        let mut input = TextEdit::new(default.to_string());
        input.set_single_line(true);
        input.set_caret(default.len());
        self.fs_prompt = Some(FsPrompt { kind, input, target });
        tx.focus("fs-input", false);
    }

    fn close_fs_prompt(&mut self, tx: &mut Tx) {
        self.fs_prompt = None;
        tx.focus("editor", false);
    }

    fn apply_fs_prompt(&mut self, tx: &mut Tx) {
        let Some(p) = self.fs_prompt.take() else { return };
        let name = p.input.text.trim().to_string();
        if name.is_empty() { return; }
        match p.kind {
            FsKind::NewFile | FsKind::NewDir => {
                let path = p.target.join(&name);
                let ok = if p.kind == FsKind::NewFile {
                    if path.exists() { false } else { std::fs::write(&path, "").is_ok() }
                } else {
                    std::fs::create_dir_all(&path).is_ok()
                };
                if ok {
                    self.tree_expanded.insert(p.target.clone());
                    self.refresh_files();
                    if p.kind == FsKind::NewFile { self.open(path.clone()); self.tree_sel = Some(path); }
                    self.note = format!("created {name}");
                    self.save_session();
                } else {
                    self.note = format!("cannot create {name} (exists?)");
                }
            }
            FsKind::Rename => {
                if let Some(parent) = p.target.parent() {
                    let path = parent.join(&name);
                    match std::fs::rename(&p.target, &path) {
                        Ok(()) => {
                            for d in &mut self.docs {
                                if d.path.as_deref() == Some(p.target.as_path()) {
                                    d.path = Some(path.clone());
                                    d.name = name.clone();
                                }
                            }
                            self.tree_sel = Some(path);
                            self.refresh_files();
                            self.save_session();
                            self.note = format!("renamed to {name}");
                        }
                        Err(e) => self.note = format!("rename failed: {e}"),
                    }
                }
            }
            FsKind::Delete => {
                let res = if p.target.is_dir() { std::fs::remove_dir_all(&p.target) } else { std::fs::remove_file(&p.target) };
                match res {
                    Ok(()) => {
                        self.docs.retain(|d| d.path.as_deref() != Some(p.target.as_path()));
                        if self.docs.is_empty() { self.new_doc(); }
                        self.active = self.active.min(self.docs.len() - 1);
                        self.tree_sel = None;
                        self.refresh_files();
                        self.save_session();
                        self.note = "deleted".into();
                    }
                    Err(e) => self.note = format!("delete failed: {e}"),
                }
            }
        }
        tx.focus("editor", false);
    }

    fn reload_force(&mut self) {
        let i = self.active;
        let _ = self.reload_from_disk(i);
    }

    fn overwrite_conflict(&mut self) {
        let i = self.active;
        if let Some(p) = self.docs.get(i).and_then(|d| d.path.clone()) {
            self.save_path(p);
            if let Some(d) = self.docs.get_mut(i) { d.conflict = false; }
        }
    }
}

fn find_one(text: &str, query: &str, case: bool, word: bool, regex: bool) -> Option<(usize, usize)> {
    find_all_limited(text, query, case, word, regex, 1).into_iter().next()
}

fn find_all(text: &str, query: &str, case: bool, word: bool, regex: bool) -> Vec<(usize, usize)> {
    find_all_limited(text, query, case, word, regex, 5000)
}

fn find_all_limited(text: &str, query: &str, case: bool, word: bool, regex: bool, limit: usize) -> Vec<(usize, usize)> {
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

fn is_word_boundary(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    !word(before) && !word(after)
}

/// A deliberately narrow .gitignore reader: exact names, `*.ext` and `dir/` prefixes. It is
/// enough to keep project search from walking `target` and build output without a glob crate.
fn gitignored(root: &Path, path: &Path) -> bool {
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

fn byte_line_col(text: &str, byte: usize) -> (u32, u32) {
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
fn text_diff(old: &str, new: &str) -> (usize, usize, String) {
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

fn path_from_uri(uri: &str) -> PathBuf {
    let raw = uri.strip_prefix("file://").unwrap_or(uri);
    let decoded = raw.replace("%20", " ").replace("%25", "%");
    PathBuf::from(decoded)
}

impl App {
    fn active_position(&self) -> Option<(String, u32, u32)> {
        let d = self.docs.get(self.active)?;
        let path = d.path.as_ref()?;
        let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
        Some((lsp::uri_for(path), line, col))
    }

    fn request_definition(&mut self) {
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp.as_mut() {
            c.defs.clear();
            c.definition(&uri, line, col);
            self.note = "definition…".into();
        }
    }

    fn request_hover(&mut self) {
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp.as_mut() {
            c.hover = None;
            c.hover(&uri, line, col);
            self.note = "hover…".into();
        }
    }

    fn request_completion(&mut self) {
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp.as_mut() {
            c.completions.clear();
            c.completion(&uri, line, col);
        }
        self.completion_open = true;
        self.completion_idx = 0;
    }

    fn open_location(&mut self, loc: &Loc) {
        if let Some(d) = self.docs.get(self.active) {
            let here = d.path.clone();
            if let Some(p) = here {
                let cur = Loc { path: p, line: 0, col: 0 };
                self.nav_back.push(cur);
            }
        }
        self.open(loc.path.clone());
        if let Some(d) = self.docs.get_mut(self.active) {
            let starts = line_starts(&d.edit.text);
            let at = pos_byte(&d.edit.text, &starts, loc.line, loc.col);
            d.edit.set_selection(at, at);
        }
    }

    fn nav_back(&mut self) {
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

    fn nav_forward(&mut self) {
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

// ---------------------------------------------------------------- file tree

fn tree_button<F>(key: &str, label: &str, t: &tok::Theme, f: F) -> El
where
    F: Fn(&mut App, &mut Tx) + 'static,
{
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(20.0)
        .padding(5.0)
        .radius(4.0)
        .center()
        .fill(t.control_off)
        .child(text(label).font(type_::SECTION).color(t.text_secondary))
        .on_press_tx(f)
}

fn tree_dir(s: &App, dir: &Path, t: &tok::Theme, depth: usize) -> El {
    let mut list = col().w_full().gap(1.0);
    if depth > 12 { return list; }
    let Ok(rd) = std::fs::read_dir(dir) else { return list };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort_by(|a, b| {
        let ad = a.is_dir();
        let bd = b.is_dir();
        bd.cmp(&ad).then_with(|| a.file_name().cmp(&b.file_name()))
    });
    let mut shown = 0usize;
    for p in entries {
        if shown >= 300 { break; }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name.starts_with('.') || name == "target" || name == "node_modules" { continue; }
        let selected = s.tree_sel.as_deref() == Some(p.as_path());
        if p.is_dir() {
            let expanded = s.tree_expanded.contains(&p);
            let mark = if expanded { "▾" } else { "▸" };
            let path = p.clone();
            let mut row = row()
                .key(format!("tree-dir-{}", p.to_string_lossy()))
                .w_full()
                .h(24.0)
                .items_center()
                .gap(4.0)
                .padding(if depth == 0 { 4.0 } else { 4.0 + depth as f32 * 10.0 })
                .radius(4.0)
                .fill(if selected { t.control_off } else { t.bg })
                .child(text(mark).font(type_::SECTION).color(t.text_secondary))
                .child(text(&name).font(type_::LABEL).color(if selected { t.text } else { t.text_secondary }))
                .on_press(move |s: &mut App| {
                    s.tree_sel = Some(path.clone());
                    if s.tree_expanded.contains(&path) {
                        s.tree_expanded.remove(&path);
                    } else {
                        s.tree_expanded.insert(path.clone());
                    }
                });
            list = list.child(row);
            if expanded {
                list = list.child(tree_dir(s, &p, t, depth + 1));
            }
            shown += 1;
        } else if is_text_file(&p) {
            let path = p.clone();
            let open = s.docs.iter().any(|d| d.path.as_deref() == Some(path.as_path()));
            list = list.child(
                row()
                    .key(format!("tree-file-{}", p.to_string_lossy()))
                    .w_full()
                    .h(24.0)
                    .items_center()
                    .gap(4.0)
                    .padding(if depth == 0 { 4.0 } else { 4.0 + depth as f32 * 10.0 })
                    .radius(4.0)
                    .fill(if selected || open { t.control_off } else { t.bg })
                    .child(text("·").font(type_::SECTION).color(t.text_secondary))
                    .child(text(&name).font(type_::LABEL).color(if open { t.text } else { t.text_secondary }))
                    .on_press(move |s: &mut App| s.open(path.clone())),
            );
            shown += 1;
        }
    }
    list
}

// ---------------------------------------------------------------- save as + filesystem prompt

fn save_as_view(s: &App, t: &tok::Theme) -> El {
    let input = s.save_as.as_ref().unwrap();
    col()
        .grow(1.0)
        .h_full()
        .fill(t.bg)
        .padding(60.0)
        .items_center()
        .child(
            col()
                .w(620.0)
                .gap(8.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
                .child(text("SAVE AS").font(type_::SECTION).color(t.text_secondary))
                .child(
                    text_input(input, type_::MONO_CAPTION)
                        .key("save-as-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder("path relative to the project, or an absolute path", t.text_secondary)
                        .on_edit(|s: &mut App| s.save_as.as_mut().unwrap())
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let path = s.save_as.as_ref().map(|i| i.text.trim().to_string()).unwrap_or_default();
                                let path = if Path::new(&path).is_absolute() { PathBuf::from(&path) } else { s.root.join(&path) };
                                s.save_path(path);
                                tx.focus("editor", false);
                                true
                            }
                            Key::Escape => { s.save_as = None; tx.focus("editor", false); true }
                            _ => false,
                        }),
                )
                .child(text("enter saves · esc cancels").font(type_::SECTION).color(t.text_secondary)),
        )
}

fn fs_prompt_view(s: &App, t: &tok::Theme) -> El {
    let Some(p) = s.fs_prompt.as_ref() else { return el() };
    let (title, hint) = match p.kind {
        FsKind::NewFile => ("NEW FILE", "name in the selected folder"),
        FsKind::NewDir => ("NEW FOLDER", "name in the selected folder"),
        FsKind::Rename => ("RENAME", "new name"),
        FsKind::Delete => ("DELETE", "this cannot be undone"),
    };
    let target = p.target.to_string_lossy().to_string();
    let body = col()
        .w(520.0)
        .gap(8.0)
        .padding(14.0)
        .radius(10.0)
        .fill(t.card)
        .child(text(title).font(type_::SECTION).color(t.text_secondary))
        .child(text(if p.kind == FsKind::Delete { format!("delete {target}?") } else { format!("{}: {target}", title.to_lowercase()) }).font(type_::LABEL).color(t.text))
        .child(text(hint).font(type_::SECTION).color(t.text_secondary));
    let body = if p.kind == FsKind::Delete {
        body.child(
            row().gap(8.0).justify_end()
                .child(el().key("fs-confirm").h(26.0).padding(9.0).radius(5.0).center().fill(t.control_off).child(text("delete").font(type_::SECTION).color(t.text)).on_press_tx(|s: &mut App, tx: &mut Tx| s.apply_fs_prompt(tx)))
                .child(el().key("fs-cancel").h(26.0).padding(9.0).radius(5.0).center().fill(t.control_off).child(text("cancel").font(type_::SECTION).color(t.text_secondary)).on_press_tx(|s: &mut App, tx: &mut Tx| s.close_fs_prompt(tx))),
        )
    } else {
        body.child(
            text_input(&p.input, type_::MONO_CAPTION)
                .key("fs-input")
                .single_line()
                .grow(1.0)
                .h(28.0)
                .color(t.text)
                .placeholder("name", t.text_secondary)
                .on_edit(|s: &mut App| &mut s.fs_prompt.as_mut().unwrap().input)
                .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                    Key::Enter => { s.apply_fs_prompt(tx); true }
                    Key::Escape => { s.close_fs_prompt(tx); true }
                    _ => false,
                }),
        )
    };
    col().grow(1.0).h_full().fill(t.bg).padding(60.0).items_center().child(body)
}

// ---------------------------------------------------------------- LSP hover + completion

fn lsp_overlay(s: &App, t: &tok::Theme) -> El {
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
    fn accept_completion(&mut self, i: usize) {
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

    fn move_completion(&mut self, delta: isize) {
        if self.completions.is_empty() { return; }
        let len = self.completions.len() as isize;
        self.completion_idx = ((self.completion_idx as isize + delta).rem_euclid(len)) as usize;
    }
}

fn status_chip(key: &str, label: &str, t: &tok::Theme, f: fn(&mut App)) -> El {
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(18.0)
        .padding(5.0)
        .radius(4.0)
        .center()
        .fill(t.control_off)
        .child(text(label).font(type_::SECTION).color(t.text_secondary))
        .on_press(move |s: &mut App| f(s))
}

fn open_save_as(s: &mut App, tx: &mut Tx) {
    let default = s.docs.get(s.active).and_then(|d| d.path.as_ref()).map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| s.root.join("untitled.md").to_string_lossy().to_string());
    let mut input = TextEdit::new(default);
    input.set_single_line(true);
    input.set_caret(input.text.len());
    s.save_as = Some(input);
    tx.focus("save-as-input", false);
}

fn toggle_chip(key: &str, label: &str, on: bool, t: &tok::Theme) -> El {
    let key_s = key.to_string();
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(20.0)
        .padding(5.0)
        .radius(4.0)
        .center()
        .fill(if on { tok::accent(0, true) } else { t.control_off })
        .child(text(label).font(type_::SECTION).color(if on { t.bg } else { t.text_secondary }))
        .on_press(move |s: &mut App| {
            match key_s.as_str() {
                "find-case" => if let Some(f) = &mut s.find { f.case = !f.case; },
                "find-word" => if let Some(f) = &mut s.find { f.word = !f.word; },
                "find-regex" => if let Some(f) = &mut s.find { f.regex = !f.regex; },
                "search-case" => if let Some(x) = &mut s.search { x.case = !x.case; },
                "search-word" => if let Some(x) = &mut s.search { x.word = !x.word; },
                "search-regex" => if let Some(x) = &mut s.search { x.regex = !x.regex; },
                _ => {}
            }
            if key_s.starts_with("find") {
                s.recompute_find();
                s.jump_to_match();
            } else {
                s.run_search();
            }
        })
}

impl App {
    fn current_line_bounds(&self) -> (usize, usize, usize) {
        let d = &self.docs[self.active];
        let text = &d.edit.text;
        let caret = d.edit.focus.min(text.len());
        let line = d.edit.line_of_byte(caret);
        let range = d.edit.line_range(line);
        let mut end = range.end;
        if end < text.len() && text.as_bytes()[end] == b'\n' { end += 1; }
        (range.start, end, line)
    }

    fn move_current_line(&mut self, delta: isize) {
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
        let new_start = if delta < 0 { target_start } else { target_start + block.len() };
        doc.edit.set_caret((new_start + offset).min(doc.edit.text.len()));
        doc.dirty = doc.edit.text != doc.saved;
    }

    fn duplicate_current_line(&mut self) {
        let (start, end, _) = self.current_line_bounds();
        let line = self.docs[self.active].edit.text[start..end].to_string();
        let d = &mut self.docs[self.active];
        d.edit.set_selection(end, end);
        d.edit.insert(&line);
        d.dirty = d.edit.text != d.saved;
    }

    fn word_range_at(text: &str, at: usize) -> Option<(usize, usize)> {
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

    fn select_next_occurrence(&mut self) {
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

    fn toggle_split(&mut self) {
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

fn markdown_sections(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut section = 0usize;
    for line in text.split_inclusive('\n') {
        if line.starts_with('#') && !current.trim().is_empty() {
            out.push((section, std::mem::take(&mut current)));
            section += 1;
        }
        current.push_str(line);
    }
    if !current.is_empty() { out.push((section, current)); }
    out
}

fn section_at(text: &str, byte: usize) -> usize {
    let mut section = 0usize;
    let mut pos = 0usize;
    for line in text.split_inclusive('\n') {
        if pos > byte { break; }
        if line.starts_with('#') && pos > 0 { section += 1; }
        pos += line.len();
    }
    section
}

fn preview_pane(s: &App, k: &Kit, t: &tok::Theme, height: f32) -> El {
    let blocks = if s.preview_doc == s.active { s.preview_blocks.clone() } else { Vec::new() };
    let mut list = col().w_full().gap(6.0).padding(16.0);
    for (i, chunk) in blocks.into_iter().enumerate() {
        list = list.child(
            col()
                .key(format!("preview-sec-{i}"))
                .w_full()
                .child(Markdown::new(&chunk).selectable(true).scroll_wide(true).build(k)),
        );
    }
    col()
        .grow(1.0)
        .shrink()
        .h_full()
        .fill(t.card)
        .child(
            col()
                .key("preview-scroll")
                .w_full()
                .h(height)
                .grow(1.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(list),
        )
}

impl App {
    fn vim_object_range(&self, prefix: char, kind: char, count: usize) -> Option<(usize, usize)> {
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

    fn vim_motion_range(&self, motion: char, count: usize) -> Option<(usize, usize, bool)> {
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

    fn vim_apply_op(&mut self, op: char, a: usize, b: usize, linewise: bool, tx: &mut Tx) {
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

    fn vim_repeat_apply(&mut self, tx: &mut Tx) {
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

    fn current_line_bounds_at_line(&self, line: usize) -> (usize, usize, usize) {
        let text = &self.docs[self.active].edit.text;
        let line = line.min(self.vim_lines().saturating_sub(1));
        let start = self.vim_line_start(line);
        let mut end = self.vim_line_end(start);
        if end < text.len() && text.as_bytes()[end] == b'\n' { end += 1; }
        (start, end, line)
    }
}

impl App {
    fn run_ex(&mut self, cmd: &str) {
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
