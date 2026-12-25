//! Syntax-aware minimap rows: samples buffer lines to the number of rows the minimap can draw and
//! turns each sampled line into its visible code shape (character columns and syntax paint).
//!
//! 中文模块导读（小地图采样器）：把整篇文本按高度采样成最多 `max_rows` 行，每行计算缩进、
//! 可见字符数和按语法 token 合并好的列区间；`liditor-app` 的 `minimap` 视图再把区间画成
//! 按主题着色的小条（`Code` 模式）或单根横条（`Bars` 模式）。纯函数、无 UI 依赖，方便单测。

use rune_kit::syntax::{self, Paint};

/// Widest line (in characters) considered for a minimap row; longer lines are clipped.
pub const MAX_COLS: usize = 120;

/// One coloured (or plain) run of non-whitespace characters inside a minimap row, in 0-based
/// character columns. `paint = None` means unhighlighted text.
#[derive(Clone, Debug, PartialEq)]
pub struct MinimapSegment {
    pub start: usize,
    pub end: usize,
    pub paint: Option<Paint>,
}

/// One sampled line of the minimap.
#[derive(Clone, Debug, PartialEq)]
pub struct MinimapRow {
    /// 0-based line index in the buffer.
    pub line: usize,
    /// Number of characters in the line (clipped to [`MAX_COLS`]).
    pub len: usize,
    /// Leading whitespace columns (tabs count as 4), capped.
    pub indent: usize,
    /// Non-whitespace runs in source order.
    pub segments: Vec<MinimapSegment>,
}

/// Sample `text` into at most `max_rows` minimap rows. `lang` selects the syntax highlighter;
/// with `None` or an unknown language, lines still produce plain segments for their shape.
pub fn rows(text: &str, lang: Option<&str>, max_rows: usize) -> Vec<MinimapRow> {
    if max_rows == 0 || text.is_empty() {
        return Vec::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let total = lines.len();
    let take = max_rows.min(total);
    let step = total as f32 / take as f32;
    let starts = liditor_core::text::line_starts(text);
    let highlights = syntax::highlight(lang, text);
    let mut out = Vec::with_capacity(take);
    let mut hi = 0usize;
    for j in 0..take {
        let li = ((j as f32 * step) as usize).min(total - 1);
        let line = lines[li].trim_end_matches('\r');
        let line_start = starts.get(li).copied().unwrap_or(0);
        while hi < highlights.len() && highlights[hi].0.end <= line_start {
            hi += 1;
        }
        let mut len = 0usize;
        let mut indent = 0usize;
        let mut seen_non_ws = false;
        let mut segments: Vec<MinimapSegment> = Vec::new();
        let mut cur: Option<MinimapSegment> = None;
        for (off, ch) in line.char_indices() {
            if len >= MAX_COLS {
                break;
            }
            let col = len;
            len += 1;
            if ch == ' ' || ch == '\t' {
                if !seen_non_ws {
                    indent += if ch == '\t' { 4 } else { 1 };
                }
                if let Some(seg) = cur.take() {
                    segments.push(seg);
                }
                continue;
            }
            seen_non_ws = true;
            let byte = line_start + off;
            let byte_end = byte + ch.len_utf8();
            while hi < highlights.len() && highlights[hi].0.end <= byte {
                hi += 1;
            }
            let paint = highlights.get(hi).and_then(|(r, p)| (r.start < byte_end && r.end > byte).then_some(*p));
            let extend = cur.as_ref().is_some_and(|s| s.paint == paint);
            if extend {
                if let Some(seg) = cur.as_mut() {
                    seg.end = col + 1;
                }
            } else {
                if let Some(seg) = cur.take() {
                    segments.push(seg);
                }
                cur = Some(MinimapSegment { start: col, end: col + 1, paint });
            }
        }
        if let Some(seg) = cur.take() {
            segments.push(seg);
        }
        out.push(MinimapRow { line: li, len, indent: indent.min(80), segments });
    }
    out
}

/// One line of the minimap hover preview: 0-based buffer line, the text shown in the card
/// (clipped to `max_chars` characters, trailing whitespace and CR removed) and syntax highlights
/// with byte ranges relative to `text`.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewLine {
    pub line: usize,
    pub text: String,
    pub highlights: Vec<(std::ops::Range<usize>, Paint)>,
}

/// Build the context window for the minimap hover preview around `focus` (0-based): up to
/// `context` lines before and after. Highlights are taken from the whole buffer so multi-line
/// comments and strings keep their paint on every previewed line.
pub fn preview_lines(text: &str, focus: usize, lang: Option<&str>, context: usize, max_chars: usize) -> Vec<PreviewLine> {
    let total = text.lines().count().max(1);
    let focus = focus.min(total - 1);
    let start = focus.saturating_sub(context);
    let end = (focus + context + 1).min(total);
    let starts = liditor_core::text::line_starts(text);
    let highlights = syntax::highlight(lang, text);
    let mut out = Vec::with_capacity(end - start);
    for li in start..end {
        let line_start = starts.get(li).copied().unwrap_or(text.len()).min(text.len());
        let raw_end = starts.get(li + 1).map_or(text.len(), |&s| s.saturating_sub(1)).max(line_start).min(text.len());
        let raw = text[line_start..raw_end].trim_end_matches('\r').trim_end();
        let cut = if max_chars == usize::MAX { raw.len() } else { raw.char_indices().nth(max_chars).map_or(raw.len(), |(i, _)| i) };
        let shown = &raw[..cut];
        let shown_end = line_start + shown.len();
        let mut local = Vec::new();
        let mut hi = highlights.partition_point(|(r, _)| r.end <= line_start);
        while hi < highlights.len() && highlights[hi].0.start < shown_end {
            let (r, p) = &highlights[hi];
            let a = r.start.max(line_start);
            let b = r.end.min(shown_end);
            if a < b {
                local.push((a - line_start..b - line_start, *p));
            }
            hi += 1;
        }
        out.push(PreviewLine { line: li, text: shown.to_string(), highlights: local });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune_kit::syntax::Syntax;

    #[test]
    fn rows_keep_code_shape_indent_and_syntax_paint() {
        let text = "fn main() {\n    let value = 42;\n}\n";
        let out = rows(text, Some("rust"), 10);
        assert_eq!(out.len(), 3);
        assert_eq!((out[0].line, out[0].indent, out[0].len), (0, 0, 11));
        assert!(out[0].segments.iter().any(|s| matches!(s.paint, Some(Paint::Kind(Syntax::Keyword)))), "keyword painted: {:?}", out[0].segments);
        assert_eq!((out[1].line, out[1].indent), (1, 4));
        assert!(out[1].segments.iter().all(|s| s.start >= 4), "leading indent is not a segment");
        assert!(out[1].segments.iter().any(|s| matches!(s.paint, Some(Paint::Kind(Syntax::Number)))), "number painted: {:?}", out[1].segments);
        assert_eq!(out[2].len, 1);
    }

    #[test]
    fn rows_merge_plain_runs_and_handle_wide_characters() {
        let out = rows("你好 world", None, 5);
        assert_eq!(out.len(), 1);
        // 你(0) 好(1) space(2) world(3..8) — two segments, columns count characters not bytes.
        assert_eq!(out[0].len, 8);
        assert_eq!(out[0].segments.len(), 2);
        assert_eq!((out[0].segments[0].start, out[0].segments[0].end), (0, 2));
        assert_eq!((out[0].segments[1].start, out[0].segments[1].end), (3, 8));
        assert!(out[0].segments.iter().all(|s| s.paint.is_none()));
    }

    #[test]
    fn rows_sample_large_buffers_to_the_height_budget() {
        let text: String = (0..500).map(|i| format!("line {i}\n")).collect();
        let out = rows(&text, Some("rust"), 40);
        assert_eq!(out.len(), 40);
        assert_eq!(out[0].line, 0);
        assert!(out.windows(2).all(|w| w[0].line < w[1].line));
        assert!(out.last().unwrap().line < 500);
        assert!(rows("", Some("rust"), 10).is_empty());
        assert!(rows("x", Some("rust"), 0).is_empty());
    }

    #[test]
    fn rows_clip_very_long_lines_and_cap_count() {
        let long = "a".repeat(300);
        let out = rows(&long, None, 5);
        assert_eq!(out[0].len, MAX_COLS);
        assert_eq!(out[0].segments.last().unwrap().end, MAX_COLS);
    }

    #[test]
    fn preview_lines_windows_and_syntax_paints_the_focus_line() {
        let text = "fn main() {\n    let value = 42;\n    // note\n}\n";
        let lines = preview_lines(text, 1, Some("rust"), 1, 80);
        assert_eq!(lines.iter().map(|l| l.line).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(lines[1].text, "    let value = 42;");
        assert!(lines[1].highlights.iter().any(|(_, p)| matches!(p, Paint::Kind(Syntax::Keyword))), "keyword painted");
        assert!(lines[1].highlights.iter().any(|(_, p)| matches!(p, Paint::Kind(Syntax::Number))), "number painted");
        assert!(lines[2].highlights.iter().any(|(_, p)| matches!(p, Paint::Kind(Syntax::Comment))), "comment painted");
        for (range, _) in &lines[1].highlights {
            assert!(range.start < range.end && range.end <= lines[1].text.len());
            assert!(lines[1].text.is_char_boundary(range.start) && lines[1].text.is_char_boundary(range.end));
        }
    }

    #[test]
    fn preview_lines_keep_multiline_comment_paint() {
        let text = "/* start\n   still comment\n*/\nfn f() {}\n";
        let lines = preview_lines(text, 1, Some("rust"), 0, 80);
        assert_eq!(lines.len(), 1);
        let line = &lines[0];
        assert_eq!(line.text, "   still comment");
        assert!(line.highlights.iter().any(|(_, p)| matches!(p, Paint::Kind(Syntax::Comment))), "multiline comment keeps paint: {:?}", line.highlights);
    }

    #[test]
    fn preview_lines_clip_by_chars_and_strip_crlf() {
        let text = "one\r\n你好世界abc\n";
        let first = preview_lines(text, 0, None, 0, 2);
        assert_eq!(first[0].text, "on");
        let second = preview_lines(text, 1, None, 0, 2);
        assert_eq!(second[0].text, "你好");
        let empty = preview_lines("", 7, Some("rust"), 4, 80);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].line, 0);
        assert!(empty[0].text.is_empty());
    }
}
