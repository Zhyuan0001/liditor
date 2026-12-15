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
