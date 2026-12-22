//! Folding display: turn collapsed fold ranges into `TextEdit` range replacements so hidden lines
//! collapse behind an ellipsis while the model text stays intact.
//!
//! 中文模块导读（折叠显示桥接）：
//! - 精髓：折叠**不修改文件真实文本**，而是用 Rune `TextEdit` 的「显示替换（replacement spans）」机制把隐藏部分临时换成 ` …` 省略号！
//! - 好处：保存文件、LSP 同步、正则查找用的依然是完整的 `edit.text`，显示层只是折叠了视觉区间，二者互不污染。
//! - 本模块负责「模型行号 ↔ 屏幕显示行号」换算（`model_line_at_display`）以及顶部吸顶上下文标题（sticky header）计算（`scope_chain`）。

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
/// 为每个当前收起的折叠计算显示替换区间 `(Range<usize>, String)`。
/// 细节：隐藏字节从 `header_end`（标题行末尾换行符处）到隐藏区末尾，替换成 ` …\n`（若文件末尾没有下一行则不加 `\n`），这样标题行后面紧跟 ` …` 再换行，视觉效果与专业编辑器一致。
pub fn fold_replacements(text: &str, state: &FoldState, ranges: &[FoldRange]) -> Vec<(Range<usize>, String)> {
    let starts = line_starts(text);
    let collapsed = state.hidden_ranges(text, ranges);
    let mut out = Vec::new();
    for hidden in collapsed {
        // The header end is the byte just before the hidden range: the newline of the header.
        // `hidden.start` is `starts[header_line + 1]`, so the partition point (the number of
        // starts before it) is one past the header line.
        // 用二分查找反推出 `hidden.start` 属于第几行行首（即隐藏首行），上一行就是露在外面的折叠标题行。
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
/// 把计算出的折叠替换区间设置到 `TextEdit` 上（`set_replacements`）；若没有折叠则清空替换与隐藏区间恢复原文显示。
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
/// 清除所有折叠显示变换（例如在关闭折叠功能或切换大文件模式时调用）。
pub fn clear_fold_display(edit: &mut TextEdit) {
    edit.clear_concealed();
    edit.set_replacements(std::iter::empty::<(Range<usize>, String)>());
}

/// Map a visible (display) line index to the model line index, skipping lines concealed by
/// collapsed folds. `display_line` is clamped only implicitly: indices past the last fold are
/// returned shifted by the total hidden lines, which keeps scrolling monotonic.
/// 把「屏幕第几行（从 0 开始）」换算回「文件真实第几行」。因为屏幕上看不见被折叠隐藏的行，所以鼠标点屏幕某行时需要把上面被藏掉的行数加回去。
/// 算法：按行号顺序遍历收起的折叠，若目标显示行位于该折叠标题之后，则真实行号加上被隐藏的 `hide` 行数，并累计 `hidden_before` 供后续嵌套折叠计算其屏幕标题行位置。
pub fn model_line_at_display(folds: &[FoldRange], state: &FoldState, display_line: usize) -> u32 {
    let mut collapsed: Vec<&FoldRange> = folds.iter().filter(|r| state.is_collapsed(r.start_line)).collect();
    collapsed.sort_by_key(|r| r.start_line);
    let mut model = display_line;
    let mut hidden_before = 0usize;
    for f in collapsed {
        let header_display = (f.start_line as usize).saturating_sub(hidden_before);
        let hide = f.end_line.saturating_sub(f.start_line) as usize;
        if display_line > header_display {
            model += hide;
        } else {
            break;
        }
        hidden_before += hide;
    }
    model as u32
}

/// Enclosing fold header lines for `top_line`, outermost first (nested chain only). A header is
/// sticky only once it has scrolled above the top visible line (`start_line < top_line <=
/// end_line`); at most the `max` innermost headers are returned.
/// 计算顶部吸顶导航条（sticky scope header）要显示的外层作用域标题行：当顶部可见行 `top_line` 落在某折叠区间内部（`start_line < top_line <= end_line`）且标题已滚出屏幕上方时，把外层到内层的标题链返回。
/// 最多只保留最内层的 `max` 个标题，超出的外层标题截断（防止顶部吸顶栏叠太多行把代码挤没）。
pub fn scope_chain(folds: &[FoldRange], top_line: u32, max: usize) -> Vec<u32> {
    if max == 0 || top_line == 0 {
        return Vec::new();
    }
    let mut enclosing: Vec<&FoldRange> = folds.iter().filter(|r| r.start_line < top_line && top_line <= r.end_line).collect();
    enclosing.sort_by_key(|r| (r.start_line, std::cmp::Reverse(r.end_line)));
    let mut chain: Vec<&FoldRange> = Vec::new();
    for r in enclosing {
        if chain.last().is_none_or(|last| r.start_line >= last.start_line && r.end_line <= last.end_line) {
            chain.push(r);
        }
    }
    let skip = chain.len().saturating_sub(max);
    chain[skip..].iter().map(|r| r.start_line).collect()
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
    fn scope_chain_keeps_enclosing_headers_outermost_first() {
        let folds = vec![
            FoldRange { start_line: 1, end_line: 12, kind: FoldKind::Indent },
            FoldRange { start_line: 3, end_line: 8, kind: FoldKind::Indent },
            FoldRange { start_line: 5, end_line: 6, kind: FoldKind::Indent },
            FoldRange { start_line: 14, end_line: 20, kind: FoldKind::Indent },
        ];
        assert!(scope_chain(&folds, 0, 3).is_empty());
        assert!(scope_chain(&folds, 1, 3).is_empty(), "a header that is itself visible is not sticky");
        assert_eq!(scope_chain(&folds, 2, 3), vec![1]);
        assert_eq!(scope_chain(&folds, 4, 3), vec![1, 3]);
        assert_eq!(scope_chain(&folds, 6, 3), vec![1, 3, 5]);
        assert_eq!(scope_chain(&folds, 6, 2), vec![3, 5]);
        assert_eq!(scope_chain(&folds, 6, 1), vec![5]);
        assert_eq!(scope_chain(&folds, 10, 3), vec![1]);
        assert!(scope_chain(&folds, 14, 3).is_empty());
        assert_eq!(scope_chain(&folds, 15, 3), vec![14]);
    }

    #[test]
    fn display_line_maps_past_collapsed_folds() {
        let folds = vec![
            FoldRange { start_line: 0, end_line: 3, kind: FoldKind::Indent },
            FoldRange { start_line: 5, end_line: 6, kind: FoldKind::Indent },
        ];
        let mut st = FoldState::new();
        assert_eq!(model_line_at_display(&folds, &st, 3), 3);
        st.collapse(0);
        st.collapse(5);
        // Visible model lines: 0, 4, 5, 7, 8, ...
        assert_eq!(model_line_at_display(&folds, &st, 0), 0);
        assert_eq!(model_line_at_display(&folds, &st, 1), 4);
        assert_eq!(model_line_at_display(&folds, &st, 2), 5);
        assert_eq!(model_line_at_display(&folds, &st, 3), 7);
        assert_eq!(model_line_at_display(&folds, &st, 4), 8);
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
