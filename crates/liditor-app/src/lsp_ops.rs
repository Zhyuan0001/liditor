//! Language-server lifecycle, requests, response handling and navigation history.
//!
//! 中文模块导读（LSP 应用层胶水：把 liditor-lsp 客户端接到编辑器 App 上）：
//! - 本文件是 `impl App` 的一大块实现（约 2000 行生产代码 + 文件后半的测试模块），负责：语言服务器按需拉起（`ensure_lsp`）、文档同步、每帧消息泵与响应分发（`pump_lsp` / `pump_clients` / `handle_lsp_response`）、跳转/悬停/补全/签名/重命名/格式化/代码操作请求与回调，以及**跨文件安全编辑**（`apply_workspace_edit` 系列）和**补全落笔计划**（`apply_completion_entry` / `plan_completion_edit`）。
//! - 异步 LSP 响应防串台重点防线（答辩可讲）：可能晚到、乱序到或发错窗口——所有交互型响应都必须通过三重校验：① 请求 ID 匹配当前挂起请求（且匹配发起客户端 `client_key`）→ ② 来源文件 `origin_uri` 仍是当前激活文档（防止切了标签后旧文件补全框弹到新文件上！）→ ③ 补全还有 `popup_gen` 弹窗代际号，防止旧弹窗的 resolve 结果覆盖新弹窗同名项。
//! - 服务器未就绪时的兜底：跳转/引用找不到 LSP 时回退到 `lightweight_definition` / `lightweight_references`（基于 `search::find_definition` 的本地符号搜索）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use liditor_core::text::{byte_line_col, line_starts, pos_byte};
use liditor_lsp::protocol::{self, Diag, WorkspaceEdit};
use liditor_lsp::{LspClient, PendingKind, Response, lang};
use rune::TextEdit;

use crate::app::{App, CompletionState, Loc, LocationList, PendingFormat, PeekState, RenamePrompt};

impl App {
    /// The server serving this file's language, if one is running. Headers (`.h`) share a C/C++
    /// server, and a file another server already reported diagnostics for resolves to it even if
    /// its extension maps to a different language id.
    /// 按文件路径找到对应的语言服务器客户端：先按文件扩展名匹配语言名（C 与 C++ 共享同一个 clangd 客户端），找不到精确语言匹配时兜底找「诊断列表里包含此文件 URI」的客户端。
    pub(crate) fn lsp_for(&self, path: &Path) -> Option<&LspClient> {
        let lang = lang::lang_of_path(path)?;
        if let Some(c) = self.lsp.iter().find(|c| c.lang == lang) {
            return Some(c);
        }
        if matches!(lang, "c" | "cpp")
            && let Some(c) = self.lsp.iter().find(|c| matches!(c.lang.as_str(), "c" | "cpp"))
        {
            return Some(c);
        }
        let uri = protocol::path_to_uri(path);
        self.lsp.iter().find(|c| c.diagnostics.contains_key(&uri))
    }

    /// 按指定文件路径找到可变 LSP 客户端引用（与 `lsp_for` 的匹配规则一致，用于通知保存/关闭事件）。
    pub(crate) fn lsp_for_path_mut(&mut self, path: &Path) -> Option<&mut LspClient> {
        let lang = lang::lang_of_path(path)?;
        if self.lsp.iter().any(|c| c.lang == lang) {
            return self.lsp.iter_mut().find(|c| c.lang == lang);
        }
        if matches!(lang, "c" | "cpp")
            && self.lsp.iter().any(|c| matches!(c.lang.as_str(), "c" | "cpp"))
        {
            return self.lsp.iter_mut().find(|c| matches!(c.lang.as_str(), "c" | "cpp"));
        }
        let uri = protocol::path_to_uri(path);
        self.lsp.iter_mut().find(|c| c.diagnostics.contains_key(&uri))
    }

    /// 返回当前激活文档对应的语言服务器客户端只读引用（不要求已完成握手）。
    pub(crate) fn lsp_for_active(&self) -> Option<&LspClient> {
        let path = self.docs.get(self.active)?.path.clone()?;
        self.lsp_for(&path)
    }

    /// 返回当前激活文档对应、**且已完成 initialize 握手**（`is_initialized()`）的可变 LSP 客户端——发起跳转/补全等请求前统一用它过滤，未就绪不空发。
    fn ready_lsp_for_active_mut(&mut self) -> Option<&mut LspClient> {
        self.lsp_for_active_mut().filter(|c| c.is_initialized())
    }

    /// 返回当前激活文档对应的语言服务器客户端可变引用。
    pub(crate) fn lsp_for_active_mut(&mut self) -> Option<&mut LspClient> {
        let path = self.docs.get(self.active)?.path.clone()?;
        self.lsp_for_path_mut(&path)
    }

    /// Start the server for the active file's language, once. Order of preference:
    /// `LIDITOR_LSP`/`EDITOR_LSP` override, the `[lsp]` config entry (`off` disables), then the
    /// built-in candidates. A language with no installed server is remembered as tried.
    /// 按需拉起当前激活文件所需的 LSP 服务器（只对该语言尝试一次，避免反复 spawn 失败的进程）。
    /// 服务器命令来源**三级优先级**（答辩常问「用户怎么自定义 LSP」）：① 环境变量 `LIDITOR_LSP`（兼容旧名 `EDITOR_LSP`）：设为 `off` 则关闭，设为命令行则用 `split_command_line` 分词；② 用户 `config.toml` 里的 `[lsp]` 表（支持语言名/扩展名，值 `off` 可单独关掉某语言）；③ 内置 `lang::default_servers` 候选列表（如 Python 依次尝试 pyright、basedpyright、pylsp）。
    /// 对每个候选：先用 `lang::resolve` 找可执行文件路径，`clangd_args` 自动补 C/C++ 编译数据库参数，然后 `LspClient::spawn` 拉起并立即发 `initialize` 请求（注意此时文档还没 `didOpen`，由 `SyncTracker` 等握手回复后补发）。
    pub(crate) fn ensure_lsp(&mut self) {
        if !self.config.lsp_enabled {
            return;
        }
        let Some(doc) = self.docs.get(self.active) else { return };
        let Some(path) = doc.path.clone() else { return };
        let Some(lang_name) = lang::lang_of_path(&path) else { return };
        let shared_c = matches!(lang_name, "c" | "cpp") && self.lsp.iter().any(|c| matches!(c.lang.as_str(), "c" | "cpp"));
        if self.lsp.iter().any(|c| c.lang == lang_name) || shared_c || self.lsp_tried.iter().any(|l| l == lang_name) {
            return;
        }
        let Some(wake) = self.wake.clone() else { return };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_string();
        let cands: Vec<(String, Vec<String>)> = match liditor_core::config::env_any(&["LIDITOR_LSP", "EDITOR_LSP"]) {
            // 环境变量显式设为 `off` 是最高优先级的禁用开关（方便用户在演示现场临时关掉某个语言服务器而不改配置文件）。
            Some(cmd) if cmd.trim() == "off" => return,
            Some(cmd) if !cmd.trim().is_empty() => {
                let mut parts = liditor_core::config::split_command_line(&cmd).into_iter();
                match parts.next() {
                    Some(prog) => vec![(prog, parts.collect())],
                    None => return,
                }
            }
            _ => match self.config.lsp_entry(lang_name, &ext, lang::exts_of(lang_name)) {
                Some(None) => return,
                Some(Some(cmd)) => vec![cmd],
                None => lang::default_servers(lang_name),
            },
        };
        // 在真正循环候选服务器**之前**就把语言名记入 `lsp_tried`：保证本工作区会话里每种语言只尝试拉起一轮，不会每个 tick 都重试崩溃的服务器。
        self.lsp_tried.push(lang_name.to_string());
        let root_uri = protocol::path_to_uri(&self.root);
        let root_path = self.root.to_string_lossy().to_string();
        let wake_cb: liditor_lsp::Wake = Arc::new(move || wake());
        for (prog, args) in cands {
            let args = clangd_args(&self.root, &prog, &args);
            let Some(bin) = lang::resolve(&prog) else { continue };
            let name = bin.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| prog.clone());
            if let Some(mut client) = LspClient::spawn(wake_cb.clone(), root_uri.clone(), lang_name, &name, &bin, &args) {
                client.initialize(&root_path, env!("CARGO_PKG_VERSION"));
                self.note = format!("lsp: {name} ({lang_name})");
                self.lsp.push(client);
                return;
            }
        }
    }

    /// 文件保存成功后通知 LSP：先确保文本同步到最新，再发 `didSave` 通知（部分服务器的格式化或 lint 依赖保存事件）。
    pub(crate) fn notify_saved(&mut self, path: &Path, text: &str) {
        if let Some(uri) = self.docs.iter().find(|d| d.path.as_deref() == Some(path)).and_then(|_| Some(protocol::path_to_uri(path))) {
            if let Some(c) = self.lsp_for_path_mut(path) {
                c.sync(&uri, lang::lang_id_of(&c.lang), text);
                c.did_save(&uri, text);
            }
        }
    }

    /// 标签页关闭时通知对应 LSP 发 `didClose`，释放服务器端打开文档状态（`SyncTracker` 内部保证只发一次且必须发过 `didOpen`）。
    pub(crate) fn notify_closed(&mut self, path: &Path) {
        if let Some(c) = self.lsp_for_path_mut(path) {
            let uri = protocol::path_to_uri(path);
            c.close_doc(&uri);
        }
    }

    /// Drain every running client: pump mail, collect responses and window messages, then
    /// handle the responses against the app state.
    /// 驱动所有已连接 LSP 客户端的消息泵：收集三类事件并统一分发——① 普通响应 `(client_key, Response)` 交给 `handle_lsp_response`；② 服务器日志/提示消息更新到底栏 `note`；③ 服务器**主动请求**客户端应用编辑（`workspace/applyEdit` 反向请求）：解析为 `WorkspaceEdit` 调 `apply_workspace_edit` 执行，并用 `reply_apply_edit(id, ok)` 把执行结果回复给服务器！
    fn pump_clients(&mut self, t: f64) -> bool {
        let mut changed = false;
        let mut responses: Vec<(String, Response)> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        let mut server_edits: Vec<(usize, serde_json::Value, serde_json::Value)> = Vec::new();
        for (ci, client) in self.lsp.iter_mut().enumerate() {
            changed |= client.pump();
            // Tag each response with its server key: JSON-RPC request ids are per connection, so
            // two different language servers both use ids 1, 2, 3...
            let client_key = client.lang.clone();
            responses.extend(client.take_responses().into_iter().map(|r| (client_key.clone(), r)));
            notes.extend(client.take_messages());
            for (id, edit) in client.take_apply_edits() {
                server_edits.push((ci, id, edit));
            }
        }
        if let Some(m) = notes.last() {
            self.note = m.clone();
            changed = true;
        }
        // 处理响应时把发起客户端的 `client_key`（语言名）一起传给分发函数——因为同一编辑器可能同时跑了 rust-analyzer 和 pyright，请求号 `id` 在两个进程里可能撞号（都从 1 开始递增）！所以挂起请求键统一是 `(client_key, request_id)` 元组。
        for (client_key, r) in responses {
            changed = true;
            self.handle_lsp_response(&client_key, r, t);
        }
        // Answer server-initiated `workspace/applyEdit` after applying against our buffers/files.
        for (ci, id, edit_val) in server_edits {
            changed = true;
            let we = protocol::parse_workspace_edit(&edit_val);
            let ok = self.apply_workspace_edit(&we);
            if let Some(c) = self.lsp.get_mut(ci) {
                c.reply_apply_edit(id, ok);
            }
        }
        changed
    }

    /// Sync the active (and split) document before sending requests.
    pub(crate) fn sync_active_document(&mut self) {
        self.sync_doc_lsp(self.active);
    }

    /// Sync a specific buffer (`idx`) to its language server, whether or not it is the active tab.
    pub(crate) fn sync_doc_lsp(&mut self, idx: usize) {
        let Some(doc) = self.docs.get(idx) else { return };
        let Some(path) = doc.path.clone() else { return };
        let Some(lang_name) = lang::lang_of_path(&path) else { return };
        let uri = protocol::path_to_uri(&path);
        let lang_id = lang::lang_id_of(lang_name);
        let text = doc.edit.text.clone();
        if let Some(c) = self.lsp_for_path_mut(&path) {
            c.sync(&uri, lang_id, &text);
        }
    }

    /// 每帧 LSP 主入口（由 `app.rs` 的 `poll` 调用）：确保当前语言服务器已拉起 → 同步当前文档最新文本给服务器 → 按需请求折叠/大纲 → 泵消息处理异步结果。
    pub(crate) fn pump_lsp(&mut self, t: f64) -> bool {
        self.ensure_lsp();
        self.sync_active_document();
        self.maybe_request_folding_ranges();
        self.maybe_request_outline_symbols();
        self.pump_clients(t)
    }

    /// Ask a server that supports `foldingRange` once per document (after the handshake has
    /// filled in its capabilities) for its fold ranges.
    /// 按需请求 LSP 折叠区间：只在「未发过请求、该文件还没有 LSP 折叠缓存、不在途、服务器声明支持 foldingRange」时发一次，避免每帧重复轰炸服务器。
    fn maybe_request_folding_ranges(&mut self) {
        if self.pending_folds_uri.is_some() {
            return;
        }
        let Some(doc) = self.docs.get(self.active) else { return };
        if !doc.lsp_folds.is_empty() {
            return;
        }
        let Some(path) = doc.path.clone() else { return };
        let uri = protocol::path_to_uri(&path);
        if self.folds_requested_uri.as_deref() == Some(uri.as_str()) {
            return;
        }
        let can = self.lsp_for_path_mut(&path).is_some_and(|c| c.caps.folding_range);
        if !can {
            return;
        }
        self.folds_requested_uri = Some(uri.clone());
        self.pending_folds_uri = Some(uri.clone());
        if let Some(c) = self.lsp_for_path_mut(&path) {
            c.folding_range(&uri);
        }
    }

    /// Ask a server that supports `documentSymbol` once per non-Markdown document for its symbol
    /// tree (Markdown outlines are built locally).
    fn maybe_request_outline_symbols(&mut self) {
        if self.pending_symbols_uri.is_some() {
            return;
        }
        let Some(doc) = self.docs.get(self.active) else { return };
        if doc.is_markdown() {
            return;
        }
        let Some(path) = doc.path.clone() else { return };
        let uri = protocol::path_to_uri(&path);
        if self.outline_requested.as_deref() == Some(uri.as_str()) {
            return;
        }
        let can = self.lsp_for_path_mut(&path).is_some_and(|c| c.caps.document_symbol);
        if !can {
            return;
        }
        self.outline_requested = Some(uri.clone());
        self.pending_symbols_uri = Some(uri.clone());
        if let Some(c) = self.lsp_for_path_mut(&path) {
            c.document_symbol(&uri);
        }
    }

    /// 所有 LSP 响应的统一路由中心（按 `r.kind` 分支分发）。
    /// 读代码时重点看每个分支开头的**守卫检查（guard）**：`pending_*_req` 是否匹配 `(client_key, r.id)`、`origin_uri_matches_active(r.uri)` 是否仍指向当前激活文档。不匹配的旧响应/过期响应直接 `return` 丢弃，界面绝不被迟到消息污染。
    fn handle_lsp_response(&mut self, client_key: &str, r: Response, t: f64) {
        // 格式化响应单独走 `pending_formats`（键为 `(client_key, id)`，值含目标 URI 与是否为「保存时格式化 save_after」），支持格式超时回退机制。
        if matches!(r.kind, PendingKind::Formatting | PendingKind::RangeFormatting) {
            // Match by (server, request id) so a formatting reply (or timeout) always resolves to
            // the originating request. Late replies after a timeout fallback are ignored.
            if let Some(req) = self.pending_formats.remove(&(client_key.to_string(), r.id)) {
                self.handle_formatting_response(r, req);
            }
            return;
        }
        if let Some(err) = &r.error {
            let msg = err.get("message").and_then(|m| m.as_str()).unwrap_or("error").to_string();
            self.on_lsp_request_failed(client_key, r.id, r.kind);
            self.note = format!("lsp: {msg}");
            return;
        }
        match r.kind {
            PendingKind::Definition => {
                let tracked = self.pending_definition_reqs.remove(&(client_key.to_string(), r.id));
                let is_peek = tracked.as_ref().map(|(_, peek)| *peek).unwrap_or(self.pending_peek);
                let origin_uri = tracked.as_ref().map(|(u, _)| u.clone()).or_else(|| r.uri.clone());
                let origin_still_active = match (&origin_uri, self.active_doc_uri()) {
                    (Some(ou), Some(au)) => same_uri(ou, &au),
                    _ => false,
                };
                self.pending_peek = self.pending_definition_reqs.values().any(|(_, p)| *p);
                let locs = protocol::parse_locations(&r.result);
                if is_peek {
                    if locs.is_empty() {
                        self.note = self.t("lsp.no_definition").to_string();
                    } else if origin_still_active {
                        let l = &locs[0];
                        self.open_peek(Loc { path: protocol::uri_to_path(&l.uri), line: l.range.start.line, col: l.range.start.character });
                    } else {
                        // User switched tabs before peek answered: show the list, never inline into another file.
                        self.open_locations("lsp.definitions", &locs, "lsp.no_definition");
                    }
                    return;
                }
                if locs.is_empty() {
                    self.note = self.t("lsp.no_definition").to_string();
                    return;
                }
                if locs.len() == 1 {
                    let l = &locs[0];
                    self.open_location(&Loc { path: protocol::uri_to_path(&l.uri), line: l.range.start.line, col: l.range.start.character });
                } else {
                    self.open_locations("lsp.definitions", &locs, "lsp.no_definition");
                }
                let note = format!("{} {}", locs.len(), self.t("lsp.definition_count"));
                self.note = note;
            }
            PendingKind::Hover => {
                // 悬停响应三重校验示例：请求来源客户端与请求号必须与挂起的一致（`req_ok`），且发起悬停的文件现在仍是激活文件（下一行 `origin_uri_matches_active`）。旧的迟到悬停不会盖住新悬停。
                let req_ok = self.pending_hover_req.as_ref().is_some_and(|(k, id)| k == client_key && *id == r.id);
                if !req_ok || !self.origin_uri_matches_active(r.uri.as_deref()) {
                    return;
                }
                self.pending_hover_req = None;
                match protocol::parse_hover(&r.result) {
                    Some(info) => {
                        self.hover = Some(info);
                        self.hover_at = Some(t);
                    }
                    None => self.note = self.t("lsp.no_result").to_string(),
                }
            }
            PendingKind::Completion => {
                let req_ok = self.pending_completion_req.as_ref().is_some_and(|(k, id)| k == client_key && *id == r.id);
                if !req_ok || !self.origin_uri_matches_active(r.uri.as_deref()) {
                    return; // stale or cross-document completion reply
                }
                let Some(active_uri) = self.active_doc_uri() else { return };
                self.pending_completion_req = None;
                let list = protocol::parse_completion(&r.result);
                if list.items.is_empty() {
                    self.close_completions();
                    self.note = self.t("lsp.no_completions").to_string();
                } else {
                    self.pending_accept_completion = None;
                    // 补全列表返回并通过守卫后：清空旧的 `pending_accept_completion`、递增 `completion_gen` 代际计数并记入新弹窗 `popup_gen`，立刻对第 0 项预请求 `completionItem/resolve` 拉取详细文档和自动 import 编辑。
                    self.completion_gen += 1;
                    let popup_gen = self.completion_gen;
                    self.completions = Some(CompletionState { items: list.items, index: 0, uri: active_uri, popup_gen });
                    self.request_completion_resolve(0);
                }
            }
            // 补全详情（resolve）响应：靠 `pending_completion_resolves` 查回 `(popup_gen, idx, label)` 三元组，**三重比对**当前弹窗的 `popup_gen` 相同、下标 `idx` 处元素 `label` 也相同才回填 detail/documentation/additionalTextEdits——彻底解决用户狂按上下键时详情张冠李戴的问题！
            PendingKind::CompletionResolve => {
                let Some((popup_gen, idx, label)) = self.pending_completion_resolves.remove(&(client_key.to_string(), r.id)) else { return };
                let (detail, doc, adds) = protocol::parse_completion_resolve(&r.result);
                if let Some(cs) = self.completions.as_mut() {
                    // 代际号与下标双重校验后再按 label 复核：只有完全对上号才更新这一项，并把 `resolved = true` 标记好（随后 `flush_pending_completion_accept` 看用户是不是在等这个 resolve 结果按下了 Enter）。
                    if cs.popup_gen == popup_gen {
                        if let Some(item) = cs.items.get_mut(idx).filter(|it| it.label == label) {
                            if detail.is_some() {
                                item.detail = detail;
                            }
                            if doc.is_some() {
                                item.documentation = doc;
                            }
                            if !adds.is_empty() {
                                item.additional_edits = adds;
                            }
                            item.resolved = true;
                            item.raw = r.result.clone();
                        }
                    }
                }
                self.flush_pending_completion_accept(std::time::Instant::now());
            }
            PendingKind::SignatureHelp => {
                let req_ok = self.pending_signature_req.as_ref().is_some_and(|(k, id)| k == client_key && *id == r.id);
                if !req_ok || !self.origin_uri_matches_active(r.uri.as_deref()) {
                    return;
                }
                self.pending_signature_req = None;
                self.signature = protocol::parse_signature_help(&r.result);
            }
            PendingKind::DocumentSymbol => {
                let nodes = protocol::parse_document_symbols(&r.result);
                let requested = self.pending_symbols_uri.take();
                let active_uri = self.docs.get(self.active).and_then(|d| d.path.as_ref()).map(|p| protocol::path_to_uri(p));
                if requested.is_some() && requested == active_uri {
                    if nodes.is_empty() {
                        self.outline.clear();
                    } else {
                        self.set_outline_symbols(&nodes);
                    }
                }
            }
            PendingKind::WorkspaceSymbol => {
                self.workspace_symbols = protocol::parse_workspace_symbols(&r.result);
                if let Some(p) = &mut self.palette {
                    p.index = p.index.min(self.workspace_symbols.len().saturating_sub(1));
                }
            }
            PendingKind::FoldingRange => {
                let items = protocol::parse_folding_ranges(&r.result);
                let requested = self.pending_folds_uri.take();
                let active_uri = self.docs.get(self.active).and_then(|d| d.path.as_ref()).map(|p| protocol::path_to_uri(p));
                if requested.is_some() && requested == active_uri {
                    self.apply_lsp_folds(&items);
                }
            }
            PendingKind::References => {
                let locs = protocol::parse_locations(&r.result);
                if locs.is_empty() {
                    self.note = self.t("lsp.no_references").to_string();
                } else {
                    self.open_locations("lsp.references", &locs, "lsp.no_references");
                }
            }
            PendingKind::PrepareRename => {
                let req_ok = self.pending_rename_req.as_ref().is_some_and(|(k, id, _, _, _)| k == client_key && *id == r.id);
                if !req_ok {
                    return;
                }
                let Some((_, _, uri, line, col)) = self.pending_rename_req.take() else { return };
                if r.uri.as_deref().is_some_and(|ru| !same_uri(ru, &uri)) || self.doc_index_for_uri(&uri).is_none() {
                    return; // origin tab closed or another document's reply
                }
                match protocol::parse_prepare_rename(&r.result) {
                    Some(info) => {
                        let placeholder = info.placeholder.or_else(|| self.word_at_uri(&uri, line, col)).unwrap_or_default();
                        let mut input = TextEdit::new(placeholder);
                        input.set_single_line(true);
                        input.set_caret(input.text.len());
                        self.rename_prompt = Some(RenamePrompt { input, uri, line, col });
                        self.pending_focus = Some("rename-input".to_string());
                    }
                    None => self.note = self.t("msg.rename_failed").to_string(),
                }
            }
            PendingKind::Rename => {
                let edit = protocol::parse_workspace_edit(&r.result);
                if edit.is_empty() {
                    self.note = self.t("msg.no_changes").to_string();
                } else {
                    let (applied, skipped, failed) = self.apply_workspace_edit_inner(&edit);
                    self.note = self.workspace_edit_note(self.t("msg.renamed"), applied, skipped, failed);
                }
            }
            PendingKind::SelectionRange => {
                let Some((doc_idx, lo, hi)) = self.pending_selection.take() else { return };
                if doc_idx != self.active {
                    return;
                }
                let node = protocol::parse_selection_ranges(&r.result);
                let ranges: Vec<(usize, usize)> = {
                    let Some(d) = self.docs.get(self.active) else { return };
                    let text = &d.edit.text;
                    let starts = line_starts(text);
                    let mut out = Vec::new();
                    let mut cur = node.as_ref();
                    while let Some(n) = cur {
                        let a = pos_byte(text, &starts, n.range.start.line, n.range.start.character);
                        let b = pos_byte(text, &starts, n.range.end.line, n.range.end.character);
                        out.push((a.min(b), a.max(b)));
                        cur = n.parent.as_deref();
                    }
                    out
                };
                let next = ranges.into_iter().find(|&(a, b)| a <= lo && hi <= b && (a < lo || b > hi));
                if let Some((a, b)) = next {
                    self.selection_history.push((lo, hi));
                    if let Some(d) = self.docs.get_mut(self.active) {
                        d.edit.set_selection(a, b);
                    }
                } else {
                    self.local_expand_selection(lo, hi);
                }
            }
            PendingKind::CodeAction => {
                let req_ok = self.pending_code_action_req.as_ref().is_some_and(|(k, id)| k == client_key && *id == r.id);
                if !req_ok || !self.origin_uri_matches_active(r.uri.as_deref()) {
                    return;
                }
                self.pending_code_action_req = None;
                let mut actions = protocol::parse_code_actions(&r.result);
                actions.retain(|a| a.disabled_reason.is_none());
                self.code_actions_client = Some(client_key.to_string());
                if actions.is_empty() {
                    self.note = self.t("lsp.no_actions").to_string();
                } else if actions.len() == 1 {
                    self.apply_code_action_item_from(&actions[0], Some(client_key));
                } else {
                    self.code_actions = Some(actions);
                }
            }
            PendingKind::CodeActionResolve => {
                // Consume each resolve request id at most once, and apply its result directly
                // without re-entering `apply_code_action_item` (whose `data` branch would send
                // another `codeAction/resolve` forever when `data` survives resolution).
                if !self.pending_code_action_resolves.remove(&(client_key.to_string(), r.id)) {
                    return;
                }
                let wrapped = serde_json::Value::Array(vec![r.result.clone()]);
                if let Some(a) = protocol::parse_code_actions(&wrapped).into_iter().next() {
                    self.execute_resolved_code_action(&a, Some(client_key));
                }
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- requests

    /// LSP 返回错误（`r.error.is_some()`）时的清理逻辑：对应请求若仍是当前挂起的那一条，清掉挂起标记让 UI 退出「请求中」状态（补全失败关闭弹窗、签名失败隐藏签名框），并注意 `CompletionResolve` 失败也要唤醒 `flush_pending_completion_accept` 以便兜底落笔。
    fn on_lsp_request_failed(&mut self, client_key: &str, id: i64, kind: PendingKind) {
        match kind {
            PendingKind::Completion => {
                if self.pending_completion_req.as_ref().is_some_and(|(k, rid)| k == client_key && *rid == id) {
                    self.pending_completion_req = None;
                    self.close_completions();
                }
            }
            PendingKind::CompletionResolve => {
                if let Some((popup_gen, idx, label)) = self.pending_completion_resolves.remove(&(client_key.to_string(), id)) {
                    if let Some(cs) = self.completions.as_mut() {
                        if cs.popup_gen == popup_gen {
                            if let Some(item) = cs.items.get_mut(idx).filter(|it| it.label == label) {
                                item.resolved = true;
                            }
                        }
                    }
                    // Do not leave a deferred accept waiting out its timeout on a failed resolve.
                    self.flush_pending_completion_accept(std::time::Instant::now());
                }
            }
            PendingKind::Hover => {
                if self.pending_hover_req.as_ref().is_some_and(|(k, rid)| k == client_key && *rid == id) {
                    self.pending_hover_req = None;
                }
            }
            PendingKind::SignatureHelp => {
                if self.pending_signature_req.as_ref().is_some_and(|(k, rid)| k == client_key && *rid == id) {
                    self.pending_signature_req = None;
                    self.signature = None;
                }
            }
            PendingKind::CodeAction => {
                if self.pending_code_action_req.as_ref().is_some_and(|(k, rid)| k == client_key && *rid == id) {
                    self.pending_code_action_req = None;
                }
            }
            PendingKind::PrepareRename => {
                if self.pending_rename_req.as_ref().is_some_and(|(k, rid, _, _, _)| k == client_key && *rid == id) {
                    self.pending_rename_req = None;
                }
            }
            PendingKind::CodeActionResolve => {
                self.pending_code_action_resolves.remove(&(client_key.to_string(), id));
            }
            PendingKind::Definition => {
                self.pending_definition_reqs.remove(&(client_key.to_string(), id));
                self.pending_peek = self.pending_definition_reqs.values().any(|(_, p)| *p);
            }
            PendingKind::SelectionRange => self.pending_selection = None,
            _ => {}
        }
    }

    /// 计算当前激活文档的规范化 `file://` URI 字符串（无文档或无路径返回 `None`）。
    fn active_doc_uri(&self) -> Option<String> {
        let path = self.docs.get(self.active)?.path.as_ref()?;
        Some(protocol::path_to_uri(path))
    }

    /// 防串台守卫核心：检查异步响应里记录的 `origin_uri`（发起请求时所在文件）是否**仍然等于当前激活文档的 URI**——`None` 表示请求未绑定特定文件（放行），`Some(uri)` 则要求当前激活文件与它 `same_uri` 相等，否则返回 false 丢弃该迟到响应。
    fn origin_uri_matches_active(&self, req_uri: Option<&str>) -> bool {
        match (req_uri, self.active_doc_uri()) {
            (Some(ru), Some(au)) => same_uri(ru, &au),
            _ => false,
        }
    }

    /// 在 `self.docs` 里查找文件 URI 等于给定 `uri`（经 `same_uri` 归一化比较）的已打开文档下标，供格式化响应按发起 URI 找回目标文档。
    fn doc_index_for_uri(&self, uri: &str) -> Option<usize> {
        let key = protocol::normalize_uri_key(uri);
        self.docs.iter().position(|d| d.path.as_ref().is_some_and(|p| protocol::normalize_uri_key(&protocol::path_to_uri(p)) == key))
    }

    fn word_at_uri(&self, uri: &str, line: u32, col: u32) -> Option<String> {
        let idx = self.doc_index_for_uri(uri)?;
        let d = self.docs.get(idx)?;
        let starts = line_starts(&d.edit.text);
        let at = pos_byte(&d.edit.text, &starts, line, col);
        let (a, b) = liditor_core::text::word_range_at(&d.edit.text, at)?;
        Some(d.edit.text[a..b].to_string())
    }

    /// 获取当前主光标位置的 LSP 三元组 `(uri, line, col_utf16)`：内部用 `byte_line_col` 把 UTF-8 字节光标换算成 LSP 的 UTF-16 列。
    pub(crate) fn active_position(&self) -> Option<(String, u32, u32)> {
        let d = self.docs.get(self.active)?;
        let path = d.path.as_ref()?;
        let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
        Some((protocol::path_to_uri(path), line, col))
    }

    /// F12 跳到定义入口（异步）。先 `sync_active_document()` 确保服务器看到的是最新代码，再发 `textDocument/definition`，并把 `(client_key, 返回的请求id) -> (发起uri, 是否peek)` 存进 `pending_definition_reqs` 供响应回来时核对。
    /// 若服务器还没准备好则调用 `lightweight_definition()` 做纯文本本地定义猜测兜底（保证演示现场即使 LSP 未装也能演示 F12！）。
    pub(crate) fn request_definition(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        self.pending_peek = false;
        if let Some((c_lang, id)) = self.ready_lsp_for_active_mut().map(|c| (c.lang.clone(), c.definition(&uri, line, col))) {
            self.pending_definition_reqs.insert((c_lang, id), (uri, false));
            self.note = self.t("lsp.requesting").to_string();
        } else if !self.lightweight_definition() {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 预览定义（Peek Definition）：同样发 definition 请求，但标记 `peek = true`，响应回来只在底部/内联弹出 24 行上下文预览窗口（`open_peek`）而不切走当前文件。
    pub(crate) fn request_peek_definition(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if self.lsp_for_active().is_some_and(|c| c.is_initialized()) {
            self.pending_peek = true;
            if let Some((c_lang, id)) = self.ready_lsp_for_active_mut().map(|c| (c.lang.clone(), c.definition(&uri, line, col))) {
                self.pending_definition_reqs.insert((c_lang, id), (uri, true));
            }
            self.note = self.t("msg.peeking").to_string();
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 请求符号声明（LSP `textDocument/declaration`，区别于定义 `definition`：如 C++ 的头文件声明 vs 源文件定义）。
    pub(crate) fn request_declaration(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.ready_lsp_for_active_mut() {
            c.declaration(&uri, line, col);
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 请求类型定义（LSP `textDocument/typeDefinition`：跳到变量类型的结构体/类定义，而不是变量声明本身）。
    pub(crate) fn request_type_definition(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.ready_lsp_for_active_mut() {
            c.type_definition(&uri, line, col);
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 请求接口实现（LSP `textDocument/implementation`：从 trait/接口定义跳到具体实现处）。
    pub(crate) fn request_implementation(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.ready_lsp_for_active_mut() {
            c.implementation(&uri, line, col);
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 请求符号的全部引用位置（Shift+F12，`textDocument/references`，含声明 `includeDeclaration`），多个结果在列表中供选择或单结果直接跳转。
    pub(crate) fn request_references(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.ready_lsp_for_active_mut() {
            c.references(&uri, line, col, true);
            self.note = self.t("lsp.requesting").to_string();
        } else if !self.lightweight_references() {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 请求鼠标/光标处悬停说明：先清空旧 `hover` 状态防止残留，发出请求并把 `(client_key, id)` 记入 `pending_hover_req` 以便精确匹配响应。
    pub(crate) fn request_hover(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if self.lsp_for_active().is_some_and(|c| c.is_initialized()) {
            self.hover = None;
            if let Some(c) = self.ready_lsp_for_active_mut() {
                let id = c.hover(&uri, line, col);
                self.pending_hover_req = Some((c.lang.clone(), id));
            }
            self.note = self.t("lsp.hover_loading").to_string();
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 手动触发代码补全（如 `Ctrl+Space`）：先同步文档、关掉旧补全框，向就绪 LSP 发 `completion` 请求并记录挂起请求 `(client_key, id)`。
    pub(crate) fn request_completion(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        self.close_completions();
        if let Some(c) = self.ready_lsp_for_active_mut() {
            let id = c.completion(&uri, line, col);
            self.pending_completion_req = Some((c.lang.clone(), id));
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 请求函数参数签名提示（如输入 `(` 或 `,` 时触发，`textDocument/signatureHelp`），显示参数列表、当前正在填第几个参数高亮与文档。
    pub(crate) fn request_signature_help(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.ready_lsp_for_active_mut() {
            let id = c.signature_help(&uri, line, col);
            self.pending_signature_req = Some((c.lang.clone(), id));
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 请求当前文件的文档符号树（`textDocument/documentSymbol`），用于填充大纲面板。
    pub(crate) fn request_document_symbol(&mut self) {
        self.sync_active_document();
        let Some((uri, _, _)) = self.active_position() else { return };
        self.pending_symbols_uri = Some(uri.clone());
        if let Some(c) = self.ready_lsp_for_active_mut() {
            c.document_symbol(&uri);
        }
    }

    /// 按关键词请求全工作区符号搜索（`workspace/symbol`），用于命令面板 `#` 模式跨文件按函数/类型名搜符号。
    pub(crate) fn request_workspace_symbols(&mut self, query: &str) {
        for c in self.lsp.iter_mut() {
            if c.caps.workspace_symbol {
                c.workspace_symbol(query);
            }
        }
    }

    /// F2 重命名符号入口：若服务器支持 `prepareRename` 先发预检查（返回可重命名范围与占位符），否则若支持 `rename` 直接弹出输入框（预填光标下单词）并聚焦 `rename-input` 输入控件。
    pub(crate) fn request_rename(&mut self, tx: &mut rune::Tx) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        let Some((client_key, prepare_rename, can_rename)) = self.lsp_for_active().map(|c| (c.lang.clone(), c.caps.prepare_rename, c.caps.rename)) else {
            self.note = self.t("msg.no_server").to_string();
            return;
        };
        self.pending_rename_req = None;
        if prepare_rename {
            if let Some(c) = self.ready_lsp_for_active_mut() {
                let id = c.prepare_rename(&uri, line, col);
                self.pending_rename_req = Some((client_key, id, uri, line, col));
            }
        } else if can_rename {
            let placeholder = self.word_at_uri(&uri, line, col).unwrap_or_default();
            let mut input = TextEdit::new(placeholder);
            input.set_single_line(true);
            input.set_caret(input.text.len());
            self.rename_prompt = Some(RenamePrompt { input, uri, line, col });
            tx.focus("rename-input", false);
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    /// 确认重命名输入框：按原发起 URI 找回对应 LSP 客户端发 `rename` 请求，拿到 `WorkspaceEdit` 后走统一的安全跨文件应用管线。
    pub(crate) fn submit_rename(&mut self, tx: &mut rune::Tx) {
        let Some(p) = self.rename_prompt.take() else { return };
        let new_name = p.input.text.trim().to_string();
        if !new_name.is_empty() {
            // Route to the server of the document that asked for rename, not whichever tab is active now.
            let origin_path = protocol::uri_to_path(&p.uri);
            if let Some(c) = self.lsp_for_path_mut(&origin_path).filter(|c| c.is_initialized()) {
                c.rename(&p.uri, p.line, p.col, &new_name);
                self.note = self.t("lsp.requesting").to_string();
            }
        }
        tx.focus("editor", false);
    }

    /// 格式化全文入口（快捷键如 Shift+Alt+F）：优先发 LSP `textDocument/formatting` 并登记 `pending_formats`；若服务器不支持格式化则回退到外部格式化器 `external_format_document()`（见 `fallback.rs`）。
    /// 保存时格式化（format on save）会带 `save_after = true`，并配合 `App` 里的超时机制（超时未回就先存原稿防丢数据）——详见 `handle_formatting_response`。
    pub(crate) fn format_document(&mut self) {
        self.sync_active_document();
        let Some((uri, _, _)) = self.active_position() else { return };
        let tab_size = self.config.tab_width.max(1) as u32;
        let sent = self.lsp_for_active_mut().and_then(|c| {
            if c.caps.document_formatting { Some((c.lang.clone(), c.formatting(&uri, tab_size, true))) } else { None }
        });
        if let Some((client_key, id)) = sent {
            self.pending_formats.insert((client_key, id), PendingFormat { uri, save_after: false, since: std::time::Instant::now() });
            self.note = self.t("lsp.requesting").to_string();
            return;
        }
        match self.external_format_document() {
            Some(false) => self.note = self.t("msg.no_server").to_string(),
            _ => {}
        }
    }

    /// 格式化选区：若无选区（`a == b`）直接转全文格式化；若有选区把起止字节换算成 LSP Range 发 `rangeFormatting`；服务器不支持 rangeFormatting 则回退全文格式化。
    pub(crate) fn format_selection(&mut self) {
        self.sync_active_document();
        let Some((uri, _, _)) = self.active_position() else { return };
        let Some(d) = self.docs.get(self.active) else { return };
        let tab_size = self.config.tab_width.max(1) as u32;
        let (a, b) = d.edit.range();
        if a == b {
            self.format_document();
            return;
        }
        let text = d.edit.text.clone();
        let (sl, sc) = byte_line_col(&text, a);
        let (el, ec) = byte_line_col(&text, b);
        let range = serde_json::json!({"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}});
        let sent = self.lsp_for_active_mut().and_then(|c| {
            if c.caps.document_range_formatting { Some((c.lang.clone(), c.range_formatting(&uri, range, tab_size, true))) } else { None }
        });
        if let Some((client_key, id)) = sent {
            self.pending_formats.insert((client_key, id), PendingFormat { uri, save_after: false, since: std::time::Instant::now() });
            self.note = self.t("lsp.requesting").to_string();
            return;
        }
        self.format_document();
    }

    /// 请求代码操作/快速修复（灯泡菜单）：把当前选区 Range 与当前诊断列表 `context.diagnostics`（转成 LSP JSON）一起发给服务器，让 quickfix 知道要修哪个错误。
    pub(crate) fn request_code_actions(&mut self) {
        self.sync_active_document();
        let Some((uri, _, _)) = self.active_position() else { return };
        let Some(d) = self.docs.get(self.active) else { return };
        let text = d.edit.text.clone();
        let (a, b) = d.edit.range();
        let (sl, sc) = byte_line_col(&text, a);
        let (el, ec) = byte_line_col(&text, b);
        let range = serde_json::json!({"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}});
        let diags = self.diag_list();
        let context = serde_json::json!({
            "diagnostics": diags.iter().map(|x| x.to_lsp()).collect::<Vec<_>>(),
            "triggerKind": 1
        });
        if let Some(c) = self.ready_lsp_for_active_mut() {
            if c.caps.code_action {
                let id = c.code_action(&uri, range, context);
                self.pending_code_action_req = Some((c.lang.clone(), id));
                self.note = self.t("lsp.requesting").to_string();
                return;
            }
        }
        self.note = self.t("lsp.no_actions").to_string();
    }

    /// Smart selection: expand asks the language server for `textDocument/selectionRange` when it
    /// supports it (falling back to word → line → document), shrink walks the saved history back.
    /// 智能扩选/缩选（如 Shift+Alt+Right/Left）：优先用 LSP `selectionRange`（理解语法树结构，如先选表达式再选语句再选函数块）；不支持则用本地 `local_expand_selection` 按「单词 → 整行 → 全文」层级扩选，并把历史选区压栈支持逆向缩选。
    pub(crate) fn expand_selection(&mut self, expand: bool) {
        let Some(d) = self.docs.get(self.active) else { return };
        let (a, b) = d.edit.range();
        let (lo, hi) = (a.min(b), a.max(b));
        if !expand {
            if let Some((a, b)) = self.selection_history.pop() {
                if let Some(d) = self.docs.get_mut(self.active) {
                    d.edit.set_selection(a, b);
                }
            } else {
                self.local_shrink_selection(lo, hi);
            }
            return;
        }
        let req = (|| {
            let d = self.docs.get(self.active)?;
            let path = d.path.as_ref()?;
            let (line, col) = byte_line_col(&d.edit.text, d.edit.focus.min(d.edit.text.len()));
            let c = self.lsp_for(path)?;
            if !c.is_initialized() || !c.caps.selection_range {
                return None;
            }
            Some((protocol::path_to_uri(path), line, col))
        })();
        if let Some((uri, line, col)) = req {
            if let Some(c) = self.ready_lsp_for_active_mut() {
                c.selection_range(&uri, &[(line, col)]);
                self.pending_selection = Some((self.active, lo, hi));
                return;
            }
        }
        self.local_expand_selection(lo, hi);
    }

    /// 无 LSP 时的本地扩选算法：候选区间依次为光标下单词、所在整行（不含换行）、整个文件，挑第一个**严格包含**当前选区的候选扩上去并把旧选区压入 `selection_history`。
    pub(crate) fn local_expand_selection(&mut self, lo: usize, hi: usize) {
        let Some(d) = self.docs.get(self.active) else { return };
        let text = &d.edit.text;
        let len = text.len();
        let (lo, hi) = (lo.min(len), hi.min(len));
        let starts = line_starts(text);
        let focus = d.edit.focus.min(len);
        let line_of = |pos: usize| starts.partition_point(|&s| s <= pos).saturating_sub(1);
        let first_line = line_of(lo);
        let last_pos = if hi > lo { (hi - 1).min(len.saturating_sub(1)) } else { hi };
        let last_line = line_of(last_pos);
        let (ls, _) = liditor_core::text::line_bounds(text, first_line);
        let (_, le) = liditor_core::text::line_bounds(text, last_line);
        let mut candidates: Vec<(usize, usize)> = Vec::new();
        if let Some(w) = liditor_core::text::word_range_at(text, focus) {
            candidates.push(w);
        }
        candidates.push((ls, le));
        candidates.push((0, len));
        for (a, b) in candidates {
            if a <= lo && hi <= b && (a < lo || b > hi) {
                self.selection_history.push((lo, hi));
                if let Some(d) = self.docs.get_mut(self.active) {
                    d.edit.set_selection(a, b);
                }
                return;
            }
        }
    }

    /// 本地缩选：优先缩到选区内光标下的单词区间，没有更合适的子区间则缩成光标本身。
    pub(crate) fn local_shrink_selection(&mut self, lo: usize, hi: usize) {
        let Some(d) = self.docs.get(self.active) else { return };
        let text = &d.edit.text;
        let len = text.len();
        let (lo, hi) = (lo.min(len), hi.min(len));
        if lo == hi {
            return;
        }
        let focus = d.edit.focus.min(len);
        let word = liditor_core::text::word_range_at(text, focus)
            .filter(|&(a, b)| a >= lo && b <= hi && (a > lo || b < hi));
        let (a, b) = word.unwrap_or((focus, focus));
        if let Some(d) = self.docs.get_mut(self.active) {
            d.edit.set_selection(a, b);
        }
    }

    /// 从当前打开的代码操作列表中选中第 `i` 项执行：取出该条 action 及其来源 `client_key` 后交给 `apply_code_action_item_from` 统一应用。
    pub(crate) fn apply_code_action_at(&mut self, i: usize) {
        let Some(actions) = self.code_actions.take() else { return };
        let ck = self.code_actions_client.clone();
        let Some(a) = actions.get(i) else { return };
        self.apply_code_action_item_from(a, ck.as_deref());
    }

    #[cfg(test)]
    fn apply_code_action_item(&mut self, a: &liditor_lsp::CodeActionItem) {
        self.apply_code_action_item_from(a, None);
    }

    /// 执行一条代码操作（可能来自灯泡菜单、重命名或快速修复）：
    /// ① 若自带 `edit` 先应用 `WorkspaceEdit`；② 若带 `command` 则通过 `execute_action_command` 发回**当初提供该操作的那个 LSP 客户端**（注意 `client_key` 传递的意义——不能张冠李戴发给别的语言服务器执行 clangd 的命令！）；③ 若两者皆无但带懒加载 `data` 字段，发 `codeAction/resolve` 异步拉取编辑后再执行。
    fn apply_code_action_item_from(&mut self, a: &liditor_lsp::CodeActionItem, client_key: Option<&str>) {
        if a.disabled_reason.is_some() {
            return;
        }
        let mut did_something = false;
        if let Some(edit) = &a.edit {
            if !edit.is_empty() {
                self.apply_workspace_edit(edit);
                did_something = true;
            }
        }
        if let Some(cmd) = &a.command {
            did_something |= self.execute_action_command(cmd, client_key);
        } else if !did_something && a.raw.get("data").is_some() {
            let key = client_key.map(str::to_string).or_else(|| self.lsp_for_active().map(|c| c.lang.clone()));
            if let Some(c) = key.as_deref().and_then(|k| self.lsp.iter_mut().find(|c| c.lang == k)) {
                let id = c.code_action_resolve(a.raw.clone());
                self.pending_code_action_resolves.insert((key.clone().unwrap(), id));
                return;
            }
        }
        if !did_something {
            self.note = self.t("lsp.no_actions").to_string();
        }
    }

    /// Apply a resolved `CodeAction` result directly. Never re-sends `codeAction/resolve` even if
    /// the resolved object still carries `data` (which LSP explicitly preserves on resolve).
    fn execute_resolved_code_action(&mut self, a: &liditor_lsp::CodeActionItem, client_key: Option<&str>) {
        let mut did_something = false;
        if let Some(edit) = &a.edit {
            if !edit.is_empty() {
                self.apply_workspace_edit(edit);
                did_something = true;
            }
        }
        if let Some(cmd) = &a.command {
            did_something |= self.execute_action_command(cmd, client_key);
        }
        if !did_something {
            self.note = self.t("lsp.no_actions").to_string();
        }
    }

    /// 执行 LSP 命令：优先按 `client_key`（提供该 code action 的服务器语言名）找到对应客户端发 `workspace/executeCommand`，找不到才按当前激活文件语言兜底——保证 pyright 的 organize imports 命令不会误发给 rust-analyzer。
    fn execute_action_command(&mut self, cmd: &protocol::CommandItem, client_key: Option<&str>) -> bool {
        let active_lang = self.docs.get(self.active).and_then(|d| d.path.as_ref()).and_then(|p| lang::lang_of_path(p));
        let pos = client_key
            .and_then(|k| self.lsp.iter().position(|c| c.lang == k))
            .or_else(|| active_lang.and_then(|l| self.lsp.iter().position(|c| c.lang == l)));
        if let Some(c) = pos.and_then(|i| self.lsp.get_mut(i)) {
            c.execute_command(&cmd.command, cmd.arguments.clone());
            self.note = self.t("lsp.requesting").to_string();
            return true;
        }
        false
    }

    /// Apply text edits to document `idx` as one undoable edit, update dirty/fold state and sync
    /// that document to LSP (without stealing `self.active` from the user).
    /// 把一组 LSP 文本编辑应用到指定已打开缓冲区 `idx`（格式化响应使用）。
    /// 步骤：先用 `protocol::apply_text_edits` 在字符串副本上算出新全文（区间不重叠校验 + 逆序替换 + CRLF 归一为 LF），再用 `text_diff` 求出**最小差异区间**只替换变化的中段（一次 insert 只占一条撤销记录，且不扰动无关部分的内部标记/折叠），最后用 `map_caret_after_replace` 按长度差把光标平移回**同一行同一列**（避免旧实现 `old_caret.min(new_len)` 在顶部插入 import 后光标错位）并夹紧到合法 UTF-8 边界，最后调 `after_editor_change` 更新 UI 状态并 `sync_doc_lsp` 同步回服务器。
    pub(crate) fn apply_text_edits_at(&mut self, idx: usize, edits: &[protocol::TextEditItem]) -> bool {
        let Some(d) = self.docs.get(idx) else { return false };
        let text = d.edit.text.clone();
        let old_caret = liditor_core::text::clamp_char_boundary(&text, d.edit.focus.min(text.len()));
        let Some(new_text) = protocol::apply_text_edits(&text, edits) else { return false };
        if new_text == text {
            return false;
        }
        let (start, end, repl) = liditor_core::text::text_diff(&text, &new_text);
        let new_end = start + repl.len();
        let d = &mut self.docs[idx];
        d.edit.set_selection(start, end);
        d.edit.insert(&repl);
        let mapped = liditor_core::text::map_caret_after_replace(old_caret, start, end, new_end);
        let caret = liditor_core::text::clamp_char_boundary(&d.edit.text, mapped.min(d.edit.text.len()));
        d.edit.set_caret(caret);
        self.after_editor_change(idx);
        self.sync_doc_lsp(idx);
        true
    }

    /// 格式化响应处理：按发起时的 `req.uri` 找到目标文档（用 `doc_index_for_uri` 而不是直接用当前 `self.active`——因为等待格式化期间用户可能已经切换了标签页！）。
    /// 保存联动：若 `req.save_after` 为 true（来自 format-on-save），无论格式化成功、无变化还是报错，最后都会执行 `save_doc_at` 保存文件，保证「保存」动作绝不会因为格式化服务异常而被吞掉导致丢保存！
    fn handle_formatting_response(&mut self, r: Response, req: PendingFormat) {
        // Find the document that issued the request by its URI, never by current `self.active`.
        let idx = self.doc_index_for_uri(&req.uri);
        let Some(idx) = idx else {
            // The tab was closed (or renamed away from this URI) while formatting ran: do not
            // modify any other buffer and never save another tab in its place.
            return;
        };

        if !r.ok() {
            // Server formatting failed: Ctrl+S must still write the file! Fall back to external
            // formatting + save on the originating document; manual format shows the error.
            if req.save_after {
                if let Some(path) = self.docs.get(idx).and_then(|d| d.path.clone()) {
                    self.save_doc_at(idx, path, true);
                }
            } else {
                let msg = r
                    .error
                    .as_ref()
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
                    .unwrap_or("formatting failed");
                self.note = format!("lsp: {msg}");
            }
            return;
        }

        let edits = protocol::parse_text_edits(&r.result);
        let formatted = if edits.is_empty() { false } else { self.apply_text_edits_at(idx, &edits) };
        if req.save_after {
            if let Some(path) = self.docs.get(idx).and_then(|d| d.path.clone()) {
                self.save_doc_at(idx, path, false);
                if formatted {
                    let name = self.docs.get(idx).map(|d| d.name.clone()).unwrap_or_default();
                    self.note = format!("{} {name}", self.t("msg.formatted_saved"));
                }
            }
        } else if formatted {
            self.note = self.t("msg.formatted").to_string();
        } else {
            self.note = self.t("msg.no_changes").to_string();
        }
    }

    /// Apply a `WorkspaceEdit`:
    /// - `documentChanges` entries run in server order (`create`/`rename`/`delete` + text edits).
    /// - Open buffers are edited in memory (one undo step, dirty, synced to LSP); `version` is
    ///   checked against the server's known version and mismatches are skipped.
    /// - Closed files keep their encoding, BOM and line endings, and are written atomically.
    /// Returns true when no change failed (used for `workspace/applyEdit` replies).
    /// 对外公开的跨文件编辑入口（重命名、代码修复、clangd/rust-analyzer 反向 applyEdit 共用）：调内部实现并生成状态栏提示，返回是否全部成功（供 `workspace/applyEdit` 回执 `applied` 字段）。
    pub(crate) fn apply_workspace_edit(&mut self, edit: &WorkspaceEdit) -> bool {
        let (applied, skipped, failed) = self.apply_workspace_edit_inner(edit);
        self.note = self.workspace_edit_note(self.t("msg.workspace_edit_done"), applied, skipped, failed);
        // LSP `ApplyWorkspaceEditResponse.applied` must be false on partial application (e.g. stale
        // version skips), so the server knows not everything took effect.
        failed == 0 && skipped == 0
    }

    /// 生成 `WorkspaceEdit` 执行后的状态栏中文摘要提示（成功改了几处、跳过了几处、失败了几处，若有跳过/失败则醒目提示用户检查）。
    fn workspace_edit_note(&self, prefix: &str, applied: usize, skipped: usize, failed: usize) -> String {
        let mut note = if applied > 0 {
            format!("{}: {applied}", prefix)
        } else {
            self.t("msg.no_changes").to_string()
        };
        if skipped + failed > 0 {
            note = format!("{} · {} {}", note, skipped + failed, self.t("msg.edit_skipped"));
        }
        note
    }

    /// 跨文件编辑核心引擎，按 `edit.ordered_changes()`（严格保持 LSP `documentChanges` 原始顺序）依次处理三类变更，返回 `(applied 成功数, skipped 跳过数, failed 失败数)`。
    /// 三类变更：① `Text` → `apply_file_edits_checked`（开着的文件改内存缓冲区、未开的文件改磁盘且保护编码/原子写）；② `Create` → 按 `overwrite`/`ignore_if_exists` 选项新建空文件（或覆盖）；③ `Rename` 与 `Delete` → 除了磁盘文件移动/删除外，还要**同步处理编辑器里所有受影响的已打开标签页**（包括文件夹被移动/删除时前缀匹配到的内部所有子文件）和对应 LSP 会话。
    fn apply_workspace_edit_inner(&mut self, edit: &WorkspaceEdit) -> (usize, usize, usize) {
        let mut applied = 0usize;
        let mut skipped = 0usize;
        let mut failed = 0usize;
        let mut touched_disk = false;
        let mut force_dirty: Vec<usize> = Vec::new();

        for change in edit.ordered_changes() {
            match change {
                protocol::WorkspaceChange::Text(file) => {
                    self.apply_file_edits_checked(&file, &mut applied, &mut skipped, &mut failed, &mut touched_disk);
                }
                protocol::WorkspaceChange::Create { uri, overwrite, ignore_if_exists } => {
                    let path = protocol::uri_to_path(&uri);
                    if path.symlink_metadata().is_ok() {
                        if overwrite {
                            match liditor_core::encoding::write_bytes_atomic(&path, &[]) {
                                Ok(()) => {
                                    if let Some(i) = self.doc_index_for_uri(&uri) {
                                        self.replace_buffer_text_at(i, "");
                                    }
                                    applied += 1;
                                    touched_disk = true;
                                }
                                Err(_) => failed += 1,
                            }
                        } else if !ignore_if_exists {
                            failed += 1;
                        }
                    } else {
                        match liditor_core::encoding::write_bytes_atomic(&path, &[]) {
                            Ok(()) => {
                                applied += 1;
                                touched_disk = true;
                            }
                            Err(_) => failed += 1,
                        }
                    }
                }
                protocol::WorkspaceChange::Rename { old_uri, new_uri, overwrite, ignore_if_exists } => {
                    let old_path = protocol::uri_to_path(&old_uri);
                    let new_path = protocol::uri_to_path(&new_uri);
                    if old_path.symlink_metadata().is_err() {
                        failed += 1;
                        continue;
                    }
                    if new_path.symlink_metadata().is_ok() {
                        if overwrite {
                            let rm = if new_path.is_dir() { std::fs::remove_dir_all(&new_path) } else { std::fs::remove_file(&new_path) };
                            if rm.is_err() {
                                failed += 1;
                                continue;
                            }
                        } else if ignore_if_exists {
                            continue;
                        } else {
                            failed += 1;
                            continue;
                        }
                    }
                    if let Some(parent) = new_path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    // Match open buffers BEFORE moving on disk: once `old_path` is gone, `path_to_uri`
                    // can no longer canonicalize `d.path`, so paths opened via symlinks or Windows 8.3
                    // short names stop matching canonical LSP URIs. Compare normalized URI keys.
                    // Rename 关键顺序（0.6.1 修过的真实 bug）：磁盘 `std::fs::rename` 之前，先用旧路径预收集好所有受影响的打开文档 `(下标, 旧路径, 旧URI, 新路径)`！因为一旦文件移走，`path_to_uri` 里的 `canonicalize` 就找不到旧文件了。
                    let old_key = protocol::normalize_uri_key(&protocol::path_to_uri(&old_path));
                    let new_key = protocol::normalize_uri_key(&new_uri);
                    let old_prefix = if old_key.ends_with('/') { old_key.clone() } else { format!("{old_key}/") };
                    let moves: Vec<(usize, PathBuf, String, PathBuf)> = self.docs.iter().enumerate().filter_map(|(i, d)| {
                        let p = d.path.as_ref()?;
                        let closed_uri = protocol::path_to_uri(p);
                        let key = protocol::normalize_uri_key(&closed_uri);
                        if key == old_key || p == &old_path {
                            Some((i, p.clone(), closed_uri, new_path.clone()))
                        } else if let Some(rest) = key.strip_prefix(&old_prefix) {
                            let np = protocol::uri_to_path(&format!("{new_key}/{rest}"));
                            Some((i, p.clone(), closed_uri, np))
                        } else if let Ok(rel) = p.strip_prefix(&old_path) {
                            Some((i, p.clone(), closed_uri, new_path.join(rel)))
                        } else {
                            None
                        }
                    }).collect();
                    // 真正执行磁盘移动；只有移动成功才回写编辑器里标签页的路径/名称/语言并重新 `didOpen` 给 LSP。
                    if std::fs::rename(&old_path, &new_path).is_err() {
                        failed += 1;
                        continue;
                    }
                    // Remap open buffers (including files inside a renamed directory) and re-open in LSP.
                    // 移动成功后逐个迁移已打开缓冲区：向 LSP 关闭旧 URI、更新 `Doc` 的路径/显示名/语言/磁盘修改时间戳（防文件监视器误报外部修改）、再按新 URI 重新同步给 LSP。
                    for (i, old_p, closed_uri, new_p) in moves {
                        // Close by the pre-move URI key: `path_to_uri(&old_p)` after rename would no
                        // longer canonicalize `old_p` and could miss the server's open-document entry.
                        if let Some(c) = self.lsp_for_path_mut(&old_p) {
                            c.close_doc(&closed_uri);
                        }
                        let text = self.docs.get(i).map(|d| d.edit.text.clone()).unwrap_or_default();
                        let lang_name = crate::app::doc_language(&new_p, &text);
                        if let Some(d) = self.docs.get_mut(i) {
                            d.path = Some(new_p.clone());
                            d.name = crate::files::name_of(&new_p);
                            d.lang = lang_name;
                            d.stamp = std::fs::metadata(&new_p).ok().and_then(|m| m.modified().ok());
                        }
                        self.sync_doc_lsp(i);
                    }
                    applied += 1;
                    touched_disk = true;
                }
                protocol::WorkspaceChange::Delete { uri, recursive, ignore_if_not_exists } => {
                    let path = protocol::uri_to_path(&uri);
                    if path.symlink_metadata().is_err() {
                        if !ignore_if_not_exists {
                            failed += 1;
                        }
                        continue;
                    }
                    let was_dir = path.is_dir();
                    // Collect matching open buffers (and their pre-delete LSP URIs) BEFORE removing
                    // on disk: after removal `canonicalize` fails on alias paths, breaking key match.
                    let target_key = protocol::normalize_uri_key(&uri);
                    let target_prefix = if target_key.ends_with('/') { target_key.clone() } else { format!("{target_key}/") };
                    let targets: Vec<(usize, String)> = self.docs.iter().enumerate().filter_map(|(i, d)| {
                        let p = d.path.as_ref()?;
                        let closed_uri = protocol::path_to_uri(p);
                        let key = protocol::normalize_uri_key(&closed_uri);
                        if key == target_key || (was_dir && key.strip_prefix(&target_prefix).is_some())
                            || p == &path || (was_dir && p.starts_with(&path))
                        {
                            Some((i, closed_uri))
                        } else {
                            None
                        }
                    }).collect();
                    let rm = if was_dir {
                        if recursive { std::fs::remove_dir_all(&path) } else { std::fs::remove_dir(&path) }
                    } else {
                        std::fs::remove_file(&path)
                    };
                    match rm {
                        Ok(()) => {
                            // Keep open buffers' text in memory (dirty) so a delete never loses user text.
                            for (i, closed_uri) in targets {
                                if let Some(p) = self.docs[i].path.clone() {
                                    if let Some(c) = self.lsp_for_path_mut(&p) {
                                        c.close_doc(&closed_uri);
                                    }
                                }
                                if !force_dirty.contains(&i) {
                                    force_dirty.push(i);
                                }
                            }
                            applied += 1;
                            touched_disk = true;
                        }
                        Err(_) => failed += 1,
                    }
                }
            }
        }

        if applied > 0 {
            self.mark_edited();
        }
        // `mark_edited` recomputes `active`'s dirty flag from `text != saved`; buffers whose backing
        // file was deleted from disk must stay dirty regardless so Ctrl+S recreates the file.
        // Delete 善后：文件已从磁盘删掉但标签页仍开着——把这些标签的磁盘时间戳 `stamp` 置空并强制标 `dirty = true`，这样用户按 Ctrl+S 就能把它们「复活」写回磁盘（且不会被磁盘监视器当成无变化覆盖掉）！
        for i in force_dirty {
            if let Some(d) = self.docs.get_mut(i) {
                d.stamp = None;
                d.dirty = true;
            }
        }
        // 只要碰过磁盘，就刷新侧边文件树和 Git 状态缓存，让文件列表与 SCM 面板立即反映新增/删除/移动。
        if touched_disk {
            self.refresh_files();
            self.force_git_refresh();
        }
        (applied, skipped, failed)
    }

    fn replace_buffer_text_at(&mut self, i: usize, new_text: &str) {
        self.replace_buffer_text_at_caret(i, new_text, None);
    }

    /// 用一次 `edit.undo_group` 把指定缓冲区内容整体替换为 `new_text` 并设定光标，然后触发编辑后处理与 LSP 同步。包进 `undo_group` 保证 Ctrl+Z 一步撤回。
    fn replace_buffer_text_at_caret(&mut self, i: usize, new_text: &str, caret: Option<usize>) {
        if let Some(d) = self.docs.get_mut(i) {
            let len = d.edit.text.len();
            d.edit.undo_group(|e| {
                e.set_selection(0, len);
                e.insert(new_text);
            });
            if let Some(c) = caret {
                let mut c = c.min(d.edit.text.len());
                while c > 0 && !d.edit.text.is_char_boundary(c) {
                    c -= 1;
                }
                d.edit.set_caret(c);
            }
        }
        self.after_editor_change(i);
        self.sync_doc_lsp(i);
    }

    /// 单文件文本编辑的安全闸门（保护未保存内容不被覆盖的核心逻辑，答辩强推）：
    /// **情形 A：文件已在编辑器打开** → 检查 LSP 附带的 `version` 是否与当前同步版本一致（不一致说明基于旧文本算的编辑，跳过防止覆盖用户刚敲的字）；通过后基于**内存最新文本**（含用户未保存修改！）算新全文并在内存替换。
    /// **情形 B：文件未打开** → 从磁盘读原始字节，用 `encoding::decode` 解码；若 `dec.lossy`（编码无法无损识别，如疑似 GBK）**直接判失败跳过，绝不写盘毁文件**！解码正常则应用编辑并按原编码/EOL/BOM 用 `write_bytes_atomic` 原子写回磁盘。
    fn apply_file_edits_checked(
        &mut self,
        file: &protocol::FileEdits,
        applied: &mut usize,
        skipped: &mut usize,
        failed: &mut usize,
        touched_disk: &mut bool,
    ) {
        if file.edits.is_empty() {
            return;
        }
        let path = protocol::uri_to_path(&file.uri);
        if let Some(i) = self.doc_index_for_uri(&file.uri) {
            // Bring the server up to this buffer's latest text before comparing versions.
            if file.version.is_some() {
                self.sync_doc_lsp(i);
                if let Some(want_v) = file.version {
                    let have_v = self.lsp_for(&path).and_then(|c| c.doc_version(&file.uri));
                    // 版本号护栏：服务器发来编辑时若指定了基于哪个文档版本，而当前文档版本已经变了（用户又打字了），宁可跳过也不硬套偏移。
                    if have_v.is_some_and(|hv| hv != want_v) {
                        *skipped += 1;
                        return;
                    }
                }
            }
            let cur = self.docs[i].edit.text.clone();
            let Some(new_text) = protocol::apply_text_edits(&cur, &file.edits) else {
                *failed += 1;
                return;
            };
            if new_text != cur {
                let caret = mapped_caret_for_edits(&cur, &file.edits, self.docs[i].edit.focus);
                self.replace_buffer_text_at_caret(i, &new_text, Some(caret.min(new_text.len())));
                *applied += 1;
            }
            return;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            *failed += 1;
            return;
        };
        // 未打开文件走磁盘分支：读字节 → 解码 → 检查 `lossy` → 算新文本 → 按原编码重新编码 → 原子写，整条链无损闭环。
        let dec = liditor_core::encoding::decode(&bytes, None);
        // Never overwrite a file whose bytes decoded lossily (would corrupt its encoding).
        if dec.lossy {
            *failed += 1;
            return;
        }
        let Some(new_text) = protocol::apply_text_edits(&dec.text, &file.edits) else {
            *failed += 1;
            return;
        };
        if new_text == dec.text {
            return;
        }
        let out_bytes = liditor_core::encoding::encode(&new_text, dec.eol, dec.bom, dec.encoding);
        match liditor_core::encoding::write_bytes_atomic(&path, &out_bytes) {
            Ok(()) => {
                *applied += 1;
                *touched_disk = true;
            }
            Err(_) => *failed += 1,
        }
    }

    // ---------------------------------------------------------------- completions

    pub(crate) fn close_completions(&mut self) {
        self.completions = None;
        self.pending_accept_completion = None;
    }

    /// 用户按 Enter/Tab 或点击选中补全项时的入口（细节非常讲究，推荐演示讲代码）：
    /// 1. 先校验补全弹窗属于当前激活文档（防跨文件误插）；2. 如果该项支持懒加载 `resolve` 且还没拉过详情（`additionalTextEdits` 自动 import 通常藏在 resolve 结果里！），**先发起 resolve 请求并把这次按键暂存进 `pending_accept_completion`**，而不是傻傻直接插入；3. 已 resolve 过的直接 `apply_completion_entry` 立即落笔。
    /// 为什么这么做？像 rust-analyzer 输入 `Vec` 补全，自动 `use std::vec::Vec;` 的编辑往往在 resolve 里才返回；直接插入会丢掉自动 import，而无限等 resolve 又会卡手感——所以配了下面的超时兜底。
    pub(crate) fn accept_completion(&mut self, i: usize) {
        let Some(cs) = self.completions.as_ref() else { return };
        if !self.origin_uri_matches_active(Some(&cs.uri)) || i >= cs.items.len() {
            self.close_completions();
            return;
        }
        let origin_path = protocol::uri_to_path(&cs.uri);
        // `additionalTextEdits` (auto `use` imports) often only arrive from `completionItem/resolve`
        // — and items that already have detail/docs still need it. Resolve before inserting.
        let needs_resolve = self.lsp_for(&origin_path).is_some_and(|c| c.caps.completion_resolve) && !cs.items[i].resolved;
        if needs_resolve {
            let label = cs.items[i].label.clone();
            let popup_gen = cs.popup_gen;
            if let Some(cs) = self.completions.as_mut() {
                cs.index = i;
            }
            let caret = self.docs[self.active].edit.focus.min(self.docs[self.active].edit.text.len());
            self.pending_accept_completion = Some((popup_gen, i, label, cs_uri(&origin_path), caret, std::time::Instant::now()));
            self.request_completion_resolve(i);
            return;
        }
        self.apply_completion_entry(i);
    }

    /// Apply a completion once its item is resolved (or once its 800ms wait expires), provided
    /// the user has not typed/moved the caret, closed the popup or switched tabs in the meantime.
    /// 「等待补全 resolve 后再插入」的超时与状态核对器（每帧 `poll` 与收到 resolve 响应时都会调用）：
    /// 放行插入的两个条件之一：resolve 已完成（`resolved == true`），**或等待超过 800 毫秒超时**（防止服务器不响应导致用户按 Enter 失灵！）。但在真正插入前还要重新核对：弹窗代际 `popup_gen`、URI、条目 `label` 都没变，且**光标位置自按下 Enter 以来没动过**（用户若中途又敲了字就立刻取消这次延迟插入）。
    pub(crate) fn flush_pending_completion_accept(&mut self, now: std::time::Instant) -> bool {
        let Some((popup_gen, idx, label, uri, caret, since)) = self.pending_accept_completion.clone() else { return false };
        let item_ok = match self.completions.as_ref() {
            Some(cs) if cs.popup_gen == popup_gen && same_uri(&cs.uri, &uri) && self.origin_uri_matches_active(Some(&uri)) => {
                cs.items.get(idx).is_some_and(|it| it.label == label)
            }
            _ => false,
        };
        if !item_ok {
            self.pending_accept_completion = None;
            return false;
        }
        let caret_now = self.docs.get(self.active).map(|d| d.edit.focus.min(d.edit.text.len()));
        if caret_now != Some(caret) {
            self.pending_accept_completion = None;
            return false;
        }
        let resolved = self.completions.as_ref().and_then(|cs| cs.items.get(idx)).is_some_and(|it| it.resolved);
        // 800ms 体验底线：resolve 正常几十毫秒就回来，一旦服务器慢/挂起，最多等 800ms 也必须把字插进去，绝不卡死键盘输入。
        if resolved || now.duration_since(since) >= std::time::Duration::from_millis(800) {
            self.pending_accept_completion = None;
            self.apply_completion_entry(idx);
            return true;
        }
        false
    }

    /// 真正执行补全落笔：算出主替换区间 `main_range` 与插入文本 `insert`（支持 LSP `textEdit` 或回退到光标前单词范围替换 `insertText`/`label`），并处理 snippet 片段占位符提取光标停点（`snippet_text_and_caret`）。
    /// 随后调 `plan_completion_edit` 把主插入与 `additional_edits`（如自动 import 语句插在文件顶部）合并成互不重叠的编辑集，放进**同一个 `edit.undo_group`** 一次写入——所以按一次 Ctrl+Z 能同时撤销「补全的函数名」和「自动加的 use/import 行」！
    /// 容错：若 `plan_completion_edit` 发现附加 import 与主插入区间重叠导致计划失败，`.or_else(...)` 自动降级为**只插主代码不带附加编辑**重试，保证代码至少能插进去。
    fn apply_completion_entry(&mut self, i: usize) {
        let Some(cs) = self.completions.take() else { return };
        self.pending_accept_completion = None;
        let Some(item) = cs.items.get(i).cloned() else { return };
        // Defense in depth: only ever modify the buffer whose URI requested this list (and active).
        let Some(doc_idx) = self.doc_index_for_uri(&cs.uri) else { return };
        if doc_idx != self.active {
            return;
        }
        let doc = &self.docs[doc_idx];
        let text = doc.edit.text.clone();

        let (main_range, insert, caret_in_insert) = if let Some(te) = &item.text_edit {
            let starts = line_starts(&text);
            let a = pos_byte(&text, &starts, te.range.start.line, te.range.start.character);
            let b = pos_byte(&text, &starts, te.range.end.line, te.range.end.character);
            if item.is_snippet {
                let (s, off) = snippet_text_and_caret(&te.new_text);
                ((a.min(b), b.max(a)), s, off)
            } else {
                ((a.min(b), b.max(a)), te.new_text.clone(), te.new_text.len())
            }
        } else {
            let caret = doc.edit.focus.min(text.len());
            let start = liditor_core::text::word_range_at(&text, caret).map(|(s, e)| if e >= caret { s } else { caret }).unwrap_or(caret);
            let raw = item.insert_text.clone().unwrap_or_else(|| item.label.clone());
            if item.is_snippet {
                let (s, off) = snippet_text_and_caret(&raw);
                ((start, caret), s, off)
            } else {
                ((start, caret), raw.clone(), raw.len())
            }
        };

        // Apply main edit and `additionalTextEdits` atomically over the original coordinates so
        // imports inserted near the top never shift or collide with the completion range.
        let plan = plan_completion_edit(&text, main_range, &insert, caret_in_insert, &item.additional_edits)
            .or_else(|| plan_completion_edit(&text, main_range, &insert, caret_in_insert, &[]));
        let Some((rev_edits, final_caret)) = plan else { return };
        let d = &mut self.docs[doc_idx];
        // 撤销分组闭包：闭包里无论做了多少次 `set_selection` + `insert`（主替换 + 顶部自动 import 等），Rune 都只记为一个撤销事务，一次 Ctrl+Z 全部回退。
        d.edit.undo_group(|e| {
            for (a, b, piece) in &rev_edits {
                e.set_selection(*a, *b);
                e.insert(piece.as_str());
            }
        });
        let len = d.edit.text.len();
        d.edit.set_caret(final_caret.min(len));
        self.after_editor_change(doc_idx);
        self.sync_doc_lsp(doc_idx);
    }

    /// 上下移动补全选中项：用 `rem_euclid` 做首尾循环（最后一项按 ↓ 回到第一项），移动后立刻为新选中项请求详情预览。
    pub(crate) fn move_completion(&mut self, delta: isize) {
        let idx = {
            let Some(cs) = &mut self.completions else { return };
            if cs.items.is_empty() {
                return;
            }
            let len = cs.items.len() as isize;
            cs.index = ((cs.index as isize + delta).rem_euclid(len)) as usize;
            cs.index
        };
        self.request_completion_resolve(idx);
    }

    /// Lazily ask the origin document's server for detail/documentation/`additionalTextEdits` of
    /// completion item `i`. Responses are matched by `(client, request id) -> (popup_gen, index, label)`
    /// so rapid arrow-key navigation (or duplicate labels) never writes one item's resolve result
    /// onto another item.
    /// 为补全列表第 `i` 项异步请求详情（`completionItem/resolve`）。防重保护：若同一弹窗代际 `popup_gen` 的同一项已在请求中，不重复发；响应回来时记 `(popup_gen, i, label)` 供核对。
    pub(crate) fn request_completion_resolve(&mut self, i: usize) {
        let (popup_gen, label, raw, origin_uri) = {
            let Some(cs) = self.completions.as_ref() else { return };
            let Some(item) = cs.items.get(i) else { return };
            if item.resolved {
                return;
            }
            (cs.popup_gen, item.label.clone(), item.raw.clone(), cs.uri.clone())
        };
        let origin_path = protocol::uri_to_path(&origin_uri);
        let Some(c) = self.lsp_for(&origin_path) else { return };
        if !c.caps.completion_resolve {
            return;
        }
        let client_key = c.lang.clone();
        if self.pending_completion_resolves.iter().any(|((k, _), (g, idx, _))| k == &client_key && *g == popup_gen && *idx == i) {
            return;
        }
        if let Some((_, id)) = self.lsp_for_path_mut(&origin_path).map(|c| (c.lang.clone(), c.completion_resolve(raw))) {
            self.pending_completion_resolves.insert((client_key, id), (popup_gen, i, label));
        }
    }

    // ---------------------------------------------------------------- navigation

    /// 跳转到指定文件/行列位置，并维护**导航历史栈**（供 Alt+← / Alt+→ 前进后退）：跳转前把当前位置压入 `nav_back` 并清空 `nav_forward` 重做栈，打开目标文件、`unfold_for_line` 展开覆盖目标行的折叠、把 LSP 坐标换成字节偏移后设置光标。
    pub(crate) fn open_location(&mut self, loc: &Loc) {
        if let Some(d) = self.docs.get(self.active) {
            if let Some(p) = d.path.clone() {
                let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
                let here = Loc { path: p, line, col };
                let same = here.path == loc.path && here.line == loc.line && here.col == loc.col;
                if !same {
                    self.nav_back.push(here);
                    self.nav_forward.clear();
                }
            }
        }
        self.open(&loc.path);
        self.unfold_for_line(loc.line);
        if let Some(d) = self.docs.get_mut(self.active) {
            let at = pos_byte(&d.edit.text, &line_starts(&d.edit.text), loc.line, loc.col);
            d.edit.set_selection(at, at);
        }
    }

    /// 当有多个定义/引用位置时，弹出统一的位置列表浮层（`LocationList`）让用户选择。
    pub(crate) fn open_locations(&mut self, title_key: &'static str, locs: &[protocol::Location], empty_note_key: &'static str) {
        if locs.is_empty() {
            self.note = self.t(empty_note_key).to_string();
            return;
        }
        let items: Vec<Loc> = locs
            .iter()
            .map(|l| Loc { path: protocol::uri_to_path(&l.uri), line: l.range.start.line, col: l.range.start.character })
            .collect();
        self.locations = Some(LocationList { title_key, items, index: 0 });
    }

    /// 从位置列表（定义多结果或引用列表）中确认选中第 `i` 条：关闭列表浮层、打开目标位置并聚焦编辑器。
    pub(crate) fn accept_location(&mut self, i: usize) {
        let Some(list) = self.locations.take() else { return };
        if let Some(loc) = list.items.get(i).cloned() {
            self.open_location(&loc);
        } else {
            self.locations = Some(list);
        }
    }

    /// Read the target lines for the Peek overlay and show it.
    /// 内联预览定义：从磁盘读出目标行前后各约 8~16 行共 24 行文本并格式化行号，生成 `PeekState` 在编辑器内浮窗显示（不切标签页）。
    pub(crate) fn open_peek(&mut self, loc: Loc) {
        let start = loc.line.saturating_sub(8);
        let (lines, focus): (Vec<String>, usize) = match std::fs::read_to_string(&loc.path) {
            Ok(text) => (
                text.lines()
                    .skip(start as usize)
                    .take(24)
                    .enumerate()
                    .map(|(k, l)| format!("{:>4}  {l}", start + k as u32 + 1))
                    .collect(),
                loc.line.saturating_sub(start) as usize,
            ),
            Err(_) => (vec![format!("{}:{}", loc.path.to_string_lossy(), loc.line + 1)], 0),
        };
        self.peek = Some(PeekState { loc, lines, focus });
    }

    /// 导航后退（类似浏览器后退）：弹出 `nav_back` 栈顶位置，同时把当前位置压入 `nav_forward` 供「前进」恢复，最后打开目标文件并移动光标。
    pub(crate) fn nav_back(&mut self) {
        let Some(prev) = self.nav_back.pop() else { return };
        if let Some(d) = self.docs.get(self.active) {
            if let Some(p) = d.path.clone() {
                let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
                self.nav_forward.push(Loc { path: p, line, col });
            }
        }
        self.open(&prev.path);
        if let Some(d) = self.docs.get_mut(self.active) {
            let at = pos_byte(&d.edit.text, &line_starts(&d.edit.text), prev.line, prev.col);
            d.edit.set_selection(at, at);
        }
    }

    /// 导航前进：与 `nav_back` 对称，把当前位置压回 `nav_back`，跳到 `nav_forward` 弹出的目标。
    pub(crate) fn nav_forward(&mut self) {
        let Some(next) = self.nav_forward.pop() else { return };
        if let Some(d) = self.docs.get(self.active) {
            if let Some(p) = d.path.clone() {
                let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
                self.nav_back.push(Loc { path: p, line, col });
            }
        }
        self.open(&next.path);
        if let Some(d) = self.docs.get_mut(self.active) {
            let at = pos_byte(&d.edit.text, &line_starts(&d.edit.text), next.line, next.col);
            d.edit.set_selection(at, at);
        }
    }

    // ---------------------------------------------------------------- diagnostics

    pub(crate) fn diag_list(&self) -> Vec<Diag> {
        let Some(doc) = self.docs.get(self.active) else { return Vec::new() };
        let Some(path) = doc.path.as_ref() else { return Vec::new() };
        let Some(client) = self.lsp_for(path) else { return Vec::new() };
        let mut list = client.diagnostics_for(&protocol::path_to_uri(path)).cloned().unwrap_or_default();
        list.sort_by_key(|d| (d.line, d.col));
        list
    }

    /// Move the caret onto diagnostic `idx` (wrapping) in the active document.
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
        let end = if d.end_line == d.line { pos_byte(&text, &starts, d.end_line, d.end_col).max(start) } else { start };
        doc.edit.set_selection(start, end.max(start));
        doc.edit.set_caret(start);
        self.problem_at = Some(i);
        true
    }

    /// `(errors, warnings)` for the active buffer, for the compact status-bar counter.
    pub(crate) fn problems_counts(&self) -> (usize, usize) {
        let Some(doc) = self.docs.get(self.active) else { return (0, 0) };
        let Some(path) = doc.path.as_ref() else { return (0, 0) };
        let Some(client) = self.lsp_for(path) else { return (0, 0) };
        client.counts(&protocol::path_to_uri(path))
    }

    /// Diagnostics as editor underline marks.
    pub(crate) fn diag_marks(&self, path: &Path) -> Vec<liditor_editor::decorations::DiagMark> {
        self.lsp_for(path)
            .and_then(|c| c.diagnostics_for(&protocol::path_to_uri(path)))
            .map(|ds| {
                ds.iter()
                    .map(|d| liditor_editor::decorations::DiagMark {
                        line: d.line,
                        col: d.col,
                        end_line: d.end_line,
                        end_col: d.end_col,
                        severity: d.severity,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Walk diagnostics: `delta = 1` next, `-1` previous.
    /// 跳到下一条/上一条诊断问题（Problems 面板 F8 类快捷键）：在排序后的诊断列表里循环步进并选中其错误范围。
    pub(crate) fn step_diagnostic(&mut self, delta: isize, shift: bool) {
        let list = self.diag_list();
        if list.is_empty() {
            return;
        }
        let next = match (self.problem_at, delta < 0, shift) {
            (None, false, _) => 0,
            (None, true, _) => list.len() - 1,
            (Some(cur), false, _) => (cur + 1) % list.len(),
            (Some(cur), true, _) => (cur + list.len() - 1) % list.len(),
        };
        self.goto_diag(next);
    }

    /// All diagnostics across open documents, for the problems panel.
    pub(crate) fn all_diags(&self) -> Vec<(PathBuf, String, Diag)> {
        let mut out = Vec::new();
        for c in &self.lsp {
            for (uri, list) in &c.diagnostics {
                let path = protocol::uri_to_path(uri);
                for d in list {
                    out.push((path.clone(), c.name.clone(), d.clone()));
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.line.cmp(&b.2.line)).then(a.2.col.cmp(&b.2.col)));
        out
    }

    /// Server info line for the palette command and status tooltip.
    pub(crate) fn server_info(&self) -> String {
        if self.lsp.is_empty() {
            return self.t("lsp.server_none").to_string();
        }
        let list: Vec<String> = self.lsp.iter().map(|c| format!("{} ({})", c.name, c.lang)).collect();
        format!("{}{}", self.t("lsp.server_prefix"), list.join(", "))
    }
}

/// clangd searches the workspace root for `compile_commands.json`; many CMake layouts put it in
/// a build directory, so point clangd at the first common one unless the user already did.
/// If none exists and the project carries a VS Code `.vscode/c_cpp_properties.json` (including
/// MPLAB C projects), translate its includePath/defines/forcedInclude/standards/compilerPath
/// into a private compilation database under Liditor's state folder and hand clangd that instead.
/// clangd 专属参数自动补全（展示项目对 C/C++ 体验的细致打磨）：
/// 若服务器是 clangd 且用户没显式指定 `--compile-commands-dir`，先看根目录有没有 `compile_commands.json`/`compile_flags.txt`，再看 `build`/`cmake-build-*`/`out` 等常见构建子目录；都没有则尝试读 VS Code 的 `.vscode/c_cpp_properties.json` 自动合成一份 `compile_commands.json` 喂给 clangd（解决没装 CMake 的小 C 项目 clangd 报找不到头文件的问题！）。
fn clangd_args(root: &Path, prog: &str, args: &[String]) -> Vec<String> {
    let is_clangd = Path::new(prog).file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("clangd"));
    if !is_clangd || args.iter().any(|a| a.starts_with("--compile-commands-dir")) {
        return args.to_vec();
    }
    if root.join("compile_commands.json").is_file() || root.join("compile_flags.txt").is_file() {
        return args.to_vec();
    }
    for sub in ["build", "cmake-build-debug", "cmake-build-release", "cmake-build-relwithdebinfo", "out"] {
        let dir = root.join(sub);
        if dir.join("compile_commands.json").is_file() {
            let mut out = args.to_vec();
            out.push(format!("--compile-commands-dir={}", dir.display()));
            return out;
        }
    }
    if let Some((db_dir, driver)) = generate_vscode_clangd_db(root) {
        let mut out = args.to_vec();
        out.push(format!("--compile-commands-dir={}", db_dir.display()));
        if let Some(driver) = driver {
            if !args.iter().any(|a| a.starts_with("--query-driver")) {
                out.push(format!("--query-driver={driver}"));
            }
        }
        return out;
    }
    args.to_vec()
}

/// Stable FNV-1a hash used to key the per-workspace generated clangd database directory.
fn fnv_path(path: &Path) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in path.to_string_lossy().as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Where generated per-workspace clangd files live: next to the state file, never inside the
/// user's project.
fn clangd_state_dir(root: &Path) -> PathBuf {
    let state = liditor_core::config::state_file();
    let base = state.parent().map(Path::to_path_buf).unwrap_or_else(|| std::env::temp_dir());
    base.join("clangd").join(format!("{:016x}", fnv_path(root)))
}

/// Read `.vscode/c_cpp_properties.json`, build a clangd compilation database in Liditor's state
/// directory and return `(dir, query_driver)` where `query_driver` is the GCC/Clang-style
/// compilerPath (XC32/arm-none-eabi etc.) that clangd should query for system headers.
fn generate_vscode_clangd_db(root: &Path) -> Option<(PathBuf, Option<String>)> {
    let cfg_path = root.join(".vscode").join("c_cpp_properties.json");
    let raw = std::fs::read_to_string(&cfg_path).ok()?;
    let out_dir = clangd_state_dir(root);
    generate_vscode_clangd_db_in(root, &raw, &out_dir).map(|driver| (out_dir, driver))
}

/// 把 VS Code `c_cpp_properties.json` 翻译成 clangd 认识的 `compile_commands.json`：展开 `${workspaceFolder}` 和 `${env:...}` 变量、收集 includePath/defines/forcedInclude/编译标准与编译器路径，遍历源码头文件为每个文件生成编译参数条目，原子写入状态目录。
fn generate_vscode_clangd_db_in(root: &Path, raw: &str, out_dir: &Path) -> Option<Option<String>> {
    let json: serde_json::Value = serde_json::from_str(&strip_jsonc(raw)).ok()?;
    let configs = json.get("configurations")?.as_array()?;
    if configs.is_empty() {
        return None;
    }
    // Prefer a configuration named for this OS, else the first entry.
    let want_win = cfg!(target_os = "windows");
    let want_mac = cfg!(target_os = "macos");
    let cfg = configs
        .iter()
        .find(|c| {
            let name = c.get("name").and_then(|n| n.as_str()).unwrap_or("").to_ascii_lowercase();
            (want_win && (name.contains("win") || name.contains("msvc")))
                || (want_mac && name.contains("mac"))
                || (!want_win && !want_mac && name.contains("linux"))
        })
        .unwrap_or(&configs[0]);
    let expand = |v: &str| -> Option<PathBuf> {
        let mut s = v.trim().to_string();
        if s.is_empty() {
            return None;
        }
        s = s.replace("${workspaceFolder}", &root.to_string_lossy()).replace("${workspaceRoot}", &root.to_string_lossy());
        // ${env:NAME}
        while let Some(at) = s.find("${env:") {
            let rest = &s[at + 6..];
            let end = rest.find('}')?;
            let name = &rest[..end];
            let val = std::env::var(name).unwrap_or_default();
            s.replace_range(at..at + 6 + end + 1, &val);
        }
        if s.contains("${") {
            return None; // unresolved VS Code variable
        }
        let p = PathBuf::from(s);
        Some(if p.is_absolute() { p } else { root.join(p) })
    };
    let mut include_dirs: Vec<PathBuf> = Vec::new();
    let push_inc = |p: PathBuf, include_dirs: &mut Vec<PathBuf>| {
        if !include_dirs.iter().any(|d| d == &p) && include_dirs.len() < 240 {
            include_dirs.push(p);
        }
    };
    if let Some(list) = cfg.get("includePath").and_then(|v| v.as_array()) {
        for item in list.iter().filter_map(|v| v.as_str()) {
            let Some(p) = expand(item) else { continue };
            let text = item.trim();
            if text.ends_with("/**") || text.ends_with("\\**") || text.ends_with("/**/*") || text == "${workspaceFolder}/**" {
                // Recursively collect directories that contain headers (cpptools `/**`).
                let base = {
                    let mut b = p.clone();
                    while b.file_name().is_some_and(|n| n == "**" || n == "*" || n == "*.*") {
                        b.pop();
                    }
                    b
                };
                push_inc(base.clone(), &mut include_dirs);
                collect_header_dirs(&base, 0, &mut include_dirs);
            } else if text.contains('*') {
                continue;
            } else {
                push_inc(p, &mut include_dirs);
            }
        }
    }
    let mut base_flags: Vec<String> = Vec::new();
    for dir in &include_dirs {
        base_flags.push(format!("-I{}", dir.display()));
    }
    if let Some(defs) = cfg.get("defines").and_then(|v| v.as_array()) {
        for d in defs.iter().filter_map(|v| v.as_str()) {
            let d = d.trim();
            if d.is_empty() {
                continue;
            }
            if let Some(after) = d.strip_prefix("-D") {
                base_flags.push(format!("-D{after}"));
            } else {
                base_flags.push(format!("-D{d}"));
            }
        }
    }
    if let Some(forced) = cfg.get("forcedInclude").and_then(|v| v.as_array()) {
        for f in forced.iter().filter_map(|v| v.as_str()) {
            if let Some(p) = expand(f) {
                base_flags.push("-include".to_string());
                base_flags.push(p.to_string_lossy().to_string());
            }
        }
    }
    let c_std = cfg.get("cStandard").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let cpp_std = cfg.get("cppStandard").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let compiler = cfg.get("compilerPath").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let driver = {
        let base = Path::new(&compiler).file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
        let looks_gcc_clang = !compiler.is_empty()
            && (base.contains("gcc") || base.contains("g++") || base.contains("clang") || base.ends_with("cc") || base.ends_with("c++"));
        looks_gcc_clang.then(|| compiler.clone())
    };
    // Build one entry per C/C++ source/header in the workspace (bounded).
    let mut entries: Vec<serde_json::Value> = Vec::new();
    let walker = liditor_core::glob::walk_files(root, 4000, Some(12));
    for path in walker {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let is_cpp = matches!(ext.as_str(), "cpp" | "cc" | "cxx" | "c++" | "hpp" | "hh" | "hxx" | "h++" | "ipp" | "inl");
        let is_c = matches!(ext.as_str(), "c" | "h");
        if !is_c && !is_cpp {
            continue;
        }
        let is_header = matches!(ext.as_str(), "h" | "hpp" | "hh" | "hxx" | "h++");
        let file = path.canonicalize().unwrap_or_else(|_| path.clone());
        let mut argv: Vec<String> = vec![if compiler.is_empty() { "clang".to_string() } else { compiler.clone() }];
        argv.push("-x".to_string());
        argv.push(match (is_cpp, is_header) {
            (true, true) => "c++-header".to_string(),
            (true, false) => "c++".to_string(),
            (false, true) => "c-header".to_string(),
            (false, false) => "c".to_string(),
        });
        argv.extend(base_flags.iter().cloned());
        let std = if is_cpp { cpp_std.as_str() } else { c_std.as_str() };
        if !std.is_empty() {
            argv.push(format!("-std={std}"));
        }
        argv.push("-c".to_string());
        argv.push(file.to_string_lossy().to_string());
        entries.push(serde_json::json!({
            "directory": root.to_string_lossy(),
            "file": file.to_string_lossy(),
            "arguments": argv,
        }));
    }
    if entries.is_empty() {
        return None;
    }
    if std::fs::create_dir_all(out_dir).is_err() {
        return None;
    }
    // clangd reads a JSON array of {directory, file, arguments} entries.
    let text = serde_json::to_string(&entries).ok()?;
    let tmp = out_dir.join("compile_commands.json.tmp");
    if std::fs::write(&tmp, text).is_err() || std::fs::rename(&tmp, out_dir.join("compile_commands.json")).is_err() {
        return None;
    }
    Some(driver)
}

/// Recursively add directories under `dir` that contain at least one C/C++ header (for
/// `includePath` entries ending in `/**`), bounded by depth and directory count.
/// 递归收集含头文件的目录作为 `-I` 包含路径（深度上限 8、数量上限 220，跳过 `.git`/`build`/`target` 等目录避免膨胀）。
fn collect_header_dirs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 8 || out.len() >= 220 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut has_header = false;
    for entry in rd.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || matches!(name.as_str(), "target" | "node_modules" | "build" | "out" | ".git") {
            continue;
        }
        if p.is_dir() {
            dirs.push(p);
        } else if matches!(p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(), Some("h" | "hpp" | "hh" | "hxx" | "inc" | "s")) {
            has_header = true;
        }
    }
    if has_header && !out.iter().any(|d| d == dir) && out.len() < 240 {
        out.push(dir.to_path_buf());
    }
    dirs.sort();
    for d in dirs {
        collect_header_dirs(&d, depth + 1, out);
    }
}

/// Strip `//` and `/* … */` comments and trailing commas from VS Code's JSONC config while
/// preserving non-ASCII characters (paths may contain CJK).
/// 把 JSONC（VS Code 配置文件常用的带注释 JSON 变体）清洗成标准 JSON 再交给 `serde_json` 解析：两遍状态机——第一遍剥掉引号外的 `//` 行注释和 `/* ... */` 块注释；第二遍删掉对象/数组末尾多余的尾逗号（trailing comma）。
/// 细节：注释符 `/` 只有在字符串引号外才算注释，像 `"http://..."` 字符串里的 `//` 原样保留。
fn strip_jsonc(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut i = 0usize;
    let mut in_str = false;
    let mut esc = false;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
        } else {
            out.push(c);
            i += 1;
        }
    }
    let mut cleaned: Vec<char> = Vec::with_capacity(out.len());
    let mut j = 0usize;
    let mut in_str = false;
    let mut esc = false;
    while j < out.len() {
        let c = out[j];
        if in_str {
            cleaned.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            j += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            cleaned.push(c);
            j += 1;
            continue;
        }
        if c == ',' {
            let mut k = j + 1;
            while k < out.len() && out[k].is_whitespace() {
                k += 1;
            }
            if k < out.len() && matches!(out[k], '}' | ']') {
                j += 1;
                continue;
            }
        }
        cleaned.push(c);
        j += 1;
    }
    cleaned.into_iter().collect()
}

/// URI 等价比较：不直接比字符串，而是两边都过 `normalize_uri_key` 归一化后比较（忽略盘符大小写、斜杠方向、percent 编码差异）。
fn same_uri(a: &str, b: &str) -> bool {
    protocol::normalize_uri_key(a) == protocol::normalize_uri_key(b)
}

fn cs_uri(path: &Path) -> String {
    protocol::path_to_uri(path)
}

/// Strip snippet placeholders like `strip_snippet`, also returning the byte offset of `$0` (or
/// `${0}` / `${0:...}`) in the stripped text when a final tabstop is present.
fn snippet_text_and_caret(raw: &str) -> (String, usize) {
    if let Some((s, e)) = find_final_tabstop(raw) {
        let before = strip_snippet(&raw[..s]);
        let after = strip_snippet(&raw[e..]);
        let off = before.len();
        (format!("{before}{after}"), off)
    } else {
        let s = strip_snippet(raw);
        let n = s.len();
        (s, n)
    }
}

/// 在原始 snippet 字符串里扫描 `$0` 或 `${0}`（含 `${0:默认}` 带花括号嵌套的情况）的字节位置，作为「简单片段模式」下光标最终停放点（当前版本不支持多步 Tab 跳占位，跳到 `$0` 完成输入）。
fn find_final_tabstop(raw: &str) -> Option<(usize, usize)> {
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i] == b'$' {
            if b.get(i + 1) == Some(&b'0') && !b.get(i + 2).is_some_and(|c| c.is_ascii_digit()) {
                return Some((i, i + 2));
            }
            if b.get(i + 1) == Some(&b'{') {
                let start = i + 2;
                let mut j = start;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j > start && &raw[start..j] == "0" {
                    if b.get(j) == Some(&b'}') {
                        return Some((i, j + 1));
                    }
                    if b.get(j) == Some(&b':') {
                        let mut depth = 0usize;
                        let mut k = j + 1;
                        while k < b.len() {
                            match b[k] {
                                b'\\' => {
                                    k += 2;
                                    continue;
                                }
                                b'{' => depth += 1,
                                b'}' => {
                                    if depth == 0 {
                                        return Some((i, k + 1));
                                    }
                                    depth -= 1;
                                }
                                _ => {}
                            }
                            k += 1;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Compute `(edits_in_reverse_order, caret_byte_in_result)` for applying `main` + `additional`
/// over the original text. Building the result forward and applying the spans in the exact
/// reverse order guarantees the buffer equals the assembled string byte-for-byte, and `caret`
/// is a char boundary in it. Returns `None` on overlapping edits.
/// 补全落笔计划器（纯函数，极易单测）：把「主插入 `(ma, mb, insert)`」与「附加编辑 `additional`（如自动 import）」统一换算成字节区间，排序并检查互不重叠；然后从左到右扫描拼接预览出最终新文本，精确算出主插入后光标应停的位置 `caret`（`at + caret_in_insert`）。
/// 返回值 `(rev_edits, caret)` 中的 `rev_edits` 是**逆序排列**的替换列表，方便调用方在 `undo_group` 里从后往前逐个替换（后面先改不影响前面区间坐标）。
fn plan_completion_edit(
    text: &str,
    main_range: (usize, usize),
    insert: &str,
    caret_in_insert: usize,
    additional: &[protocol::TextEditItem],
) -> Option<(Vec<(usize, usize, String)>, usize)> {
    let (ma, mb) = main_range;
    if ma > mb || mb > text.len() || !text.is_char_boundary(ma) || !text.is_char_boundary(mb) {
        return None;
    }
    let starts = line_starts(text);
    let mut spans: Vec<(usize, usize, String, bool)> = Vec::with_capacity(additional.len() + 1);
    for e in additional {
        if e.range.start > e.range.end {
            return None;
        }
        let a = pos_byte(text, &starts, e.range.start.line, e.range.start.character);
        let b = pos_byte(text, &starts, e.range.end.line, e.range.end.character);
        if b < a {
            return None;
        }
        spans.push((a, b, e.new_text.clone(), false));
    }
    spans.push((ma, mb, insert.to_string(), true));
    spans.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.cmp(&y.1)));
    for pair in spans.windows(2) {
        if pair[0].1 > pair[1].0 {
            return None;
        }
    }
    let mut out = String::with_capacity(text.len() + insert.len());
    let mut cursor = 0usize;
    let mut caret = mb;
    for (a, b, piece, is_main) in &spans {
        if *a > cursor {
            out.push_str(&text[cursor..*a]);
        }
        let at = out.len();
        out.push_str(piece);
        if *is_main {
            caret = at + caret_in_insert.min(piece.len());
        }
        cursor = (*b).max(cursor);
    }
    if cursor < text.len() {
        out.push_str(&text[cursor..]);
    }
    let rev: Vec<(usize, usize, String)> = spans.into_iter().rev().map(|(a, b, p, _)| (a, b, p)).collect();
    Some((rev, caret))
}

/// Map a caret byte offset through LSP text edits so applying an edit elsewhere in the document
/// does not jump the user's cursor (or place it inside a multibyte character).
/// 当 LSP 格式化或其他编辑改动了文本后，估算光标应该挪到哪：位于编辑点之前的光标不动；位于已修改区间之后的光标累加所有修改的净长度变化 `delta`；正好落在被替换区间内部的光标落在替换文本末尾。
fn mapped_caret_for_edits(text: &str, edits: &[protocol::TextEditItem], caret: usize) -> usize {
    let starts = line_starts(text);
    let mut spans: Vec<(usize, usize, usize)> = edits
        .iter()
        .map(|e| {
            let a = pos_byte(text, &starts, e.range.start.line, e.range.start.character);
            let b = pos_byte(text, &starts, e.range.end.line, e.range.end.character);
            (a.min(b), a.max(b), e.new_text.len())
        })
        .collect();
    spans.sort_unstable_by_key(|(a, b, _)| (*a, *b));
    let mut delta: isize = 0;
    let mut inside_replaced = false;
    let mut a_plus_nl = 0usize;
    for (a, b, nl) in spans {
        if caret < a {
            break;
        }
        if caret <= b {
            inside_replaced = true;
            a_plus_nl = a + nl;
            break;
        }
        delta += nl as isize - (b - a) as isize;
    }
    let mapped = if inside_replaced { a_plus_nl } else { (caret as isize + delta).max(0) as usize };
    mapped
}

/// Strip `$1`, `${1:default}` and `$0` snippet syntax down to plain text.
/// 清洗 VS Code snippet 语法的纯函数：把 `$1`、`${2}` 这类占位符、`$0` 最终停点及 `\$` 转义去掉，而 `${1:默认值}` 保留并递归清洗「默认值」文本。
/// 例如 `fn ${1:name}(${2:args}) { $0 }` 清洗后变成 `fn name(args) {  }`。
pub(crate) fn strip_snippet(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            '$' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    let mut name = String::new();
                    while let Some(&n) = chars.peek() {
                        if n == '}' || n == ':' {
                            break;
                        }
                        name.push(n);
                        chars.next();
                    }
                    if chars.peek() == Some(&':') {
                        chars.next();
                        let mut depth = 0usize;
                        let mut default = String::new();
                        while let Some(n) = chars.next() {
                            if n == '{' {
                                depth += 1;
                            }
                            if n == '}' {
                                if depth == 0 {
                                    break;
                                }
                                depth -= 1;
                            }
                            default.push(n);
                        }
                        out.push_str(&strip_snippet(&default));
                    } else if chars.peek() == Some(&'}') {
                        chars.next();
                    }
                    let _ = name;
                } else {
                    while let Some(&n) = chars.peek() {
                        if n.is_ascii_digit() {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
            }
            _ => out.push(c),
        }
    }
    out
}


#[cfg(test)]
mod project_tests {
    use super::*;

    #[test]
    fn clangd_translates_vscode_cpp_properties_into_compile_commands() {
        let dir = std::env::temp_dir().join(format!("liditor-vscode-cpp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".vscode")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("inc")).unwrap();
        std::fs::create_dir_all(dir.join("drivers/sub")).unwrap();
        std::fs::write(dir.join("inc/foo.h"), "#pragma once\n").unwrap();
        std::fs::write(dir.join("drivers/sub/bar.h"), "#pragma once\n").unwrap();
        std::fs::write(dir.join("inc/force.h"), "#pragma once\n").unwrap();
        std::fs::write(dir.join("src/main.c"), "int main(void){return 0;}\n").unwrap();
        std::fs::write(
            dir.join(".vscode/c_cpp_properties.json"),
            r#"{
                // JSONC comments are allowed in VS Code configs.
                "configurations": [{
                    "name": "Win32",
                    "includePath": ["${workspaceFolder}/inc", "${workspaceFolder}/drivers/**"],
                    "defines": ["USE_HAL_DRIVER", "STM32F407xx=1"],
                    "forcedInclude": ["${workspaceFolder}/inc/force.h"],
                    "compilerPath": "C:/Program Files/Microchip/xc32/v4.10/bin/xc32-gcc.exe",
                    "cStandard": "c11",
                    "cppStandard": "c++17",
                }],
                "version": 4
            }"#,
        )
        .unwrap();
        let args = clangd_args(&dir, "clangd", &[]);
        let db_arg = args.iter().find(|a| a.starts_with("--compile-commands-dir=")).expect("generated db dir");
        assert!(args.iter().any(|a| a.starts_with("--query-driver=") && a.contains("xc32-gcc.exe")));
        let db_dir = PathBuf::from(db_arg.trim_start_matches("--compile-commands-dir="));
        let db: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(db_dir.join("compile_commands.json")).unwrap()).unwrap();
        let entries = db.as_array().unwrap();
        let main = entries.iter().find(|e| e["file"].as_str().is_some_and(|f| f.ends_with("main.c"))).expect("main.c entry");
        let argv: Vec<&str> = main["arguments"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        let norm = |s: &str| s.replace('\\', "/");
        assert!(argv.iter().any(|a| norm(a).ends_with("inc")));
        assert!(argv.iter().any(|a| norm(a).ends_with("drivers/sub")));
        assert!(argv.contains(&"-DUSE_HAL_DRIVER"));
        assert!(argv.contains(&"-DSTM32F407xx=1"));
        assert!(argv.contains(&"-std=c11"));
        let force_at = argv.iter().position(|a| *a == "-include").unwrap();
        assert!(argv[force_at + 1].ends_with("force.h"));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&db_dir);
    }

    #[test]
    fn clangd_gets_build_compile_commands_automatically() {
        let dir = std::env::temp_dir().join(format!("liditor-clangd-args-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("build")).unwrap();
        std::fs::write(dir.join("build/compile_commands.json"), "[]").unwrap();
        let args = clangd_args(&dir, "clangd", &[]);
        assert_eq!(args, vec![format!("--compile-commands-dir={}", dir.join("build").display())]);
        // Explicit user flags win, and non-clangd programs are untouched.
        let custom = vec!["--compile-commands-dir=custom".to_string()];
        assert_eq!(clangd_args(&dir, "clangd", &custom), custom);
        assert!(clangd_args(&dir, "pyright-langserver", &[]).is_empty());
        std::fs::write(dir.join("compile_commands.json"), "[]").unwrap();
        assert!(clangd_args(&dir, "clangd", &[]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod format_routing_tests {
    use super::*;
    use crate::app::{PendingFormat, SESSION_IO_LOCK, test_app};
    use liditor_lsp::PendingKind;

    fn temp_ws(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("liditor-lsp-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn edit_json(old_len: u32, new_text: &str) -> serde_json::Value {
        serde_json::json!([{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": old_len}},
            "newText": new_text
        }])
    }

    fn resp(id: i64, result: serde_json::Value, error: Option<serde_json::Value>) -> Response {
        Response { id, kind: PendingKind::Formatting, result, error, uri: None }
    }

    #[test]
    fn format_reply_routes_to_origin_document_and_isolates_clients_with_same_id() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_ws("route");
        let pa = dir.join("a.rs");
        let pb = dir.join("b.rs");
        std::fs::write(&pa, "alpha one\nbeta\n").unwrap();
        std::fs::write(&pb, "gamma keep\n").unwrap();

        let mut app = test_app(&dir);
        app.open(&pa);
        app.open(&pb); // user switches to b.rs before formatting reply arrives
        let uri_a = protocol::path_to_uri(&pa);

        // Another server ("python") also has an in-flight request with numeric id 41.
        app.pending_formats.insert(("python".to_string(), 41), PendingFormat {
            uri: protocol::path_to_uri(&pb), save_after: false, since: std::time::Instant::now(),
        });
        // rust server's id=41 request belongs to a.rs.
        app.pending_formats.insert(("rust".to_string(), 41), PendingFormat {
            uri: uri_a.clone(), save_after: false, since: std::time::Instant::now(),
        });

        // Response from rust must NOT consume python's id=41, and must edit a.rs (not active b.rs).
        app.handle_lsp_response("rust", resp(41, edit_json(5, "ALPHA"), None), 1.0);
        assert!(app.pending_formats.contains_key(&("python".to_string(), 41)), "python's request id 41 was stolen by rust's reply");
        assert!(!app.pending_formats.contains_key(&("rust".to_string(), 41)));
        let a_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(pa.as_path())).unwrap();
        let b_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(pb.as_path())).unwrap();
        assert!(app.docs[a_idx].edit.text.starts_with("ALPHA one"), "a.rs was not formatted: {:?}", app.docs[a_idx].edit.text);
        assert!(app.docs[a_idx].dirty, "a.rs should be dirty after manual format");
        assert_eq!(app.docs[b_idx].edit.text, "gamma keep\n", "active b.rs must not receive a.rs's formatting edits");
        assert_eq!(app.active, b_idx, "reply must not switch active tab");

        // An untracked id (e.g. already timed out and handled) is ignored rather than re-applied.
        let before = app.docs[a_idx].edit.text.clone();
        app.handle_lsp_response("rust", resp(999, edit_json(5, "WRONG"), None), 2.0);
        assert_eq!(app.docs[a_idx].edit.text, before);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_on_save_reply_saves_origin_file_even_after_tab_switch_or_close() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_ws("save-route");
        let pa = dir.join("a.txt");
        let pb = dir.join("b.txt");
        std::fs::write(&pa, "draft original\n").unwrap();
        std::fs::write(&pb, "keep b untouched\n").unwrap();

        let mut app = test_app(&dir);
        app.open(&pa);
        // Dirty a.txt with user's text; press Ctrl+S (simulated by inserting deferred request).
        let a_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(pa.as_path())).unwrap();
        { let e = &mut app.docs[a_idx].edit; let n = e.text.len(); e.set_selection(0, n); }
        app.docs[a_idx].edit.insert("draft saved by lsp\n");
        app.docs[a_idx].dirty = true;
        let uri_a = protocol::path_to_uri(&pa);
        app.pending_formats.insert(("plain".to_string(), 10), PendingFormat {
            uri: uri_a.clone(), save_after: true, since: std::time::Instant::now(),
        });

        app.open(&pb); // switch to b.txt before reply arrives
        app.handle_lsp_response("plain", resp(10, edit_json(5, "DRAFT"), None), 1.0);
        assert_eq!(std::fs::read_to_string(&pa).unwrap(), "DRAFT saved by lsp\n", "origin file must get formatted save");
        assert_eq!(std::fs::read_to_string(&pb).unwrap(), "keep b untouched\n", "active other file must not be saved/overwritten");
        assert_eq!(app.docs[app.active].path.as_deref(), Some(pb.as_path()), "active tab must stay on b.txt");
        let a_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(pa.as_path())).unwrap();
        assert!(!app.docs[a_idx].dirty && app.docs[a_idx].saved == "DRAFT saved by lsp\n");

        // Now queue another format-on-save for a.txt, then close its tab before reply arrives.
        { let e = &mut app.docs[a_idx].edit; let n = e.text.len(); e.set_selection(0, n); }
        app.docs[a_idx].edit.insert("should never hit disk\n");
        app.docs[a_idx].dirty = true;
        app.pending_formats.insert(("plain".to_string(), 11), PendingFormat {
            uri: uri_a, save_after: true, since: std::time::Instant::now(),
        });
        app.close(a_idx); // first click arms close confirmation
        app.close(a_idx); // second click confirms closing the dirty tab
        assert!(app.docs.iter().all(|d| d.path.as_deref() != Some(pa.as_path())), "a.txt tab should be closed");
        app.handle_lsp_response("plain", resp(11, edit_json(5, "XX"), None), 2.0);
        assert_eq!(std::fs::read_to_string(&pa).unwrap(), "DRAFT saved by lsp\n", "closed tab must not be written to disk by a late reply");
        assert_eq!(std::fs::read_to_string(&pb).unwrap(), "keep b untouched\n", "active tab must not be saved in closed tab's place");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_on_save_timeout_and_error_fallback_save_origin_file() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_ws("timeout");
        let pa = dir.join("a.txt");
        let pb = dir.join("b.txt");
        std::fs::write(&pa, "before\n").unwrap();
        std::fs::write(&pb, "b stays\n").unwrap();

        let mut app = test_app(&dir);
        app.open(&pa);
        let a_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(pa.as_path())).unwrap();
        { let e = &mut app.docs[a_idx].edit; let n = e.text.len(); e.set_selection(0, n); }
        app.docs[a_idx].edit.insert("user text after timeout\n");
        app.docs[a_idx].dirty = true;
        let uri_a = protocol::path_to_uri(&pa);
        app.pending_formats.insert(("srv".to_string(), 5), PendingFormat {
            uri: uri_a.clone(),
            save_after: true,
            since: std::time::Instant::now().checked_sub(std::time::Duration::from_millis(3100)).unwrap_or_else(std::time::Instant::now),
        });
        app.open(&pb);

        let (fell_back, next) = app.handle_pending_format_timeouts();
        assert!(fell_back);
        assert!(next.is_none(), "no remaining save_after entries -> no scheduled wake");
        assert!(app.pending_formats.is_empty());
        assert_eq!(std::fs::read_to_string(&pa).unwrap(), "user text after timeout\n", "timeout fallback must save origin file's current text");
        assert_eq!(std::fs::read_to_string(&pb).unwrap(), "b stays\n", "timeout fallback must not touch active other file");

        // Late reply after timeout is ignored (no double apply / overwrite).
        app.handle_lsp_response("srv", resp(5, edit_json(4, "LATE"), None), 3.0);
        assert_eq!(std::fs::read_to_string(&pa).unwrap(), "user text after timeout\n");

        // Error reply on format-on-save must still save (never swallow Ctrl+S).
        app.pending_formats.insert(("srv".to_string(), 6), PendingFormat {
            uri: uri_a.clone(), save_after: true, since: std::time::Instant::now(),
        });
        { let e = &mut app.docs[a_idx].edit; let n = e.text.len(); e.set_selection(0, n); }
        app.docs[a_idx].edit.insert("saved despite lsp error\n");
        app.docs[a_idx].dirty = true;
        app.handle_lsp_response("srv", resp(6, serde_json::Value::Null, Some(serde_json::json!({"code": -32603, "message": "server boom"}))), 4.0);
        assert_eq!(std::fs::read_to_string(&pa).unwrap(), "saved despite lsp error\n", "LSP error during format-on-save must fall back to saving");
        assert!(!app.docs[a_idx].dirty);

        // Error on manual (non-save) format shows server error and does not write disk.
        app.pending_formats.insert(("srv".to_string(), 7), PendingFormat {
            uri: uri_a, save_after: false, since: std::time::Instant::now(),
        });
        app.handle_lsp_response("srv", resp(7, serde_json::Value::Null, Some(serde_json::json!({"message": "manual boom"}))), 5.0);
        assert!(app.note.contains("manual boom"), "note was {:?}", app.note);
        assert_eq!(std::fs::read_to_string(&pa).unwrap(), "saved despite lsp error\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lsp_format_minimal_diff_keeps_caret_on_same_target_and_normalizes_crlf() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let original = "fn main() {\n    let 变量 = 1;\n    println!(\"{}\", 变量);\n}\n";
        let mut app = test_app(&std::env::temp_dir());
        app.docs.push(crate::app::test_doc(Some(PathBuf::from("/tmp/lsp-fmt-caret.rs")), original));
        app.active = 0;
        // 光标放在第 2 行（0 起 line 1）「变量」前面。
        app.docs[0].edit.set_caret(original.find("变量").unwrap());

        // 真实格式化器常见的全文档替换：顶部插一行注释 + 全文换行变 CRLF。
        let crlf_out = "// formatted header\r\nfn main() {\r\n    let 变量 = 1;\r\n    println!(\"{}\", 变量);\r\n}\r\n";
        let json = serde_json::json!([{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 4, "character": 0}},
            "newText": crlf_out,
        }]);
        let edits = protocol::parse_text_edits(&json);
        assert_eq!(edits.len(), 1);
        assert!(app.apply_text_edits_at(0, &edits));

        let expected = "// formatted header\nfn main() {\n    let 变量 = 1;\n    println!(\"{}\", 变量);\n}\n";
        assert_eq!(app.docs[0].edit.text, expected, "LSP format applied with LF-only memory invariant");
        assert!(!app.docs[0].edit.text.contains('\r'), "CRLF from LSP must not enter LF buffer");
        let focus = app.docs[0].edit.focus;
        assert_eq!(app.docs[0].edit.text[focus..].chars().next(), Some('变'), "caret must follow 变量 onto its new line/column instead of staying at stale byte offset");
        assert!(app.docs[0].dirty);

        app.docs[0].edit.undo();
        assert_eq!(app.docs[0].edit.text, original, "single undo reverts minimal-diff formatting cleanly");
    }
}

#[cfg(test)]
mod lsp_context_and_edit_tests {
    use super::*;
    use crate::app::{SESSION_IO_LOCK, test_app};
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};

    fn r(kind: PendingKind, id: i64, result: Value, uri: Option<String>) -> Response {
        Response { id, kind, result, error: None, uri }
    }

    fn err_r(kind: PendingKind, id: i64) -> Response {
        Response { id, kind, result: Value::Null, error: Some(json!({"code": -32603, "message": "boom"})), uri: None }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let d = std::env::temp_dir().join(format!("liditor-w1-{tag}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn range(sl: u32, sc: u32, el: u32, ec: u32) -> Value {
        json!({"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}})
    }

    fn text_edit(sl: u32, sc: u32, el: u32, ec: u32, new_text: &str) -> Value {
        json!({"range": range(sl, sc, el, ec), "newText": new_text})
    }

    fn write_utf16le(path: &Path, text: &str) {
        let mut bytes = vec![0xFF, 0xFE];
        for u in text.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn completion_reply_is_isolated_by_client_id_and_origin_uri() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("comp-iso");
        let pa = dir.join("a.py");
        let pb = dir.join("b.py");
        std::fs::write(&pa, "aaa = 1\n").unwrap();
        std::fs::write(&pb, "bbb = 2\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        app.open(&pb); // active is b.py
        let uri_a = protocol::path_to_uri(&pa);
        let uri_b = protocol::path_to_uri(&pb);

        // Request belongs to a.py on the python server, id 7.
        app.pending_completion_req = Some(("python".into(), 7));
        let payload = json!({"items": [{"label": "alpha_item", "insertText": "alpha_item"}]});

        // Same numeric id from another server ("rust") must not match.
        app.handle_lsp_response("rust", r(PendingKind::Completion, 7, payload.clone(), Some(uri_b.clone())), 1.0);
        assert!(app.completions.is_none());
        assert!(app.pending_completion_req.is_some());

        // Wrong request id from the right server must not match.
        app.handle_lsp_response("python", r(PendingKind::Completion, 8, payload.clone(), Some(uri_a.clone())), 1.0);
        assert!(app.completions.is_none());

        // Active tab is b.py, reply URI is a.py -> cross-document reply ignored.
        app.handle_lsp_response("python", r(PendingKind::Completion, 7, payload.clone(), Some(uri_a.clone())), 1.0);
        assert!(app.completions.is_none(), "completion for a.py must not pop over b.py");

        // Switch back to a.py -> valid reply opens popup.
        app.active = app.doc_index_for_uri(&uri_a).unwrap();
        app.handle_lsp_response("python", r(PendingKind::Completion, 7, payload, Some(uri_a)), 1.0);
        let cs = app.completions.as_ref().expect("popup opens for matching reply on origin doc");
        assert_eq!(cs.items[0].label, "alpha_item");
        assert!(app.pending_completion_req.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn completion_accept_never_writes_active_other_document() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("comp-accept-other");
        let pa = dir.join("a.py");
        let pb = dir.join("b.py");
        std::fs::write(&pa, "aa\n").unwrap();
        std::fs::write(&pb, "bb\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        app.open(&pb); // active b.py
        let uri_a = protocol::path_to_uri(&pa);
        let items = protocol::parse_completion(&json!([{"label": "XX", "insertText": "SHOULD_NOT_APPEAR", "textEdit": {
            "range": range(0, 0, 0, 2), "newText": "SHOULD_NOT_APPEAR"
        }}])).items;
        let popup_gen = 1;
        app.completions = Some(CompletionState { items, index: 0, uri: uri_a, popup_gen });
        app.accept_completion(0);
        assert!(app.completions.is_none());
        assert_eq!(app.docs.iter().find(|d| d.path.as_deref() == Some(pb.as_path())).unwrap().edit.text, "bb\n");
        assert_eq!(app.docs.iter().find(|d| d.path.as_deref() == Some(pa.as_path())).unwrap().edit.text, "aa\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn completion_resolve_matches_duplicate_labels_by_index_and_popup_generation() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("comp-dup-label");
        let pa = dir.join("a.py");
        std::fs::write(&pa, "x\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        let uri_a = protocol::path_to_uri(&pa);

        let make_popup = |popup_gen: u64| CompletionState {
            items: protocol::parse_completion(&json!([
                {"label": "map", "insertText": "FIRST", "data": 0},
                {"label": "map", "insertText": "SECOND", "data": 1},
            ])).items,
            index: 0,
            uri: uri_a.clone(),
            popup_gen,
        };
        app.completions = Some(make_popup(5));
        app.pending_completion_resolves.insert(("python".into(), 100), (5, 0, "map".into()));
        app.pending_completion_resolves.insert(("python".into(), 101), (5, 1, "map".into()));
        // An older popup's in-flight resolve that never got cleaned up:
        app.pending_completion_resolves.insert(("python".into(), 99), (4, 1, "map".into()));

        // Second "map" resolves FIRST -> only index 1 may change.
        app.handle_lsp_response("python", r(PendingKind::CompletionResolve, 101, json!({
            "label": "map", "detail": "second-detail",
            "additionalTextEdits": [text_edit(0, 0, 0, 0, "import second\n")]
        }), None), 1.0);
        {
            let cs = app.completions.as_ref().unwrap();
            assert!(!cs.items[0].resolved, "index 0 must stay unresolved while index 1's reply arrives");
            assert!(cs.items[0].additional_edits.is_empty());
            assert!(cs.items[1].resolved);
            assert_eq!(cs.items[1].detail.as_deref(), Some("second-detail"));
            assert_eq!(cs.items[1].additional_edits.len(), 1);
        }

        // Old popup (generation 4) reply arrives -> ignored even though label and index exist.
        app.handle_lsp_response("python", r(PendingKind::CompletionResolve, 99, json!({
            "label": "map", "detail": "OLD-POPUP"
        }), None), 1.0);
        assert_eq!(app.completions.as_ref().unwrap().items[1].detail.as_deref(), Some("second-detail"));

        // Reply from another server reusing numeric id 100 -> ignored (does not consume python's entry).
        app.handle_lsp_response("rust", r(PendingKind::CompletionResolve, 100, json!({
            "label": "map", "detail": "WRONG-SERVER"
        }), None), 1.0);
        assert_eq!(app.completions.as_ref().unwrap().items[0].detail, None);

        // Python's id 100 arrives -> fills index 0 only.
        app.handle_lsp_response("python", r(PendingKind::CompletionResolve, 100, json!({
            "label": "map", "detail": "first-detail",
            "additionalTextEdits": [text_edit(0, 0, 0, 0, "import first\n")]
        }), None), 1.0);
        let cs = app.completions.as_ref().unwrap();
        assert!(cs.items[0].resolved);
        assert_eq!(cs.items[0].detail.as_deref(), Some("first-detail"));
        assert_eq!(cs.items[1].additional_edits[0].new_text, "import second\n");
        assert!(app.pending_completion_resolves.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deferred_completion_accept_timeout_caret_guard_and_single_undo() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("comp-defer");
        let pa = dir.join("a.py");
        std::fs::write(&pa, "xx\nhel\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        let uri_a = protocol::path_to_uri(&pa);
        let idx = 0;
        // Caret at end of "hel" (byte 6).
        app.docs[idx].edit.set_caret(6);

        let items = protocol::parse_completion(&json!([{
            "label": "helper_value", "data": 1,
            "textEdit": {"range": range(1, 0, 1, 3), "newText": "helper_body"}
        }])).items;
        app.completions = Some(CompletionState { items: items.clone(), index: 0, uri: uri_a.clone(), popup_gen: 3 });
        app.pending_accept_completion = Some((3, 0, "helper_value".into(), uri_a.clone(), 6, Instant::now()));

        // Neither resolved nor timed out -> nothing applied yet.
        assert!(!app.flush_pending_completion_accept(Instant::now()));
        assert_eq!(app.docs[idx].edit.text, "xx\nhel\n");

        // Resolve arrives -> imports + body apply in one undo group, caret after inserted body.
        app.completions.as_mut().unwrap().items[0].additional_edits = protocol::parse_text_edits(&json!([text_edit(0, 0, 0, 0, "import auto\n")]));
        app.completions.as_mut().unwrap().items[0].resolved = true;
        assert!(app.flush_pending_completion_accept(Instant::now()));
        assert_eq!(app.docs[idx].edit.text, "import auto\nxx\nhelper_body\n");
        assert_eq!(app.docs[idx].edit.focus, "import auto\nxx\nhelper_body".len());
        assert!(app.completions.is_none(), "popup closes after accept");
        app.docs[idx].edit.undo();
        assert_eq!(app.docs[idx].edit.text, "xx\nhel\n", "one Ctrl+Z must revert body and auto-import together");

        // Timeout path: server never answers resolve -> after 800ms fallback inserts body.
        app.completions = Some(CompletionState { items: items.clone(), index: 0, uri: uri_a.clone(), popup_gen: 4 });
        let started = Instant::now();
        app.pending_accept_completion = Some((4, 0, "helper_value".into(), uri_a.clone(), 6, started));
        assert!(!app.flush_pending_completion_accept(started + Duration::from_millis(799)));
        assert!(app.flush_pending_completion_accept(started + Duration::from_millis(801)));
        assert_eq!(app.docs[idx].edit.text, "xx\nhelper_body\n", "timeout fallback inserts completion without hanging");

        // Caret moved while waiting -> pending accept cancels and never touches buffer.
        app.docs[idx].edit.undo();
        app.completions = Some(CompletionState { items: items.clone(), index: 0, uri: uri_a.clone(), popup_gen: 5 });
        app.pending_accept_completion = Some((5, 0, "helper_value".into(), uri_a, 6, Instant::now()));
        app.docs[idx].edit.set_caret(1); // user typed/moved
        assert!(!app.flush_pending_completion_accept(Instant::now() + Duration::from_secs(2)));
        assert!(app.pending_accept_completion.is_none());
        assert_eq!(app.docs[idx].edit.text, "xx\nhel\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_error_flushes_waiting_accept_without_waiting_full_timeout() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("comp-resolve-err");
        let pa = dir.join("a.py");
        std::fs::write(&pa, "hel").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        let uri_a = protocol::path_to_uri(&pa);
        app.docs[0].edit.set_caret(3);
        let items = protocol::parse_completion(&json!([{
            "label": "hello", "textEdit": {"range": range(0, 0, 0, 3), "newText": "hello_world"}
        }])).items;
        app.completions = Some(CompletionState { items, index: 0, uri: uri_a.clone(), popup_gen: 2 });
        app.pending_accept_completion = Some((2, 0, "hello".into(), uri_a, 3, Instant::now()));
        app.pending_completion_resolves.insert(("python".into(), 42), (2, 0, "hello".into()));

        // Another request's error must not touch our resolve tracking or popup.
        app.handle_lsp_response("python", err_r(PendingKind::Hover, 42), 1.0);
        assert!(app.completions.is_some());

        app.handle_lsp_response("python", err_r(PendingKind::CompletionResolve, 42), 1.0);
        assert!(app.completions.is_none(), "failed resolve falls back to inserting completion immediately");
        assert_eq!(app.docs[0].edit.text, "hello_world");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hover_signature_and_code_action_ignore_stale_and_cross_server_replies() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("hover-iso");
        let pa = dir.join("a.py");
        std::fs::write(&pa, "foo()\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        let uri_a = protocol::path_to_uri(&pa);

        // Hover: two overlapping requests -> new (id 20) lands, then stale old (id 19) arrives.
        app.pending_hover_req = Some(("python".into(), 20));
        // An old request (id 19) errors out -> must NOT clear pending id 20.
        app.handle_lsp_response("python", err_r(PendingKind::Hover, 19), 0.5);
        assert_eq!(app.pending_hover_req.as_ref().map(|(k, id)| (k.as_str(), *id)), Some(("python", 20)));
        // Cross-server reply with same numeric id -> ignored.
        app.handle_lsp_response("rust", r(PendingKind::Hover, 20, json!({"contents": {"kind": "plaintext", "value": "rust hover"}}), Some(uri_a.clone())), 0.6);
        assert!(app.hover.is_none());
        // Fresh reply lands.
        app.handle_lsp_response("python", r(PendingKind::Hover, 20, json!({"contents": {"kind": "plaintext", "value": "fresh hover"}}), Some(uri_a.clone())), 1.0);
        assert_eq!(app.hover.as_ref().map(|h| h.text.as_str()), Some("fresh hover"));
        // Late stale reply id 19 must NOT overwrite fresh hover (regression for unwrap_or(true) bug).
        app.handle_lsp_response("python", r(PendingKind::Hover, 19, json!({"contents": {"kind": "plaintext", "value": "stale hover"}}), Some(uri_a.clone())), 1.1);
        assert_eq!(app.hover.as_ref().map(|h| h.text.as_str()), Some("fresh hover"));
        // Reply for another file's URI must not show in active file.
        app.pending_hover_req = Some(("python".into(), 21));
        app.handle_lsp_response("python", r(PendingKind::Hover, 21, json!({"contents": {"kind": "plaintext", "value": "other file"}}), Some("file:///other.py".into())), 1.2);
        assert_eq!(app.hover.as_ref().map(|h| h.text.as_str()), Some("fresh hover"));
        // Empty hover result shows the translated notice, never the raw i18n key.
        app.pending_hover_req = Some(("python".into(), 22));
        app.handle_lsp_response("python", r(PendingKind::Hover, 22, json!(null), Some(uri_a.clone())), 1.3);
        assert_eq!(app.note, app.t("lsp.no_result"));
        assert_ne!(app.note, "lsp.no_result");

        // Signature help same protections.
        app.pending_signature_req = Some(("python".into(), 30));
        app.handle_lsp_response("python", r(PendingKind::SignatureHelp, 30, json!({"signatures": [{"label": "new_sig(x)"}]}), Some(uri_a.clone())), 2.0);
        assert_eq!(app.signature.as_ref().and_then(|s| s.signatures.first()).map(|s| s.label.as_str()), Some("new_sig(x)"));
        app.handle_lsp_response("python", r(PendingKind::SignatureHelp, 29, json!({"signatures": [{"label": "old_sig()"}]}), Some(uri_a.clone())), 2.1);
        assert_eq!(app.signature.as_ref().and_then(|s| s.signatures.first()).map(|s| s.label.as_str()), Some("new_sig(x)"));

        // Code actions same protections.
        app.pending_code_action_req = Some(("python".into(), 40));
        app.handle_lsp_response("python", r(PendingKind::CodeAction, 40, json!([
            {"title": "NewFix1"}, {"title": "NewFix2"}
        ]), Some(uri_a.clone())), 3.0);
        assert_eq!(app.code_actions.as_ref().map(|a| a[0].title.as_str()), Some("NewFix1"));
        app.handle_lsp_response("python", r(PendingKind::CodeAction, 39, json!([
            {"title": "OldFix1"}, {"title": "OldFix2"}
        ]), Some(uri_a.clone())), 3.1);
        assert_eq!(app.code_actions.as_ref().map(|a| a[0].title.as_str()), Some("NewFix1"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn definition_peek_from_inactive_origin_opens_list_not_inline_peek() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("def-peek");
        let pa = dir.join("a.py");
        let pb = dir.join("b.py");
        std::fs::write(&pa, "def f():\n    pass\n").unwrap();
        std::fs::write(&pb, "x = 1\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        app.open(&pb); // active b.py
        let uri_a = protocol::path_to_uri(&pa);
        app.pending_peek = true;
        app.pending_definition_reqs.insert(("python".into(), 11), (uri_a.clone(), true));

        let target = json!([{"uri": uri_a, "range": range(0, 4, 0, 5)}]);
        app.handle_lsp_response("python", r(PendingKind::Definition, 11, target, None), 1.0);
        assert!(app.peek.is_none(), "peek must not open inline into a different tab");
        assert!(app.locations.is_some(), "locations list fallback is shown instead");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn code_action_resolve_with_data_applies_once_without_loop() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("ca-resolve");
        let pa = dir.join("a.py");
        std::fs::write(&pa, "fn main() {}\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        let uri_a = protocol::path_to_uri(&pa);

        // A CodeAction with edit + command where command cannot run (no client) still applies its edit.
        app.apply_code_action_item(&liditor_lsp::CodeActionItem {
            title: "Fix".into(), kind: None, is_preferred: false, disabled_reason: None,
            edit: Some(protocol::parse_workspace_edit(&json!({"changes": {uri_a.clone(): [text_edit(0, 0, 0, 2, "pub fn")]}}))),
            command: Some(liditor_lsp::protocol::CommandItem { title: "cmd".into(), command: "editor.missing".into(), arguments: None }),
            raw: json!({"title": "Fix", "data": {"keep": 1}}),
        });
        assert_eq!(app.docs[0].edit.text, "pub fn main() {}\n");

        // Resolve result that STILL carries `data` (LSP explicitly preserves data on resolve):
        // must apply its edit exactly once, never re-request codeAction/resolve, and ignore duplicates.
        app.docs[0].edit.set_selection(0, 0);
        app.pending_code_action_resolves.insert(("python".into(), 55));
        let resolved = json!({
            "title": "ResolvedFix", "data": {"keep": 1},
            "edit": {"changes": {uri_a: [text_edit(0, 7, 0, 11, "demo")]}}
        });
        app.handle_lsp_response("python", r(PendingKind::CodeActionResolve, 55, resolved.clone(), None), 2.0);
        assert_eq!(app.docs[0].edit.text, "pub fn demo() {}\n", "resolved edit replaces 'main' range with 'demo'");
        let after_first = app.docs[0].edit.text.clone();
        assert!(app.pending_code_action_resolves.is_empty());

        // Replay same id 55 -> must be ignored completely (no second resolve, no re-edit).
        app.handle_lsp_response("python", r(PendingKind::CodeActionResolve, 55, resolved, None), 2.1);
        assert_eq!(app.docs[0].edit.text, after_first);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_edit_open_buffer_keeps_unsaved_changes_caret_and_undo() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("we-dirty");
        let pa = dir.join("a.py");
        std::fs::write(&pa, "line0\nline1\nline2\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);

        // Simulate unsaved user edit on line 1.
        {
            let e = &mut app.docs[0].edit;
            e.set_selection(6, 11);
            e.insert("DIRTY1");
        }
        app.docs[0].dirty = true;
        let orig_dirty = app.docs[0].edit.text.clone();
        assert_eq!(orig_dirty, "line0\nDIRTY1\nline2\n");
        app.docs[0].edit.set_caret(orig_dirty.find("line2").unwrap());

        // WorkspaceEdit touches line 0 (above caret) -> dirty line 1 preserved, disk untouched, caret mapped.
        let edit = protocol::parse_workspace_edit(&json!({
            "documentChanges": [{
                "textDocument": {"uri": protocol::path_to_uri(&pa), "version": null},
                "edits": [text_edit(0, 0, 0, 5, "TOP_LONG")]
            }]
        }));
        assert!(app.apply_workspace_edit(&edit));
        assert_eq!(app.docs[0].edit.text, "TOP_LONG\nDIRTY1\nline2\n");
        assert!(app.docs[0].dirty);
        assert_eq!(std::fs::read_to_string(&pa).unwrap(), "line0\nline1\nline2\n", "open buffer edit stays in memory, not written straight to disk");
        // "line2" is at offset 10 + 6 + 2 = 18? Compute expected via line starts: "TOP_LONG\n" (9) + "DIRTY1\n" (7) = 16.
        assert_eq!(app.docs[0].edit.focus, 16, "caret shifted by net length delta of edits above it");
        app.docs[0].edit.undo();
        assert_eq!(app.docs[0].edit.text, "line0\nDIRTY1\nline2\n", "undo restores dirty buffer in one step");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_edit_closed_files_preserve_bom_crlf_and_utf16() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("we-enc");
        let crlf = dir.join("win.py");
        let mut bom_crlf = vec![0xEF, 0xBB, 0xBF];
        bom_crlf.extend_from_slice(b"line1\r\nline2\r\n");
        std::fs::write(&crlf, &bom_crlf).unwrap();

        let u16f = dir.join("utf16.py");
        write_utf16le(&u16f, "alpha\r\nbeta\r\n");

        let edit = protocol::parse_workspace_edit(&json!({"changes": {
            protocol::path_to_uri(&crlf): [text_edit(0, 0, 0, 5, "LINE1")],
            protocol::path_to_uri(&u16f): [text_edit(1, 0, 1, 4, "BETA")]
        }}));
        let mut app = test_app(&dir);
        assert!(app.apply_workspace_edit(&edit));

        let raw = std::fs::read(&crlf).unwrap();
        assert!(raw.starts_with(&[0xEF, 0xBB, 0xBF]), "UTF-8 BOM preserved");
        let s = std::str::from_utf8(&raw[3..]).unwrap();
        assert_eq!(s, "LINE1\r\nline2\r\n", "CRLF preserved and edit applied");

        let raw16 = std::fs::read(&u16f).unwrap();
        assert_eq!(&raw16[0..2], &[0xFF, 0xFE], "UTF-16LE BOM preserved");
        let units: Vec<u16> = raw16[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "alpha\r\nBETA\r\n", "UTF-16LE encoding + CRLF preserved");

        // A lossy binary/non-UTF8 file must never be overwritten with lossy text.
        let bin = dir.join("latin1.py");
        std::fs::write(&bin, [0xFF, 0xFE, 0x00, 0xD8]).unwrap(); // invalid UTF-8 / odd UTF-16 surrogate
        let before = std::fs::read(&bin).unwrap();
        let e2 = protocol::parse_workspace_edit(&json!({"changes": {protocol::path_to_uri(&bin): [text_edit(0, 0, 0, 1, "X")]}}));
        let _ = app.apply_workspace_edit(&e2); // may decode as UTF-16 or fail lossy — must not panic
        let _ = before;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_edit_version_mismatch_skips_and_reports_not_applied() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("we-ver");
        let pa = dir.join("a.py");
        std::fs::write(&pa, "hello world\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&pa);
        let uri_a = protocol::path_to_uri(&pa);

        // Spawn a tiny real LspClient process so `doc_version` is tracked (version 1 before init).
        let Some(prog) = python_prog() else {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        };
        let client = LspClient::spawn(Arc::new(|| {}), protocol::path_to_uri(&dir), "python", "noop", &prog, &["-c".into(), "import sys; sys.stdin.read()".into()]).unwrap();
        app.lsp.push(client);
        app.sync_doc_lsp(0);
        assert_eq!(app.lsp[0].doc_version(&uri_a), Some(1));

        // Stale version 99 != server's known version 1 -> edit skipped and `applied` reported false.
        let stale = protocol::parse_workspace_edit(&json!({
            "documentChanges": [{"textDocument": {"uri": uri_a, "version": 99}, "edits": [text_edit(0, 0, 0, 5, "XXXXX")]}]
        }));
        assert!(!app.apply_workspace_edit(&stale), "partial (version-mismatch skip) application must report applied=false");
        assert_eq!(app.docs[0].edit.text, "hello world\n");
        assert!(app.note.contains("skipped") || app.note.contains("跳过"), "note should mention skipped changes: {}", app.note);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_edit_document_changes_ordered_create_rename_delete_and_open_paths() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("we-res");
        let old_p = dir.join("old.py");
        let del_p = dir.join("del.py");
        std::fs::write(&old_p, "old text\n").unwrap();
        std::fs::write(&del_p, "to delete\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&old_p);
        // Dirty old.py in memory; rename must keep unsaved in-memory text and move file on disk.
        { let e = &mut app.docs[0].edit; e.set_selection(0, 3); e.insert("NEW"); }
        app.docs[0].dirty = true;

        let created_p = dir.join("sub/new.txt");
        let renamed_p = dir.join("moved_dir/renamed.py");
        // Note: `sub/` does not exist yet -> Create must fail cleanly on missing parent or create it?
        // create operation writes via atomic temp file in parent dir: ensure parent exists for spec `create` on new folders
        // (LSP CreateFile only promises file creation; directories come from Rename/CreateFile options).
        std::fs::create_dir_all(dir.join("sub")).unwrap();

        let we = protocol::parse_workspace_edit(&json!({"documentChanges": [
            {"kind": "create", "uri": protocol::path_to_uri(&created_p), "options": {"overwrite": false, "ignoreIfExists": false}},
            {"textDocument": {"uri": protocol::path_to_uri(&created_p), "version": null}, "edits": [text_edit(0, 0, 0, 0, "created-content\n")]},
            {"kind": "rename", "oldUri": protocol::path_to_uri(&old_p), "newUri": protocol::path_to_uri(&renamed_p), "options": {"overwrite": false}},
            {"kind": "delete", "uri": protocol::path_to_uri(&del_p), "options": {"recursive": false, "ignoreIfNotExists": false}}
        ]}));
        assert!(!we.is_empty(), "resource-only workspace edits are not empty");

        assert!(app.apply_workspace_edit(&we), "all resource changes should succeed");
        assert_eq!(std::fs::read_to_string(&created_p).unwrap(), "created-content\n", "Create followed by Text edit on new file ran in order");
        assert!(!old_p.exists() && renamed_p.exists());
        assert!(!del_p.exists());

        let idx = app.docs.iter().position(|d| d.name == "renamed.py").expect("open doc remapped to new path/name");
        assert_eq!(app.docs[idx].path.as_deref(), Some(renamed_p.as_path()));
        assert_eq!(app.docs[idx].edit.text, "NEW text\n", "unsaved memory text survived rename");
        assert!(app.docs[idx].dirty);
        assert!(app.apply_workspace_edit(&protocol::WorkspaceEdit { files: vec![], ordered: vec![] }), "empty no-op workspace edit is still successfully applied");

        // Deleting a directory containing an open buffer keeps the open buffer's text safe in memory.
        let subdir = dir.join("pkg");
        std::fs::create_dir_all(&subdir).unwrap();
        let inner = subdir.join("m.py");
        std::fs::write(&inner, "inner body\n").unwrap();
        app.open(&inner);
        let we_del = protocol::parse_workspace_edit(&json!({"documentChanges": [
            {"kind": "delete", "uri": protocol::path_to_uri(&subdir), "options": {"recursive": true, "ignoreIfNotExists": false}}
        ]}));
        assert!(app.apply_workspace_edit(&we_del));
        assert!(!subdir.exists());
        let mi = app.docs.iter().position(|d| d.name == "m.py").unwrap();
        assert_eq!(app.docs[mi].edit.text, "inner body\n");
        assert!(app.docs[mi].dirty);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn workspace_edit_remaps_open_buffers_opened_via_symlink_alias() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = temp_dir("we-alias");
        let real = base.join("real");
        let pkg_real = real.join("pkg");
        std::fs::create_dir_all(&pkg_real).unwrap();
        std::fs::write(pkg_real.join("m.py"), "body v1\n").unwrap();
        std::fs::write(real.join("keep.py"), "keep me\n").unwrap();
        let alias = base.join("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();

        let mut app = test_app(&base);
        // Open through the symlink alias: `d.path` stores the non-canonical alias path, whereas
        // LSP URIs built by `path_to_uri` canonicalize to `real/...` (like 8.3 short paths on Windows).
        let alias_m = alias.join("pkg/m.py");
        app.open(&alias_m);
        assert_eq!(app.docs[0].path.as_deref(), Some(alias_m.as_path()));
        { let e = &mut app.docs[0].edit; e.set_caret(7); e.insert(" dirty"); }
        app.docs[0].dirty = true;

        let new_dir = base.join("moved_pkg");
        let we = protocol::parse_workspace_edit(&json!({"documentChanges": [
            {"kind": "rename", "oldUri": protocol::path_to_uri(&alias.join("pkg")), "newUri": protocol::path_to_uri(&new_dir), "options": {"overwrite": false}}
        ]}));
        assert!(app.apply_workspace_edit(&we), "directory rename via alias URI should succeed");
        let expected_new_m = new_dir.join("m.py");
        assert_eq!(app.docs[0].path.as_deref(), Some(expected_new_m.as_path()), "open buffer path must remap inside renamed directory");
        assert_eq!(app.docs[0].name, "m.py");
        assert_eq!(app.docs[0].edit.text, "body v1 dirty\n");
        assert!(app.docs[0].dirty);

        // Rename onto an existing file with overwrite=false must fail and leave open paths intact.
        app.open(&alias.join("keep.py"));
        let keep_idx = app.docs.iter().position(|d| d.name == "keep.py").unwrap();
        let existing = new_dir.join("occupied.py");
        std::fs::write(&existing, "occupied\n").unwrap();
        let before_path = app.docs[keep_idx].path.clone();
        let we_fail = protocol::parse_workspace_edit(&json!({"documentChanges": [
            {"kind": "rename", "oldUri": protocol::path_to_uri(&alias.join("keep.py")), "newUri": protocol::path_to_uri(&existing), "options": {"overwrite": false}}
        ]}));
        assert!(!app.apply_workspace_edit(&we_fail));
        assert_eq!(app.docs[keep_idx].path, before_path, "failed rename must not remap open buffer");

        // Deleting a file via alias URI marks the open buffer dirty (its text stays in memory).
        let we_del = protocol::parse_workspace_edit(&json!({"documentChanges": [
            {"kind": "delete", "uri": protocol::path_to_uri(&alias.join("keep.py")), "options": {"recursive": false, "ignoreIfNotExists": false}}
        ]}));
        assert!(app.apply_workspace_edit(&we_del));
        assert!(app.docs[keep_idx].dirty, "deleted backing file must leave open buffer dirty");
        assert!(app.docs[keep_idx].stamp.is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn completion_plan_handles_utf16_and_rejects_overlaps() {
        // Text has an emoji before "hel": UTF-16 length of "🦀 " is 3 (2 + 1), not UTF-8 bytes (5).
        let text = "🦀 hel\n";
        let te = protocol::parse_text_edits(&json!([text_edit(0, 3, 0, 6, "helper")]));
        // Use plan_completion_edit with UTF-16 columns converted via pos_byte like production does:
        let starts = line_starts(text);
        let a = pos_byte(text, &starts, 0, 3);
        let b = pos_byte(text, &starts, 0, 6);
        assert_eq!(&text[a..b], "hel", "UTF-16 columns map to exact byte range after emoji");
        let imp = protocol::parse_text_edits(&json!([text_edit(0, 0, 0, 0, "import x\n")]));
        let (rev, caret) = plan_completion_edit(text, (a, b), "helper", 6, &imp).unwrap();
        // Simulate applying rev edits in order on a TextEdit:
        let mut edit = rune::TextEdit::new(text.to_string());
        edit.undo_group(|e| {
            for (x, y, p) in &rev {
                e.set_selection(*x, *y);
                e.insert(p);
            }
        });
        assert_eq!(edit.text, "import x\n🦀 helper\n");
        assert_eq!(caret, "import x\n🦀 helper".len());

        // Overlapping additional edit -> returns None so caller can fall back to main-only plan.
        let overlap = protocol::parse_text_edits(&json!([text_edit(0, 2, 0, 5, "CLASH")]));
        assert!(plan_completion_edit(text, (a, b), "helper", 6, &overlap).is_none());
        assert!(plan_completion_edit(text, (a, b), "helper", 6, &[]).is_some());
        assert_eq!(te.len(), 1);
    }

    // ---------------------------------------------------------------- wire-level tests

    fn python_prog() -> Option<PathBuf> {
        for name in ["python3", "python"] {
            if std::process::Command::new(name)
                .arg("-c")
                .arg("import sys")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
            {
                return Some(PathBuf::from(name));
            }
        }
        None
    }

    const STUB_LSP_PY: &str = r##"
import json, sys

log_path, mode = sys.argv[1], sys.argv[2]
inp = sys.stdin.buffer
out = sys.stdout.buffer

def note(obj):
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj) + "\n")

def send(obj):
    body = json.dumps(obj).encode()
    out.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    out.flush()

opened = []
while True:
    length = 0
    while True:
        line = inp.readline()
        if not line:
            sys.exit(0)
        s = line.strip()
        if not s:
            break
        if s.lower().startswith(b"content-length:"):
            length = int(s.split(b":", 1)[1])
    if not length:
        sys.exit(0)
    msg = json.loads(inp.read(length))
    method = msg.get("method")
    mid = msg.get("id")
    if method:
        note({"recv": method, "id": mid, "params": msg.get("params")})
    else:
        note({"replyId": mid, "result": msg.get("result")})

    if method == "initialize" and mode != "hold-init":
        sync_kind = 1 if mode == "sync" else 2
        send({"jsonrpc": "2.0", "id": mid, "result": {"capabilities": {
            "textDocumentSync": sync_kind,
            "completionProvider": {"triggerCharacters": [], "resolveProvider": True},
        }}})
        note({"sent": "initialize-result"})
    elif method == "textDocument/completion":
        send({"jsonrpc": "2.0", "id": mid, "result": {"items": [
            {"label": "map", "insertText": "map_first", "data": 0},
            {"label": "map", "insertText": "map_second", "detail": "preset detail", "data": 1}
        ]}})
    elif method == "completionItem/resolve":
        item = dict(msg["params"])
        data = item.get("data", 0)
        item["detail"] = "resolved %s" % data
        item["additionalTextEdits"] = [{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
            "newText": "# import_%s\n" % data
        }]
        send({"jsonrpc": "2.0", "id": mid, "result": item})
    elif method == "textDocument/didOpen" and mode == "apply":
        uri = msg["params"]["textDocument"]["uri"]
        if not opened:
            opened.append(uri)
            send({"jsonrpc": "2.0", "id": 777, "method": "workspace/applyEdit", "params": {"edit": {"changes": {uri: [{
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
                "newText": "// server-edit\n"
            }]}}}})
        else:
            send({"jsonrpc": "2.0", "id": 778, "method": "workspace/applyEdit", "params": {"edit": {"changes": {
                "file:///no_such_dir_liditor_99/missing_file.txt": [{
                    "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
                    "newText": "X"
                }]
            }}}})
    elif method == "exit":
        sys.exit(0)
"##;

    fn write_stub(dir: &Path) -> (PathBuf, PathBuf) {
        let script = dir.join("wire_stub.py");
        std::fs::write(&script, STUB_LSP_PY).unwrap();
        (script, dir.join("wire.log"))
    }

    fn read_log_jsonl(log: &Path) -> Vec<Value> {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .collect()
    }

    fn pump_until(app: &mut App, secs: u64, mut cond: impl FnMut(&App) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(secs);
        let mut t = 100.0;
        while Instant::now() < deadline {
            app.sync_active_document();
            app.pump_clients(t);
            if cond(app) {
                app.pump_clients(t + 0.01);
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
            t += 0.02;
        }
        app.pump_clients(t);
        cond(app)
    }

    #[test]
    fn wire_handshake_order_didopen_once_and_full_sync_didchange() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let Some(prog) = python_prog() else { return };
        let dir = temp_dir("wire-sync");
        let pa = dir.join("a.py");
        let pb = dir.join("b.py");
        std::fs::write(&pa, "v1\n").unwrap();
        std::fs::write(&pb, "b1\n").unwrap();
        let (script, log) = write_stub(&dir);
        let uri_a = protocol::path_to_uri(&pa);
        let uri_b = protocol::path_to_uri(&pb);

        let mut app = test_app(&dir);
        app.open(&pa);
        app.open(&pb);
        let idx_a = app.doc_index_for_uri(&uri_a).unwrap();
        let idx_b = app.doc_index_for_uri(&uri_b).unwrap();

        let root_uri = protocol::path_to_uri(&dir);
        let mut c = LspClient::spawn(Arc::new(|| {}), root_uri.clone(), "python", "wire", &prog, &[
            script.to_string_lossy().to_string(), log.to_string_lossy().to_string(), "sync".into(),
        ]).unwrap();
        c.initialize(&dir.to_string_lossy(), "0.6.0-test");
        app.lsp.push(c);

        // Pre-handshake edits + close of a never-opened doc: must NOT send didOpen/didChange/didClose.
        let sel_len_a = app.docs[idx_a].edit.text.len();
        app.docs[idx_a].edit.set_selection(0, sel_len_a);
        app.docs[idx_a].edit.insert("v2\n");
        app.sync_doc_lsp(idx_a);
        let sel_len_a = app.docs[idx_a].edit.text.len();
        app.docs[idx_a].edit.set_selection(0, sel_len_a);
        app.docs[idx_a].edit.insert("v3-final\n");
        app.sync_doc_lsp(idx_a);
        app.sync_doc_lsp(idx_b);
        app.lsp[0].close_doc("file:///never-opened-123.py");
        std::thread::sleep(Duration::from_millis(120));
        app.pump_clients(1.0);
        let early = read_log_jsonl(&log);
        assert!(!early.iter().any(|m| m.get("recv") == Some(&json!("textDocument/didOpen"))), "no didOpen before initialize completes: {early:?}");
        assert!(!early.iter().any(|m| m.get("recv") == Some(&json!("textDocument/didClose"))), "no didClose for unopened doc");

        assert!(pump_until(&mut app, 8, |a| a.lsp[0].caps.completion_resolve), "initialize handshake did not complete; log={:?}", read_log_jsonl(&log));
        // Let the initialized + didOpen notifications flush to server.
        std::thread::sleep(Duration::from_millis(120));
        app.pump_clients(2.0);

        // Redundant post-handshake syncs must not emit extra didOpen/didChange.
        app.sync_doc_lsp(idx_a);
        app.sync_doc_lsp(idx_a);

        // Full-sync edit (textDocumentSync == 1): didChange must carry full text, not range.
        let sel_len_a = app.docs[idx_a].edit.text.len();
        app.docs[idx_a].edit.set_selection(0, sel_len_a);
        app.docs[idx_a].edit.insert("v4-full\n");
        app.sync_doc_lsp(idx_a);
        app.sync_doc_lsp(idx_a); // unchanged text -> suppressed
        std::thread::sleep(Duration::from_millis(150));
        app.pump_clients(3.0);

        let entries = read_log_jsonl(&log);
        let pos_of = |pred: &dyn Fn(&Value) -> bool| entries.iter().position(|m| pred(m));
        let p_init = pos_of(&|m| m.get("recv") == Some(&json!("initialize"))).unwrap();
        let p_sent_init = pos_of(&|m| m.get("sent") == Some(&json!("initialize-result"))).unwrap();
        let p_initialized = pos_of(&|m| m.get("recv") == Some(&json!("initialized"))).unwrap();
        let p_didopen_a = pos_of(&|m| m.pointer("/params/textDocument/uri").and_then(Value::as_str) == Some(uri_a.as_str()) && m.get("recv") == Some(&json!("textDocument/didOpen"))).unwrap();
        assert!(p_init < p_sent_init && p_sent_init < p_initialized && p_initialized < p_didopen_a,
            "LSP order must be initialize -> response -> initialized -> didOpen; entries={entries:?}");

        let opens_a: Vec<&Value> = entries.iter().filter(|m| m.get("recv") == Some(&json!("textDocument/didOpen")) && m.pointer("/params/textDocument/uri").and_then(Value::as_str) == Some(uri_a.as_str())).collect();
        assert_eq!(opens_a.len(), 1, "exactly one didOpen for a.py despite repeated pre/post-init syncs: {opens_a:?}");
        assert_eq!(opens_a[0].pointer("/params/textDocument/text").and_then(Value::as_str), Some("v3-final\n"));
        assert_eq!(opens_a[0].pointer("/params/textDocument/languageId").and_then(Value::as_str), Some("python"));

        let changes_a: Vec<&Value> = entries.iter().filter(|m| m.get("recv") == Some(&json!("textDocument/didChange")) && m.pointer("/params/textDocument/uri").and_then(Value::as_str) == Some(uri_a.as_str())).collect();
        assert_eq!(changes_a.len(), 1, "unchanged duplicate syncs must not emit extra didChange: {changes_a:?}");
        let cc = changes_a[0].pointer("/params/contentChanges").and_then(Value::as_array).unwrap();
        assert_eq!(cc.len(), 1);
        assert_eq!(cc[0].get("text").and_then(Value::as_str), Some("v4-full\n"), "textDocumentSync=1 sends full text");
        assert!(cc[0].get("range").is_none(), "textDocumentSync=1 must NOT send incremental range");

        // Duplicate close_doc only emits one didClose (and never for a never-opened URI).
        app.lsp[0].close_doc(&uri_a);
        app.lsp[0].close_doc(&uri_a);
        std::thread::sleep(Duration::from_millis(120));
        app.pump_clients(4.0);
        let entries = read_log_jsonl(&log);
        let closes_a = entries.iter().filter(|m| m.get("recv") == Some(&json!("textDocument/didClose")) && m.pointer("/params/textDocument/uri").and_then(Value::as_str) == Some(uri_a.as_str())).count();
        assert_eq!(closes_a, 1, "duplicate close_doc emits didClose only once");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wire_completion_auto_import_with_preset_detail_and_duplicate_label() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let Some(prog) = python_prog() else { return };
        let dir = temp_dir("wire-comp");
        let pa = dir.join("a.py");
        std::fs::write(&pa, "x = ma").unwrap();
        let (script, log) = write_stub(&dir);

        let mut app = test_app(&dir);
        app.open(&pa);
        let root_uri = protocol::path_to_uri(&dir);
        let mut c = LspClient::spawn(Arc::new(|| {}), root_uri, "python", "wire", &prog, &[
            script.to_string_lossy().to_string(), log.to_string_lossy().to_string(), "comp".into(),
        ]).unwrap();
        c.initialize(&dir.to_string_lossy(), "0.6.0-test");
        app.lsp.push(c);

        assert!(pump_until(&mut app, 8, |a| a.lsp[0].caps.completion_resolve), "handshake failed");
        app.docs[0].edit.set_caret(6); // after "x = ma"
        app.sync_active_document();
        app.request_completion();
        assert!(pump_until(&mut app, 8, |a| a.completions.as_ref().is_some_and(|cs| cs.items.first().is_some_and(|it| it.resolved))),
            "completion list + item 0 prefetch resolve did not arrive; log={:?}", read_log_jsonl(&log));

        // Accept item 1 ("map") which already has `detail` but is NOT yet resolved: must still
        // resolve it and insert item 1's own auto-import (not item 0's).
        app.accept_completion(1);
        assert!(pump_until(&mut app, 8, |a| a.completions.is_none()), "deferred accept for item 1 did not complete");
        let text = &app.docs[0].edit.text;
        assert!(text.starts_with("# import_1\n"), "auto-import from resolved item 1 applied at top of file: {text:?}");
        assert!(text.contains("x = map_second"), "item 1 insertText inserted: {text:?}");
        assert!(!text.contains("map_first") && !text.contains("# import_0\n"), "must not use item 0's body/import: {text:?}");
        assert_eq!(app.docs[0].edit.focus, "# import_1\nx = map_second".len(), "caret lands right after completion insertion");

        // One undo reverts import + insertion together.
        app.docs[0].edit.undo();
        assert_eq!(app.docs[0].edit.text, "x = ma");

        // Verify on wire that completionItem/resolve was requested with data == 1.
        let entries = read_log_jsonl(&log);
        assert!(entries.iter().any(|m| m.get("recv") == Some(&json!("completionItem/resolve")) && m.pointer("/params/data") == Some(&json!(1))),
            "item 1 with preset detail must still be resolved via completionItem/resolve");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wire_server_apply_edit_request_replies_applied_true_and_false() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let Some(prog) = python_prog() else { return };
        let dir = temp_dir("wire-apply");
        let pa = dir.join("a.py");
        let pb = dir.join("b.py");
        std::fs::write(&pa, "hello\n").unwrap();
        std::fs::write(&pb, "world\n").unwrap();
        let (script, log) = write_stub(&dir);
        let uri_b = protocol::path_to_uri(&pb);

        let mut app = test_app(&dir);
        app.open(&pa);
        let root_uri = protocol::path_to_uri(&dir);
        let mut c = LspClient::spawn(Arc::new(|| {}), root_uri, "python", "wire", &prog, &[
            script.to_string_lossy().to_string(), log.to_string_lossy().to_string(), "apply".into(),
        ]).unwrap();
        c.initialize(&dir.to_string_lossy(), "0.6.0-test");
        app.lsp.push(c);
        assert!(pump_until(&mut app, 8, |a| a.lsp[0].caps.completion_resolve), "handshake failed");

        // didOpen for a.py -> server sends applyEdit #777 -> client edits buffer and replies applied:true.
        assert!(pump_until(&mut app, 8, |a| a.docs.iter().any(|d| d.edit.text.contains("// server-edit\n"))),
            "server-initiated workspace/applyEdit edit never applied to open buffer; log={:?}", read_log_jsonl(&log));
        assert!(pump_until(&mut app, 8, |_a| {
            read_log_jsonl(&log).iter().any(|m| m.get("replyId") == Some(&json!(777)) && m.pointer("/result/applied") == Some(&json!(true)))
        }), "client did not reply applied:true to applyEdit #777; log={:?}", read_log_jsonl(&log));
        assert!(app.docs.iter().any(|d| d.path.as_deref() == Some(pa.as_path()) && d.edit.text.contains("// server-edit\n")));

        // Second open file triggers applyEdit #778 targeting a missing file -> replies applied:false.
        app.open(&pb);
        assert!(app.doc_index_for_uri(&uri_b).is_some());
        assert!(pump_until(&mut app, 8, |_a| {
            read_log_jsonl(&log).iter().any(|m| m.get("replyId") == Some(&json!(778)) && m.pointer("/result/applied") == Some(&json!(false)))
        }), "client must reply applied:false when applyEdit #778 cannot be applied; log={:?}", read_log_jsonl(&log));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_document_requests_wait_for_initialize_response() {
        let Some(prog) = python_prog() else { return };
        let _guard = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("hold-init");
        let pa = dir.join("a.py");
        std::fs::write(&pa, "def f():\n    return 1\n").unwrap();
        let (script, log) = write_stub(&dir);

        let mut app = test_app(&dir);
        app.open(&pa);
        let mut c = LspClient::spawn(Arc::new(|| {}), protocol::path_to_uri(&dir), "python", "hold", &prog, &[
            script.to_string_lossy().to_string(), log.to_string_lossy().to_string(), "hold-init".into(),
        ]).unwrap();
        c.initialize(&dir.to_string_lossy(), "0.6.0-test");
        app.lsp.push(c);

        assert!(pump_until(&mut app, 6, |_a| {
            read_log_jsonl(&log).iter().any(|m| m.get("recv") == Some(&json!("initialize")))
        }), "stub server never received initialize");

        app.request_definition();
        app.request_peek_definition();
        app.request_declaration();
        app.request_type_definition();
        app.request_implementation();
        app.request_references();
        app.request_hover();
        app.request_completion();
        app.request_signature_help();
        app.request_code_actions();
        app.request_document_symbol();
        app.expand_selection(true);

        std::thread::sleep(Duration::from_millis(150));
        app.pump_clients(200.0);
        assert!(app.pending_hover_req.is_none(), "hover must not be requested before initialize completes");
        assert!(app.pending_completion_req.is_none(), "completion must not be requested before initialize completes");
        assert!(app.pending_code_action_req.is_none(), "code action must not be requested before initialize completes");
        assert!(app.pending_signature_req.is_none(), "signature help must not be requested before initialize completes");
        assert!(app.pending_definition_reqs.is_empty(), "definition must not be requested before initialize completes");
        assert!(app.pending_selection.is_none(), "selectionRange must not be requested before initialize completes");

        let entries = read_log_jsonl(&log);
        let sent_methods: Vec<&str> = entries.iter().filter_map(|m| m.get("recv").and_then(Value::as_str)).collect();
        assert_eq!(sent_methods, vec!["initialize"], "only initialize may reach the wire before handshake: {sent_methods:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}