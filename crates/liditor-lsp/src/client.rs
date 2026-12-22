//! One language-server process: JSON-RPC framing over stdio, request/response correlation,
//! document synchronization and capability tracking. Nothing here depends on Rune or the UI.
//!
//! 中文模块导读（LSP 客户端核心：进程、线程、协议帧与同步状态机）：
//! - 通信模型：每个语言服务器是一个独立的操作系统子进程（如 `rust-analyzer`、`pyright-langserver`），通过标准输入/输出管道（stdio）收发 JSON-RPC 2.0 消息。
//! - 线程模型（答辩必问）：UI 主线程绝不能阻塞在管道读取上！`spawn` 启动时另起**两个后台线程**：`writer` 线程阻塞监听 mpsc channel `rx` 把 JSON 写进子进程 stdin；`reader` 线程从子进程 stdout 按 `Content-Length` 帧解析 JSON，塞进共享队列 `inbox`（`Arc<Mutex<Vec<Value>>>`）并调用 `wake()` 唤醒 UI。UI 每帧调用非阻塞的 `pump()` 把 `inbox` 排空处理。
//! - 三级消息结构（`pump` 内严格区分）：① 服务器发来的请求（有 `method` 也有 `id`，如 `workspace/configuration`，客户端必须回复 `id` 响应）；② 服务器通知（有 `method` 无 `id`，如 `publishDiagnostics` 推送诊断）；③ 请求响应（只有 `id` 没有 `method`，按 `id` 在 `pending` 表里查出当初发的 `kind` 与目标 `uri`）。
//! - 文档同步由 `SyncTracker` 状态机专门把关：握手完成前绝不发送 `textDocument/didOpen`，先缓存最新文本，收到 `initialize` 响应后补发 `initialized` + `didOpen`。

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
/// 请求类型标签枚举：发请求时在 `self.pending` 中记录 `id -> PendingReq { kind, uri }`，因为 LSP 响应**乱序返回**且响应体本身不重复 method 名，必须靠请求时的 `id` 反查这是跳转还是补全请求。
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
/// 交给 UI 层处理的已配对响应：`id` 请求号、`kind` 请求类型、`result` 结果 JSON、`error` 错误（若有）、`uri` 发起请求时的目标文件 URI（供上层校验响应是否还对应现在的文档/光标）。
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
/// 在途请求的簿记信息：`kind` 用来决定响应该怎么解析，`uri` 记录这个请求最初是为哪个文件发的。
struct PendingReq {
    kind: PendingKind,
    uri: Option<String>,
}

#[derive(Clone, Debug)]
/// `SyncTracker` 为每个打开文档维护的同步账本：当前最新文本 `text`、上次已发给服务器的文本 `last_sent`、递增版本号 `version`、是否已向服务器发过 `didOpen`（`announced`）。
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
/// LSP 文档生命周期同步状态机：严格遵守 LSP 协议顺序约束（initialize 响应前禁止发送任何 `textDocument/*` 通知；未 `didOpen` 的文档不能发 `didChange`/`didClose`）。
/// `initialized` 标志握手是否完成；`full_sync` 表示服务器是否只支持全量文本同步（`textDocumentSync == 1`）。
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
    /// 状态机核心入口：传入编辑器当前全文，产出是否需要刷新 UI 以及**本次要发给服务器的通知消息列表**。
    /// 三种情况：① 握手未完成：只更新内部缓存文本，`return (..., Vec::new())` 一条通知都不发！② 握手完成但本文档还没 `didOpen`：构造 `didOpen`（带最新全文）并置 `announced = true`。③ 已打开且文本变化：`version += 1`，按服务器能力选择全量替换或增量区间替换（`text_diff` 算最小改动区间并换算成 UTF-16 起止坐标）。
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

        // 握手未完成直接返回空消息列表——这是 LSP 规范硬性要求，也是当初修复「打开文件过早导致语言服务器报错/状态错乱」的关键行。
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
            // 增量同步（Incremental Sync）：算出自上次发给服务器以来变化的最小字节区间，用旧文本 `st.last_sent` 的坐标系换算起止行列（LSP 规定 range 是相对**上一次版本**文本的坐标，千万别用新文本算！）。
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
    /// 收到 `initialize` 成功响应时调用：标记握手完成，生成协议要求的 `initialized` 通知，然后按 URI 排序把之前缓存的所有未公告文档依次补发 `didOpen`（附带缓存的最新文本）。
    /// 幂等保护：若已经 `initialized` 则直接返回空列表，重复调用不会重复打开文档。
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

    /// 关闭文档：从账本移除；只有「握手已完成且此前确实发过 didOpen」才返回 `didClose` 通知，否则不发（避免服务器收到从未打开过的文档关闭报错）。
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
/// 一个已拉起的语言服务器连接句柄（每个 LSP 服务器配置/实例对应一个 `LspClient`）。
/// `caps` 是服务器能力表（支持补全/跳转/格式化哪些特性、触发字符是什么）；`inbox`/`out` 是与后台读写线程通信的通道；`pending` 记录在途请求；`sync_state` 管理文档同步。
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
/// 构造发给语言服务器的客户端能力声明 JSON（`initialize` 请求的一部分）。服务器会根据这个声明决定开启哪些功能以及用什么格式返回数据。
/// 重点字段：显式声明 `"positionEncodings": ["utf-16"]`（全链路统一用 UTF-16 坐标）、支持 `WorkspaceEdit.documentChanges`（含 create/rename/delete 文件操作）、补全支持 snippet 片段与 `additionalTextEdits`（自动 import 依赖此能力！）以及 `codeAction` 懒加载 resolve。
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
    /// 拉起语言服务器子进程并启动后台读写线程。
    /// 细节：① Windows 下若程序是 `.cmd`/`.bat` 包装脚本，需包一层 `cmd /c` 启动，并用 `hidden_command` 避免弹出黑色命令行窗口（`CREATE_NO_WINDOW`）；② stdin/stdout 管道接管，stderr 丢弃（或另行处理）防止管道缓冲区塞满卡死服务器。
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
        // 后台写线程：独占子进程 stdin 句柄，从 channel `rx` 收消息写出去——UI 主线程只管往 channel `send`（瞬时非阻塞），永不直接阻塞写管道。
        std::thread::spawn(move || writer(stdin, rx));
        let inbox_bg = inbox.clone();
        let alive_bg = alive.clone();
        // 后台读线程：独占子进程 stdout 句柄循环解析帧，收到消息放进 `inbox` 并回调 `wake()` 通知 UI 重绘/轮询。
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

    /// 发送 JSON-RPC 请求（区别于通知：请求带自增 `id`，期待响应）。分配新 `id`，从参数里提取 `/textDocument/uri` 记录发起文件，登记进 `pending` 表，然后把 JSON 推到写线程 channel。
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
    /// 发送 `initialize` 握手请求：带上工作区根路径/URI、客户端名称版本和能力声明。响应回来后由 `pump` 解析 `ServerCaps` 并触发 `on_initialized` 补发缓存的 `didOpen`。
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
    /// 发送 `textDocument/didSave` 通知（告知服务器文件已存盘，某些 linter 如 eslint 会据此重跑检查）；若文档尚未 `didOpen` 则跳过。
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
    /// 优雅关闭语言服务器：先发 `shutdown` 请求，再发 `exit` 通知（LSP 标准两步关闭流程）。
    pub fn shutdown(&mut self) {
        self.send_request("shutdown", Value::Null, PendingKind::Other);
        self.notify("exit", Value::Null);
    }

    // ---------------------------------------------------------------- mail

    /// Drain messages from the reader thread: answer server requests, collect responses and
    /// store published diagnostics. Returns true when something the app cares about arrived.
    /// 非阻塞消息泵（UI 主线程每帧调用）：把后台读线程攒在 `inbox` 里的消息一次性 drain 出来逐条处理，返回 `changed` 告诉 UI 是否有状态变化需要重绘。
    /// 三类消息路由：带 `method` 且带 `id` → 服务器向客户端发起的**请求**（如服务器问配置、请求执行 `workspace/applyEdit` 批量改文件，必须回复响应否则服务器会干等）；带 `method` 无 `id` → **通知**（主要是诊断推送）；无 `method` 有 `id` → **请求响应**，用 `id` 从 `pending` 移除对应请求恢复 `kind` 和原始 `uri`，若为 `initialize` 响应还要解析 `caps` 并触发 `on_initialized`。
    /// 对不认识的反向请求回标准错误码 `-32601`（Method not found），遵循 JSON-RPC 规范，不让服务器干等超时。
    pub fn pump(&mut self) -> bool {
        let messages: Vec<Value> = self.inbox.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        let mut changed = false;
        for m in messages {
            let method = m.get("method").and_then(Value::as_str);
            if let Some(method) = method {
                // 判定为「服务器发给客户端的请求」（例如 clangd/pyright 主动问 `workspace/configuration` 要配置）。这类消息必须回 `reply` 带相同 `id`！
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
                // 请求响应按 `id` 配对：从 `pending` 移除并取出当初的 `kind` 与 `uri`；若早已超时/取消不在表里，安全忽略。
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

    /// 用 `std::mem::take` 把暂存区里的响应一次性「搬走」（留一个空 Vec 在原处），O(1) 无逐元素拷贝，避免每帧克隆分配。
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

/// 析构兜底：当 `LspClient` 被丢弃（如关闭工作区/退出编辑器）时自动 `kill()` 子进程并 `wait()` 回收僵尸进程，防止语言服务器变孤儿进程残留后台占 CPU。
impl Drop for LspClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 后台写线程循环：从 mpsc 接收端 `rx` 阻塞取 JSON 值，序列化成紧凑字符串，按 LSP 规定的帧格式写出 `Content-Length: <字节数>\r\n\r\n<JSON正文>` 并 `flush`。
/// 答辩考点：`body.len()` 在 Rust 里返回的是 **UTF-8 字节数**而非字符数——LSP 的 `Content-Length` 明确规定按字节数算！含中文时若写成字符数服务器分帧就会错位卡死。
fn writer(mut w: impl Write, rx: Receiver<Value>) {
    for msg in rx {
        let body = msg.to_string();
        if write!(w, "Content-Length: {}\r\n\r\n{}", body.len(), body).is_err() {
            return;
        }
        let _ = w.flush();
    }
}

/// 后台读线程循环：严格按「读 HTTP 风格头行 → 解析 `Content-Length` → 读到空行（`\r\n`）头结束 → `read_exact` 精确读取指定字节数的正文 → 解析 JSON 入队并 `wake()`」协议拆帧。
/// 为什么必须用 `read_exact` 而不能用 `read_line` 读 JSON？因为 JSON 字符串里可能含有 `\n` 换行符或任意中文多字节字符，只有按字节数 `read_exact` 才能精确读完一个完整 JSON 包不串包！
/// 容错：管道 EOF（`Ok(0)`）或读取错误说明服务器进程退出/崩溃，置 `alive = false` 并唤醒 UI（让界面提示「语言服务器已退出」）后退出线程。
fn reader(r: impl Read, inbox: Arc<Mutex<Vec<Value>>>, alive: Arc<AtomicBool>, wake: Wake) {
    let mut r = BufReader::new(r);
    loop {
        let mut len = 0usize;
        // 内层循环逐行读帧头，直到遇到空行（`trimmed.is_empty()`）且已见过 `Content-Length` 头（`saw_header`）才结束，接下来紧跟的就是 JSON 字节流。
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
        // 分配恰好 `len` 字节缓冲区并用 `read_exact` 读满（`read_exact` 内部会自动循环直到读满或遇到 EOF，处理 TCP/管道分包问题）。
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
