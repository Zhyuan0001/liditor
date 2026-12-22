//! Language-server lifecycle, requests, response handling and navigation history.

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

    pub(crate) fn lsp_for_active(&self) -> Option<&LspClient> {
        let path = self.docs.get(self.active)?.path.clone()?;
        self.lsp_for(&path)
    }

    pub(crate) fn lsp_for_active_mut(&mut self) -> Option<&mut LspClient> {
        let path = self.docs.get(self.active)?.path.clone()?;
        self.lsp_for_path_mut(&path)
    }

    /// Start the server for the active file's language, once. Order of preference:
    /// `LIDITOR_LSP`/`EDITOR_LSP` override, the `[lsp]` config entry (`off` disables), then the
    /// built-in candidates. A language with no installed server is remembered as tried.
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
            Some(cmd) if cmd.trim() == "off" => return,
            Some(cmd) if !cmd.trim().is_empty() => {
                let mut parts = cmd.split_whitespace();
                match parts.next() {
                    Some(prog) => vec![(prog.to_string(), parts.map(str::to_string).collect())],
                    None => return,
                }
            }
            _ => match self.config.lsp_entry(lang_name, &ext, lang::exts_of(lang_name)) {
                Some(None) => return,
                Some(Some(cmd)) => vec![cmd],
                None => lang::default_servers(lang_name),
            },
        };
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

    pub(crate) fn notify_saved(&mut self, path: &Path, text: &str) {
        if let Some(uri) = self.docs.iter().find(|d| d.path.as_deref() == Some(path)).and_then(|_| Some(protocol::path_to_uri(path))) {
            if let Some(c) = self.lsp_for_path_mut(path) {
                c.sync(&uri, lang::lang_id_of(&c.lang), text);
                c.did_save(&uri, text);
            }
        }
    }

    pub(crate) fn notify_closed(&mut self, path: &Path) {
        if let Some(c) = self.lsp_for_path_mut(path) {
            let uri = protocol::path_to_uri(path);
            c.close_doc(&uri);
        }
    }

    /// Drain every running client: pump mail, collect responses and window messages, then
    /// handle the responses against the app state.
    fn pump_clients(&mut self, t: f64) -> bool {
        let mut changed = false;
        let mut responses: Vec<(String, Response)> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        for client in self.lsp.iter_mut() {
            changed |= client.pump();
            // Tag each response with its server key: JSON-RPC request ids are per connection, so
            // two different language servers both use ids 1, 2, 3...
            let client_key = client.lang.clone();
            responses.extend(client.take_responses().into_iter().map(|r| (client_key.clone(), r)));
            notes.extend(client.take_messages());
        }
        if let Some(m) = notes.last() {
            self.note = m.clone();
            changed = true;
        }
        for (client_key, r) in responses {
            changed = true;
            self.handle_lsp_response(&client_key, r, t);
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

    pub(crate) fn pump_lsp(&mut self, t: f64) -> bool {
        self.ensure_lsp();
        self.sync_active_document();
        self.maybe_request_folding_ranges();
        self.maybe_request_outline_symbols();
        self.pump_clients(t)
    }

    /// Ask a server that supports `foldingRange` once per document (after the handshake has
    /// filled in its capabilities) for its fold ranges.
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

    fn handle_lsp_response(&mut self, client_key: &str, r: Response, t: f64) {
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
            self.note = format!("lsp: {msg}");
            return;
        }
        self.sync_active_document();
        match r.kind {
            PendingKind::Definition => {
                let locs = protocol::parse_locations(&r.result);
                if self.pending_peek {
                    self.pending_peek = false;
                    if locs.is_empty() {
                        self.note = self.t("lsp.no_definition").to_string();
                    } else {
                        let l = &locs[0];
                        self.open_peek(Loc { path: protocol::uri_to_path(&l.uri), line: l.range.start.line, col: l.range.start.character });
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
            PendingKind::Hover => match protocol::parse_hover(&r.result) {
                Some(info) => {
                    self.hover = Some(info);
                    self.hover_at = Some(t);
                }
                None => self.note = self.t("lsp.no_result").to_string(),
            },
            PendingKind::Completion => {
                let list = protocol::parse_completion(&r.result);
                if list.items.is_empty() {
                    self.completions = None;
                    self.note = self.t("lsp.no_completions").to_string();
                } else {
                    self.completions = Some(CompletionState { items: list.items, index: 0 });
                }
            }
            PendingKind::CompletionResolve => {
                let (detail, doc) = protocol::parse_completion_resolve(&r.result);
                if let (Some(cs), Some(idx)) = (self.completions.as_mut(), self.pending_completion_item.take()) {
                    if let Some(item) = cs.items.get_mut(idx) {
                        if detail.is_some() {
                            item.detail = detail;
                        }
                        if doc.is_some() {
                            item.documentation = doc;
                        }
                    }
                }
            }
            PendingKind::SignatureHelp => {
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
                let Some((uri, line, col)) = self.pending_rename_pos.take() else { return };
                match protocol::parse_prepare_rename(&r.result) {
                    Some(info) => {
                        let placeholder = info.placeholder.or_else(|| self.active_word_at(line, col)).unwrap_or_default();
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
                    self.apply_workspace_edit(&edit);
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
                let actions = protocol::parse_code_actions(&r.result);
                if actions.is_empty() {
                    self.note = self.t("lsp.no_actions").to_string();
                } else if actions.len() == 1 {
                    self.apply_code_action_item(&actions[0]);
                } else {
                    self.code_actions = Some(actions);
                }
            }
            PendingKind::CodeActionResolve => {
                let wrapped = serde_json::Value::Array(vec![r.result.clone()]);
                if let Some(a) = protocol::parse_code_actions(&wrapped).into_iter().next() {
                    self.apply_code_action_item(&a);
                }
            }
            _ => {}
        }
    }

    fn active_word_at(&self, line: u32, col: u32) -> Option<String> {
        let d = self.docs.get(self.active)?;
        let starts = line_starts(&d.edit.text);
        let at = pos_byte(&d.edit.text, &starts, line, col);
        let (a, b) = liditor_core::text::word_range_at(&d.edit.text, at)?;
        Some(d.edit.text[a..b].to_string())
    }

    // ---------------------------------------------------------------- requests

    pub(crate) fn active_position(&self) -> Option<(String, u32, u32)> {
        let d = self.docs.get(self.active)?;
        let path = d.path.as_ref()?;
        let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
        Some((protocol::path_to_uri(path), line, col))
    }

    pub(crate) fn request_definition(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.definition(&uri, line, col);
            self.note = self.t("lsp.requesting").to_string();
        } else if !self.lightweight_definition() {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn request_peek_definition(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if self.lsp_for_active().is_some() {
            self.pending_peek = true;
            if let Some(c) = self.lsp_for_active_mut() {
                c.definition(&uri, line, col);
            }
            self.note = self.t("msg.peeking").to_string();
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn request_declaration(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.declaration(&uri, line, col);
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn request_type_definition(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.type_definition(&uri, line, col);
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn request_implementation(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.implementation(&uri, line, col);
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn request_references(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.references(&uri, line, col, true);
            self.note = self.t("lsp.requesting").to_string();
        } else if !self.lightweight_references() {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn request_hover(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if self.lsp_for_active().is_some() {
            self.hover = None;
            if let Some(c) = self.lsp_for_active_mut() {
                c.hover(&uri, line, col);
            }
            self.note = self.t("lsp.hover_loading").to_string();
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn request_completion(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.completion(&uri, line, col);
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn request_signature_help(&mut self) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        if let Some(c) = self.lsp_for_active_mut() {
            c.signature_help(&uri, line, col);
        } else {
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn request_document_symbol(&mut self) {
        self.sync_active_document();
        let Some((uri, _, _)) = self.active_position() else { return };
        self.pending_symbols_uri = Some(uri.clone());
        if let Some(c) = self.lsp_for_active_mut() {
            c.document_symbol(&uri);
        }
    }

    pub(crate) fn request_workspace_symbols(&mut self, query: &str) {
        for c in self.lsp.iter_mut() {
            if c.caps.workspace_symbol {
                c.workspace_symbol(query);
            }
        }
    }

    pub(crate) fn request_rename(&mut self, tx: &mut rune::Tx) {
        self.sync_active_document();
        let Some((uri, line, col)) = self.active_position() else { return };
        let Some(caps) = self.lsp_for_active().map(|c| (c.caps.prepare_rename, c.caps.rename)) else {
            self.note = self.t("msg.no_server").to_string();
            return;
        };
        self.pending_rename_pos = Some((uri.clone(), line, col));
        let (prepare_rename, can_rename) = caps;
        if prepare_rename {
            if let Some(c) = self.lsp_for_active_mut() {
                c.prepare_rename(&uri, line, col);
            }
        } else if can_rename {
            let placeholder = self.active_word_at(line, col).unwrap_or_default();
            let mut input = TextEdit::new(placeholder);
            input.set_single_line(true);
            input.set_caret(input.text.len());
            self.rename_prompt = Some(RenamePrompt { input, uri, line, col });
            tx.focus("rename-input", false);
        } else {
            self.pending_rename_pos = None;
            self.note = self.t("msg.no_server").to_string();
        }
    }

    pub(crate) fn submit_rename(&mut self, tx: &mut rune::Tx) {
        let Some(p) = self.rename_prompt.take() else { return };
        let new_name = p.input.text.trim().to_string();
        if !new_name.is_empty() {
            if let Some(c) = self.lsp_for_active_mut() {
                c.rename(&p.uri, p.line, p.col, &new_name);
                self.note = self.t("lsp.requesting").to_string();
            }
        }
        tx.focus("editor", false);
    }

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
        if let Some(c) = self.lsp_for_active_mut() {
            if c.caps.code_action {
                c.code_action(&uri, range, context);
                self.note = self.t("lsp.requesting").to_string();
                return;
            }
        }
        self.note = self.t("lsp.no_actions").to_string();
    }

    /// Smart selection: expand asks the language server for `textDocument/selectionRange` when it
    /// supports it (falling back to word → line → document), shrink walks the saved history back.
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
            if !c.caps.selection_range {
                return None;
            }
            Some((protocol::path_to_uri(path), line, col))
        })();
        if let Some((uri, line, col)) = req {
            if let Some(c) = self.lsp_for_active_mut() {
                c.selection_range(&uri, &[(line, col)]);
                self.pending_selection = Some((self.active, lo, hi));
                return;
            }
        }
        self.local_expand_selection(lo, hi);
    }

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

    pub(crate) fn apply_code_action_at(&mut self, i: usize) {
        let Some(actions) = self.code_actions.take() else { return };
        let Some(a) = actions.get(i) else { return };
        self.apply_code_action_item(a);
    }

    fn apply_code_action_item(&mut self, a: &liditor_lsp::CodeActionItem) {
        if let Some(edit) = &a.edit {
            if !edit.is_empty() {
                self.apply_workspace_edit(edit);
                return;
            }
        }
        if a.raw.get("data").is_some() {
            if let Some(c) = self.lsp_for_active_mut() {
                c.code_action_resolve(a.raw.clone());
                return;
            }
        }
        self.note = self.t("lsp.no_actions").to_string();
    }

    /// Apply text edits to document `idx` as one undoable edit, update dirty/fold state and sync
    /// that document to LSP (without stealing `self.active` from the user).
    pub(crate) fn apply_text_edits_at(&mut self, idx: usize, edits: &[protocol::TextEditItem]) -> bool {
        let Some(d) = self.docs.get(idx) else { return false };
        let old_caret = d.edit.focus.min(d.edit.text.len());
        let text = d.edit.text.clone();
        let Some(new_text) = protocol::apply_text_edits(&text, edits) else { return false };
        if new_text == text {
            return false;
        }
        let d = &mut self.docs[idx];
        d.edit.set_selection(0, d.edit.text.len());
        d.edit.insert(&new_text);
        d.edit.set_caret(old_caret.min(d.edit.text.len()));
        self.after_editor_change(idx);
        self.sync_doc_lsp(idx);
        true
    }

    fn handle_formatting_response(&mut self, r: Response, req: PendingFormat) {
        // Find the document that issued the request by its URI, never by current `self.active`.
        let idx = self.docs.iter().position(|d| {
            d.path.as_ref().map(|p| protocol::path_to_uri(p)).as_deref() == Some(req.uri.as_str())
        });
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

    /// Apply a `WorkspaceEdit`: open buffers change in memory (dirty), other files are rewritten.
    pub(crate) fn apply_workspace_edit(&mut self, edit: &WorkspaceEdit) {
        let mut applied = 0usize;
        for file in &edit.files {
            let path = protocol::uri_to_path(&file.uri);
            if let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(path.as_path())) {
                let text = self.docs[i].edit.text.clone();
                let Some(new_text) = protocol::apply_text_edits(&text, &file.edits) else { continue };
                if new_text == text {
                    continue;
                }
                let d = &mut self.docs[i];
                d.edit.set_selection(0, d.edit.text.len());
                d.edit.insert(&new_text);
                d.dirty = d.edit.text != d.saved;
                d.folds_dirty = true;
                applied += 1;
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let Some(new_text) = protocol::apply_text_edits(&text, &file.edits) else { continue };
                if new_text != text && std::fs::write(&path, new_text).is_ok() {
                    applied += 1;
                }
            }
        }
        if applied == 0 {
            self.note = self.t("msg.no_changes").to_string();
        } else {
            self.mark_edited();
            self.note = format!("{}: {applied}", self.t("msg.renamed"));
        }
        self.sync_active_document();
    }

    // ---------------------------------------------------------------- completions

    pub(crate) fn accept_completion(&mut self, i: usize) {
        let Some(cs) = self.completions.take() else { return };
        let Some(item) = cs.items.get(i).cloned() else { return };
        let doc = &mut self.docs[self.active];
        let text = doc.edit.text.clone();
        if let Some(te) = &item.text_edit {
            let starts = line_starts(&text);
            let a = pos_byte(&text, &starts, te.range.start.line, te.range.start.character);
            let b = pos_byte(&text, &starts, te.range.end.line, te.range.end.character);
            doc.edit.set_selection(a, b);
            let insert = if item.is_snippet { strip_snippet(&te.new_text) } else { te.new_text.clone() };
            doc.edit.insert(&insert);
        } else {
            let caret = doc.edit.focus.min(text.len());
            let start = liditor_core::text::word_range_at(&text, caret).map(|(s, e)| if e >= caret { s } else { caret }).unwrap_or(caret);
            let raw = item.insert_text.clone().unwrap_or_else(|| item.label.clone());
            let insert = if item.is_snippet { strip_snippet(&raw) } else { raw };
            doc.edit.set_selection(start, caret);
            doc.edit.insert(&insert);
        }
        doc.folds_dirty = true;
        self.mark_edited();
    }

    pub(crate) fn move_completion(&mut self, delta: isize) {
        let Some(cs) = &mut self.completions else { return };
        if cs.items.is_empty() {
            return;
        }
        let len = cs.items.len() as isize;
        cs.index = ((cs.index as isize + delta).rem_euclid(len)) as usize;
    }

    /// Lazily ask the server for detail/documentation of the highlighted completion item.
    pub(crate) fn request_completion_resolve(&mut self, i: usize) {
        let raw = {
            let Some(cs) = self.completions.as_ref() else { return };
            let Some(item) = cs.items.get(i) else { return };
            if item.detail.is_some() && item.documentation.is_some() {
                return;
            }
            item.raw.clone()
        };
        if self.lsp_for_active().is_some_and(|c| c.caps.completion_resolve) {
            self.pending_completion_item = Some(i);
            if let Some(c) = self.lsp_for_active_mut() {
                c.completion_resolve(raw);
            }
        }
    }

    // ---------------------------------------------------------------- navigation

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

    pub(crate) fn accept_location(&mut self, i: usize) {
        let Some(list) = self.locations.take() else { return };
        if let Some(loc) = list.items.get(i).cloned() {
            self.open_location(&loc);
        } else {
            self.locations = Some(list);
        }
    }

    /// Read the target lines for the Peek overlay and show it.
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

/// Strip `$1`, `${1:default}` and `$0` snippet syntax down to plain text.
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
        Response { id, kind: PendingKind::Formatting, result, error }
    }

    #[test]
    fn format_reply_routes_to_origin_document_and_isolates_clients_with_same_id() {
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
}
