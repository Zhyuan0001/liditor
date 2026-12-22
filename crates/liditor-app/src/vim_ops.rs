//! The Vim subset: modes, operators, motions, text objects, repeat, and the `:` command line.
//! Normal/Insert/Visual with `d/y/c`, text objects (`ciw`, `da"`, `yi(`, …), `%s/old/new/g`,
//! `:e file`, `:bn`/`:bp` and line-number jumps.
//!
//! 中文模块导读（Vim 模态编辑子集状态机与 `:` Ex 命令行）：
//! - 核心状态在 `App` 里的一组 `vim_*` 字段：`vim` 总开关、`vim_mode` 当前模式（`Normal` / `Insert` / `Visual` / `VisualBlock`）、`vim_count` 数字次数前缀（如 `3dd` 里的 3）、`vim_pending` 两键操作符首字符、`vim_op` 操作符+次数、`vim_obj_prefix` 文本对象内/外修饰符（`iw`/`aw` 的 `i`/`a`）、`vim_anchor` 可视块选区锚点字节偏移。
//! - **Vim 的精髓是「操作符 × 动作/文本对象」正交组合语法**：`d`(删除)、`c`(修改)、`y`(复制) 是操作符（Operator）；`w`(词)、`$`(行尾)、`G`(文件尾) 是动作（Motion）；`iw`(词内)、`aw`(词加空格)、`i(`(括号内)、`i"`(引号内) 是文本对象（Text Object）。它们正交相乘得到 `dw`、`d$`、`di(`、`ci"` 等大量命令——本文件用 `vim_motion_range` + `vim_object_range` 把后缀翻译成字节区间 `(a, b)`，再由统一的 `vim_apply_op` 执行，代码量小但扩展性极强。
//! - 本文件还实现了：`.` 重复上次修改（`VimRepeat`）、命名寄存器 `"a`、宏录制与回放 `q`/`@`、Visual Block 列块选择与块插入（`Ctrl+V` 后按 `I` 批量在行首插注释！），以及 `:` Ex 命令（`:w`、`:e`、`:bn`、`:s/old/new/g` 等）。

use std::path::PathBuf;

use liditor_core::text::{clamp_char_boundary, line_bounds, line_bounds_with_newline, line_of_byte, step_chars, word_range_at};
use rune::{Key, KeyEvent, TextEdit, Tx};

use crate::app::App;
use crate::search_ops::Find;

#[derive(Clone, Copy)]
/// 记录「上一次修改动作」的结构，用于按 `.` 键重复执行：行级操作（如 `dd`/`yy`）、文本对象操作（如 `ciw`）、字符删除（`x`）或粘贴 `p`。
pub(crate) enum VimRepeat {
    Line(char, usize),
    Object(char, char, char, usize),
    Char(char, usize),
    Paste,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
/// 四种 Vim 模式：普通 `Normal`、插入 `Insert`、字符可视 `Visual`（选连续一段）与列块可视 `VisualBlock`（选矩形列块）。
pub(crate) enum VimMode {
    Normal,
    Insert,
    Visual,
    VisualBlock,
}

/// Pending block insert/change started from `Ctrl+V` + `I`/`A`/`c`: text typed on the first
/// line is replicated at `col` (character column) on `start_line..=end_line` when leaving Insert.
#[derive(Clone, Copy, Debug)]
/// Visual Block 块插入会话记录：记录块覆盖的起止行 `start_line..=end_line`、插入列 `col` 以及用户在第一行开始打字的位置 `ins_at`；退出插入模式（按 Esc）时，把用户在第一行输入的那段文字**同步复制插入到其余每一行的同一列**上！
pub(crate) struct BlockInsert {
    pub start_line: usize,
    pub end_line: usize,
    pub col: usize,
    pub ins_at: usize,
}

/// Byte offset of character column `col` on `line`, clamped to the line end (excluding `\n`).
/// 把「行号 + 第几个字符列」换算成该行内的 UTF-8 字节偏移（通过 `char_indices` 逐字符走，遇到短行走到行尾就返回行尾——保证 ASCII/中文/Emoji 混排时块列对齐按字符数而不是字节数算！）。
fn block_col_byte(text: &str, line: usize, col: usize) -> usize {
    let (s, e) = line_bounds(text, line);
    let mut off = s;
    let mut chars = text[s..e].char_indices();
    for _ in 0..col {
        let Some((i, c)) = chars.next() else { return e };
        off = s + i + c.len_utf8();
    }
    off.min(e)
}

impl App {
    /// 返回状态栏左下角显示的 Vim 模式徽标字符串（`-- NORMAL --`、`-- INSERT --`、`-- VISUAL --`、`-- V-BLOCK --`）。
    pub(crate) fn vim_label(&self) -> &'static str {
        match self.vim_mode {
            VimMode::Normal => "NORMAL",
            VimMode::Insert => "INSERT",
            VimMode::Visual => "VISUAL",
            VimMode::VisualBlock => "V-BLOCK",
        }
    }

    /// Inclusive `(line0, line1, col0, col1)` character-column bounds of the block selection.
    pub(crate) fn vim_block_bounds(&self) -> Option<(usize, usize, usize, usize)> {
        let anchor = self.vim_anchor?;
        let d = self.docs.get(self.active)?;
        let text = &d.edit.text;
        let caret = d.edit.focus.min(text.len());
        let anchor = clamp_char_boundary(text, anchor.min(text.len()));
        let (la, ba) = self.vim_line_col(anchor);
        let (lc, bc) = self.vim_line_col(caret);
        let char_col = |line: usize, byte_col: usize| {
            let (s, _) = line_bounds(text, line);
            let end = (s + byte_col).min(text.len());
            text[s..end].chars().count()
        };
        let (ca, cc) = (char_col(la, ba), char_col(lc, bc));
        Some((la.min(lc), la.max(lc), ca.min(cc), ca.max(cc)))
    }

    /// Byte ranges selected by the block, one per non-empty line (for background rendering).
    /// 计算 Visual Block 矩形选区在每行对应的字节区间列表（跳过比块左边界还短的空行，保证区间 `a < b` 非空有效）。
    pub(crate) fn vim_block_ranges(&self) -> Vec<(usize, usize)> {
        let Some((l0, l1, c0, c1)) = self.vim_block_bounds() else { return Vec::new() };
        let text = &self.docs[self.active].edit.text;
        let mut out = Vec::new();
        for line in l0..=l1 {
            let (s, e) = line_bounds(text, line);
            if text[s..e].chars().count() <= c0 {
                continue;
            }
            let a = block_col_byte(text, line, c0);
            let b = block_col_byte(text, line, c1 + 1);
            if a < b {
                out.push((a, b));
            }
        }
        out
    }

    /// 处理列块模式下的 `y`（复制）、`d`/`x`（删除）、`c`（修改）：
    /// 逐行提取矩形内文本用换行拼成 `yanked` 存入 Vim 剪贴板寄存器（支持命名寄存器与系统剪贴板同步）；删除时**逆序**（从最后一行往上删）对每行区间执行删除避免偏移错位；若 `op == 'c'` 删除后还要进入 `Insert` 模式并设置 `BlockInsert` 状态，这样用户接着敲的字在按 Esc 时会自动铺到整个块上！
    fn vim_block_yank_delete(&mut self, op: char, tx: &mut Tx) {
        let Some((l0, l1, c0, c1)) = self.vim_block_bounds() else {
            self.vim_mode = VimMode::Normal;
            self.vim_anchor = None;
            return;
        };
        let text = self.docs[self.active].edit.text.clone();
        let mut parts = Vec::new();
        let mut ranges = Vec::new();
        for line in l0..=l1 {
            let (s, e) = line_bounds(&text, line);
            if text[s..e].chars().count() <= c0 {
                parts.push(String::new());
                continue;
            }
            let a = block_col_byte(&text, line, c0);
            let b = block_col_byte(&text, line, c1 + 1);
            parts.push(text[a..b].to_string());
            if a < b {
                ranges.push((a, b));
            }
        }
        let yanked = parts.join("\n");
        self.vim_yank = yanked.clone();
        self.vim_yank_line = false;
        if let Some(reg) = self.vim_reg.take() {
            self.vim_regs.insert(reg, (yanked.clone(), false));
        }
        if self.config.vim_system_clipboard {
            tx.copy(yanked);
        }
        if op != 'y' {
            // 从最后一行往第一行逆序删除各行的矩形片段，避免前面行删短了导致后面行的字节区间越界。
            for (a, b) in ranges.into_iter().rev() {
                let d = &mut self.docs[self.active];
                d.edit.set_selection(a, b);
                d.edit.insert("");
            }
            self.docs[self.active].folds_dirty = true;
            self.docs[self.active].dirty = self.docs[self.active].edit.text != self.docs[self.active].saved;
        }
        let updated = &self.docs[self.active].edit.text;
        let pos = block_col_byte(updated, l0, c0).min(updated.len());
        let d = &mut self.docs[self.active];
        d.edit.set_selection(pos, pos);
        if op == 'c' {
            self.vim_block_insert = Some(BlockInsert { start_line: l0, end_line: l1, col: c0, ins_at: pos });
            self.vim_mode = VimMode::Insert;
        } else {
            self.vim_mode = VimMode::Normal;
        }
        self.vim_anchor = None;
        self.note = format!("{} {}", self.t("msg.vim_yanked"), l1 - l0 + 1);
    }

    /// 列块模式按 `I`（块前插入，`append=false` 插在第 `c0` 列）或 `A`（块后追加，`append=true` 插在第 `c1+1` 列）：记下 `BlockInsert` 会话并把光标放到第一行的插入起点，切换到普通 `Insert` 模式让用户正常打字。
    fn vim_block_insert_start(&mut self, append: bool) {
        let Some((l0, l1, c0, c1)) = self.vim_block_bounds() else {
            self.vim_mode = VimMode::Normal;
            self.vim_anchor = None;
            return;
        };
        let col = if append { c1 + 1 } else { c0 };
        let text = &self.docs[self.active].edit.text;
        let pos = block_col_byte(text, l0, col).min(text.len());
        let d = &mut self.docs[self.active];
        d.edit.set_selection(pos, pos);
        self.vim_block_insert = Some(BlockInsert { start_line: l0, end_line: l1, col, ins_at: pos });
        self.vim_anchor = None;
        self.vim_mode = VimMode::Insert;
    }

    /// Called on Escape from a block insert/change: replicate the text typed on the first line at
    /// the block column on every other selected line.
    /// 列块插入的收尾函数（在用户按 Esc 退出插入模式时被调用，**单次撤销撤销整个块插入**）：
    /// 计算用户在第一行实际输入的文本 `inserted = text[ins.ins_at..caret]`（排除换行和空输入），然后收集后续每一行对应列的字节位置 `positions`，放进**同一个 `d.edit.undo_group` 闭包**里从后往前逐行插入。
    /// 为什么用 `undo_group`？如果用普通的循环 insert，用户按 Esc 后按一次 `u`（撤销）只能撤回最后一行，得按十几下才能撤完；包进一个 `undo_group` 后按一次 `u` 整块插入一次性撤回——这就是 Wave 2/3 修掉的经典体验缺陷。
    fn vim_block_insert_finish(&mut self) {
        let Some(ins) = self.vim_block_insert.take() else { return };
        let idx = self.active;
        let d = &mut self.docs[idx];
        let text = d.edit.text.clone();
        let caret = d.edit.focus.min(text.len());
        if ins.ins_at > caret || ins.ins_at > text.len() {
            self.vim_anchor = None;
            return;
        }
        let inserted = text[ins.ins_at..caret].to_string();
        if inserted.is_empty() || inserted.contains('\n') {
            self.vim_anchor = None;
            return;
        }
        let first_caret = caret;
        let positions: Vec<usize> = (ins.start_line + 1..=ins.end_line)
            .map(|line| block_col_byte(&text, line, ins.col).min(text.len()))
            .collect();
        d.edit.undo_group(|e| {
            // 在同一个撤销分组 `undo_group` 内，从最后一行逆序把第一行输入的文本插入到各行指定列。
            for &pos in positions.iter().rev() {
                e.set_selection(pos, pos);
                e.insert(&inserted);
            }
        });
        let mut fc = first_caret.min(d.edit.text.len());
        while !d.edit.text.is_char_boundary(fc) {
            fc -= 1;
        }
        d.edit.set_caret(fc);
        self.vim_anchor = None;
        self.after_editor_change(idx);
        self.sync_doc_lsp(idx);
    }

    pub(crate) fn vim_line_col(&self, pos: usize) -> (usize, usize) {
        let t = &self.docs[self.active].edit.text;
        let pos = pos.min(t.len());
        let mut line = 0;
        let mut start = 0;
        for (i, b) in t.bytes().enumerate() {
            if i >= pos {
                break;
            }
            if b == b'\n' {
                line += 1;
                start = i + 1;
            }
        }
        (line, pos - start)
    }

    pub(crate) fn vim_line_start(&self, line: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        let mut cur = 0;
        let mut start = 0;
        for (i, b) in t.bytes().enumerate() {
            if b == b'\n' {
                if cur == line {
                    return start;
                }
                cur += 1;
                start = i + 1;
            }
        }
        start
    }

    pub(crate) fn vim_lines(&self) -> usize {
        let t = &self.docs[self.active].edit.text;
        if t.is_empty() {
            1
        } else {
            t.bytes().filter(|b| *b == b'\n').count() + if t.ends_with('\n') { 0 } else { 1 }
        }
        .max(1)
    }

    pub(crate) fn vim_put(&mut self, pos: usize, select: bool) {
        let t = &self.docs[self.active].edit.text;
        let mut p = pos.min(t.len());
        while p > 0 && !t.is_char_boundary(p) {
            p -= 1;
        }
        let a = self.vim_anchor.unwrap_or(p);
        let d = &mut self.docs[self.active];
        if select {
            d.edit.set_selection(a, p);
        } else {
            d.edit.set_selection(p, p);
        }
    }

    pub(crate) fn vim_move_to(&mut self, pos: usize) {
        let visual = self.vim_mode == VimMode::Visual;
        let block = self.vim_mode == VimMode::VisualBlock;
        self.vim_put(pos, visual);
        if !visual && !block {
            self.vim_anchor = None;
        }
    }

    pub(crate) fn vim_step_chars(&self, pos: usize, n: isize) -> usize {
        step_chars(&self.docs[self.active].edit.text, pos, n)
    }

    /// 计算 Vim `w`（下一个单词开头）的字节位置：先跳过当前所在的词字符序列，再跳过空白字符（区分单词与非空白标点块）。
    pub(crate) fn vim_word_next(&self, pos: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        let isw = |c: char| c.is_alphanumeric() || c == '_';
        let mut p = pos.min(t.len());
        while p < t.len() {
            let c = t[p..].chars().next().unwrap();
            if isw(c) {
                p += c.len_utf8();
            } else {
                break;
            }
        }
        while p < t.len() {
            let c = t[p..].chars().next().unwrap();
            if isw(c) {
                break;
            }
            if c == '\n' {
                p += 1;
                break;
            }
            p += c.len_utf8();
        }
        p
    }

    /// 计算 Vim `b`（上一个单词开头）的字节位置：从光标后退跳过空白再逆向退到词首。
    pub(crate) fn vim_word_prev(&self, pos: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        let isw = |c: char| c.is_alphanumeric() || c == '_';
        let mut p = pos.min(t.len());
        while p > 0 {
            match t[..p].chars().next_back() {
                Some(c) if !isw(c) => p -= c.len_utf8(),
                _ => break,
            }
        }
        while p > 0 {
            match t[..p].chars().next_back() {
                Some(c) if isw(c) => p -= c.len_utf8(),
                _ => break,
            }
        }
        p
    }

    /// Index of the last character of the word at or after `pos` (Vim's `e` motion).
    pub(crate) fn vim_word_end(&self, pos: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        let isw = |c: char| c.is_alphanumeric() || c == '_';
        let n = t.len();
        if n == 0 {
            return 0;
        }
        let mut i = pos.min(n.saturating_sub(1));
        let c0 = t[i..].chars().next().unwrap_or(' ');
        if isw(c0) {
            loop {
                let c = t[i..].chars().next().unwrap();
                let next = i + c.len_utf8();
                if next >= n || !isw(t[next..].chars().next().unwrap()) {
                    return i;
                }
                i = next;
            }
        }
        while i < n {
            let c = t[i..].chars().next().unwrap();
            if isw(c) {
                break;
            }
            i += c.len_utf8();
        }
        if i >= n {
            return n.saturating_sub(1);
        }
        loop {
            let c = t[i..].chars().next().unwrap();
            let next = i + c.len_utf8();
            if next >= n || !isw(t[next..].chars().next().unwrap()) {
                return i;
            }
            i = next;
        }
    }

    pub(crate) fn vim_line_end(&self, pos: usize) -> usize {
        let t = &self.docs[self.active].edit.text;
        match t[pos.min(t.len())..].find('\n') {
            Some(i) => pos + i,
            None => t.len(),
        }
    }

    pub(crate) fn vim_search_step(&mut self, forward: bool, n: usize) {
        let Some(q) = self.vim_search.as_ref().map(|q| q.to_ascii_lowercase()) else { return };
        if q.is_empty() {
            return;
        }
        let text = self.docs[self.active].edit.text.to_ascii_lowercase();
        let mut hits = Vec::new();
        let mut from = 0;
        while let Some(i) = text[from..].find(&q) {
            hits.push(from + i);
            from += i + q.len().max(1);
            if from >= text.len() {
                break;
            }
        }
        if hits.is_empty() {
            self.note = self.t("msg.vim_no_match").to_string();
            return;
        }
        let caret = self.docs[self.active].edit.focus;
        let target = if forward {
            let start = hits.iter().position(|h| *h > caret).unwrap_or(0);
            hits[(start + n - 1) % hits.len()]
        } else {
            let start = hits.iter().rposition(|h| *h < caret).unwrap_or(hits.len() - 1);
            hits[(start + hits.len() - (n % hits.len())) % hits.len()]
        };
        self.vim_move_to(target);
        self.vim_mode = VimMode::Normal;
        let idx = hits.iter().position(|h| *h == target).map(|i| i + 1).unwrap_or(0);
        self.note = format!("{} {idx}", self.t("msg.vim_match"));
    }

    pub(crate) fn vim_delete_range(&mut self, a: usize, b: usize) {
        let d = &mut self.docs[self.active];
        d.edit.set_selection(a, b);
        d.edit.insert("");
        d.folds_dirty = true;
    }

    /// 执行 Vim 粘贴（`p`）：优先从命名寄存器 `vim_regs` 取（若本次按了 `"a` 前缀则取完清空前缀，一次性使用），否则取匿名默认寄存器 `vim_yank`（默认按 `1` 步长后退字符）。
    /// 位置规则遵循 Vim：行级复制内容（`linewise`）插入到**当前行下方**（行尾换行符之后）；字符级内容插入到**光标所在字符之后** `pos` 下一字符处。
    pub(crate) fn vim_paste(&mut self) {
        let (text, linewise) = if let Some(reg) = self.vim_reg.take() {
            match self.vim_regs.get(&reg) {
                Some((t, l)) => (t.clone(), *l),
                None => return,
            }
        } else {
            (self.vim_yank.clone(), self.vim_yank_line)
        };
        if text.is_empty() {
            return;
        }
        let pos = self.docs[self.active].edit.focus;
        let doc_len = self.docs[self.active].edit.text.len();
        let at = if linewise {
            // `p` after the current line: insert after its newline (or at EOF).
            let line_end = self.vim_line_end(pos);
            if line_end < doc_len && self.docs[self.active].edit.text.as_bytes()[line_end] == b'\n' {
                line_end + 1
            } else {
                line_end
            }
        } else {
            self.vim_step_chars(pos, 1)
        };
        let d = &mut self.docs[self.active];
        let at = at.min(d.edit.text.len());
        d.edit.set_selection(at, at);
        if linewise {
            let needs_lead = at > 0 && !d.edit.text[..at].ends_with('\n');
            let body = if text.ends_with('\n') { text } else { format!("{text}\n") };
            let ins = if needs_lead { format!("\n{body}") } else { body };
            d.edit.insert(&ins);
            let line = self.vim_line_col(at).0 + usize::from(needs_lead) + 1;
            let start = self.vim_line_start(line);
            let e = &mut self.docs[self.active];
            e.edit.set_selection(start, start);
        } else {
            d.edit.insert(&text);
            let p = at + text.len();
            let e = &mut self.docs[self.active];
            e.edit.set_selection(p, p);
        }
        self.docs[self.active].folds_dirty = true;
        self.vim_mode = VimMode::Normal;
        self.vim_repeat = Some(VimRepeat::Paste);
    }

    // ---------------------------------------------------------------- command state machine

    /// Vim 按键状态机总入口（`keys.rs` 在未输入浮层且非插入模式时把按键交到这里）：返回 `true` 表示该键被 Vim 消费。
    /// 处理顺序：① 带 Ctrl/Alt/Cmd 的修饰键组合基本放行给全局快捷键；② **挂起状态优先处理**（宏录制 `q`、宏回放 `@`、命名寄存器前缀 `"`、未完成的两键命令如 `gg`/`dd`/`zz` 等）；③ 录制中的按键压入 `vim_macro_buf`；④ 数字前缀累积（如按 `1` `2` 得到 `count=12`，但注意单独按 `0` 是跳到行首而不是数字 10！）；⑤ 模式分支：`Normal` 处理移动/操作符进入、动作执行与 `:` 进入 Ex 命令行，`Visual`/`VisualBlock` 处理选区移动与 `y`/`d`/`c`/`I`/`A` 等块操作。
    pub(crate) fn vim_cmd(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let (k, mods) = (&e.key, e.mods);
        let visual = self.vim_mode == VimMode::Visual;
        let block = self.vim_mode == VimMode::VisualBlock;
        let count = if self.vim_count == 0 { 1 } else { self.vim_count };
        let plain = !(mods.cmd || mods.ctrl || mods.alt || mods.logo);
        if plain && !visual && !block {
            if self.vim_pending_reg {
                self.vim_pending_reg = false;
                if let Key::Text(t) = k {
                    if let Some(ch) = t.chars().next().filter(|c| c.is_ascii_alphabetic()) {
                        self.vim_reg = Some(ch.to_ascii_lowercase());
                    }
                }
                return true;
            }
            if self.vim_q_pending {
                self.vim_q_pending = false;
                if let Key::Text(t) = k {
                    if let Some(ch) = t.chars().next().filter(|c| c.is_ascii_alphabetic()) {
                        let ch = ch.to_ascii_lowercase();
                        self.vim_recording = Some(ch);
                        self.vim_macro_buf.clear();
                        self.note = format!("recording @{ch}");
                    }
                }
                return true;
            }
            if self.vim_at_pending {
                self.vim_at_pending = false;
                if let Key::Text(t) = k {
                    if let Some(ch) = t.chars().next().filter(|c| c.is_ascii_alphabetic()) {
                        let ch = ch.to_ascii_lowercase();
                        if let Some(keys) = self.vim_macros.get(&ch).cloned() {
                            for key in keys {
                                tx.send_key(rune::KeyEvent { key, mods: rune::Mods::default() });
                            }
                        }
                    }
                }
                return true;
            }
            // 宏录制中按 `q` 停止录制：把录下来的按键序列 `vim_macro_buf` 存进 `vim_macros` 哈希表（键为寄存器字母 `a`~`z`），之后按 `@a` 就能回放整串操作。
            if self.vim_recording.is_some()
                && matches!(k, Key::Text(t) if t == "q")
                && self.vim_pending.is_none()
                && self.vim_op.is_none()
                && self.vim_obj_prefix.is_none()
            {
                if let Some(reg) = self.vim_recording.take() {
                    self.vim_macros.insert(reg, std::mem::take(&mut self.vim_macro_buf));
                    self.note = format!("macro @{reg} saved");
                }
                return true;
            }
            // Handle `"x` (named register) and `@x` (play macro) prefixes before executing.
            if matches!(k, Key::Text(t) if t == "\"") {
                self.vim_pending_reg = true;
                return true;
            }
            if matches!(k, Key::Text(t) if t == "@") {
                self.vim_at_pending = true;
                return true;
            }
            if matches!(k, Key::Text(t) if t == "q") && matches!(self.vim_mode, VimMode::Normal) {
                self.vim_q_pending = true;
                return true;
            }
        }
        if let Some(_) = self.vim_recording {
            self.vim_macro_buf.push(k.clone());
        }

        if let Key::Escape = k {
            self.vim_count = 0;
            self.vim_pending = None;
            if self.vim_mode == VimMode::Insert {
                if self.vim_block_insert.is_some() {
                    self.vim_block_insert_finish();
                }
                self.vim_mode = VimMode::Normal;
            } else if visual || block {
                self.vim_mode = VimMode::Normal;
                self.vim_anchor = None;
                let p = self.docs[self.active].edit.focus;
                self.vim_put(p, false);
            } else {
                self.vim_mode = VimMode::Normal;
            }
            return true;
        }
        if mods.ctrl
            && matches!(k, Key::Text(t) if t.eq_ignore_ascii_case("v"))
            && !mods.alt
            && !mods.shift
            && self.vim_mode != VimMode::Insert
        {
            self.vim_count = 0;
            self.vim_pending = None;
            self.vim_op = None;
            let caret = self.docs[self.active].edit.focus;
            match self.vim_mode {
                VimMode::VisualBlock => {
                    self.vim_mode = VimMode::Normal;
                    self.vim_anchor = None;
                    self.vim_put(caret, false);
                }
                VimMode::Visual => {
                    self.vim_mode = VimMode::VisualBlock;
                    self.vim_put(caret, false);
                }
                _ => {
                    self.vim_anchor = Some(caret);
                    self.vim_mode = VimMode::VisualBlock;
                    self.vim_put(caret, false);
                }
            }
            return true;
        }
        if mods.ctrl && matches!(k, Key::Text(t) if t.eq_ignore_ascii_case("r")) {
            self.docs[self.active].edit.redo();
            return true;
        }
        if !plain {
            return false;
        }
        if let VimMode::Insert = self.vim_mode {
            return false;
        }

        // Pending character takes the next literal key: r<char> replaces, f/t/F/T finds.
        if matches!(self.vim_pending, Some('r' | 'f' | 't' | 'F' | 'T')) {
            let pending = self.vim_pending.take().unwrap_or('r');
            let n = if self.vim_count == 0 { 1 } else { self.vim_count };
            self.vim_count = 0;
            if let Key::Text(text) = k {
                if let Some(ch) = text.chars().next() {
                    let caret = self.docs[self.active].edit.focus;
                    match pending {
                        'r' => {
                            let doc_text = self.docs[self.active].edit.text.clone();
                            let caret = caret.min(doc_text.len());
                            let mut end = caret;
                            for _ in 0..n {
                                if end >= doc_text.len() {
                                    break;
                                }
                                let c = doc_text[end..].chars().next().unwrap();
                                if c == '\n' {
                                    break;
                                }
                                end += c.len_utf8();
                            }
                            if end > caret {
                                let len = doc_text[caret..end].chars().count().max(1);
                                let replacement: String = std::iter::repeat(ch).take(len).collect();
                                let d = &mut self.docs[self.active];
                                d.edit.set_selection(caret, end);
                                d.edit.insert(&replacement);
                                d.folds_dirty = true;
                                let after = caret + replacement.len();
                                self.vim_move_to(after.min(self.docs[self.active].edit.text.len()));
                            }
                        }
                        'f' | 't' | 'F' | 'T' => {
                            let doc_text = self.docs[self.active].edit.text.clone();
                            let caret = caret.min(doc_text.len());
                            let (line, _) = self.vim_line_col(caret);
                            let ls = self.vim_line_start(line);
                            let le = self.vim_line_end(ls);
                            let found = match pending {
                                'f' | 't' => doc_text[caret.min(le)..le]
                                    .char_indices()
                                    .skip(1)
                                    .find(|(_, c)| *c == ch)
                                    .map(|(i, _)| caret.min(le) + i),
                                _ => doc_text[ls..caret.max(ls)]
                                    .char_indices()
                                    .rev()
                                    .find(|(_, c)| *c == ch)
                                    .map(|(i, _)| ls + i),
                            };
                            if let Some(pos) = found {
                                let target = if pending == 't' {
                                    self.vim_step_chars(pos, -1)
                                } else if pending == 'T' {
                                    self.vim_step_chars(pos, 1)
                                } else {
                                    pos
                                };
                                self.vim_move_to(target);
                            }
                        }
                        _ => {}
                    }
                }
            }
            return true;
        }

        if let Some((op, n)) = self.vim_op {
            if let Key::Text(t) = k {
                if t == "i" || t == "a" {
                    self.vim_obj_prefix = Some(t.chars().next().unwrap());
                    return true;
                }
                if let Some(prefix) = self.vim_obj_prefix.take() {
                    let kind = t.chars().next().unwrap_or('w');
                    if let Some((a, b)) = self.vim_object_range(prefix, kind, n) {
                        self.vim_apply_op(op, a, b, false, tx);
                        self.vim_repeat = Some(VimRepeat::Object(op, prefix, kind, n));
                    } else {
                        self.note = format!("{} {prefix}{kind}", self.t("msg.vim_no_object"));
                    }
                    self.vim_op = None;
                    self.vim_count = 0;
                    return true;
                }
                if t.chars().next() == Some(op) {
                    let text_len = self.docs[self.active].edit.text.len();
                    let (start, mut end2, _) = self.current_line_bounds();
                    for _ in 1..n {
                        end2 = self.vim_line_end(end2);
                        if end2 < text_len {
                            end2 += 1;
                        }
                    }
                    if op == 'y' && t.chars().next() == Some('y') {
                        // `yy` yanks linewise without editing.
                        self.vim_yank = self.docs[self.active].edit.text[start..end2.min(text_len)].to_string();
                        self.vim_yank_line = true;
                        if let Some(reg) = self.vim_reg.take() {
                            self.vim_regs.insert(reg, (self.vim_yank.clone(), true));
                        }
                        if self.config.vim_system_clipboard {
                            tx.copy(self.vim_yank.clone());
                        }
                        self.vim_mode = VimMode::Normal;
                        self.note = format!("{} {}", self.t("msg.vim_yanked"), end2.saturating_sub(start).min(1));
                    } else {
                        self.vim_apply_op(op, start, end2.min(text_len), true, tx);
                    }
                    self.vim_repeat = Some(VimRepeat::Line(op, n));
                    self.vim_op = None;
                    self.vim_count = 0;
                    return true;
                }
                if t == "G" {
                    let last = self.vim_lines() - 1;
                    let start = self.vim_line_start(last);
                    self.vim_apply_op(op, self.docs[self.active].edit.focus, self.vim_line_end(start), true, tx);
                    self.vim_repeat = Some(VimRepeat::Line(op, n));
                    self.vim_op = None;
                    self.vim_count = 0;
                    return true;
                }
                let motion = t.chars().next().unwrap_or(' ');
                if let Some((a, b, linewise)) = self.vim_motion_range(motion, n) {
                    self.vim_apply_op(op, a, b, linewise, tx);
                    self.vim_repeat = Some(VimRepeat::Line(op, n));
                    self.vim_op = None;
                    self.vim_count = 0;
                    return true;
                }
            }
            self.vim_op = None;
            self.vim_obj_prefix = None;
            self.note = self.t("msg.vim_unknown_target").to_string();
            return true;
        }

        // Counts: a leading 0 is the "start of line" motion, not a digit.
        if let Key::Text(t) = k {
            if t.len() == 1 && t.chars().next().is_some_and(|c| c.is_ascii_digit()) && !(t == "0" && self.vim_count == 0) {
                let d = t.chars().next().unwrap().to_digit(10).unwrap() as usize;
                self.vim_count = self.vim_count * 10 + d;
                return true;
            }
        }

        let caret = self.docs[self.active].edit.focus;
        match k {
            Key::Text(t) if t == "h" => {
                let p = self.vim_step_chars(caret, -(count as isize));
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "l" => {
                let p = self.vim_step_chars(caret, count as isize);
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "j" => {
                let (line, col) = self.vim_line_col(caret);
                let target = (line + count).min(self.vim_lines() - 1);
                let start = self.vim_line_start(target);
                let end = self.vim_line_end(start);
                let p = self.vim_step_chars(start, col.min(end - start) as isize).min(end);
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "k" => {
                let (line, col) = self.vim_line_col(caret);
                let target = line.saturating_sub(count);
                let start = self.vim_line_start(target);
                let end = self.vim_line_end(start);
                let p = self.vim_step_chars(start, col.min(end - start) as isize).min(end);
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "w" => {
                let mut p = caret;
                for _ in 0..count {
                    p = self.vim_word_next(p);
                }
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "b" => {
                let mut p = caret;
                for _ in 0..count {
                    p = self.vim_word_prev(p);
                }
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "0" => {
                let (line, _) = self.vim_line_col(caret);
                let p = self.vim_line_start(line);
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "$" => {
                let p = self.vim_line_end(caret);
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "G" => {
                let last = self.vim_lines().saturating_sub(1);
                let line = if self.vim_count > 1 { (self.vim_count - 1).min(last) } else { last };
                let p = self.vim_line_start(line);
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "g" => {
                if self.vim_pending == Some('g') {
                    self.vim_pending = None;
                    let last = self.vim_lines().saturating_sub(1);
                    let line = if self.vim_count > 0 { (self.vim_count - 1).min(last) } else { 0 };
                    let p = self.vim_line_start(line);
                    self.vim_move_to(p);
                } else {
                    self.vim_pending = Some('g');
                }
            }
            Key::Text(t) if t == "i" => {
                self.vim_mode = VimMode::Insert;
                self.vim_anchor = None;
            }
            Key::Text(t) if t == "a" => {
                let p = self.vim_step_chars(caret, 1);
                self.vim_put(p, false);
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "I" => {
                if block {
                    self.vim_block_insert_start(false);
                } else {
                    let (line, _) = self.vim_line_col(caret);
                    let p = self.vim_line_start(line);
                    self.vim_put(p, false);
                    self.vim_mode = VimMode::Insert;
                }
            }
            Key::Text(t) if t == "A" => {
                if block {
                    self.vim_block_insert_start(true);
                } else {
                    let p = self.vim_line_end(caret);
                    self.vim_put(p, false);
                    self.vim_mode = VimMode::Insert;
                }
            }
            Key::Text(t) if t == "o" => {
                let p = self.vim_line_end(caret);
                let d = &mut self.docs[self.active];
                d.edit.set_selection(p, p);
                d.edit.insert("\n");
                d.folds_dirty = true;
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "O" => {
                let (line, _) = self.vim_line_col(caret);
                let p = self.vim_line_start(line);
                let d = &mut self.docs[self.active];
                d.edit.set_selection(p, p);
                d.edit.insert("\n");
                d.folds_dirty = true;
                let back = self.vim_step_chars(p, -1);
                let e = &mut self.docs[self.active];
                e.edit.set_selection(back, back);
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "^" => {
                let (line, _) = self.vim_line_col(caret);
                let ls = self.vim_line_start(line);
                let le = self.vim_line_end(ls);
                let text = &self.docs[self.active].edit.text;
                let mut p = ls;
                while p < le && matches!(text.as_bytes()[p], b' ' | b'\t') {
                    p += 1;
                }
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "e" => {
                let mut p = caret;
                for _ in 0..count {
                    p = self.vim_word_end(p);
                }
                self.vim_move_to(p);
            }
            Key::Text(t) if t == "J" => {
                let (line, _) = self.vim_line_col(caret);
                let ls = self.vim_line_start(line);
                let le = self.vim_line_end(ls);
                let text = self.docs[self.active].edit.text.clone();
                let next_start = (le + 1).min(text.len());
                if next_start < text.len() {
                    let next_end = text[next_start..].find('\n').map(|i| next_start + i).unwrap_or(text.len());
                    let next = text[next_start..next_end].trim_start();
                    let left = text[ls..le].trim_end();
                    let sep = if left.is_empty() || next.is_empty() { "" } else { " " };
                    let joined = format!("{left}{sep}{next}");
                    let d = &mut self.docs[self.active];
                    d.edit.set_selection(ls, next_end);
                    d.edit.insert(&joined);
                    d.folds_dirty = true;
                    let at = ls + left.len();
                    self.vim_move_to(at);
                }
            }
            Key::Text(t) if t == "~" => {
                let text = self.docs[self.active].edit.text.clone();
                let mut i = caret.min(text.len());
                let mut out = String::new();
                for _ in 0..count {
                    if i >= text.len() {
                        break;
                    }
                    let c = text[i..].chars().next().unwrap();
                    if c == '\n' {
                        break;
                    }
                    if c.is_uppercase() {
                        out.extend(c.to_lowercase());
                    } else {
                        out.extend(c.to_uppercase());
                    }
                    i += c.len_utf8();
                }
                if !out.is_empty() {
                    let d = &mut self.docs[self.active];
                    d.edit.set_selection(caret, i);
                    d.edit.insert(&out);
                    d.folds_dirty = true;
                    let after = (caret + out.len()).min(self.docs[self.active].edit.text.len());
                    self.vim_move_to(after);
                }
            }
            Key::Text(t) if t == "Y" => {
                // Yank the whole current line (`Y` is a synonym for `yy`).
                let text_len = self.docs[self.active].edit.text.len();
                let (start, end, _) = self.current_line_bounds();
                self.vim_yank = self.docs[self.active].edit.text[start..end.min(text_len)].to_string();
                self.vim_yank_line = true;
                if let Some(reg) = self.vim_reg.take() {
                    self.vim_regs.insert(reg, (self.vim_yank.clone(), true));
                }
                if self.config.vim_system_clipboard {
                    tx.copy(self.vim_yank.clone());
                }
                self.vim_mode = VimMode::Normal;
                self.vim_anchor = None;
                self.vim_repeat = Some(VimRepeat::Line('y', 1));
                self.note = format!("{} {}", self.t("msg.vim_yanked"), end.saturating_sub(start).min(1));
            }
            Key::Text(t) if t == "X" => {
                let p = self.vim_step_chars(caret, -(count as isize));
                self.vim_apply_op('d', p, caret, false, tx);
                self.vim_repeat = Some(VimRepeat::Char('d', count));
            }
            Key::Text(t) if t == "D" => {
                let end = self.vim_line_end(caret);
                self.vim_apply_op('d', caret, end, false, tx);
                self.vim_repeat = Some(VimRepeat::Char('d', 1));
            }
            Key::Text(t) if t == "C" => {
                let end = self.vim_line_end(caret);
                self.vim_apply_op('c', caret, end, false, tx);
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "s" => {
                let q = self.vim_step_chars(caret, count as isize);
                self.vim_apply_op('c', caret, q, false, tx);
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "S" => {
                let (line, _) = self.vim_line_col(caret);
                let ls = self.vim_line_start(line);
                let le = self.vim_line_end(ls);
                self.vim_apply_op('c', ls, le, false, tx);
                self.vim_mode = VimMode::Insert;
            }
            Key::Text(t) if t == "r" => {
                self.vim_pending = Some('r');
            }
            Key::Text(t) if t == "f" || t == "t" || t == "F" || t == "T" => {
                self.vim_pending = Some(t.chars().next().unwrap());
            }
            Key::Text(t) if t == "*" || t == "#" => {
                let text = &self.docs[self.active].edit.text;
                let caret = caret.min(text.len());
                if let Some((a, b)) = word_range_at(text, caret) {
                    if b > a {
                        let word = text[a..b].to_string();
                        self.vim_search = Some(word);
                        self.vim_move_to(a);
                        self.vim_search_step(t == "*", count);
                    }
                }
            }
            Key::Text(t) if t == ">" || t == "<" => {
                let ch = t.chars().next().unwrap();
                if self.vim_pending == Some(ch) {
                    self.vim_pending = None;
                    let (line, _) = self.vim_line_col(caret);
                    let ls = self.vim_line_start(line);
                    let le = self.vim_line_end(ls);
                    let tw = self.config.tab_width.max(1);
                    if ch == '>' {
                        let indent = " ".repeat(tw * count);
                        let d = &mut self.docs[self.active];
                        d.edit.set_selection(ls, ls);
                        d.edit.insert(&indent);
                        d.folds_dirty = true;
                        self.vim_move_to(ls + indent.len());
                    } else {
                        let text = &self.docs[self.active].edit.text;
                        let mut remove = 0usize;
                        for b in text[ls..le].bytes() {
                            if (b == b' ' || b == b'\t') && remove < tw * count {
                                remove += 1;
                            } else {
                                break;
                            }
                        }
                        if remove > 0 {
                            let d = &mut self.docs[self.active];
                            d.edit.set_selection(ls, ls + remove);
                            d.edit.insert("");
                            d.folds_dirty = true;
                        }
                        self.vim_move_to(ls);
                    }
                    self.vim_count = 0;
                    return true;
                }
                self.vim_pending = Some(ch);
            }
            Key::Text(t) if t == "/" => {
                self.find = Some(Find::new(false));
                tx.focus("find-input", false);
            }
            Key::Text(t) if t == ":" => {
                let mut input = TextEdit::new(String::new());
                input.set_single_line(true);
                self.ex = Some(input);
                tx.focus("ex-input", false);
            }
            Key::Text(t) if t == "v" => {
                if block {
                    self.vim_mode = VimMode::Visual;
                    let caret = self.docs[self.active].edit.focus;
                    self.vim_move_to(caret);
                } else if visual {
                    self.vim_mode = VimMode::Normal;
                    self.vim_anchor = None;
                } else {
                    self.vim_anchor = Some(caret);
                    self.vim_mode = VimMode::Visual;
                }
            }
            Key::Text(t) if t == "x" => {
                if block {
                    self.vim_block_yank_delete('d', tx);
                } else {
                    let p = self.docs[self.active].edit.focus;
                    let q = self.vim_step_chars(p, count as isize);
                    self.vim_apply_op('d', p, q, false, tx);
                    self.vim_repeat = Some(VimRepeat::Char('d', count));
                }
            }
            Key::Text(t) if t == "n" => self.vim_search_step(true, count),
            Key::Text(t) if t == "N" => self.vim_search_step(false, count),
            Key::Text(t) if t == "d" || t == "y" || t == "c" => {
                let ch = t.chars().next().unwrap();
                if block {
                    self.vim_block_yank_delete(ch, tx);
                } else if visual {
                    let a = self.vim_anchor.unwrap_or(caret);
                    let (lo, hi) = (a.min(caret), a.max(caret));
                    self.vim_apply_op(ch, lo, hi, false, tx);
                    self.vim_mode = if ch == 'c' { VimMode::Insert } else { VimMode::Normal };
                    self.vim_anchor = None;
                } else {
                    self.vim_op = Some((ch, count));
                }
            }
            Key::Text(t) if t == "." => self.vim_repeat_apply(tx),
            Key::Text(t) if t == "p" || t == "P" => self.vim_paste(),
            Key::Text(t) if t == "u" => {
                self.docs[self.active].edit.undo();
                self.docs[self.active].folds_dirty = true;
                self.docs[self.active].dirty = self.docs[self.active].edit.text != self.docs[self.active].saved;
            }
            _ => {
                // Normal/Visual swallows typing so letters never leak into the buffer.
                self.vim_count = 0;
                return true;
            }
        }
        self.vim_count = 0;
        true
    }

    /// 计算 Vim **文本对象（Text Object）** 对应的字节区间 `[start, end)`，`prefix` 为 `'i'`（inner，仅内部内容）或 `'a'`（around，连同分隔符/引号/周围空格）：
    /// - `kind == 'w'`（词）：连续取 `count` 个词的范围，`a` 版本额外往后吃掉尾随空白；
    /// - 引号类 `kind` 为 `"`、`'`、`` ` ``：在当前行内向左找最近的开引号、向右找最近的闭引号，`i` 只取引号中间、`a` 连同引号本身（如 `ci"` 修改双引号内字符串内容，写代码极其常用）；
    /// - 成对括号 `(`/`[`/`{`/`<`：用 `depth` 嵌套计数器向左逆向扫描找配对的开括号（跳过内层同种括号），再从开括号正向扫描找配对的闭括号，`i` 取括号内部、`a` 含括号本身。
    pub(crate) fn vim_object_range(&self, prefix: char, kind: char, count: usize) -> Option<(usize, usize)> {
        let text = &self.docs[self.active].edit.text;
        let caret = self.docs[self.active].edit.focus.min(text.len());
        if kind == 'w' {
            let mut start = caret;
            let mut end = caret;
            for _ in 0..count.max(1) {
                let (s, e) = word_range_at(text, end)?;
                if start == caret {
                    start = s;
                }
                end = e;
            }
            if prefix == 'a' {
                while end < text.len() {
                    let c = text[end..].chars().next()?;
                    if !c.is_whitespace() {
                        break;
                    }
                    end += c.len_utf8();
                }
            }
            return Some((start, end));
        }
        if matches!(kind, '"' | '\'' | '`') {
            let edit = &self.docs[self.active].edit;
            let line_idx = edit.line_of_byte(caret);
            let (ls, le) = line_bounds(text, line_idx);
            let quote = kind as u8;
            let mut a = None;
            let mut b = None;
            for i in ls..le {
                if text.as_bytes()[i] == quote {
                    if i < caret {
                        a = Some(i);
                    }
                    if i >= caret {
                        b = Some(i);
                        break;
                    }
                }
            }
            let (a, b) = (a?, b?);
            return Some(if prefix == 'i' { (a + 1, b) } else { (a, (b + 1).min(text.len())) });
        }
        let (open, close) = match kind {
            '(' | ')' => ('(', ')'),
            '[' | ']' => ('[', ']'),
            '{' | '}' => ('{', '}'),
            '<' | '>' => ('<', '>'),
            _ => return None,
        };
        let mut depth = 0usize;
        let mut a = None;
        // 从光标位置向左逆向扫描，用 `depth` 深度计数配对嵌套括号：每遇到右括号 `close` 深度 +1，遇到左括号 `open` 时若深度为 0 说明找到了包裹当前位置的最外层配对左括号，否则深度 -1 继续找。
        for (i, c) in text[..caret].char_indices().rev() {
            if c == close {
                depth += 1;
            }
            if c == open {
                if depth == 0 {
                    a = Some(i);
                    break;
                }
                depth -= 1;
            }
        }
        let a = a?;
        let mut depth = 0usize;
        let mut b = None;
        for (i, c) in text[a..].char_indices() {
            let i = a + i;
            if c == open {
                depth += 1;
            }
            if c == close {
                depth -= 1;
                if depth == 0 {
                    b = Some(i);
                    break;
                }
            }
        }
        let b = b?;
        Some(if prefix == 'i' { ((a + 1).min(b), b) } else { (a, (b + 1).min(text.len())) })
    }

    /// 计算普通动作（Motion）从当前光标出发移动 `count` 次后的字节范围 `(start, end, 是否按行)`，供 `d`/`c`/`y` 搭配（如 `dw` 删一个词、`d$` 删到行尾、`dG` 删到文件尾）。
    pub(crate) fn vim_motion_range(&self, motion: char, count: usize) -> Option<(usize, usize, bool)> {
        let caret = self.docs[self.active].edit.focus;
        match motion {
            'w' => {
                let mut p = caret;
                for _ in 0..count {
                    p = self.vim_word_next(p);
                }
                Some((caret, p, false))
            }
            'b' => {
                let mut p = caret;
                for _ in 0..count {
                    p = self.vim_word_prev(p);
                }
                Some((p, caret, false))
            }
            '$' => {
                let p = self.vim_line_end(caret);
                Some((caret, p, false))
            }
            '0' => {
                let (line, _) = self.vim_line_col(caret);
                Some((self.vim_line_start(line), caret, false))
            }
            'G' => {
                let last = self.vim_lines() - 1;
                Some((self.vim_line_start(last), self.vim_line_end(self.vim_line_start(last)), true))
            }
            _ => None,
        }
    }

    /// 统一执行操作符：先把 `[lo, hi)` 区间的文本复制到 `vim_yank` 寄存器（`c`/`d` 删除也先进剪贴板，和真实 Vim 一致，删了还能 `p` 粘回来！），若 `op != 'y'` 执行删除，`c` 切到插入模式而 `y`/`d` 回到普通模式。
    pub(crate) fn vim_apply_op(&mut self, op: char, a: usize, b: usize, linewise: bool, tx: &mut Tx) {
        let (lo, hi) = (a.min(b), a.max(b));
        if lo == hi {
            return;
        }
        let hi = hi.min(self.docs[self.active].edit.text.len());
        let yanked = self.docs[self.active].edit.text[lo..hi].to_string();
        self.vim_yank = yanked.clone();
        self.vim_yank_line = linewise;
        if let Some(reg) = self.vim_reg.take() {
            self.vim_regs.insert(reg, (yanked.clone(), linewise));
        }
        if self.config.vim_system_clipboard {
            tx.copy(yanked);
        }
        if op != 'y' {
            self.vim_delete_range(lo, hi);
        }
        self.vim_mode = if op == 'c' { VimMode::Insert } else { VimMode::Normal };
        let len = self.docs[self.active].edit.text.len();
        self.vim_move_to(lo.min(len));
    }

    /// `.` 命令重复上次修改：按 `self.vim_repeat` 记录的枚举类型重新以**当前光标位置**为基准计算目标区间再执行一遍 `vim_apply_op` / `vim_paste`。
    pub(crate) fn vim_repeat_apply(&mut self, tx: &mut Tx) {
        let Some(rep) = self.vim_repeat else { return };
        match rep {
            VimRepeat::Line(op, n) => {
                let text_len = self.docs[self.active].edit.text.len();
                let (start, mut end2, _) = self.current_line_bounds();
                for _ in 1..n {
                    end2 = self.vim_line_end(end2);
                    if end2 < text_len {
                        end2 += 1;
                    }
                }
                self.vim_apply_op(op, start, end2.min(text_len), true, tx);
                self.vim_repeat = Some(VimRepeat::Line(op, n));
            }
            VimRepeat::Object(op, prefix, kind, n) => {
                if let Some((a, b)) = self.vim_object_range(prefix, kind, n) {
                    self.vim_apply_op(op, a, b, false, tx);
                    self.vim_repeat = Some(VimRepeat::Object(op, prefix, kind, n));
                }
            }
            VimRepeat::Char(op, n) => {
                let p = self.docs[self.active].edit.focus;
                let q = self.vim_step_chars(p, n as isize);
                self.vim_apply_op(op, p, q, false, tx);
                self.vim_repeat = Some(VimRepeat::Char(op, n));
            }
            VimRepeat::Paste => self.vim_paste(),
        }
        self.vim_mode = if matches!(rep, VimRepeat::Line('c', _) | VimRepeat::Object('c', _, _, _)) { VimMode::Insert } else { VimMode::Normal };
    }

    /// 返回光标所在当前行的 `(行起始字节偏移, 不含换行的行尾字节偏移, 含换行的行末字节偏移)`，供行内 `:s` 替换和行操作定位使用。
    pub(crate) fn current_line_bounds(&self) -> (usize, usize, usize) {
        let text = &self.docs[self.active].edit.text;
        let caret = clamp_char_boundary(text, self.docs[self.active].edit.focus.min(text.len()));
        let line = line_of_byte(text, caret);
        let (start, end) = line_bounds_with_newline(text, line);
        (start, end, line)
    }

    /// Run an Ex command: `:e file`, `:bn`, `:bp`, `:%s/old/new/g`, `:s/old/new`, `:N`.
    /// `:` Ex 命令行解释器：支持 `:e <文件>` 打开文件、`:bn`/`:bp` 切换前后标签、`:fold`/`:unfold` 折叠、`:s/old/new/` 或 `:%s/old/new/g` 行内/全文替换，以及纯数字行号（如 `:42` 跳到第 42 行）等。
    /// 替换语义细节：`:s/a/b/` 默认只替换当前行第一处（`replacen(..., 1)`），加 `g` 标志（`:s/a/b/g`）才替换当前行全部，`%s` 前缀作用于整个文件；替换同样用 `set_selection(region) + insert` 单次插入，方便一步撤销。
    pub(crate) fn run_ex(&mut self, cmd: &str) {
        if let Some(rest) = cmd.strip_prefix("e ") {
            let path = if std::path::Path::new(rest).is_absolute() { PathBuf::from(rest) } else { self.root.join(rest) };
            self.open(&path);
            return;
        }
        if let Some(rest) = cmd.strip_prefix("e").map(str::trim).filter(|r| !r.is_empty()) {
            let path = if std::path::Path::new(rest).is_absolute() { PathBuf::from(rest) } else { self.root.join(rest) };
            self.open(&path);
            return;
        }
        if cmd == "bn" {
            if !self.docs.is_empty() {
                let n = (self.active + 1) % self.docs.len();
                self.activate(n);
            }
            return;
        }
        if cmd == "bp" {
            if !self.docs.is_empty() {
                let n = (self.active + self.docs.len() - 1) % self.docs.len();
                self.activate(n);
            }
            return;
        }
        if cmd == "fold" {
            self.fold_all();
            return;
        }
        if cmd == "unfold" {
            self.unfold_all();
            return;
        }
        if cmd == "nohl" || cmd == "noh" {
            return;
        }
        if let Some(rest) = cmd.strip_prefix("%s/").or_else(|| cmd.strip_prefix("s/")) {
            let all = cmd.starts_with('%');
            let mut parts = rest.split('/');
            let old = parts.next().unwrap_or("");
            let new = parts.next().unwrap_or("");
            let flags = parts.next().unwrap_or("");
            if old.is_empty() {
                self.note = self.t("msg.vim_empty_pattern").to_string();
                return;
            }
            let global = flags.contains('g');
            let (region_start, region_end) = if all {
                (0, self.docs[self.active].edit.text.len())
            } else {
                let (a, b, _) = self.current_line_bounds();
                (a, b)
            };
            let text = self.docs[self.active].edit.text.clone();
            let source = &text[region_start..region_end];
            let replaced = if global { source.replace(old, new) } else { source.replacen(old, new, 1) };
            if replaced == source {
                self.note = format!("{}: {old}", self.t("msg.vim_no_sub_match"));
                return;
            }
            let caret = self.docs[self.active].edit.focus;
            let doc = &mut self.docs[self.active];
            doc.edit.set_selection(region_start, region_end);
            doc.edit.insert(&replaced);
            let new_caret = (region_start + caret.saturating_sub(region_start).min(replaced.len())).min(doc.edit.text.len());
            doc.edit.set_caret(new_caret);
            doc.dirty = doc.edit.text != doc.saved;
            doc.folds_dirty = true;
            self.note = format!("{} {old} → {new}", self.t("msg.vim_substituted"));
            return;
        }
        if let Ok(n) = cmd.parse::<usize>() {
            self.goto_line_col(n, 1);
            return;
        }
        self.note = format!("{}: {cmd}", self.t("msg.vim_unknown_ex"));
    }

    /// 处理 Vim 最常见的经典 `:w`（保存）、`:q`（关闭，走未保存确认）、`:q!`（强制不保存关闭：先清 `dirty` 再 `close`）、`:wq`（保存并关闭），其余命令转给通用 `run_ex`。
    pub(crate) fn run_ex_line(&mut self, cmd: &str, tx: &mut Tx) {
        match cmd {
            "w" => self.save(),
            "q" => {
                let i = self.active;
                self.close(i);
            }
            "q!" => {
                let i = self.active;
                if let Some(d) = self.docs.get_mut(i) {
                    d.dirty = false;
                }
                self.close(i);
            }
            "wq" => {
                self.save();
                let i = self.active;
                self.close(i);
            }
            _ => self.run_ex(cmd),
        }
        tx.focus("editor", false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{SESSION_IO_LOCK, test_app};
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let d = std::env::temp_dir().join(format!("liditor-w3-vim-{tag}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn block_insert_replicates_as_one_undo_group_and_keeps_caret_on_first_line() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("group");
        let file = dir.join("block.txt");
        std::fs::write(&file, "aa\nbb\ncc\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&file);
        let idx = app.docs.iter().position(|d| d.path.as_deref() == Some(file.as_path())).expect("opened doc");
        let ins_at = block_col_byte(&app.docs[idx].edit.text, 0, 1);
        app.docs[idx].edit.set_caret(ins_at);
        app.docs[idx].edit.insert("!");
        app.vim_block_insert = Some(BlockInsert { start_line: 0, end_line: 2, col: 1, ins_at });
        app.vim_block_insert_finish();

        assert_eq!(app.docs[idx].edit.text, "a!a\nb!b\nc!c\n");
        assert_eq!(app.docs[idx].edit.focus, ins_at + 1, "caret stays after first line's insertion");
        assert!(app.docs[idx].dirty, "buffer marked dirty via after_editor_change");
        assert!(app.vim_block_insert.is_none());
        assert!(app.vim_anchor.is_none());

        app.docs[idx].edit.undo();
        assert_eq!(
            app.docs[idx].edit.text, "a!a\nbb\ncc\n",
            "one undo reverts all replicated lines as one group while keeping the typed line"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn block_insert_multibyte_and_short_lines_clamp_to_char_boundaries() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("cjk");
        let file = dir.join("cjk.txt");
        std::fs::write(&file, "中文x\na\n🦀z\n").unwrap();
        let mut app = test_app(&dir);
        app.open(&file);
        let idx = app.docs.iter().position(|d| d.path.as_deref() == Some(file.as_path())).expect("opened doc");
        let ins_at = block_col_byte(&app.docs[idx].edit.text, 0, 1);
        app.docs[idx].edit.set_caret(ins_at);
        app.docs[idx].edit.insert("|");
        app.vim_block_insert = Some(BlockInsert { start_line: 0, end_line: 2, col: 1, ins_at });
        app.vim_block_insert_finish();

        assert_eq!(app.docs[idx].edit.text, "中|文x\na|\n🦀|z\n");
        assert_eq!(app.docs[idx].edit.focus, ins_at + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
