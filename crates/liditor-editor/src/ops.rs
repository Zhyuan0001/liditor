//! Text operations the editor commands drive: line moves, duplication, soft tabs, comment
//! toggling, whitespace trimming and the keyboard multi-cursor helpers.
//!
//! Each operation works on a `TextEdit` directly, so every change lands in its undo history.
//!
//! 中文模块导读（纯编辑操作集）：
//! - 每个函数直接操作 Rune 的 `TextEdit`（内含 `text` 字符串、`focus` 主光标位置、`set_selection` 选区设置、`insert` 替换插入，以及自动维护的撤销/重做栈）。
//! - 关键设计：所有改动都通过 `edit.set_selection(...)` + `edit.insert(...)` 落笔，确保**每一步编辑都进入撤销栈**，用户按 `Ctrl+Z` 可以完整撤销，不会出现「改了代码但撤销不到」的断层。

use liditor_core::comment::{line_comment_token, toggle_comment_lines};
use liditor_core::text::{clamp_char_boundary, line_bounds_with_newline, line_count, line_of_byte, trim_trailing_whitespace};
use rune::TextEdit;

/// Whether `start..end` sits on word boundaries (used by same-word highlights).
pub fn is_word_boundary_at(text: &str, start: usize, end: usize) -> bool {
    liditor_core::search::is_word_boundary(text, start, end)
}

/// Start and end (including the trailing newline) of the line holding the primary caret, and its
/// 0-based line number.
/// 返回主光标所在行的 `(行首字节, 行尾含换行字节, 0起行号)`。是行移动、复制行、删行等行级命令的基础工具。
pub fn current_line_bounds(edit: &TextEdit) -> (usize, usize, usize) {
    let text = &edit.text;
    let caret = clamp_char_boundary(text, edit.focus.min(text.len()));
    let line = line_of_byte(text, caret);
    let (start, end) = line_bounds_with_newline(text, line);
    (start, end, line)
}

/// Move the caret's line one line up (`delta < 0`) or down (`delta > 0`), keeping the caret at
/// the same column within the line. Returns false at the top/bottom edge.
/// 上下移动光标所在行（对应快捷键 `Alt+↑` / `Alt+↓`），移动后光标仍落在原列位置。
/// 实现技巧：向上移时把「上一行」与「当前行」交换拼接并一次性 `insert`（区间内一次替换 = 一次撤销单元）；向下移同理把「当前行」与「下一行」交换。
pub fn move_line(edit: &mut TextEdit, delta: isize) -> bool {
    let text = edit.text.clone();
    let (start, end, line) = current_line_bounds(edit);
    let line_total = line_count(&text);
    let target_line = if delta < 0 {
        if line == 0 {
            return false;
        }
        line - 1
    } else {
        if line + 1 >= line_total {
            return false;
        }
        line + 1
    };
    let (target_start, target_end) = line_bounds_with_newline(&text, target_line);
    let block = text[start..end].to_string();
    // 先把光标夹紧到合法 UTF-8 字符边界（原始 `edit.focus` 可能越界或落在多字节字符中间），列偏移以「不含换行符的行内容末尾」封顶，防止光标落在换行符上时跨到下一行中间。
    let caret = clamp_char_boundary(&text, edit.focus.min(text.len()));
    let content_end = if end > start && text.as_bytes().get(end - 1) == Some(&b'\n') { end - 1 } else { end };
    let offset = caret.min(content_end).saturating_sub(start);
    // 算出需要整体替换的字节区间 `[lo, hi)` 和交换后的文本：向上移覆盖 `[上一行首, 本行尾)`，向下移覆盖 `[本行首, 下一行尾)`。
    let (lo, hi, replaced, new_start) = if delta < 0 {
        (target_start, end, format!("{block}{}", &text[target_start..start]), target_start)
    } else {
        (start, target_end, format!("{}{block}", &text[end..target_end]), start + (target_end - end))
    };
    edit.set_selection(lo, hi);
    edit.insert(&replaced);
    let target_caret = (new_start + offset).min(edit.text.len());
    let target_caret = clamp_char_boundary(&edit.text, target_caret);
    edit.set_caret(target_caret);
    true
}

/// Duplicate the caret's line below it.
/// 复制当前行到正下方：若原行末尾没有换行符（文件最后一行），自动在副本前补一个 `\n`。
pub fn duplicate_line(edit: &mut TextEdit) -> bool {
    let text = edit.text.clone();
    let (start, end, _) = current_line_bounds(edit);
    let mut block = text[start..end].to_string();
    if !block.ends_with('\n') {
        block = format!("\n{block}");
    }
    edit.set_selection(end, end);
    edit.insert(&block);
    true
}

/// Delete all lines touched by the selection, or the caret's line.
/// 删除选区覆盖的所有整行（无选区时删光标所在行）。若删的是文件末尾行且前一行有换行，则把前一个 `\n` 也纳入删除范围，避免留下多余空行。
pub fn delete_lines(edit: &mut TextEdit) -> bool {
    let text = edit.text.clone();
    let (a, b) = edit.range();
    let first = line_of_byte(&text, a.min(text.len()));
    let last = line_of_byte(&text, if b > a && b > 0 && text.as_bytes().get(b - 1) == Some(&b'\n') { b - 1 } else { b.min(text.len()) });
    let (start, _) = line_bounds_with_newline(&text, first);
    let (_, end) = line_bounds_with_newline(&text, last);
    if start == end {
        return false;
    }
    // Deleting the last line inside a file that ends with a newline leaves no stray blank line.
    let sel_start = if end == text.len() && start > 0 && text.as_bytes()[start - 1] == b'\n' { start - 1 } else { start };
    edit.set_selection(sel_start, end);
    edit.insert("");
    edit.set_caret(sel_start.min(edit.text.len()));
    true
}

/// Select the caret's line, including its newline.
pub fn select_line(edit: &mut TextEdit) {
    let (start, end, _) = current_line_bounds(edit);
    edit.set_selection(start, end);
}

/// Insert spaces up to the next soft-tab stop.
/// 软 Tab：不插入 `\t` 字符而是补空格，使光标对齐到下一个 `width`（默认 4）的整数倍列（计算 `width - col % width` 个空格）。
pub fn insert_soft_tab(edit: &mut TextEdit, width: usize) -> bool {
    let width = width.max(1);
    let text = &edit.text;
    let caret = clamp_char_boundary(text, edit.focus.min(text.len()));
    let line_start = text[..caret].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col = text[line_start..caret].chars().count();
    let spaces = width - col % width;
    edit.insert(&" ".repeat(spaces));
    true
}

/// Remove up to `width` leading spaces (or one leading tab) from the caret's line.
/// 减少行首缩进：优先删掉一个 `\t`，否则最多删 `width` 个空格；行首本来无缩进则返回 `false` 不动文本。
pub fn unindent(edit: &mut TextEdit, width: usize) -> bool {
    let width = width.max(1);
    let (start, _) = line_bounds_with_newline(&edit.text, line_of_byte(&edit.text, edit.focus.min(edit.text.len())));
    let text = &edit.text;
    if text[start..].starts_with('\t') {
        edit.set_selection(start, start + 1);
        edit.insert("");
        return true;
    }
    let mut n = 0;
    while n < width && text[start + n..].starts_with(' ') {
        n += 1;
    }
    if n == 0 {
        return false;
    }
    edit.set_selection(start, start + n);
    edit.insert("");
    true
}

/// Toggle line comments on the selected lines using the language's token. Returns `Some(commented)`
/// on success or `None` when the language has no line comment or nothing changed.
/// 调用 `liditor_core::comment::toggle_comment_lines` 算出纯文本结果后，用一次「全选 + insert」写回。
/// 为什么用全选替换而不是逐行改？逐行多次 `insert` 会往撤销栈里塞十几条记录，用户要按十几次 Ctrl+Z；整体一次 `insert` 只产生一条撤销记录，恢复选区后再返回方向状态。
pub fn toggle_comment(edit: &mut TextEdit, lang: &str) -> Option<bool> {
    let token = line_comment_token(lang)?;
    let (a, b) = edit.range();
    let change = toggle_comment_lines(&edit.text, a.min(b), a.max(b), token)?;
    edit.set_selection(0, edit.text.len());
    edit.insert(&change.text);
    edit.set_selection(change.sel_start.min(edit.text.len()), change.sel_end.min(edit.text.len()));
    Some(change.commented)
}

/// Strip trailing spaces and tabs from every line in one undo step. Returns true if anything changed.
/// 全文件去除行尾空白：一次 `insert` 完成替换并恢复主光标位置（限制在文件长度内防越界），同样只占一条撤销记录。
pub fn trim_whitespace(edit: &mut TextEdit) -> bool {
    let Some(trimmed) = trim_trailing_whitespace(&edit.text) else { return false };
    let caret = edit.focus;
    edit.set_selection(0, edit.text.len());
    edit.insert(&trimmed);
    edit.set_caret(caret.min(edit.text.len()));
    true
}

/// `Ctrl+D`: select the word at the caret, then add the next occurrence of the selection.
/// `Ctrl+D` 核心：光标处无选区时先选中当前单词，再按一次选中下一个相同词并增加一个光标（多光标编辑）——直接委托给 Rune 内置的 `add_next_occurrence`。
pub fn select_next_occurrence(edit: &mut TextEdit) -> bool {
    edit.add_next_occurrence()
}

/// `Ctrl+Shift+L`: expand the current selection to every occurrence of its text.
/// `Ctrl+Shift+L`「选中全部相同词」：循环调用 `add_next_occurrence` 不断追加未覆盖的相同词，直到光标集合不再增长（或达到 5000 次安全上限）为止。
/// 防止死循环：用 `edit.carets().len() <= before` 检测「本轮调用没有新增任何光标」则立即 `break`。
pub fn select_all_occurrences(edit: &mut TextEdit) -> bool {
    // The first call selects the word when nothing is selected; each further call adds one
    // uncovered occurrence until the set stops growing.
    let (a, b) = edit.range();
    if a == b && !edit.add_next_occurrence() {
        return false;
    }
    let mut guard = 0usize;
    loop {
        let before = edit.carets().len();
        if !edit.add_next_occurrence() || edit.carets().len() <= before {
            break;
        }
        guard += 1;
        if guard >= 5000 {
            break;
        }
    }
    true
}

/// 在光标上一行添加一个额外光标（多光标列编辑基础）。
pub fn add_caret_above(edit: &mut TextEdit) -> bool {
    edit.add_caret_above(None)
}

/// 在光标下一行添加一个额外光标。
pub fn add_caret_below(edit: &mut TextEdit) -> bool {
    edit.add_caret_below(None)
}

pub fn clear_extra_carets(edit: &mut TextEdit) -> bool {
    edit.clear_extra_carets()
}

/// Number of active carets (primary + secondary).
pub fn caret_count(edit: &TextEdit) -> usize {
    edit.carets().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str) -> TextEdit {
        let mut e = TextEdit::new(text);
        e.set_caret(0);
        e
    }

    #[test]
    fn move_line_down_and_up() {
        let mut e = edit("one\ntwo\nthree\n");
        e.set_caret(1);
        assert!(move_line(&mut e, 1));
        assert_eq!(e.text, "two\none\nthree\n");
        assert_eq!(e.focus, 5);
        assert!(move_line(&mut e, 1));
        assert_eq!(e.text, "two\nthree\none\n");
        e.set_caret(13);
        assert!(!move_line(&mut e, 1));
        e.set_caret(5);
        assert!(move_line(&mut e, 1));
        assert_eq!(e.text, "two\none\nthree\n");
        assert!(move_line(&mut e, -1));
        assert_eq!(e.text, "two\nthree\none\n");
        e.set_caret(0);
        assert!(!move_line(&mut e, -1));
    }

    #[test]
    fn move_line_keeps_utf8_caret_and_never_crosses_newline() {
        let mut e = edit("汉字甲\n短行\n");
        // 直接把内部 focus 字段设为「行」字（13..16 字节）中间的 14，模拟异常非字符边界 focus。
        e.focus = 14;
        assert!(move_line(&mut e, -1));
        assert_eq!(e.text, "短行\n汉字甲\n");
        assert!(e.text.is_char_boundary(e.focus));
        assert_eq!(e.focus, 3, "clamped caret was at start of 「行」 (offset 3 on moved line)");

        // 光标落在换行符字节上（原第 0 行「汉字甲\n」的 '\n' 在字节 9）：移动后偏移不能超过行内容末尾。
        let mut e2 = edit("汉字甲\n短行\n");
        e2.focus = 9;
        assert!(move_line(&mut e2, 1));
        assert_eq!(e2.text, "短行\n汉字甲\n");
        assert_eq!(e2.focus, 16, "moved line starts at byte 7 after 「短行\\n」; offset 9 lands right before its '\\n' at byte 16");
        assert!(e2.text.is_char_boundary(e2.focus));
    }

    #[test]
    fn duplicate_delete_select() {
        let mut e = edit("a\nb\n");
        e.set_caret(0);
        duplicate_line(&mut e);
        assert_eq!(e.text, "a\na\nb\n");
        e.set_caret(0);
        select_line(&mut e);
        delete_lines(&mut e);
        assert_eq!(e.text, "a\nb\n");

        let mut last = edit("x\ny");
        last.set_caret(3);
        duplicate_line(&mut last);
        assert_eq!(last.text, "x\ny\ny");
    }

    #[test]
    fn soft_tabs_and_unindent() {
        let mut e = edit("ab");
        e.set_caret(2);
        insert_soft_tab(&mut e, 4);
        assert_eq!(e.text, "ab  ");
        let mut e = edit("      x");
        e.set_caret(6);
        assert!(unindent(&mut e, 4));
        assert_eq!(e.text, "  x");
        assert!(!unindent(&mut e, 4) == false);
    }

    #[test]
    fn comments_and_trim() {
        let mut e = edit("a\nb\n");
        e.set_selection(0, 4);
        assert_eq!(toggle_comment(&mut e, "rust"), Some(true));
        assert_eq!(e.text, "// a\n// b\n");
        assert_eq!(toggle_comment(&mut e, "markdown"), None);
        let mut e = edit("x  \ny\t\n");
        assert!(trim_whitespace(&mut e));
        assert_eq!(e.text, "x\ny\n");
        assert!(!trim_whitespace(&mut e));
    }

    #[test]
    fn multi_cursor_keys() {
        let mut e = edit("foo bar foo\nfoo\n");
        e.set_caret(0);
        assert!(select_next_occurrence(&mut e));
        assert_eq!(e.carets().len(), 1);
        assert!(select_next_occurrence(&mut e));
        assert_eq!(e.carets().len(), 2);
        assert!(select_next_occurrence(&mut e));
        assert_eq!(e.carets().len(), 3);
        assert!(clear_extra_carets(&mut e));
        assert_eq!(caret_count(&e), 1);

        let mut e = edit("x x x x");
        e.set_caret(0);
        assert!(select_all_occurrences(&mut e));
        assert_eq!(e.carets().len(), 4);

        let mut e = edit("a\nb\nc");
        e.set_caret(0);
        assert!(add_caret_below(&mut e));
        assert_eq!(caret_count(&e), 2);
    }
}
