//! Folding display: turn collapsed fold ranges into `TextEdit` range replacements so hidden lines
//! collapse behind an ellipsis while the model text stays intact.

use std::ops::Range;

use liditor_core::fold::{FoldRange, FoldState};
use liditor_core::text::line_starts;
use rune::TextEdit;

/// Replacement text shown in place of a folded block.
pub const FOLD_MARKER: &str = " …";

/// Replacement spans for every visibly collapsed fold, in ascending order. A fold from header
/// line `s` to last hidden line `e` replaces the bytes from the end of the header line through
/// the newline that ends line `e` with ` …\n` (or ` …` at the end of the file), so the header
/// stays on its own line followed by the next visible line.
pub fn fold_replacements(text: &str, state: &FoldState, ranges: &[FoldRange]) -> Vec<(Range<usize>, String)> {
    let starts = line_starts(text);
    let collapsed = state.hidden_ranges(text, ranges);
    let mut out = Vec::new();
    for hidden in collapsed {
        // The header end is the byte just before the hidden range: the newline of the header.
        // `hidden.start` is `starts[header_line + 1]`, so the partition point (the number of
        // starts before it) is one past the header line.
        let header_line = starts.partition_point(|&s| s < hidden.start).saturating_sub(1);
        let header_end = starts.get(header_line + 1).copied().map(|s| s.saturating_sub(1)).unwrap_or(0).max(starts.get(header_line).copied().unwrap_or(0));
        let has_next_line = hidden.end < text.len();
        let replacement = if has_next_line { format!("{FOLD_MARKER}\n") } else { FOLD_MARKER.to_string() };
        out.push((header_end..hidden.end, replacement));
    }
    out
}

/// Apply the current fold state to the editor's display. When nothing is folded both concealed
/// ranges and replacements are cleared, so the editor shows the plain buffer again.
pub fn apply_fold_display(edit: &mut TextEdit, state: &FoldState, ranges: &[FoldRange]) {
    let reps = fold_replacements(&edit.text, state, ranges);
    if reps.is_empty() {
        edit.clear_concealed();
        edit.set_replacements(std::iter::empty::<(Range<usize>, String)>());
    } else {
        edit.clear_concealed();
        edit.set_replacements(reps);
    }
}

/// Remove any fold-related display transform from the editor.
pub fn clear_fold_display(edit: &mut TextEdit) {
    edit.clear_concealed();
    edit.set_replacements(std::iter::empty::<(Range<usize>, String)>());
}

#[cfg(test)]
mod tests {
    use super::*;
    use liditor_core::fold::{FoldKind, indent_folds};

    #[test]
    fn replacements_collapse_child_lines() {
        let text = "fn a() {\n    x\n    y\n}\nnext\n";
        let ranges = indent_folds(text, 4);
        let mut st = FoldState::new();
        st.collapse(0);
        let reps = fold_replacements(text, &st, &ranges);
        assert_eq!(reps.len(), 1);
        let (range, marker) = &reps[0];
        // Starts at the newline ending the header line and covers all of the hidden children.
        assert_eq!(text[..range.start].lines().next(), Some("fn a() {"));
        assert!(text[..range.start].ends_with("fn a() {"));
        assert!(text[range.end..].starts_with("}\nnext\n"));
        assert_eq!(marker, " …\n");
        // Applying the replacement yields the collapsed display text.
        let mut shown = text.to_string();
        for (r, m) in reps.iter().rev() {
            shown.replace_range(r.clone(), m);
        }
        assert_eq!(shown, "fn a() { …\n}\nnext\n");
    }

    #[test]
    fn last_line_fold_has_no_trailing_newline() {
        let text = "head\n  a\n  b";
        let ranges = vec![FoldRange { start_line: 0, end_line: 2, kind: FoldKind::Indent }];
        let mut st = FoldState::new();
        st.collapse(0);
        let reps = fold_replacements(text, &st, &ranges);
        assert_eq!(reps.len(), 1);
        assert_eq!(reps[0].1, " …");
        assert_eq!(&text[..reps[0].0.start], "head");
    }

    #[test]
    fn fold_starting_after_the_first_line_keeps_its_header() {
        let text = "intro\nhead {\n  a\n  b\n}\nnext\n";
        let ranges = vec![FoldRange { start_line: 1, end_line: 3, kind: FoldKind::Indent }];
        let mut st = FoldState::new();
        st.collapse(1);
        let reps = fold_replacements(text, &st, &ranges);
        assert_eq!(reps.len(), 1);
        let (range, marker) = &reps[0];
        assert!(text[..range.start].ends_with("head {"), "replacement must start after the header line");
        assert!(text[range.end..].starts_with("}\nnext\n"));
        assert_eq!(marker, " …\n");
        let mut shown = text.to_string();
        for (r, m) in reps.iter().rev() {
            shown.replace_range(r.clone(), m);
        }
        assert_eq!(shown, "intro\nhead { …\n}\nnext\n");
    }

    #[test]
    fn nested_collapsed_folds_render_once() {
        let text = "a {\n  b {\n    c\n  }\n}\n";
        let ranges = vec![
            FoldRange { start_line: 0, end_line: 4, kind: FoldKind::Indent },
            FoldRange { start_line: 1, end_line: 3, kind: FoldKind::Indent },
        ];
        let mut st = FoldState::new();
        st.collapse(0);
        st.collapse(1);
        let reps = fold_replacements(text, &st, &ranges);
        assert_eq!(reps.len(), 1);
        let mut shown = text.to_string();
        for (r, m) in reps.iter().rev() {
            shown.replace_range(r.clone(), m);
        }
        assert_eq!(shown, "a { …");
    }
}
