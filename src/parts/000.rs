
use std::path::{Path, PathBuf};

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

struct Doc {
    path: Option<PathBuf>,
    name: String,
    edit: TextEdit,
    lang: Option<&'static str>,
    saved: String,
    dirty: bool,
    /// mtime the buffer was last reconciled with; `None` before the first stat.
    stamp: Option<std::time::SystemTime>,
}

#[derive(Clone, Copy, PartialEq)]
enum VimMode { Normal, Insert, Visual }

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
}

/// `Ctrl+Shift+P` 的命令表：名字 + 快捷键提示。
const COMMANDS: [(&str, &str); 16] = [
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
];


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
    }

    /// Servers we know how to start, in order. `EDITOR_LSP` wins so a user can point at a
    /// different server without rebuilding.
    fn candidates() -> Vec<(&'static str, String, Vec<String>)> {
        let mut v = Vec::new();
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

    pub fn spawn(wake: rune::Waker, root_uri: String) -> Option<Client> {
        for (name, prog, args) in candidates() {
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

