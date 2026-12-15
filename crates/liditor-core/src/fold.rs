//! Code folding: fold-range sources (indentation, Markdown headings, region markers and language
//! servers), merging and the collapsed-header state.
//!
//! A [`FoldRange`] names a header line and the last line hidden with it (both 0-based, inclusive).
//! Folding a range hides lines `start_line + 1 ..= end_line`; the header line stays visible.

use std::collections::HashSet;
use std::ops::Range;

use crate::text::line_starts;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FoldKind {
    Indent,
    Markdown,
    Region,
    Lsp,
    Manual,
}

/// Inclusive 0-based line range: `start_line` is the header, `end_line` the last hidden line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FoldRange {
    pub start_line: u32,
    pub end_line: u32,
    pub kind: FoldKind,
}

impl FoldRange {
    /// Build a range, rejecting empty folds (`end_line <= start_line`).
    pub fn new(start_line: usize, end_line: usize, kind: FoldKind) -> Option<FoldRange> {
        if end_line > start_line {
            Some(FoldRange { start_line: start_line as u32, end_line: end_line as u32, kind })
        } else {
            None
        }
    }
}

fn indent_of(line: &str, tab_width: usize) -> usize {
    let mut width = 0usize;
    for c in line.chars() {
        match c {
            ' ' => width += 1,
            '\t' => width += tab_width.max(1),
            _ => break,
        }
    }
    width
}

/// Indentation-based folds: a non-blank line folds all following lines that are indented further,
/// through the last non-blank one. Blank lines between children are part of the fold; trailing
/// blank lines are not. This covers every indentation-based language without a parser.
pub fn indent_folds(text: &str, tab_width: usize) -> Vec<FoldRange> {
    // Single pass with a stack of open headers: each non-blank line closes every open header
    // whose indent is >= its own, using the previous non-blank line as that fold's end.
    let mut out = Vec::new();
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut prev_nonblank: Option<usize> = None;
    for (i, line) in text.split('\n').enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let ind = indent_of(line, tab_width);
        while let Some(&(base, start)) = stack.last() {
            if ind <= base {
                stack.pop();
                if let Some(end) = prev_nonblank {
                    if let Some(r) = FoldRange::new(start, end, FoldKind::Indent) {
                        out.push(r);
                    }
                }
            } else {
                break;
            }
        }
        stack.push((ind, i));
        prev_nonblank = Some(i);
    }
    while let Some((_, start)) = stack.pop() {
        if let Some(end) = prev_nonblank {
            if let Some(r) = FoldRange::new(start, end, FoldKind::Indent) {
                out.push(r);
            }
        }
    }
    out.sort_by_key(|r| (r.start_line, r.end_line));
    out
}

fn heading_level(line: &str) -> Option<usize> {
    let spaces = line.bytes().take_while(|b| *b == b' ').count();
    if spaces > 3 {
        return None;
    }
    let rest = &line[spaces..];
    let hashes = rest.bytes().take_while(|b| *b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    match rest[hashes..].chars().next() {
        None => Some(hashes),
        Some(' ' | '\t') => Some(hashes),
        _ => None,
    }
}

/// Markdown folds: every ATX heading folds through the last non-blank line before the next
/// heading of the same or a higher level. Fenced code blocks are skipped.
pub fn markdown_folds(text: &str) -> Vec<FoldRange> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut headings: Vec<(usize, usize)> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let marker = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        if let Some(ch) = marker {
            let len = trimmed.chars().take_while(|c| *c == ch).count();
            if len >= 3 {
                match fence {
                    None => {
                        fence = Some((ch, len));
                        continue;
                    }
                    Some((fc, fl)) if fc == ch && len >= fl && trimmed[len..].trim().is_empty() => {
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
        if let Some(level) = heading_level(line) {
            headings.push((i, level));
        }
    }
    let mut out = Vec::new();
    for (k, &(start, level)) in headings.iter().enumerate() {
        let mut end = headings.iter().skip(k + 1).find(|&&(_, l)| l <= level).map(|&(i, _)| i - 1).unwrap_or(lines.len().saturating_sub(1));
        while end > start && lines[end].trim().is_empty() {
            end -= 1;
        }
        if let Some(r) = FoldRange::new(start, end, FoldKind::Markdown) {
            out.push(r);
        }
    }
    out
}

/// Recognise a region marker: returns `Some(true)` for a region start and `Some(false)` for an
/// end marker. Accepts `#region`, `// region`, `//#region`, `#pragma region`, `<!-- #region -->`
/// and the matching `endregion` forms, case-insensitively.
fn region_marker(line: &str) -> Option<bool> {
    let mut s = line.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    loop {
        let before = s.clone();
        for prefix in ["<!--", "/*", "//", "#pragma", "#", "*", "--", ";"] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.trim_start().to_string();
            }
        }
        if s == before {
            break;
        }
    }
    if s.starts_with("endregion") {
        return Some(false);
    }
    if s.starts_with("region") {
        return Some(true);
    }
    None
}

/// Region-marker folds (`#region` … `#endregion`). Nested regions are supported.
pub fn region_folds(text: &str) -> Vec<FoldRange> {
    let mut stack: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        match region_marker(line) {
            Some(true) => stack.push(i),
            Some(false) => {
                if let Some(start) = stack.pop() {
                    if let Some(r) = FoldRange::new(start, i, FoldKind::Region) {
                        out.push(r);
                    }
                }
            }
            None => {}
        }
    }
    out
}

/// Sort folds by start line (larger ranges first) and drop exact duplicates.
pub fn merge_folds(mut ranges: Vec<FoldRange>) -> Vec<FoldRange> {
    ranges.retain(|r| r.end_line > r.start_line);
    ranges.sort_by(|a, b| a.start_line.cmp(&b.start_line).then(b.end_line.cmp(&a.end_line)));
    ranges.dedup_by(|a, b| a.start_line == b.start_line && a.end_line == b.end_line);
    ranges
}

/// All folding sources for a buffer: language-server ranges (when available) plus Markdown
/// headings or indentation/region heuristics.
pub fn compute_folds(text: &str, markdown: bool, lsp: &[FoldRange], tab_width: usize) -> Vec<FoldRange> {
    let mut all = Vec::new();
    all.extend_from_slice(lsp);
    if markdown {
        all.extend(markdown_folds(text));
    } else {
        all.extend(indent_folds(text, tab_width));
    }
    all.extend(region_folds(text));
    merge_folds(all)
}

/// Byte range hidden when `range` is folded: from the start of the line after the header through
/// the newline that ends `end_line`.
pub fn hidden_byte_range(text: &str, range: &FoldRange) -> Option<Range<usize>> {
    let starts = line_starts(text);
    let from = *starts.get(range.start_line as usize + 1)?;
    let to = starts.get(range.end_line as usize + 1).copied().unwrap_or(text.len());
    if to > from { Some(from..to) } else { None }
}

/// Which fold headers are currently collapsed on a buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoldState {
    collapsed: HashSet<u32>,
}

impl FoldState {
    pub fn new() -> FoldState {
        FoldState::default()
    }

    pub fn toggle(&mut self, start_line: u32) {
        if !self.collapsed.remove(&start_line) {
            self.collapsed.insert(start_line);
        }
    }

    pub fn collapse(&mut self, start_line: u32) {
        self.collapsed.insert(start_line);
    }

    pub fn expand(&mut self, start_line: u32) {
        self.collapsed.remove(&start_line);
    }

    pub fn is_collapsed(&self, start_line: u32) -> bool {
        self.collapsed.contains(&start_line)
    }

    pub fn clear(&mut self) {
        self.collapsed.clear();
    }

    /// Keep only collapsed headers that still name an existing fold (after an edit).
    pub fn retain_valid(&mut self, ranges: &[FoldRange]) {
        self.collapsed.retain(|line| ranges.iter().any(|r| r.start_line == *line));
    }

    /// Collapse every fold longer than `min_lines` (used by Fold All).
    pub fn collapse_all(&mut self, ranges: &[FoldRange]) {
        for r in ranges {
            self.collapsed.insert(r.start_line);
        }
    }

    /// Collapse to the given nesting depth: level 1 folds the outermost blocks, level 2 adds the
    /// folds directly inside them, and so on.
    pub fn collapse_level(&mut self, ranges: &[FoldRange], level: usize) {
        self.collapsed.clear();
        if level == 0 {
            return;
        }
        let mut sorted: Vec<FoldRange> = ranges.to_vec();
        sorted.sort_by_key(|r| (r.start_line, std::cmp::Reverse(r.end_line)));
        let mut stack: Vec<FoldRange> = Vec::new();
        for r in sorted {
            while stack.last().is_some_and(|top| r.start_line > top.end_line) {
                stack.pop();
            }
            let depth = stack.len() + 1;
            if depth <= level {
                self.collapsed.insert(r.start_line);
            }
            stack.push(r);
        }
    }

    /// Byte ranges to conceal for the currently collapsed folds, skipping folds nested inside
    /// another collapsed fold.
    pub fn hidden_ranges(&self, text: &str, ranges: &[FoldRange]) -> Vec<Range<usize>> {
        let mut collapsed: Vec<FoldRange> = ranges.iter().copied().filter(|r| self.collapsed.contains(&r.start_line)).collect();
        collapsed.sort_by_key(|r| (r.start_line, std::cmp::Reverse(r.end_line)));
        let mut out: Vec<Range<usize>> = Vec::new();
        let mut covered_until: Option<u32> = None;
        for r in collapsed {
            if let Some(end) = covered_until {
                if r.start_line <= end {
                    continue;
                }
            }
            if let Some(bytes) = hidden_byte_range(text, &r) {
                out.push(bytes);
                covered_until = Some(r.end_line);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indent_folds_cover_blocks() {
        let text = "fn main() {\n    let a = 1;\n    if a > 0 {\n        work();\n    }\n\n    done();\n}\n\nafter();\n";
        let folds = indent_folds(text, 4);
        assert!(folds.contains(&FoldRange { start_line: 0, end_line: 6, kind: FoldKind::Indent }));
        assert!(folds.contains(&FoldRange { start_line: 2, end_line: 3, kind: FoldKind::Indent }));
        assert_eq!(folds.len(), 2);
        assert!(!folds.iter().any(|f| f.start_line == 8));
    }

    #[test]
    fn markdown_headings_fold_sections() {
        let text = "# One\nintro\n## Two\nbody\n```\n# not a heading\n```\nmore\n# Three\nlast\n";
        let folds = markdown_folds(text);
        assert_eq!(folds, vec![
            FoldRange { start_line: 0, end_line: 7, kind: FoldKind::Markdown },
            FoldRange { start_line: 2, end_line: 7, kind: FoldKind::Markdown },
            FoldRange { start_line: 8, end_line: 9, kind: FoldKind::Markdown },
        ]);
    }

    #[test]
    fn region_markers_fold_and_nest() {
        let text = "// #region outer\na\n#region inner\nb\n#endregion\nc\n// #endregion\nd\n";
        let folds = region_folds(text);
        assert_eq!(folds.len(), 2);
        assert!(folds.contains(&FoldRange { start_line: 0, end_line: 6, kind: FoldKind::Region }));
        assert!(folds.contains(&FoldRange { start_line: 2, end_line: 4, kind: FoldKind::Region }));
        assert_eq!(region_marker("#pragma region foo"), Some(true));
        assert_eq!(region_marker("  // endregion"), Some(false));
        assert_eq!(region_marker("let region = 1;"), None);
    }

    #[test]
    fn merging_dedupes_and_sorts() {
        let a = FoldRange { start_line: 2, end_line: 5, kind: FoldKind::Indent };
        let b = FoldRange { start_line: 0, end_line: 9, kind: FoldKind::Lsp };
        let c = FoldRange { start_line: 2, end_line: 5, kind: FoldKind::Region };
        let merged = merge_folds(vec![a, b, c]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0], b);
        assert_eq!(merged[1], a);
    }

    #[test]
    fn hidden_range_covers_child_lines_and_newlines() {
        let text = "a {\n  b\n  c\n}\nd\n";
        let r = FoldRange { start_line: 0, end_line: 3, kind: FoldKind::Indent };
        let hidden = hidden_byte_range(text, &r).unwrap();
        assert_eq!(&text[hidden.clone()], "  b\n  c\n}\n");
        assert_eq!(&text[..hidden.start], "a {\n");
        assert_eq!(&text[hidden.end..], "d\n");
        let tail = FoldRange { start_line: 1, end_line: 2, kind: FoldKind::Manual };
        assert_eq!(&text[hidden_byte_range(text, &tail).unwrap()], "  c\n");
    }

    #[test]
    fn fold_state_toggles_levels_and_hides() {
        let text = "fn a() {\n    x\n    fn b() {\n        y\n    }\n}\nf();\n";
        let ranges = indent_folds(text, 4);
        let mut st = FoldState::new();
        st.toggle(0);
        assert!(st.is_collapsed(0));
        st.collapse(2);
        let hidden = st.hidden_ranges(text, &ranges);
        assert_eq!(hidden.len(), 1);
        let want_start = text.find("    x").unwrap();
        let want_end = text.find("}\nf();").unwrap();
        assert_eq!(hidden[0], want_start..want_end);
        st.clear();
        st.collapse_level(&ranges, 1);
        assert!(st.is_collapsed(0));
        assert!(!st.is_collapsed(2));
        st.collapse_level(&ranges, 2);
        assert!(st.is_collapsed(0) && st.is_collapsed(2));
        st.toggle(0);
        assert!(!st.is_collapsed(0));
    }

    #[test]
    fn compute_folds_combines_sources() {
        let text = "fn a() {\n    // #region r\n    x\n    // #endregion\n}\n";
        let folds = compute_folds(text, false, &[], 4);
        assert!(folds.iter().any(|f| f.kind == FoldKind::Indent));
        assert!(folds.iter().any(|f| f.kind == FoldKind::Region));
        let md = compute_folds("# A\nx\n", true, &[], 4);
        assert_eq!(md.len(), 1);
        assert_eq!(md[0].kind, FoldKind::Markdown);
    }

    #[test]
    fn nested_and_sibling_runs_fold_in_linear_time() {
        // 50k deeply nested lines would be quadratic for a naive forward scan.
        let mut deep = String::new();
        for i in 0..50_000 {
            deep.push_str(&" ".repeat(i % 400));
            deep.push_str("x\n");
        }
        let folds = indent_folds(&deep, 4);
        assert!(!folds.is_empty());
        // Sibling runs never fold; [0,4,4,2] folds only line 0 through line 3.
        let text = "a\n    b\n    c\nd\n";
        let f = indent_folds(text, 4);
        assert_eq!(f, vec![FoldRange { start_line: 0, end_line: 2, kind: FoldKind::Indent }]);
        let text = "a\n    b\n    c\nd\n    e\n    f\n";
        let f = indent_folds(text, 4);
        assert_eq!(
            f,
            vec![
                FoldRange { start_line: 0, end_line: 2, kind: FoldKind::Indent },
                FoldRange { start_line: 3, end_line: 5, kind: FoldKind::Indent },
            ]
        );
    }
}
