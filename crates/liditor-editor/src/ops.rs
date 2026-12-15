//! Text operations the editor commands drive: line moves, duplication, soft tabs, comment
//! toggling, whitespace trimming and the keyboard multi-cursor helpers.
//!
//! Each operation works on a `TextEdit` directly, so every change lands in its undo history.

use liditor_core::comment::{line_comment_token, toggle_comment_lines};
use liditor_core::text::{clamp_char_boundary, line_bounds_with_newline, line_count, line_of_byte, trim_trailing_whitespace};
use rune::TextEdit;

/// Whether `start..end` sits on word boundaries (used by same-word highlights).
pub fn is_word_boundary_at(text: &str, start: usize, end: usize) -> bool {
    liditor_core::search::is_word_boundary(text, start, end)
}

/// Start and end (including the trailing newline) of the line holding the primary caret, and its
/// 0-based line number.
pub fn current_line_bounds(edit: &TextEdit) -> (usize, usize, usize) {
    let text = &edit.text;
    let caret = clamp_char_boundary(text, edit.focus.min(text.len()));
    let line = line_of_byte(text, caret);
    let (start, end) = line_bounds_with_newline(text, line);
    (start, end, line)
}

/// Move the caret's line one line up (`delta < 0`) or down (`delta > 0`), keeping the caret at
/// the same column within the line. Returns false at the top/bottom edge.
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
    let caret = edit.focus;
    let (lo, hi, replaced, new_start) = if delta < 0 {
        (target_start, end, format!("{block}{}", &text[target_start..start]), target_start)
    } else {
        (start, target_end, format!("{}{block}", &text[end..target_end]), start + (target_end - end))
    };
    let offset = caret.saturating_sub(start);
    edit.set_selection(lo, hi);
    edit.insert(&replaced);
    edit.set_caret((new_start + offset).min(edit.text.len()));
    true
}

/// Duplicate the caret's line below it.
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
pub fn trim_whitespace(edit: &mut TextEdit) -> bool {
    let Some(trimmed) = trim_trailing_whitespace(&edit.text) else { return false };
    let caret = edit.focus;
    edit.set_selection(0, edit.text.len());
    edit.insert(&trimmed);
    edit.set_caret(caret.min(edit.text.len()));
    true
}

/// `Ctrl+D`: select the word at the caret, then add the next occurrence of the selection.
pub fn select_next_occurrence(edit: &mut TextEdit) -> bool {
    edit.add_next_occurrence()
}

/// `Ctrl+Shift+L`: expand the current selection to every occurrence of its text.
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

pub fn add_caret_above(edit: &mut TextEdit) -> bool {
    edit.add_caret_above(None)
}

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
