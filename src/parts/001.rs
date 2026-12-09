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

        /// Open the document the first time, push the whole buffer on every later change.
        /// Returns whether anything was sent (i.e. the server's copy moved).
        pub fn sync(&mut self, uri: &str, lang: &str, text: &str) -> bool {
            match self.docs.get(uri).cloned() {
                Some((_, seen)) if seen == text => false,
                Some((version, _)) => {
                    let v = version + 1;
                    self.notify(
                        "textDocument/didChange",
                        json!({
                            "textDocument": {"uri": uri, "version": v},
                            "contentChanges": [{"text": text}]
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

        /// Drain whatever the server said. Returns true when the diagnostic set moved.
        pub fn pump(&mut self) -> bool {
            let messages: Vec<Value> = self
                .inbox
                .lock()
                .map(|mut q| q.drain(..).collect())
                .unwrap_or_default();
            let mut changed = false;
            for m in messages {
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
    if depth == 0 || out.len() >= 160 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if out.len() >= 160 {
            return;
        }
        if p.is_dir() {
            let hidden = p
                .file_name()
                .map(|n| n.to_string_lossy().starts_with('.') || n == "target" || n == "node_modules")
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

    /// Replace the buffer with what is on disk, keeping the caret where it was (clamped).
    fn reload_from_disk(&mut self, i: usize) -> bool {

