//! Language-server lifecycle, requests, response handling and navigation history.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use liditor_core::text::{byte_line_col, line_starts, pos_byte};
use liditor_lsp::protocol::{self, Diag, WorkspaceEdit};
use liditor_lsp::{LspClient, PendingKind, Response, lang};
use rune::TextEdit;

use crate::app::{App, CompletionState, Loc, LocationList, PeekState, RenamePrompt};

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
        let mut responses: Vec<Response> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        for client in self.lsp.iter_mut() {
            changed |= client.pump();
            responses.extend(client.take_responses());
            notes.extend(client.take_messages());
        }
        if let Some(m) = notes.last() {
            self.note = m.clone();
            changed = true;
        }
        for r in responses {
            changed = true;
            self.handle_lsp_response(r, t);
        }
        changed
    }

    /// Sync the active (and split) document before sending requests.
    pub(crate) fn sync_active_document(&mut self) {
        let Some(doc) = self.docs.get(self.active) else { return };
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

    fn handle_lsp_response(&mut self, r: Response, t: f64) {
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
            PendingKind::Formatting | PendingKind::RangeFormatting => {
                let save_after = self.pending_format_save;
                self.pending_format_save = false;
                self.pending_format_since = None;
                let edits = protocol::parse_text_edits(&r.result);
                let formatted = if edits.is_empty() {
                    if !save_after {
                        self.note = self.t("msg.no_changes").to_string();
                    }
                    false
                } else {
                    self.apply_text_edits_active(&edits)
                };
                if save_after {
                    if let Some(path) = self.docs.get(self.active).and_then(|d| d.path.clone()) {
                        self.save_path_inner(path, false);
                        if formatted {
                            let name = self.docs.get(self.active).map(|d| d.name.clone()).unwrap_or_default();
                            self.note = format!("{} {name}", self.t("msg.formatted_saved"));
                        }
                    }
                } else if formatted {
                    self.note = self.t("msg.formatted").to_string();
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
        if let Some(c) = self.lsp_for_active_mut() {
            if c.caps.document_formatting {
                c.formatting(&uri, tab_size, true);
                self.note = self.t("lsp.requesting").to_string();
                return;
            }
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
        if let Some(c) = self.lsp_for_active_mut() {
            if c.caps.document_range_formatting {
                c.range_formatting(&uri, range, tab_size, true);
                self.note = self.t("lsp.requesting").to_string();
                return;
            }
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

    /// Apply edited text to the active buffer as one undoable insertion.
    pub(crate) fn apply_text_edits_active(&mut self, edits: &[protocol::TextEditItem]) -> bool {
        let Some(d) = self.docs.get(self.active) else { return false };
        let old_caret = d.edit.focus.min(d.edit.text.len());
        let text = d.edit.text.clone();
        let Some(new_text) = protocol::apply_text_edits(&text, edits) else { return false };
        if new_text == text {
            return false;
        }
        let d = &mut self.docs[self.active];
        d.edit.set_selection(0, d.edit.text.len());
        d.edit.insert(&new_text);
        d.edit.set_caret(old_caret.min(d.edit.text.len()));
        d.folds_dirty = true;
        self.mark_edited();
        true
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
fn clangd_args(root: &Path, prog: &str, args: &[String]) -> Vec<String> {
    let is_clangd = Path::new(prog).file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("clangd"));
    if !is_clangd || args.iter().any(|a| a.starts_with("--compile-commands-dir")) {
        return args.to_vec();
    }
    if root.join("compile_commands.json").is_file() {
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
    args.to_vec()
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
