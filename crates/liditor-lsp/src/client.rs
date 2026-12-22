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
    ExecuteCommand,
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
    /// Document URI from the originating request's `textDocument.uri` (when the request had one),
    /// so overlays like completion and hover never attach to a tab the user switched to meanwhile.
    pub uri: Option<String>,
}

impl Response {
    pub fn ok(&self) -> bool {
        self.error.is_none()
    }
}

#[derive(Clone, Debug)]
struct PendingReq {
    kind: PendingKind,
    uri: Option<String>,
}

#[derive(Clone, Debug)]
struct DocSync {
    /// Original URI string as sent to the server (not the normalized map key).
    uri: String,
    lang_id: String,
    text: String,
    last_sent: String,
    version: i64,
    announced: bool,
}

/// Pure document-sync state machine: before `initialize` completes it only records the latest
/// text per document and emits nothing; on initialization it emits `initialized` once followed
/// by exactly one `didOpen` per still-open document (with the latest text and its own
/// `languageId`). Afterward it sends `didChange` (incremental when `textDocumentSync` kind is 2,
/// full text otherwise) and `didClose` only for documents that were actually opened.
#[derive(Default)]
struct SyncTracker {
    initialized: bool,
    full_sync: bool,
    docs: HashMap<String, DocSync>,
}

impl SyncTracker {
    fn did_open(st: &DocSync) -> Value {
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {"textDocument": {"uri": st.uri, "languageId": st.lang_id, "version": st.version, "text": st.text}}
        })
    }

    /// Record desired document content; returns `(text_changed, notifications_to_send)`.
    fn sync(&mut self, uri: &str, lang_id: &str, text: &str) -> (bool, Vec<Value>) {
        let key = protocol::normalize_uri_key(uri);
        let existed = self.docs.contains_key(&key);
        let st = self.docs.entry(key).or_insert_with(|| DocSync {
            uri: uri.to_string(),
            lang_id: lang_id.to_string(),
            text: String::new(),
            last_sent: String::new(),
            version: 1,
            announced: false,
        });
        let text_changed = !existed || st.text != text;
        st.text = text.to_string();
        st.lang_id = lang_id.to_string();

        if !self.initialized {
            return (text_changed, Vec::new());
        }
        if !st.announced {
            let msg = Self::did_open(st);
            st.announced = true;
            st.last_sent = st.text.clone();
            return (true, vec![msg]);
        }
        if st.last_sent == st.text {
            return (false, Vec::new());
        }
        st.version += 1;
        let content_changes = if self.full_sync {
            json!([{"text": st.text}])
        } else {
            let (start, end, replacement) = text_diff(&st.last_sent, &st.text);
            let (sl, sc) = byte_line_col(&st.last_sent, start);
            let (el, ec) = byte_line_col(&st.last_sent, end);
            json!([{
                "range": {
                    "start": {"line": sl, "character": sc},
                    "end": {"line": el, "character": ec}
                },
                "text": replacement
            }])
        };
        let msg = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {"textDocument": {"uri": st.uri, "version": st.version}, "contentChanges": content_changes}
        });
        st.last_sent = st.text.clone();
        (true, vec![msg])
    }

    /// Server finished `initialize`: emit `initialized` once, then one `didOpen` per tracked doc.
    fn on_initialized(&mut self, full_sync: bool) -> Vec<Value> {
        if self.initialized {
            return Vec::new();
        }
        self.initialized = true;
        self.full_sync = full_sync;
        let mut out = vec![json!({"jsonrpc": "2.0", "method": "initialized", "params": {}})];
        let mut keys: Vec<String> = self.docs.keys().cloned().collect();
        keys.sort();
        for key in keys {
            if let Some(st) = self.docs.get_mut(&key) {
                if !st.announced {
                    out.push(Self::did_open(st));
                    st.announced = true;
                    st.last_sent = st.text.clone();
                }
            }
        }
        out
    }

    fn close_doc(&mut self, uri: &str) -> Option<Value> {
        let st = self.docs.remove(&protocol::normalize_uri_key(uri))?;
        if self.initialized && st.announced {
            Some(json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didClose",
                "params": {"textDocument": {"uri": st.uri}}
            }))
        } else {
            None
        }
    }

    fn is_announced(&self, uri: &str) -> bool {
        self.initialized && self.docs.get(&protocol::normalize_uri_key(uri)).is_some_and(|s| s.announced)
    }

    fn doc_version(&self, uri: &str) -> Option<i64> {
        self.docs.get(&protocol::normalize_uri_key(uri)).map(|s| s.version)
    }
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
    pending: HashMap<i64, PendingReq>,
    sync_state: SyncTracker,
    /// Server-initiated `workspace/applyEdit` requests `(id, edit)` awaiting a client reply.
    apply_edits: Vec<(Value, Value)>,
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
            "executeCommand": {"dynamicRegistration": false},
            "workspaceEdit": {"documentChanges": true, "resourceOperations": ["create", "rename", "delete"]},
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
                "completionItemKind": {"valueSet": (1..=25).collect::<Vec<u32>>()}
            },
            "signatureHelp": {
                "signatureInformation": {
                    "documentationFormat": ["markdown", "plaintext"],
                    "parameterInformation": {"labelOffsetSupport": true},
                    "activeParameterSupport": true
                }
            },
            "documentSymbol": {"hierarchicalDocumentSymbolSupport": true, "symbolKind": {"valueSet": (1..=26).collect::<Vec<u32>>()}},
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
            sync_state: SyncTracker::default(),
            apply_edits: Vec::new(),
        })
    }

    fn send_request(&mut self, method: &str, params: Value, kind: PendingKind) -> i64 {
        self.next_id += 1;
        let id = self.next_id;
        let uri = params.pointer("/textDocument/uri").and_then(Value::as_str).map(str::to_string);
        self.pending.insert(id, PendingReq { kind, uri });
        self.send_json(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    fn send_json(&mut self, value: Value) {
        let _ = self.out.send(value);
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send_json(json!({"jsonrpc": "2.0", "method": method, "params": params}));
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
        // Per LSP, `initialized` is sent only after the server replies to `initialize`.
    }

    /// Open or update a document on the server. Calls before initialization completes are
    /// buffered and announced once after the handshake; afterward `didChange` uses incremental
    /// ranges for servers advertising `textDocumentSync: 2` and full text otherwise.
    pub fn sync(&mut self, uri: &str, lang_id: &str, text: &str) -> bool {
        let (changed, notes) = self.sync_state.sync(uri, lang_id, text);
        for n in notes {
            self.send_json(n);
        }
        changed
    }

    /// Tell the server a document was closed (only if it was actually opened on the server).
    pub fn close_doc(&mut self, uri: &str) {
        if let Some(n) = self.sync_state.close_doc(uri) {
            self.send_json(n);
        }
    }

    /// Tell the server a document was saved (servers that run save actions listen for this).
    pub fn did_save(&mut self, uri: &str, text: &str) {
        if !self.sync_state.is_announced(uri) {
            return;
        }
        self.notify("textDocument/didSave", json!({"textDocument": {"uri": uri}, "text": text}));
    }

    /// Last LSP document version sent to the server for `uri` (used to validate WorkspaceEdit versions).
    pub fn doc_version(&self, uri: &str) -> Option<i64> {
        self.sync_state.doc_version(uri)
    }

    /// True once the server answered `initialize` and received our `initialized` notification.
    pub fn is_initialized(&self) -> bool {
        self.sync_state.initialized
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

    pub fn execute_command(&mut self, command: &str, arguments: Option<Value>) -> i64 {
        let mut params = json!({"command": command});
        if let Some(args) = arguments {
            params["arguments"] = args;
        }
        self.send_request("workspace/executeCommand", params, PendingKind::ExecuteCommand)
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
                            // Let the app layer apply edits against its open buffers and files,
                            // then answer with `reply_apply_edit`. Never drop them with false.
                            let edit = m.pointer("/params/edit").cloned().unwrap_or(Value::Null);
                            self.apply_edits.push((id, edit));
                            changed = true;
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
                let Some(req) = self.pending.remove(&id) else { continue };
                let kind = req.kind;
                let result = m.get("result").cloned().unwrap_or(Value::Null);
                let error = m.get("error").cloned().filter(|e| !e.is_null());
                if kind == PendingKind::Initialize && error.is_none() {
                    self.caps = ServerCaps::from_initialize_result(&result);
                    for n in self.sync_state.on_initialized(self.caps.text_sync != 2) {
                        self.send_json(n);
                    }
                }
                self.responses.push(Response { id, kind, result, error, uri: req.uri });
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

    /// Server-initiated `workspace/applyEdit` requests `(id, edit)` to be answered via `reply_apply_edit`.
    pub fn take_apply_edits(&mut self) -> Vec<(Value, Value)> {
        std::mem::take(&mut self.apply_edits)
    }

    pub fn reply_apply_edit(&mut self, id: Value, applied: bool) {
        self.reply(id, json!({"applied": applied}));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn methods(msgs: &[Value]) -> Vec<&str> {
        msgs.iter().filter_map(|m| m.get("method").and_then(Value::as_str)).collect()
    }

    #[test]
    fn sync_tracker_buffers_before_initialize_and_opens_once_with_latest_text() {
        let mut tr = SyncTracker::default();
        let uri = "file:///c:/Work%20Dir/Main.rs";
        let (changed, pre) = tr.sync(uri, "rust", "fn a() {}");
        assert!(changed);
        assert!(pre.is_empty(), "no notifications may be sent before initialize reply: {pre:?}");
        let (_, pre2) = tr.sync(uri, "rust", "fn b() {}");
        assert!(pre2.is_empty());

        let init_msgs = tr.on_initialized(false);
        assert_eq!(methods(&init_msgs), vec!["initialized", "textDocument/didOpen"]);
        let open = &init_msgs[1];
        assert_eq!(open.pointer("/params/textDocument/uri").and_then(Value::as_str), Some(uri), "didOpen must keep the exact original URI");
        assert_eq!(open.pointer("/params/textDocument/text").and_then(Value::as_str), Some("fn b() {}"), "didOpen carries the latest buffered text");
        assert_eq!(open.pointer("/params/textDocument/languageId").and_then(Value::as_str), Some("rust"));
        assert_eq!(open.pointer("/params/textDocument/version").and_then(Value::as_i64), Some(1));

        // Calling on_initialized twice never re-opens already announced documents.
        assert!(tr.on_initialized(false).is_empty());
        assert!(tr.sync(uri, "rust", "fn b() {}").1.is_empty());
    }

    #[test]
    fn sync_tracker_close_before_open_sends_no_did_close_or_later_did_open() {
        let mut tr = SyncTracker::default();
        let uri = "file:///tmp/short-lived.rs";
        tr.sync(uri, "rust", "x");
        assert!(tr.close_doc(uri).is_none(), "didClose without prior didOpen is forbidden");
        assert!(tr.on_initialized(false).iter().all(|m| m.get("method").and_then(Value::as_str) != Some("textDocument/didOpen")));
    }

    #[test]
    fn sync_tracker_post_init_close_and_incremental_vs_full_change() {
        let mut inc = SyncTracker::default();
        inc.on_initialized(false);
        inc.sync("file:///tmp/a.rs", "rust", "alpha beta\n");
        let (_, ch) = inc.sync("file:///tmp/a.rs", "rust", "ALPHA beta\n");
        assert_eq!(methods(&ch), vec!["textDocument/didChange"]);
        assert_eq!(ch[0].pointer("/params/textDocument/version").and_then(Value::as_i64), Some(2));
        assert!(ch[0].pointer("/params/contentChanges/0/range").is_some(), "incremental sync sends ranges");
        assert_eq!(ch[0].pointer("/params/contentChanges/0/text").and_then(Value::as_str), Some("ALPHA"));

        let mut full = SyncTracker::default();
        full.on_initialized(true);
        full.sync("file:///tmp/a.rs", "rust", "alpha\n");
        let (_, chf) = full.sync("file:///tmp/a.rs", "rust", "alpha2\n");
        assert_eq!(chf[0].pointer("/params/contentChanges/0/text").and_then(Value::as_str), Some("alpha2\n"));
        assert!(chf[0].pointer("/params/contentChanges/0/range").is_none(), "full sync (textDocumentSync: 1) must not send range");

        let close = inc.close_doc("file:///tmp/a.rs");
        assert_eq!(close.as_ref().and_then(|m| m.get("method")).and_then(Value::as_str), Some("textDocument/didClose"));
        assert!(inc.close_doc("file:///tmp/a.rs").is_none(), "closing twice sends only one didClose");
    }

    #[test]
    fn sync_tracker_keeps_per_document_language_id() {
        let mut tr = SyncTracker::default();
        tr.sync("file:///tmp/a.h", "c", "int a;");
        tr.sync("file:///tmp/b.hpp", "cpp", "int b;");
        let msgs = tr.on_initialized(false);
        let opens: Vec<&Value> = msgs.iter().filter(|m| m.get("method").and_then(Value::as_str) == Some("textDocument/didOpen")).collect();
        assert_eq!(opens.len(), 2);
        let ids: Vec<&str> = opens.iter().filter_map(|m| m.pointer("/params/textDocument/languageId").and_then(Value::as_str)).collect();
        assert!(ids.contains(&"c") && ids.contains(&"cpp"), "languageId per document preserved: {ids:?}");
    }
}
