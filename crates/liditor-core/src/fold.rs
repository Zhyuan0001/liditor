//! Code folding: fold-range sources (indentation, Markdown headings, region markers and language
//! servers), merging and the collapsed-header state.
//!
//! A [`FoldRange`] names a header line and the last line hidden with it (both 0-based, inclusive).
//! Folding a range hides lines `start_line + 1 ..= end_line`; the header line stays visible.
//!
//! 中文模块导读（代码折叠系统）：
//! - 折叠范围统一用闭区间 `(start_line, end_line)` 表示：`start_line` 是露在外面的标题行（不隐藏），实际隐藏的是 `start_line + 1 ..= end_line`。
//! - 多来源融合：优先用 LSP 语言服务器给出的精确 `foldingRange`，再叠加本地启发式（Markdown 标题折叠 或 缩进折叠）以及 `#region` 手动标记折叠，最后 `merge_folds` 排序去重。
//! - 折叠状态（哪些标题当前被收起）记录在 `FoldState` 的 `HashSet<u32>` 里，渲染或光标移动时通过 `hidden_ranges` 算出要隐藏的字节区间。

use std::collections::HashSet;
use std::ops::Range;

use crate::text::line_starts;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// 折叠来源类型：缩进启发式、Markdown 标题、`#region` 标记、LSP 语言服务器或手动折叠。
pub enum FoldKind {
    Indent,
    Markdown,
    Region,
    Lsp,
    Manual,
}

/// Inclusive 0-based line range: `start_line` is the header, `end_line` the last hidden line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// 一个可折叠代码块的范围。不变量：`end_line > start_line`（空折叠无意义，`FoldRange::new` 直接拒绝）。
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
/// 缩进折叠算法（单遍扫描 + 栈，O(N) 复杂度）：不依赖语法解析器，靠缩进宽度推断代码块，适用 Python/YAML 等几乎所有语言。
/// 栈里存 `(基准缩进宽度, 标题行号)`。遇到非空行时，只要当前行缩进 ≤ 栈顶标题的缩进，就弹栈闭合那个块，块的结束行记为**上一个非空行** `prev_nonblank`（这样块尾的空行不会被包进折叠，展开后格式干净）。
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
        // 弹栈循环：一次可能连续闭合多层嵌套块（例如 dedent 直接回到函数体外，则函数内所有层级的块同时闭合）。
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
        // 当前非空行入栈成为候选父块标题，稍后若紧跟更深缩进的行则折叠生效（`FoldRange::new` 过滤掉单行空块）。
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

/// 识别 Markdown ATX 标题（`#` 到 `######`）：缩进不能超过 3 空格（4 空格是代码块），`#` 后必须是空格/Tab 或行尾。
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
/// Markdown 标题折叠：先跳过围栏代码块（三连反引号或 ~~~ 波浪线围栏包住的区域，里面的 `#` 不是标题！），收集所有标题行。
/// 每个标题折叠到「下一个同级或更高级标题的前一行」为止（没有下一个则到文件末尾），并回退掉尾部空行。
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
        // 当前处于代码围栏内部，整行跳过不做标题解析——这是 Markdown 折叠最容易写错的坑。
        if fence.is_some() {
            continue;
        }
        if let Some(level) = heading_level(line) {
            headings.push((i, level));
        }
    }
    let mut out = Vec::new();
    for (k, &(start, level)) in headings.iter().enumerate() {
        let mut end = headings.iter().skip(k + 1).find(|&&( _, l)| l <= level).map(|&(i, _)| i - 1).unwrap_or(lines.len().saturating_sub(1));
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
/// 识别 `#region` / `// region` / `#pragma region` / `<!-- #region -->` 等区域起止标记：循环剥掉行首注释符前缀后判断 `region`/`endregion`。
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
/// 基于标记的嵌套折叠：用栈匹配 `region`（入栈行号）与 `endregion`（弹栈配对成区间），天然支持嵌套配对。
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
/// 合并多来源折叠结果：剔除无效区间，按 `start_line` 升序、`end_line` 降序（外层大块排在小块前）排序，再去除完全重复的区间。
pub fn merge_folds(mut ranges: Vec<FoldRange>) -> Vec<FoldRange> {
    ranges.retain(|r| r.end_line > r.start_line);
    ranges.sort_by(|a, b| a.start_line.cmp(&b.start_line).then(b.end_line.cmp(&a.end_line)));
    ranges.dedup_by(|a, b| a.start_line == b.start_line && a.end_line == b.end_line);
    ranges
}

/// All folding sources for a buffer: language-server ranges (when available) plus Markdown
/// headings or indentation/region heuristics.
/// 给编辑器的一揽子折叠计算入口：LSP 折叠 +（Markdown 标题 或 缩进折叠）+ region 标记折叠，统一合并输出。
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
/// 算出折叠某个区间时需要从可视区域隐藏的字节范围：从标题行下一行的行首，一直到最后被隐藏行的换行符末尾（标题行本身保留可见）。
pub fn hidden_byte_range(text: &str, range: &FoldRange) -> Option<Range<usize>> {
    let starts = line_starts(text);
    let from = *starts.get(range.start_line as usize + 1)?;
    let to = starts.get(range.end_line as usize + 1).copied().unwrap_or(text.len());
    if to > from { Some(from..to) } else { None }
}

/// Which fold headers are currently collapsed on a buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// 折叠状态管理器：内部只存当前处于「收起」状态的标题行号集合（`HashSet<u32>`）。
pub struct FoldState {
    collapsed: HashSet<u32>,
}

impl FoldState {
    pub fn new() -> FoldState {
        FoldState::default()
    }

    /// 切换某一标题行的折叠/展开状态：已在集合里就移除（展开），否则加入（收起）。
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
    /// 编辑文本后调用：清理掉已经不再对应任何折叠区间的孤儿标题行号，防止状态残留越界。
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
    /// 「折叠到第 N 级」（如 VS Code 的 Fold Level 1/2）实现：先把所有区间按起点升序、终点降序排好，再用栈追踪当前行的祖先嵌套层级。
    /// `depth = stack.len() + 1` 就是当前块所在层级，只收起 `depth <= level` 的块（更深层的块在外层收起时本来就不可见，无需单独标记）。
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
    /// 计算当前所有收起折叠对应的字节隐藏区间列表；注意跳过嵌套在被收起父块内部的子折叠，避免生成重叠区间给渲染器带来麻烦。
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
