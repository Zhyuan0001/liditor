//! Buffer commands driven by keys, menus and the palette: line moves, comments, multi-cursor
//! helpers, folding and the sidebar outline.

use liditor_core::fold::{compute_folds, FoldKind, FoldRange};
use liditor_core::text::line_of_byte;
use liditor_editor::{folding, ops};

use crate::app::{App, OutlineItem};

impl App {
    /// Common bookkeeping after an explicit edit command changed the active buffer.
    pub(crate) fn mark_edited(&mut self) {
        self.edit_stamp_pending = true;
        self.preview_dirty = true;
        if let Some(d) = self.docs.get_mut(self.active) {
            d.folds_dirty = true;
            d.dirty = d.edit.text != d.saved;
        }
    }

    /// Called by the code editor after any change (typing, paste, built-in shortcuts).
    pub(crate) fn after_editor_change(&mut self, idx: usize) {
        if let Some(d) = self.docs.get_mut(idx) {
            d.dirty = d.edit.text != d.saved;
            d.folds_dirty = true;
            d.preview = false;
        }
        self.note.clear();
        self.preview_dirty = true;
        self.edit_stamp_pending = true;
        if idx == self.active && self.docs.get(idx).is_some_and(|d| d.is_markdown()) {
            self.refresh_outline();
        }
    }

    /// Auto save on focus loss when configured (`onFocusChange`).
    pub(crate) fn maybe_autosave_for_blur(&mut self) {
        if self.config.auto_save != liditor_core::config::AutoSaveMode::OnFocusChange {
            return;
        }
        let Some(d) = self.docs.get(self.active) else { return };
        if d.dirty && d.path.is_some() && !d.read_only {
            self.save();
        }
    }

    pub(crate) fn mark_folds_dirty(&mut self, i: usize) {
        if let Some(d) = self.docs.get_mut(i) {
            d.folds_dirty = true;
        }
    }

    /// Expand the snippet whose prefix ends at the caret (`fn` + Tab -> a function template
    /// with the caret inside, continuation lines indented like the current line). Returns false
    /// when the prefix is not a known snippet, so Tab keeps its normal indent behaviour.
    pub(crate) fn expand_snippet_at_caret(&mut self) -> bool {
        let i = self.active;
        let Some(d) = self.docs.get(i) else { return false };
        if d.read_only {
            return false;
        }
        let text = &d.edit.text;
        let caret = d.edit.focus.min(text.len());
        let mut start = caret;
        while start > 0 {
            let ch = text[..start].chars().next_back().unwrap();
            if ch.is_alphanumeric() || ch == '_' {
                start -= ch.len_utf8();
            } else {
                break;
            }
        }
        if start == caret {
            return false;
        }
        let prefix = text[start..caret].to_string();
        let line_start = text[..start].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let indent: String = text[line_start..start].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let Some((body, rel2)) = crate::snippets::expand(d.lang.as_deref(), &prefix, &indent) else { return false };
        let d = &mut self.docs[i];
        d.edit.set_selection(start, caret);
        d.edit.insert(&body);
        d.folds_dirty = true;
        let at = (start + rel2).min(d.edit.text.len());
        d.edit.set_selection(at, at);
        self.after_editor_change(i);
        true
    }

    // ---------------------------------------------------------------- line operations

    pub(crate) fn move_current_line(&mut self, delta: isize) -> bool {
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return false };
        let moved = ops::move_line(&mut d.edit, delta);
        if moved {
            self.mark_edited();
        }
        moved
    }

    pub(crate) fn duplicate_current_line(&mut self) {
        let i = self.active;
        if let Some(d) = self.docs.get_mut(i) {
            ops::duplicate_line(&mut d.edit);
        }
        self.mark_edited();
    }

    pub(crate) fn delete_current_line(&mut self) {
        let i = self.active;
        if let Some(d) = self.docs.get_mut(i) {
            ops::delete_lines(&mut d.edit);
        }
        self.mark_edited();
    }

    pub(crate) fn select_current_line(&mut self) {
        let i = self.active;
        if let Some(d) = self.docs.get_mut(i) {
            ops::select_line(&mut d.edit);
        }
    }

    pub(crate) fn insert_soft_tab(&mut self) -> bool {
        let width = self.config.tab_width.max(1);
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return false };
        let ok = ops::insert_soft_tab(&mut d.edit, width);
        if ok {
            self.mark_edited();
        }
        ok
    }

    pub(crate) fn unindent_current_line(&mut self) -> bool {
        let width = self.config.tab_width.max(1);
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return false };
        let ok = ops::unindent(&mut d.edit, width);
        if ok {
            self.mark_edited();
        }
        ok
    }

    pub(crate) fn toggle_comment(&mut self) {
        let lang = self.docs.get(self.active).and_then(|d| d.lang).unwrap_or("plaintext");
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return };
        match ops::toggle_comment(&mut d.edit, lang) {
            Some(commented) => {
                self.mark_edited();
                self.note = self.t(if commented { "msg.commented" } else { "msg.uncommented" }).to_string();
            }
            None => {
                if liditor_core::comment::line_comment_token(lang).is_none() {
                    self.note = self.t("msg.no_comment_token").to_string();
                }
            }
        }
    }

    pub(crate) fn trim_trailing_whitespace(&mut self) {
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return };
        if ops::trim_whitespace(&mut d.edit) {
            self.mark_edited();
            self.note = self.t("msg.trimmed").to_string();
        }
    }

    // ---------------------------------------------------------------- multi cursor

    pub(crate) fn select_next_occurrence(&mut self) {
        let i = self.active;
        if let Some(d) = self.docs.get_mut(i) {
            ops::select_next_occurrence(&mut d.edit);
        }
    }

    pub(crate) fn select_all_occurrences(&mut self) {
        let i = self.active;
        if let Some(d) = self.docs.get_mut(i) {
            ops::select_all_occurrences(&mut d.edit);
        }
    }

    pub(crate) fn add_caret_above(&mut self) -> bool {
        let i = self.active;
        self.docs.get_mut(i).is_some_and(|d| ops::add_caret_above(&mut d.edit))
    }

    pub(crate) fn add_caret_below(&mut self) -> bool {
        let i = self.active;
        self.docs.get_mut(i).is_some_and(|d| ops::add_caret_below(&mut d.edit))
    }

    pub(crate) fn undo_last_cursor(&mut self) {
        let i = self.active;
        let removed = self.docs.get_mut(i).is_some_and(|d| ops::clear_extra_carets(&mut d.edit));
        self.note = self.t(if removed { "msg.cursor_undone" } else { "msg.no_cursor_to_undo" }).to_string();
    }

    pub(crate) fn cursor_count(&self) -> usize {
        self.docs.get(self.active).map(|d| ops::caret_count(&d.edit)).unwrap_or(1)
    }

    // ---------------------------------------------------------------- folding

    /// Recompute folds and apply the collapsed display for the active buffer when stale.
    pub(crate) fn refresh_folds(&mut self) -> bool {
        let i = self.active;
        self.refresh_folds_at(i)
    }

    /// Recompute folds and apply the collapsed display for buffer `i` when stale.
    pub(crate) fn refresh_folds_at(&mut self, i: usize) -> bool {
        let tab_width = self.config.tab_width.max(1);
        let Some(d) = self.docs.get_mut(i) else { return false };
        if !d.folds_dirty {
            return false;
        }
        d.folds_dirty = false;
        let lsp = d.lsp_folds.clone();
        let markdown = d.is_markdown();
        let mut folds = compute_folds(&d.edit.text, markdown, &lsp, tab_width);
        folds.dedup_by(|a, b| a.start_line == b.start_line && a.end_line == b.end_line);
        d.fold_state.retain_valid(&folds);
        d.folds = folds;
        folding::apply_fold_display(&mut d.edit, &d.fold_state, &d.folds);
        true
    }

    /// Toggle the fold whose header is `line` in buffer `idx` (called by a gutter fold arrow).
    pub(crate) fn toggle_fold_line(&mut self, idx: usize, line: u32) {
        if idx >= self.docs.len() {
            return;
        }
        if idx != self.active {
            self.activate(idx);
        }
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return };
        if d.folds_dirty {
            let lsp = d.lsp_folds.clone();
            d.folds = compute_folds(&d.edit.text, d.is_markdown(), &lsp, self.config.tab_width.max(1));
            d.folds_dirty = false;
        }
        if !d.folds.iter().any(|r| r.start_line == line) {
            return;
        }
        d.fold_state.toggle(line);
        d.folds_dirty = true;
        if let Some(&at) = liditor_core::text::line_starts(&d.edit.text).get(line as usize + 1) {
            let hdr_end = at.saturating_sub(1);
            if d.edit.focus >= hdr_end {
                d.edit.set_caret(hdr_end.min(d.edit.text.len()));
            }
        }
        self.refresh_folds_at(i);
        let collapsed = self.docs[i].fold_state.is_collapsed(line);
        self.note = self.t(if collapsed { "msg.folded" } else { "msg.unfolded" }).to_string();
    }

    /// Move the caret onto the bracket matching the one under (or just before) the caret.
    pub(crate) fn jump_to_matching_bracket(&mut self) -> bool {
        let Some(d) = self.docs.get_mut(self.active) else { return false };
        let Some(at) = liditor_editor::decorations::matching_bracket(&d.edit.text, d.edit.focus) else { return false };
        d.edit.set_caret(at);
        true
    }

    /// Move the caret line into view after a fold change without disturbing the model text.
    fn refold_now(&mut self) {
        self.refresh_folds();
    }

    /// Toggle the fold at the caret line (an exact header wins; otherwise the innermost enclosing
    /// fold). Returns false when the line is not foldable.
    pub(crate) fn toggle_fold_at_cursor(&mut self) -> bool {
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return false };
        if d.folds_dirty {
            let lsp = d.lsp_folds.clone();
            d.folds = compute_folds(&d.edit.text, d.is_markdown(), &lsp, self.config.tab_width.max(1));
            d.folds_dirty = false;
        }
        let line = line_of_byte(&d.edit.text, d.edit.focus) as u32;
        let exact = d.folds.iter().find(|r| r.start_line == line).copied();
        let target = exact.or_else(|| {
            d.folds
                .iter()
                .filter(|r| r.start_line < line && line <= r.end_line)
                .min_by_key(|r| r.end_line - r.start_line)
                .copied()
        });
        let Some(r) = target else { return false };
        d.fold_state.toggle(r.start_line);
        let collapsed = d.fold_state.is_collapsed(r.start_line);
        // Put the caret on the fold header so subsequent typing does not land in hidden lines.
        let starts = liditor_core::text::line_starts(&d.edit.text);
        if let Some(&at) = starts.get(r.start_line as usize + 1) {
            let hdr_end = at.saturating_sub(1);
            if d.edit.focus >= hdr_end {
                d.edit.set_caret(hdr_end.min(d.edit.text.len()));
            }
        }
        d.folds_dirty = true;
        self.refold_now();
        self.note = self.t(if collapsed { "msg.folded" } else { "msg.unfolded" }).to_string();
        true
    }

    pub(crate) fn fold_at_cursor(&mut self, collapse: bool) -> bool {
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return false };
        if d.folds_dirty {
            let lsp = d.lsp_folds.clone();
            d.folds = compute_folds(&d.edit.text, d.is_markdown(), &lsp, self.config.tab_width.max(1));
            d.folds_dirty = false;
        }
        let line = line_of_byte(&d.edit.text, d.edit.focus) as u32;
        let target = d.folds.iter().find(|r| r.start_line == line).copied().or_else(|| {
            d.folds.iter().filter(|r| r.start_line < line && line <= r.end_line).min_by_key(|r| r.end_line - r.start_line).copied()
        });
        let Some(r) = target else { return false };
        if collapse {
            d.fold_state.collapse(r.start_line);
        } else {
            d.fold_state.expand(r.start_line);
        }
        d.folds_dirty = true;
        self.refold_now();
        true
    }

    /// Expand every collapsed fold that hides `line` (0-based); jumps into folded code reveal it.
    pub(crate) fn unfold_for_line(&mut self, line: u32) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        let mut changed = false;
        for r in &d.folds {
            if d.fold_state.is_collapsed(r.start_line) && r.start_line < line && line <= r.end_line {
                d.fold_state.expand(r.start_line);
                changed = true;
            }
        }
        if changed {
            d.folds_dirty = true;
        }
    }

    pub(crate) fn unfold_at_cursor(&mut self) -> bool {
        // Unfold the innermost collapsed fold containing the caret line.
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return false };
        let line = line_of_byte(&d.edit.text, d.edit.focus) as u32;
        let target = d
            .folds
            .iter()
            .filter(|r| d.fold_state.is_collapsed(r.start_line) && r.start_line <= line && line <= r.end_line)
            .min_by_key(|r| r.end_line - r.start_line)
            .copied();
        let Some(r) = target else { return false };
        d.fold_state.expand(r.start_line);
        d.folds_dirty = true;
        self.refold_now();
        self.note = self.t("msg.unfolded").to_string();
        true
    }

    pub(crate) fn fold_all(&mut self) {
        let i = self.active;
        let Some(d) = self.docs.get_mut(i) else { return };
        if d.folds_dirty {
            let lsp = d.lsp_folds.clone();
            d.folds = compute_folds(&d.edit.text, d.is_markdown(), &lsp, self.config.tab_width.max(1));
            d.folds_dirty = false;
        }
        let folds = d.folds.clone();
        d.fold_state.collapse_all(&folds);
        // Collapsing everything hides every child block; leave only the outermost folds so the
        // result is readable.
        d.folds_dirty = true;
        self.refold_now();
        self.note = self.t("msg.folded").to_string();
    }

    pub(crate) fn unfold_all(&mut self) {
        let i = self.active;
        if let Some(d) = self.docs.get_mut(i) {
            d.fold_state.clear();
            d.folds_dirty = true;
        }
        self.refold_now();
        self.note = self.t("msg.unfolded").to_string();
    }

    /// Convert language-server `foldingRange` results into fold ranges on the active document.
    pub(crate) fn apply_lsp_folds(&mut self, items: &[liditor_lsp::FoldingRangeItem]) {
        let mut out = Vec::new();
        for it in items {
            let kind = match it.kind.as_deref() {
                Some("region") | Some("imports") => FoldKind::Region,
                Some("comment") => FoldKind::Lsp,
                _ => FoldKind::Lsp,
            };
            if let Some(r) = FoldRange::new(it.start_line as usize, it.end_line as usize, kind) {
                out.push(r);
            }
        }
        if let Some(d) = self.docs.get_mut(self.active) {
            d.lsp_folds = out;
            d.folds_dirty = true;
        }
    }

    // ---------------------------------------------------------------- outline

    /// Rebuild the outline for the active document: Markdown headings locally, other languages
    /// from the language server's `documentSymbol` (requested on demand).
    pub(crate) fn refresh_outline(&mut self) {
        let Some(d) = self.docs.get(self.active) else {
            self.outline.clear();
            self.outline_doc = None;
            return;
        };
        let path = d.path.clone();
        if d.is_markdown() {
            self.outline = markdown_outline(&d.edit.text);
            self.outline_doc = path;
            return;
        }
        // Non-Markdown: ask the language server once per document; if none is available the
        // outline stays empty.
        if path != self.outline_doc {
            self.outline.clear();
            self.outline_doc = None;
        }
        let uri = match &path {
            Some(p) => liditor_lsp::protocol::path_to_uri(p),
            None => return,
        };
        let can = self.lsp_for_active().is_some_and(|c| c.caps.document_symbol);
        if can && self.outline_requested.as_deref() != Some(uri.as_str()) {
            self.outline_requested = Some(uri.clone());
            self.pending_symbols_uri = Some(uri);
            self.request_document_symbol();
        }
    }

    /// Enclosing fold headers to pin at the top of the editor for the current scroll offset.
    pub(crate) fn sticky_scope_lines(&self) -> Vec<u32> {
        let Some(d) = self.docs.get(self.active) else { return Vec::new() };
        if d.edit.text.len() > 512 * 1024 || d.folds.is_empty() {
            return Vec::new();
        }
        let line_h = self.kit().ty.mono.line_px().max(1.0);
        let off = self.editor_scroll.get().max(0.0);
        let display = ((off - 2.0).max(0.0) / line_h).floor() as usize;
        let model = folding::model_line_at_display(&d.folds, &d.fold_state, display);
        folding::scope_chain(&d.folds, model, 3)
    }

    /// The chain of outline symbols containing the caret line, outermost first. Used by the
    /// breadcrumbs bar.
    pub(crate) fn symbol_trail(&self) -> Vec<String> {
        let Some(d) = self.docs.get(self.active) else { return Vec::new() };
        let line = d.edit.line_of_byte(d.edit.focus.min(d.edit.text.len())) as u32;
        let mut stack: Vec<(usize, String)> = Vec::new();
        for item in &self.outline {
            if item.line > line {
                continue;
            }
            while stack.last().is_some_and(|(depth, _)| *depth >= item.depth) {
                stack.pop();
            }
            stack.push((item.depth, item.name.clone()));
        }
        stack.into_iter().map(|(_, name)| name).collect()
    }

    /// Store the LSP document symbols for the active document, flattened with depth.
    pub(crate) fn set_outline_symbols(&mut self, nodes: &[liditor_lsp::SymbolNode]) {
        let mut out = Vec::new();
        flatten_symbols(nodes, 0, &mut out);
        self.outline = out;
        self.outline_doc = self.docs.get(self.active).and_then(|d| d.path.clone());
    }
}

fn flatten_symbols(nodes: &[liditor_lsp::SymbolNode], depth: usize, out: &mut Vec<OutlineItem>) {
    for n in nodes {
        out.push(OutlineItem {
            name: n.name.clone(),
            line: n.selection_range.start.line,
            depth,
            kind: n.kind,
        });
        flatten_symbols(&n.children, depth + 1, out);
    }
}

fn markdown_outline(text: &str) -> Vec<OutlineItem> {
    let mut out = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for (i, line) in text.split('\n').enumerate() {
        let trimmed = line.trim_start();
        if let Some(ch) = trimmed.chars().next().filter(|c| *c == '`' || *c == '~') {
            let len = trimmed.chars().take_while(|c| *c == ch).count();
            if len >= 3 {
                match fence {
                    None => {
                        fence = Some((ch, len));
                        continue;
                    }
                    Some((fc, fl)) if fc == ch && len >= fl => {
                        fence = None;
                        continue;
                    }
                    _ => {}
                }
            }
        }
        if fence.is_some() {
            continue;
        }
        let spaces = line.bytes().take_while(|b| *b == b' ').count();
        if spaces > 3 {
            continue;
        }
        let rest = &line[spaces..];
        let hashes = rest.bytes().take_while(|b| *b == b'#').count();
        if hashes == 0 || hashes > 6 {
            continue;
        }
        let after = &rest[hashes..];
        if !(after.is_empty() || after.starts_with(' ') || after.starts_with('\t')) {
            continue;
        }
        let name = after.trim().trim_end_matches('#').trim().to_string();
        if name.is_empty() && after.trim().is_empty() {
            continue;
        }
        out.push(OutlineItem { name, line: i as u32, depth: hashes.saturating_sub(1), kind: 0 });
    }
    out
}
