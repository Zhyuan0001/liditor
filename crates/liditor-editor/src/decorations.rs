//! Span decorations drawn inside the code editor: diagnostics, multi-cursor counts, the Vim
//! block cursor and same-word highlights.

use liditor_core::text::{line_starts, pos_byte, word_range_at};
use rune::{Color, Span};

/// A diagnostic reduced to what a squiggle needs (0-based lines, UTF-16 columns).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
pub fn diagnostic_spans(text: &str, marks: &[DiagMark], error: Color, warning: Color, info: Color) -> Vec<Span> {
    if marks.is_empty() {
        return Vec::new();
    }
    let starts = line_starts(text);
    let mut out = Vec::with_capacity(marks.len());
    for d in marks {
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

/// Colour brackets by nesting depth, cycling through `colors` (3 entries). Every matched pair's
/// two brackets receive the depth colour of the pair; unmatched brackets are left alone. A
/// deliberately simple scanner: brackets inside strings or comments are coloured as well.
pub fn bracket_color_spans(text: &str, colors: [Color; 3], max_pairs: usize) -> Vec<Span> {
    let mut stack: Vec<(u8, usize)> = Vec::new();
    let mut out = Vec::new();
    let mut pairs = 0usize;
    for (i, b) in text.bytes().enumerate() {
        let open = match b {
            b'(' => Some(b')'),
            b'[' => Some(b']'),
            b'{' => Some(b'}'),
            _ => None,
        };
        if let Some(close) = open {
            stack.push((close, i));
            continue;
        }
        if matches!(b, b')' | b']' | b'}') {
            if let Some(pos) = stack.iter().rposition(|(c, _)| *c == b) {
                let (_, at) = stack[pos];
                stack.truncate(pos);
                let depth = stack.len();
                let color = colors[depth % colors.len()];
                out.push(Span::new(at, at + 1).color(color));
                out.push(Span::new(i, i + 1).color(color));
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
    fn bracket_colours_cycle_by_depth() {
        let text = "f(a, [b])";
        let cols = [c(0.4), c(0.6), c(0.8)];
        let spans = bracket_color_spans(text, cols, 100);
        assert_eq!(spans.len(), 4);
        assert_eq!((spans[0].start, spans[0].end), (5, 6));
        assert_eq!(spans[0].color, Some(cols[1]));
        assert_eq!(spans[1].color, Some(cols[1]));
        assert_eq!(spans[2].color, Some(cols[0]));
        assert_eq!(spans[3].color, Some(cols[0]));
        assert!(bracket_color_spans("(((", cols, 100).is_empty());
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
