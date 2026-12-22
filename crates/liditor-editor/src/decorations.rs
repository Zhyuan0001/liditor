//! Span decorations drawn inside the code editor: diagnostics, multi-cursor counts, the Vim
//! block cursor and same-word highlights.
//!
//! 中文模块导读（编辑器内部 Span 装饰层）：
//! - 产出统一的 `rune::Span`（字节区间 + 文字颜色/背景色/下划线属性），由 UI 层传给 `CodeEditor` 绘制。
//! - 涵盖：LSP 诊断波浪线、Vim 块状光标反色、光标下相同词高亮、缩进参考竖线、彩虹括号配对着色（跳过字符串/注释里的括号！）以及光标括号匹配查找。

use liditor_core::text::{line_starts, pos_byte, word_range_at};
use rune::{Color, Span};

/// A diagnostic reduced to what a squiggle needs (0-based lines, UTF-16 columns).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// 精简后的诊断标记（行、UTF-16 起止列、严重度 1 错误/2 警告/3 信息/4 提示），与 LSP 原始 JSON 解耦方便测试。
pub struct DiagMark {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    /// 1 error, 2 warning, 3 information, 4 hint.
    pub severity: u8,
}

/// Underline every diagnostic, clipped to one character when its range is empty. Multi-line
/// diagnostics underline their first line only (the span underline is a single-line decoration).
/// 把诊断列表转成红色/黄色/蓝色下划线 `Span`。
/// 边界处理：多行诊断只画第一行下划线（单行 Span 装饰限制）；若诊断起止位置相同（空区间），自动扩展到该行下一个完整字符保证用户能看见波浪线。
pub fn diagnostic_spans(text: &str, marks: &[DiagMark], error: Color, warning: Color, info: Color) -> Vec<Span> {
    if marks.is_empty() {
        return Vec::new();
    }
    let starts = line_starts(text);
    let mut out = Vec::with_capacity(marks.len());
    for d in marks {
        // LSP 返回的是 UTF-16 列号，必须先通过 `text::pos_byte` 换算成 UTF-8 字节偏移才能切片绘制。
        let start = pos_byte(text, &starts, d.line, d.col);
        let line_end = starts.get(d.line as usize + 1).copied().unwrap_or(text.len());
        let mut end = pos_byte(text, &starts, d.end_line.min(d.line + 1), if d.end_line == d.line { d.end_col } else { u32::MAX });
        end = end.min(line_end);
        if end <= start {
            end = text[start..line_end].chars().next().map(|c| start + c.len_utf8()).unwrap_or(start);
        }
        if end <= start {
            continue;
        }
        let color = match d.severity {
            1 => error,
            2 => warning,
            _ => info,
        };
        out.push(Span::new(start, end).underline(color));
    }
    out
}

/// The Vim normal-mode block cursor: a one-character box in the editor's text colour. Returns
/// `None` when the caret sits on a newline or at the end of the text.
/// Vim 普通模式的块状光标：取光标下那一个字符画反色块（背景用文字色、前景用背景色）。
/// 细节：若光标停在新行符 `\n` 或文件末尾，块光标落在前一个可见字符上（与真实 Vim 行为一致），空文件返回 `None`。
pub fn vim_cursor_span(text: &str, caret: usize, fg: Color, bg: Color) -> Option<Span> {
    let caret = caret.min(text.len());
    let mut start = caret;
    if text[start..].chars().next().is_none_or(|c| c == '\n') {
        if start == 0 {
            return None;
        }
        start -= text[..start].chars().next_back().map(|c| c.len_utf8()).unwrap_or(0);
    }
    let c = text[start..].chars().next()?;
    if c == '\n' {
        return None;
    }
    Some(Span::new(start, start + c.len_utf8()).bg(fg, 0.0).color(bg))
}

/// Case-sensitive highlights of every occurrence of the identifier under the caret, including the
/// one at the caret. Words shorter than two characters are skipped. `limit` caps the spans.
/// 「相同词高亮」：取光标下单词（短于 2 字节如单字符忽略）在全文做全词边界匹配，命中处画浅色背景高亮，上限 `limit` 个。
pub fn word_highlight_spans(text: &str, caret: usize, bg: Color, limit: usize) -> Vec<Span> {
    let Some((ws, we)) = word_range_at(text, caret.min(text.len())) else { return Vec::new() };
    if we - ws < 2 {
        return Vec::new();
    }
    let needle = &text[ws..we];
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(off) = text[from..].find(needle) {
        let s = from + off;
        let e = s + needle.len();
        if crate::ops::is_word_boundary_at(text, s, e) {
            out.push(Span::new(s, e).bg(bg, 0.0));
            if out.len() >= limit {
                break;
            }
        }
        from = e.max(s + 1);
    }
    out
}

/// One background span per indentation guide stop on every line: the whitespace character that
/// sits at column `tab_width`, `2 * tab_width`, … inside the line's leading indentation. Drawn
/// with a low-opacity background it reads as a vertical guide column. At most `max_lines` lines
/// and 40 000 spans are produced.
/// 缩进参考竖线：在每行前导空白中、列号达到 `tab_width` 整数倍的那个空格字符上画一条窄背景色竖线（不改字符内容）。
/// 设 `max_lines` 与 40000 个 Span 双重上限，防止超大文件生成海量装饰拖慢渲染。
pub fn indent_guide_spans(text: &str, tab_width: usize, color: Color, max_lines: usize) -> Vec<Span> {
    let tw = tab_width.max(1);
    let mut out = Vec::new();
    let mut line_start = 0usize;
    for (n, line) in text.split('\n').enumerate() {
        if n >= max_lines || out.len() >= 40_000 {
            break;
        }
        let mut col = 0usize;
        for (i, ch) in line.char_indices() {
            match ch {
                ' ' => {
                    if col > 0 && col % tw == 0 {
                        out.push(Span::new(line_start + i, line_start + i + 1).bg(color, 0.0));
                    }
                    col += 1;
                }
                '\t' => {
                    let width = tw - col % tw;
                    if col > 0 && col % tw == 0 {
                        out.push(Span::new(line_start + i, line_start + i + 1).bg(color, 0.0));
                    }
                    col += width;
                }
                _ => break,
            }
        }
        line_start += line.len() + 1;
    }
    out
}

/// Byte length of the prefix Rune's built-in highlighter colours: everything for short text,
/// or up to the last line end inside the first 128 KiB.
fn syntax_covered_len(text: &str) -> usize {
    const MAX_SOURCE: usize = 128 * 1024;
    if text.len() <= MAX_SOURCE {
        return text.len();
    }
    text.as_bytes()[..MAX_SOURCE].iter().rposition(|&b| b == b'\n').unwrap_or(0)
}

/// Colour brackets by nesting depth, cycling through `colors` (3 entries). Every matched pair's
/// two brackets receive the depth colour of the pair; unmatched brackets are left alone. Brackets
/// inside strings, comments and regex literals — as tokenised by Rune's lexer for `lang` — are
/// skipped so rainbow brackets never break out of a string or comment colour. Only the prefix
/// the syntax highlighter covers (128 KiB, cut at a line end) is scanned.
/// 彩虹括号（按嵌套深度循环着色）算法。
/// 两大防错设计：① 先用 Rune 的词法高亮器 `rune_kit::syntax::highlight` 找出所有字符串、注释、正则字面量的字节区间，扫描时跳过它们（所以字符串 `"({"` 里的括号不会乱配色！）；② 用栈匹配 `(`/`[`/`{` 与闭合括号，配对成功时按当前栈深度 `depth % 3` 取颜色同时给左右两个括号上色。
/// 性能保护：只扫描前 128 KiB（`syntax_covered_len` 截到最后一个完整行尾）且最多着 `max_pairs` 对，兼顾大文件性能。
pub fn bracket_color_spans(text: &str, colors: [Color; 3], max_pairs: usize, lang: Option<&str>) -> Vec<Span> {
    let covered = syntax_covered_len(text);
    let scan = &text[..covered];
    let protected: Vec<(usize, usize)> = rune_kit::syntax::highlight(lang, scan)
        .iter()
        .filter_map(|(r, paint)| match paint {
            rune_kit::syntax::Paint::Kind(
                rune_kit::syntax::Syntax::String | rune_kit::syntax::Syntax::Comment | rune_kit::syntax::Syntax::Regex,
            ) => Some((r.start, r.end)),
            _ => None,
        })
        .collect();
    let mut next_protected = 0usize;
    let bytes = scan.as_bytes();
    let mut stack: Vec<(u8, usize)> = Vec::new();
    let mut out = Vec::new();
    let mut pairs = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        while next_protected < protected.len() && protected[next_protected].1 <= i {
            next_protected += 1;
        }
        // 单调递增游标 `next_protected` 扫描受保护区间（字符串/注释）：若当前字节落在保护区内，直接 `i = end` 跳到保护区末尾继续扫，复杂度保持 O(N)。
        if let Some(&(start, end)) = protected.get(next_protected)
            && start <= i
            && i < end
        {
            i = end;
            next_protected += 1;
            continue;
        }
        let b = bytes[i];
        i += 1;
        let open = match b {
            b'(' => Some(b')'),
            b'[' => Some(b']'),
            b'{' => Some(b'}'),
            _ => None,
        };
        if let Some(close) = open {
            stack.push((close, i - 1));
            continue;
        }
        if matches!(b, b')' | b']' | b'}') {
            // 遇到右括号时从栈顶往下找匹配的左括号类型（允许处理交叉嵌套容错）：找到则截断栈到该位置，未闭合的内层括号放弃配对。
            if let Some(pos) = stack.iter().rposition(|(c, _)| *c == b) {
                let (_, at) = stack[pos];
                stack.truncate(pos);
                let depth = stack.len();
                let color = colors[depth % colors.len()];
                out.push(Span::new(at, at + 1).color(color));
                out.push(Span::new(i - 1, i).color(color));
                pairs += 1;
                if pairs >= max_pairs {
                    break;
                }
            }
        }
    }
    out
}

/// Byte offset of the bracket matching the one at (or immediately before) the caret.
/// 「括号配对高亮 / 跳转到配对括号」查找：先看光标处字符是不是括号，不是再看光标前一个字符（因为光标通常在括号右边）。
/// 算法：开括号向后扫、闭括号反向扫，维护 `depth` 计数（遇同类开括号 +1、闭括号 -1），当 `depth` 回到 0 时即为配对位置。
pub fn matching_bracket(text: &str, caret: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let at = caret.min(text.len());
    let (pos, b) = if at < bytes.len() && matches!(bytes[at], b'(' | b')' | b'[' | b']' | b'{' | b'}') {
        (at, bytes[at])
    } else if at > 0 && matches!(bytes[at - 1], b'(' | b')' | b'[' | b']' | b'{' | b'}') {
        (at - 1, bytes[at - 1])
    } else {
        return None;
    };
    let (open, close, forward) = match b {
        b'(' => (b'(', b')', true),
        b')' => (b'(', b')', false),
        b'[' => (b'[', b']', true),
        b']' => (b'[', b']', false),
        b'{' => (b'{', b'}', true),
        b'}' => (b'{', b'}', false),
        _ => return None,
    };
    let mut depth = 0usize;
    if forward {
        for (i, c) in bytes.iter().enumerate().skip(pos) {
            if *c == open {
                depth += 1;
            } else if *c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    } else {
        for i in (0..=pos).rev() {
            if bytes[i] == close {
                depth += 1;
            } else if bytes[i] == open {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Color, oklch};

    fn c(l: f32) -> Color {
        oklch(l, 0.1, 25.0)
    }

    #[test]
    fn diagnostics_cover_ranges() {
        let text = "let bad = 1;\nnext";
        let marks = vec![
            DiagMark { line: 0, col: 4, end_line: 0, end_col: 7, severity: 1 },
            DiagMark { line: 1, col: 0, end_line: 1, end_col: 0, severity: 2 },
            DiagMark { line: 9, col: 0, end_line: 9, end_col: 0, severity: 3 },
        ];
        let spans = diagnostic_spans(text, &marks, c(0.5), c(0.7), c(0.8));
        assert_eq!(spans.len(), 2);
        assert_eq!((spans[0].start, spans[0].end), (4, 7));
        assert_eq!((spans[1].start, spans[1].end), (13, 14));
    }

    #[test]
    fn word_highlights_whole_word_matches() {
        let text = "cat catalog cat scatter";
        let spans = word_highlight_spans(text, 0, c(0.5), 100);
        let ranges: Vec<_> = spans.iter().map(|s| (s.start as usize)..(s.end as usize)).collect();
        assert_eq!(ranges, vec![0..3, 12..15]);
    }

    #[test]
    fn indent_guides_cover_stops() {
        let text = "fn a() {\n    x\n        y\n\tz\n}";
        let spans = indent_guide_spans(text, 4, c(0.6), 100);
        // Only the 8-space line has a whitespace character starting at a guide stop (column 4).
        let ranges: Vec<(usize, usize)> = spans.iter().map(|s| (s.start as usize, s.end as usize)).collect();
        assert_eq!(ranges, vec![(19, 20)]);
        // A 12-space line gets guides at columns 4 and 8.
        let twelve = indent_guide_spans("            z", 4, c(0.6), 10);
        let ranges: Vec<(usize, usize)> = twelve.iter().map(|s| (s.start as usize, s.end as usize)).collect();
        assert_eq!(ranges, vec![(4, 5), (8, 9)]);
    }

    #[test]
    fn rune_token_kinds_use_consistent_roles() {
        use rune_kit::syntax::{Paint, Syntax};
        let kind_at = |lang: &str, src: &str, at: usize| {
            rune_kit::syntax::highlight(Some(lang), src)
                .iter()
                .find_map(|(r, p)| match p {
                    Paint::Kind(k) if r.contains(&at) => Some(*k),
                    _ => None,
                })
                .unwrap()
        };
        let rust = "fn f() {\n    let ok = true;\n    let c = MAX;\n    let m = std::mem::size_of::<u8>();\n}\n";
        assert_eq!(kind_at("rust", rust, rust.find("true").unwrap()), Syntax::Keyword);
        assert_eq!(kind_at("rust", rust, rust.find("MAX").unwrap()), Syntax::Attribute);
        assert_eq!(kind_at("rust", rust, rust.find("std").unwrap()), Syntax::Type);
        let py = "x = True\n";
        assert_eq!(kind_at("python", py, py.find("True").unwrap()), Syntax::Keyword);
        let js = "let r = /a(b)/; const b = null; const s = \"a\\nb\";";
        assert_eq!(kind_at("javascript", js, js.find("/a(b)/").unwrap()), Syntax::Regex);
        assert_eq!(kind_at("javascript", js, js.find("null").unwrap()), Syntax::Attribute);
        // String escapes stay in the string colour instead of turning into numbers.
        let esc = js.find("\\n").unwrap();
        assert_eq!(kind_at("javascript", js, esc), Syntax::String);
    }

    #[test]
    fn bracket_colours_cycle_by_depth() {
        let text = "f(a, [b])";
        let cols = [c(0.4), c(0.6), c(0.8)];
        let spans = bracket_color_spans(text, cols, 100, None);
        assert_eq!(spans.len(), 4);
        assert_eq!((spans[0].start, spans[0].end), (5, 6));
        assert_eq!(spans[0].color, Some(cols[1]));
        assert_eq!(spans[1].color, Some(cols[1]));
        assert_eq!(spans[2].color, Some(cols[0]));
        assert_eq!(spans[3].color, Some(cols[0]));
        assert!(bracket_color_spans("(((", cols, 100, None).is_empty());
    }

    #[test]
    fn brackets_inside_strings_comments_and_regexes_are_skipped() {
        let cols = [c(0.4), c(0.6), c(0.8)];
        let text = "fn f() {\n    let s = \"call(g(x)) [y]\"; // comment (h(i))\n    /* block [j(k)] */ let v = [a(b)];\n    let r = r\"raw(p(q))\";\n}\n";
        let spans = bracket_color_spans(text, cols, 100, Some("rust"));
        let colored: Vec<usize> = spans.iter().map(|s| s.start as usize).collect();
        for needle in ["\"call(g(x)) [y]\"", "// comment (h(i))", "/* block [j(k)] */", "r\"raw(p(q))\"", "/* block [j(k)] */"] {
            let start = text.find(needle).unwrap();
            assert!(
                colored.iter().all(|&at| at < start || at >= start + needle.len()),
                "bracket inside {needle:?} was coloured: {colored:?}"
            );
        }
        // Real brackets still pair: f(), the body braces, [a(b)] and (b).
        assert_eq!(spans.len(), 2 * 4);
        let v = text.find("[a(b)]").unwrap();
        for off in [0, 2, 4, 5] {
            assert!(colored.contains(&(v + off)), "expected offset {off} in [a(b)] to be coloured");
        }
        assert!(colored.contains(&(text.find("fn f(").unwrap() + 4)));
        assert!(colored.contains(&text.find(") {").unwrap()));
        assert!(colored.contains(&(text.rfind("\n}").unwrap() + 1)));
    }

    #[test]
    fn brackets_in_other_languages_skip_strings_and_comments() {
        let cols = [c(0.4), c(0.6), c(0.8)];
        let py = "d = {'k': (1, 2)}  # note (ignored)\ns = \"tuple(a, b)\"\n";
        let spans = bracket_color_spans(py, cols, 100, Some("python"));
        let colored: Vec<usize> = spans.iter().map(|s| s.start as usize).collect();
        let comment = py.find("# note").unwrap();
        let string = py.find("\"tuple").unwrap();
        assert!(colored.iter().all(|&at| at < comment || at >= py.len()));
        assert!(colored.iter().all(|&at| at < string || at >= string + "\"tuple(a, b)\"".len()));
        assert!(colored.contains(&py.find('{').unwrap()));
        assert!(colored.contains(&py.find('(').unwrap()));

        let js = "const s = `tpl(${f(x)})`; // (ignored)\nconst re = /a(b)c/;";
        let spans = bracket_color_spans(js, cols, 100, Some("javascript"));
        let colored: Vec<usize> = spans.iter().map(|s| s.start as usize).collect();
        let call_open = js.find("f(").unwrap() + 1;
        let call_close = js.find("x)").unwrap() + 1;
        assert!(colored.contains(&call_open), "code inside ${{...}} keeps its brackets: {colored:?}");
        assert!(colored.contains(&call_close));
        for needle in ["// (ignored)", "/a(b)c/"] {
            let start = js.find(needle).unwrap();
            assert!(
                colored.iter().all(|&at| at < start || at >= start + needle.len()),
                "bracket inside {needle:?} was coloured: {colored:?}"
            );
        }
    }

    #[test]
    fn matching_bracket_both_directions() {
        let text = "a(b[c]d)e";
        assert_eq!(matching_bracket(text, 1), Some(7));
        assert_eq!(matching_bracket(text, 8), Some(1));
        assert_eq!(matching_bracket(text, 3), Some(5));
        assert_eq!(matching_bracket(text, 4), Some(5));
        assert_eq!(matching_bracket(text, 6), Some(3));
        assert_eq!(matching_bracket("abc", 1), None);
    }

    #[test]
    fn vim_cursor_on_char() {
        let span = vim_cursor_span("abc\ndef", 1, Color::WHITE, Color::BLACK).unwrap();
        assert_eq!((span.start, span.end), (1, 2));
        // At the end of a line the block sits on the last character, as in Vim normal mode.
        let end = vim_cursor_span("abc", 3, Color::WHITE, Color::BLACK).unwrap();
        assert_eq!((end.start, end.end), (2, 3));
        let nl = vim_cursor_span("a\nb", 1, Color::WHITE, Color::BLACK).unwrap();
        assert_eq!((nl.start, nl.end), (0, 1));
        assert!(vim_cursor_span("\n", 0, Color::WHITE, Color::BLACK).is_none());
    }
}
