//! Buffer commands driven by keys, menus and the palette: line moves, comments, multi-cursor
//! helpers, folding and the sidebar outline.
//!
//! 中文模块导读（激活文档上的编辑操作与结构化视图：脏标记、行操作、多光标、代码折叠、大纲/面包屑）：
//! - 定位：`editor_ops.rs` 是 `impl App` 的一层**薄适配胶水**——真正直接操作文本缓冲区（`TextEdit`）的纯算法在 `liditor-editor` crate 的 `ops`（行移动/复制/多光标/注释）、`folding`（折叠显示映射）、`decorations`（括号匹配/高亮）里；本文件负责把「当前激活文档 `App.docs[self.active]`」取出来调用那些算法，并在操作后更新 `App` 层的脏标记、预览、折叠缓存与状态栏提示。
//! - 读代码主线：先看 `mark_edited` 与 `after_editor_change`（所有编辑后状态同步的总开关），再看折叠三件套 `refresh_folds_at` / `toggle_fold_at_cursor` / `unfold_for_line` 以及大纲 `refresh_outline` / `sticky_scope_lines` / `symbol_trail`。

use liditor_core::fold::{compute_folds, FoldKind, FoldRange};
use liditor_core::text::line_of_byte;
use liditor_editor::{folding, ops};

use crate::app::{App, OutlineItem};

impl App {
    /// Common bookkeeping after an explicit edit command changed the active buffer.
    /// 标记当前文档发生了编辑的标准后处理：置 `edit_stamp_pending = true`（让下一帧 `poll` 更新自动保存计时起点 `last_edit_at`）、`preview_dirty = true`（通知 Markdown 预览重算）、`folds_dirty = true`，并用 `d.edit.text != d.saved` 精确刷新 `dirty` 标志。
    pub(crate) fn mark_edited(&mut self) {
        self.edit_stamp_pending = true;
        self.preview_dirty = true;
        if let Some(d) = self.docs.get_mut(self.active) {
            d.folds_dirty = true;
            d.dirty = d.edit.text != d.saved;
        }
    }

    /// Called by the code editor after any change (typing, paste, built-in shortcuts).
    /// 对指定下标 `idx` 的文档执行编辑后的状态同步（比 `mark_edited` 多了：编辑过的预览标签自动转正 `preview = false`、清空底部旧提示 `note`、若激活的是 Markdown 文档顺带刷新本地大纲）。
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
    /// 内置代码片段展开（如输入 `fn` 按 Tab 变成完整函数模板）：从光标处向左扫描字母数字下划线取出前缀词，取该行前缀之前的空白缩进 `indent` 传给 `snippets::expand`；命中模板则选中前缀区间插入展开文本，并把光标精确放到模板里标记的落点位置。
    /// 内置片段优先于触发字符补全：在本模块或按键流里先尝试展开片段，展开不了再走普通 Tab 缩进。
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
        // 用 `set_selection(start, caret)` 选中刚输入的触发词（如 `fn`），随后 `insert(&body)` 一次替换掉，撤销时一步还原。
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

    /// 软 Tab 缩进（把 Tab 键按 `config.tab_width` 转成等宽空格插入，而不是插入制表符 `\t`），调用 `liditor_editor::ops::insert_soft_tab` 处理多选区/光标对齐。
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

    /// 行注释切换（Ctrl+/）：把语言标识传给 `editor_ops` 外的 `ops::toggle_comment`（内部用 `core::comment` 按语言取 `//` 或 `#` 等注释前缀），若语言不支持注释（如纯文本）给出友好提示而非静默无反应。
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

    /// 多光标「选中下一个相同词」（Ctrl+D）：把光标处单词的下一个全词匹配也加入多光标选区，之后同时打字批量改名。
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

    /// 撤销最后一个附加光标（Ctrl+U，多光标时使用）：调 `ops::clear_extra_carets` 保留主光标，避免只能靠 Ctrl+Z 撤销文本才能去掉多光标。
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
    /// 折叠计算与视图刷新（脏标记惰性计算：只有 `d.folds_dirty` 为 true 才重算，平时打字没换行就不重算）：
    /// 调用 `core::fold::compute_folds` 融合**三种折叠来源**（LSP 返回的 `lsp_folds`、缩进层级计算、Markdown 标题层级），去重后用 `fold_state.retain_valid` 把旧的折叠展开/收起状态映射到新区间（尽量保留用户已折叠的状态不丢），最后调 `editor::folding::apply_fold_display` 把折叠应用到 `TextEdit` 的显示折叠区间（**注意：折叠只是隐藏显示，模型文本 `edit.text` 一个字节都没少！**）。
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
    /// 光标处折叠切换：优先选以当前行为起始行的折叠区间，没有则选**包含当前行的最内层**折叠区间（`min_by_key(|r| r.end_line - r.start_line)` 即跨度最小者）。
    /// 细节体验：折叠后把光标夹到折叠首行的行尾（`hdr_end`），防止光标留在已被隐藏的代码行里导致用户接着打字「凭空插入看不见的地方」。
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
        // 把光标收拢到折叠标题行末尾：若继续敲字符会直接落在可见标题上（通常这会触发自动展开），绝不会悄悄写进折叠隐藏的代码块里。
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
    /// 展开所有覆盖了目标行 `line` 的已折叠区间（0 起行号）：F12 跳转定义、Ctrl+P 跳文件后，目标行如果原本在折叠块里，靠它先把外层折叠展开让目标行可见。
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

    /// 全部折叠：把 `d.folds` 里所有区间标记收起，并立即重算显示折叠（嵌套折叠只显示最外层骨架）。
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
    /// 把 LSP `textDocument/foldingRange` 返回的服务器语义折叠区间转换成内部 `FoldRange` 存入 `d.lsp_folds` 并标脏，下一次 `refresh_folds` 时会与缩进折叠合并。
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
    /// 刷新左侧「大纲（Outline）」面板数据：Markdown 文件直接本地扫描标题行 `markdown_outline`（不依赖 LSP，秒出）；其他语言则走 LSP `textDocument/documentSymbol`（用 `outline_requested` 记录已请求过的 URI，保证**每个文件只按需请求一次**，除非文件切换或手动刷新，避免每帧发请求）。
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
    /// 计算「编辑器顶部吸顶作用域头」（Sticky Scroll，像 VS Code 滚到函数中间时顶部仍钉着 `impl Foo` / `fn bar` 那几行）：把当前像素滚动偏移 `editor_scroll` 除以行高换算成显示行号，再经 `folding::model_line_at_display` 折算成模型行号（跨过折叠区不偏差），取包含它的最多 3 层外层折叠首行。
    pub(crate) fn sticky_scope_lines(&self) -> Vec<u32> {
        let Some(d) = self.docs.get(self.active) else { return Vec::new() };
        if d.edit.text.len() > 512 * 1024 || d.folds.is_empty() {
            return Vec::new();
        }
        let line_h = self.kit().ty.mono.line_px().max(1.0);
        let off = self.editor_scroll.get().max(0.0);
        let display = top_display_line(off, line_h);
        let model = folding::model_line_at_display(&d.folds, &d.fold_state, display);
        folding::scope_chain(&d.folds, model, 3)
    }

    /// The chain of outline symbols containing the caret line, outermost first. Used by the
    /// breadcrumbs bar.
    /// 面包屑导航（编辑器上方的 `文件名 > 结构体 > 方法` 路径条）算法：用一个小栈遍历 `outline`（按行号排序的符号列表），跳过在当前光标行之后的符号；每遇到新符号就把栈顶所有「深度大于等于它」的项弹掉再压入自己——扫到光标行时栈里剩下的恰好就是**从最外层到最内层包含光标的符号链**！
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

/// 编辑区顶部内边距（与 `rune-kit::code_editor::PAD_Y = 8.0` 保持一致，见 `../rune/crates/rune-kit/src/code_editor/mod.rs`）。
const CODE_EDITOR_PAD_Y: f32 = 8.0;

/// 视口最上方可见的显示行（0 起）：滚动偏移先扣掉编辑区顶部内边距再按行高取整，
/// 这样某行头部还露在视口顶端时不会被提前吸顶成重复标题。
fn top_display_line(off: f32, line_h: f32) -> usize {
    ((off - CODE_EDITOR_PAD_Y).max(0.0) / line_h.max(1.0)).floor() as usize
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

#[cfg(test)]
mod sticky_scroll_tests {
    use super::top_display_line;

    #[test]
    fn top_display_line_waits_for_the_header_to_clear_the_viewport() {
        // 第一行顶部有 8pt 内边距：滚到 25.9pt 时首行仍露在视口顶部，不能算成第 2 行。
        assert_eq!(top_display_line(0.0, 18.0), 0);
        assert_eq!(top_display_line(7.9, 18.0), 0);
        assert_eq!(top_display_line(8.0, 18.0), 0);
        assert_eq!(top_display_line(25.99, 18.0), 0);
        assert_eq!(top_display_line(26.0, 18.0), 1);
        assert_eq!(top_display_line(8.0 + 18.0 * 4.0, 18.0), 4);
        assert_eq!(top_display_line(80.0, 18.0), 4);
    }
}

/// 本地扫描 Markdown 标题生成大纲（支持 `#`~`######`）：用 `fence: Option<(char, usize)>` 状态机跟踪是否处在三反引号或三波浪号代码围栏内部——**围栏里面的 `# 注释` 是代码注释，绝不能误当成 Markdown 标题收进大纲**！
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
