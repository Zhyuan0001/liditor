//! One language-server process: JSON-RPC framing over stdio, request/response correlation,
//! document synchronization and capability tracking. Nothing here depends on Rune or the UI.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use liditor_core::process::hidden_command;
use liditor_core::text::{byte_line_col, text_diff};

use crate::protocol::{self, CLIENT_NAME, Diag, ServerCaps};

/// Callback that wakes the editor event loop when a server message arrives.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What a pending request was asking for. The response queue carries this alongside the JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PendingKind {
    Initialize,
    Definition,
    Declaration,
    TypeDefinition,
    Implementation,
    References,
    DocumentHighlight,
    Hover,
    Completion,
    CompletionResolve,
    SignatureHelp,
    DocumentSymbol,
    WorkspaceSymbol,
    FoldingRange,
    SelectionRange,
    Rename,
    PrepareRename,
    Formatting,
    RangeFormatting,
    CodeAction,
    CodeActionResolve,
    Other,
}

/// A response pulled from a server, ready for the app to parse.
#[derive(Clone, Debug)]
pub struct Response {
    /// JSON-RPC request id, so callers can match a response to the document/request that issued it.
    pub id: i64,
    pub kind: PendingKind,
    pub result: Value,
    pub error: Option<Value>,
}

impl Response {
    pub fn ok(&self) -> bool {
        self.error.is_none()
    }
}

#[derive(Clone, Debug)]
struct SyncState {
    version: i64,
    text: String,
}

/// One running language server.
pub struct LspClient {
    /// Display name of the program (`pyright-langserver`, `clangd`, …).
    pub name: String,
    /// Language key from [`crate::lang::LANGS`].
    pub lang: String,
    pub root_uri: String,
    pub caps: ServerCaps,
    /// Diagnostics by document URI, replaced wholesale on every publish.
    pub diagnostics: HashMap<String, Vec<Diag>>,
    pub responses: Vec<Response>,
    /// `window/showMessage` and `window/logMessage` texts not yet consumed.
    pub messages: Vec<String>,
    /// False once the reader thread saw EOF (server exited or crashed).
    pub alive: Arc<AtomicBool>,
    child: Child,
    out: Sender<Value>,
    inbox: Arc<Mutex<Vec<Value>>>,
    next_id: i64,
    pending: HashMap<i64, PendingKind>,
    docs: HashMap<String, SyncState>,
}

/// What Liditor tells a server it can do in `initialize`. Kept in one place so capability
/// negotiation is reviewable.
pub fn client_capabilities() -> Value {
    let symbol_kinds: Vec<u32> = (1..=26).collect();
    json!({
        "workspace": {
            "configuration": true,
            "workspaceFolders": true,
            "applyEdit": true,
            "workspaceEdit": {"documentChanges": true},
            "symbol": {"symbolKind": {"valueSet": symbol_kinds}}
        },
        "textDocument": {
            "synchronization": {"dynamicRegistration": false, "willSave": false, "didSave": true},
            "publishDiagnostics": {"relatedInformation": true, "versionSupport": true},
            "definition": {"linkSupport": true},
            "declaration": {"linkSupport": true},
            "typeDefinition": {"linkSupport": true},
            "implementation": {"linkSupport": true},
            "references": {},
            "documentHighlight": {},
            "hover": {"contentFormat": ["markdown", "plaintext"]},
            "completion": {
                "contextSupport": true,
                "completionItem": {
                    "snippetSupport": true,
                    "documentationFormat": ["markdown", "plaintext"],
                    "resolveSupport": {"properties": ["documentation", "detail", "additionalTextEdits"]}
                },
                "completionItemKind": {"valueSet": (1..=25).collect::<Vec<u32>()>()}
            },
            "signatureHelp": {
                "signatureInformation": {
                    "documentationFormat": ["markdown", "plaintext"],
                    "parameterInformation": {"labelOffsetSupport": true},
                    "activeParameterSupport": true
                }
            },
            "documentSymbol": {"hierarchicalDocumentSymbolSupport": true, "symbolKind": {"valueSet": (1..=26).collect::<Vec<u32>()>()}},
            "foldingRange": {"lineFoldingOnly": true},
            "selectionRange": {},
            "documentFormatting": {"dynamicRegistration": false},
            "documentRangeFormatting": {"dynamicRegistration": false},
            "rename": {"prepareSupport": true, "prepareSupportDefaultBehavior": 1},
            "codeAction": {
                "codeActionLiteralSupport": {
                    "codeActionKind": {
                        "valueSet": ["quickfix", "refactor", "refactor.extract", "refactor.inline", "refactor.rewrite", "source", "source.organizeImports", "source.fixAll"]
                    }
                },
                "isPreferredSupport": true,
                "dataSupport": true,
                "resolveSupport": {"properties": ["edit"]}
            }
        },
        "general": {"positionEncodings": ["utf-16"]},
        "window": {"workDoneProgress": true}
    })
}

impl LspClient {
    /// Start a server process. `.cmd` / `.bat` shims (npm on Windows) go through `cmd /c`.
    pub fn spawn(wake: Wake, root_uri: String, lang: &str, name: &str, prog: &Path, args: &[String]) -> Option<LspClient> {
        let shim = prog.extension().map(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat")).unwrap_or(false);
        let mut cmd = if shim {
            let mut c = hidden_command("cmd");
            c.arg("/c").arg(prog);
            c
        } else {
            hidden_command(prog)
        };
        let mut child = cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let (out, rx) = channel::<Value>();
        let inbox = Arc::new(Mutex::new(Vec::<Value>::new()));
        let alive = Arc::new(AtomicBool::new(true));
        std::thread::spawn(move || writer(stdin, rx));
        let inbox_bg = inbox.clone();
        let alive_bg = alive.clone();
        std::thread::spawn(move || reader(stdout, inbox_bg, alive_bg, wake));
        Some(LspClient {
            name: name.to_string(),
            lang: lang.to_string(),
            root_uri,
            caps: ServerCaps::default(),
            diagnostics: HashMap::new(),
            responses: Vec::new(),
            messages: Vec::new(),
            alive,
            child,
            out,
            inbox,
            next_id: 0,
            pending: HashMap::new(),
            docs: HashMap::new(),
        })
    }

    fn send_request(&mut self, method: &str, params: Value, kind: PendingKind) -> i64 {
        self.next_id += 1;
        let id = self.next_id;
        self.pending.insert(id, kind);
        let _ = self.out.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    fn notify(&mut self, method: &str, params: Value) {
        let _ = self.out.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn reply(&mut self, id: Value, result: Value) {
        let _ = self.out.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn reply_error(&mut self, id: Value, code: i64, message: &str) {
        let _ = self.out.send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
    }

    /// Handshake: announce the opened folder as the workspace and every capability we understand,
    /// so servers index the whole project and offer their full feature set.
    pub fn initialize(&mut self, root_path: &str, version: &str) {
        let root = self.root_uri.clone();
        let name = Path::new(root_path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "workspace".to_string());
        let params = json!({
            "processId": Value::Null,
            "clientInfo": {"name": CLIENT_NAME, "version": version},
            "rootPath": root_path,
            "rootUri": root,
            "workspaceFolders": [{"uri": root, "name": name}],
            "capabilities": client_capabilities()
        });
        self.send_request("initialize", params, PendingKind::Initialize);
        self.notify("initialized", json!({}));
    }

    /// Open the document the first time, then send only the changed range. Full-text `didChange`
    /// is quadratic on a large file; all mainstream servers accept incremental ranges.
    pub fn sync(&mut self, uri: &str, lang_id: &str, text: &str) -> bool {
        let key = protocol::normalize_uri_key(uri);
        match self.docs.get(&key) {
            Some(st) if st.text == text => false,
            Some(st) => {
                let v = st.version + 1;
                let (start, end, replacement) = text_diff(&st.text, text);
                let (sl, sc) = byte_line_col(&st.text, start);
                let (el, ec) = byte_line_col(&st.text, end);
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
                self.docs.insert(key, SyncState { version: v, text: text.to_string() });
                true
            }
            None => {
                self.notify(
                    "textDocument/didOpen",
                    json!({"textDocument": {"uri": uri, "languageId": lang_id, "version": 1, "text": text}}),
                );
                self.docs.insert(key, SyncState { version: 1, text: text.to_string() });
                true
            }
        }
    }

    /// Tell the server a document was closed, so it drops its analysis state.
    pub fn close_doc(&mut self, uri: &str) {
        if self.docs.remove(&protocol::normalize_uri_key(uri)).is_some() {
            self.notify("textDocument/didClose", json!({"textDocument": {"uri": uri}}));
        }
    }

    /// Tell the server a document was saved (servers that run save actions listen for this).
    pub fn did_save(&mut self, uri: &str, text: &str) {
        self.notify("textDocument/didSave", json!({"textDocument": {"uri": uri}, "text": text}));
    }

    // ---------------------------------------------------------------- requests

    pub fn definition(&mut self, uri: &str, line: u32, col: u32) -> i64 {
        self.send_request("textDocument/definition", protocol::text_position_params(uri, line, col), PendingKind::Definition)
    }

    pub fn declaration(&mut self, uri: &str, line: u32, col: u32) -> i64 {
        self.send_request("textDocument/declaration", protocol::text_position_params(uri, line, col), PendingKind::Declaration)
    }

    pub fn type_definition(&mut self, uri: &str, line: u32, col: u32) -> i64 {
        self.send_request("textDocument/typeDefinition", protocol::text_position_params(uri, line, col), PendingKind::TypeDefinition)
    }

    pub fn implementation(&mut self, uri: &str, line: u32, col: u32) -> i64 {
        self.send_request("textDocument/implementation", protocol::text_position_params(uri, line, col), PendingKind::Implementation)
    }

    pub fn references(&mut self, uri: &str, line: u32, col: u32, include_declaration: bool) -> i64 {
        let mut params = protocol::text_position_params(uri, line, col);
        params["context"] = json!({"includeDeclaration": include_declaration});
        self.send_request("textDocument/references", params, PendingKind::References)
    }

    pub fn document_highlight(&mut self, uri: &str, line: u32, col: u32) -> i64 {
        self.send_request("textDocument/documentHighlight", protocol::text_position_params(uri, line, col), PendingKind::DocumentHighlight)
    }

    pub fn hover(&mut self, uri: &str, line: u32, col: u32) -> i64 {
        self.send_request("textDocument/hover", protocol::text_position_params(uri, line, col), PendingKind::Hover)
    }

    pub fn completion(&mut self, uri: &str, line: u32, col: u32) -> i64 {
        self.send_request("textDocument/completion", protocol::text_position_params(uri, line, col), PendingKind::Completion)
    }

    pub fn completion_resolve(&mut self, item: Value) -> i64 {
        self.send_request("completionItem/resolve", item, PendingKind::CompletionResolve)
    }

    pub fn signature_help(&mut self, uri: &str, line: u32, col: u32) -> i64 {
        self.send_request("textDocument/signatureHelp", protocol::text_position_params(uri, line, col), PendingKind::SignatureHelp)
    }

    pub fn document_symbol(&mut self, uri: &str) -> i64 {
        self.send_request("textDocument/documentSymbol", json!({"textDocument": {"uri": uri}}), PendingKind::DocumentSymbol)
    }

    pub fn workspace_symbol(&mut self, query: &str) -> i64 {
        self.send_request("workspace/symbol", json!({"query": query}), PendingKind::WorkspaceSymbol)
    }

    pub fn folding_range(&mut self, uri: &str) -> i64 {
        self.send_request("textDocument/foldingRange", json!({"textDocument": {"uri": uri}}), PendingKind::FoldingRange)
    }

    pub fn selection_range(&mut self, uri: &str, positions: &[(u32, u32)]) -> i64 {
        let pos: Vec<Value> = positions.iter().map(|(l, c)| json!({"line": l, "character": c})).collect();
        self.send_request("textDocument/selectionRange", json!({"textDocument": {"uri": uri}, "positions": pos}), PendingKind::SelectionRange)
    }

    pub fn prepare_rename(&mut self, uri: &str, line: u32, col: u32) -> i64 {
        self.send_request("textDocument/prepareRename", protocol::text_position_params(uri, line, col), PendingKind::PrepareRename)
    }

    pub fn rename(&mut self, uri: &str, line: u32, col: u32, new_name: &str) -> i64 {
        let mut params = protocol::text_position_params(uri, line, col);
        params["newName"] = json!(new_name);
        self.send_request("textDocument/rename", params, PendingKind::Rename)
    }

    pub fn formatting(&mut self, uri: &str, tab_size: u32, insert_spaces: bool) -> i64 {
        self.send_request(
            "textDocument/formatting",
            json!({"textDocument": {"uri": uri}, "options": {"tabSize": tab_size, "insertSpaces": insert_spaces}}),
            PendingKind::Formatting,
        )
    }

    pub fn range_formatting(&mut self, uri: &str, range: Value, tab_size: u32, insert_spaces: bool) -> i64 {
        self.send_request(
            "textDocument/rangeFormatting",
            json!({"textDocument": {"uri": uri}, "range": range, "options": {"tabSize": tab_size, "insertSpaces": insert_spaces}}),
            PendingKind::RangeFormatting,
        )
    }

    pub fn code_action(&mut self, uri: &str, range: Value, context: Value) -> i64 {
        self.send_request(
            "textDocument/codeAction",
            json!({"textDocument": {"uri": uri}, "range": range, "context": context}),
            PendingKind::CodeAction,
        )
    }

    pub fn code_action_resolve(&mut self, action: Value) -> i64 {
        self.send_request("codeAction/resolve", action, PendingKind::CodeActionResolve)
    }

    /// Ask the server to shut down; `exit` follows. The handle is still usable for pumping mail.
    pub fn shutdown(&mut self) {
        self.send_request("shutdown", Value::Null, PendingKind::Other);
        self.notify("exit", Value::Null);
    }

    // ---------------------------------------------------------------- mail

    /// Drain messages from the reader thread: answer server requests, collect responses and
    /// store published diagnostics. Returns true when something the app cares about arrived.
    pub fn pump(&mut self) -> bool {
        let messages: Vec<Value> = self.inbox.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        let mut changed = false;
        for m in messages {
            let method = m.get("method").and_then(Value::as_str);
            if let Some(method) = method {
                if let Some(id) = m.get("id").cloned() {
                    // Server → client request.
                    match method {
                        "workspace/configuration" => {
                            let n = m.pointer("/params/items").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                            self.reply(id, Value::Array(vec![Value::Null; n]));
                        }
                        "workspace/workspaceFolders" => {
                            self.reply(id, json!([{"uri": self.root_uri, "name": "workspace"}]));
                        }
                        "workspace/applyEdit" => {
                            self.reply(id, json!({"applied": false}));
                        }
                        "window/showMessageRequest" => {
                            self.reply(id, Value::Null);
                        }
                        "client/registerCapability"
                        | "client/unregisterCapability"
                        | "window/workDoneProgress/create"
                        | "workspace/semanticTokens/refresh"
                        | "workspace/inlayHint/refresh"
                        | "workspace/codeLens/refresh"
                        | "workspace/diagnostic/refresh" => {
                            self.reply(id, Value::Null);
                        }
                        _ => {
                            self.reply_error(id, -32601, "method not found");
                        }
                    }
                    continue;
                }
                match method {
                    "textDocument/publishDiagnostics" => {
                        if let Some((uri, diags)) = m.get("params").and_then(protocol::parse_diagnostics) {
                            self.diagnostics.insert(protocol::normalize_uri_key(&uri), diags);
                            changed = true;
                        }
                    }
                    "window/showMessage" | "window/logMessage" => {
                        if let Some(text) = m.pointer("/params/message").and_then(Value::as_str) {
                            self.messages.push(text.to_string());
                        }
                    }
                    _ => {}
                }
                continue;
            }
            if let Some(id) = m.get("id").and_then(Value::as_i64) {
                let Some(kind) = self.pending.remove(&id) else { continue };
                let result = m.get("result").cloned().unwrap_or(Value::Null);
                let error = m.get("error").cloned().filter(|e| !e.is_null());
                if kind == PendingKind::Initialize && error.is_none() {
                    self.caps = ServerCaps::from_initialize_result(&result);
                    // Documents opened before the server answered are re-announced.
                    let docs: Vec<(String, SyncState)> = self.docs.iter().map(|(u, s)| (u.clone(), s.clone())).collect();
                    for (uri, state) in docs {
                        let lang_id = crate::lang::lang_id_of(&self.lang);
                        self.notify("textDocument/didOpen", json!({"textDocument": {"uri": uri, "languageId": lang_id, "version": state.version, "text": state.text}}));
                    }
                }
                self.responses.push(Response { id, kind, result, error });
                changed = true;
            }
        }
        changed
    }

    pub fn take_responses(&mut self) -> Vec<Response> {
        std::mem::take(&mut self.responses)
    }

    pub fn take_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.messages)
    }

    /// Diagnostics stored for `uri` (normalized key lookup).
    pub fn diagnostics_for(&self, uri: &str) -> Option<&Vec<Diag>> {
        self.diagnostics.get(&protocol::normalize_uri_key(uri))
    }

    /// Number of errors and warnings the server reported for a document.
    pub fn counts(&self, uri: &str) -> (usize, usize) {
        let key = protocol::normalize_uri_key(uri);
        let Some(diags) = self.diagnostics.get(&key) else { return (0, 0) };
        let errors = diags.iter().filter(|d| d.severity == 1).count();
        let warnings = diags.iter().filter(|d| d.severity == 2).count();
        (errors, warnings)
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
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

fn reader(r: impl Read, inbox: Arc<Mutex<Vec<Value>>>, alive: Arc<AtomicBool>, wake: Wake) {
    let mut r = BufReader::new(r);
    loop {
        let mut len = 0usize;
        let mut line = String::new();
        let mut saw_header = false;
        loop {
            line.clear();
            match r.read_line(&mut line) {
                Ok(0) | Err(_) => {
                    alive.store(false, Ordering::Relaxed);
                    wake();
                    return;
                }
                Ok(_) => {}
            }
            let trimmed = line.trim_end();
            if trimmed.is_empty() {
                if saw_header {
                    break;
                }
                continue;
            }
            let lower = trimmed.to_ascii_lowercase();
            if let Some(v) = lower.strip_prefix("content-length:") {
                len = trimmed[trimmed.len() - v.len()..].trim().parse().unwrap_or(0);
                saw_header = true;
            }
        }
        if len == 0 {
            alive.store(false, Ordering::Relaxed);
            wake();
            return;
        }
        let mut buf = vec![0u8; len];
        if r.read_exact(&mut buf).is_err() {
            alive.store(false, Ordering::Relaxed);
            wake();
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
