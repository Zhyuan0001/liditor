//! Text positions, line indexing and small text helpers shared by the editor and the language
//! server.
//!
//! Buffers are UTF-8 with `\n` line endings. The editor works in byte offsets; the language
//! server counts lines and UTF-16 code units. Every conversion between the two lives here.

use std::ops::Range;

/// Line ending style of a file on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Eol {
    Lf,
    Crlf,
}

impl Eol {
    pub fn label(self) -> &'static str {
        match self {
            Eol::Lf => "LF",
            Eol::Crlf => "CRLF",
        }
    }

    /// The label used in the session file.
    pub fn as_str(self) -> &'static str {
        self.label()
    }

    pub fn from_label(s: &str) -> Eol {
        if s.eq_ignore_ascii_case("crlf") { Eol::Crlf } else { Eol::Lf }
    }

    pub fn next(self) -> Eol {
        match self {
            Eol::Lf => Eol::Crlf,
            Eol::Crlf => Eol::Lf,
        }
    }
}

/// Byte offsets at which each line starts. The vector always starts with `0`; a trailing newline
/// adds an empty final line, the way editors count lines.
pub fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

pub fn line_count(text: &str) -> usize {
    text.lines().count().max(1)
}

fn is_cjk_word(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x2A6DF
    )
}

/// `(characters, words)` for the status bar. CJK ideographs, kana and Hangul count as one word
/// each; other alphanumeric runs (including `_`) count as one word.
pub fn text_stats(text: &str) -> (usize, usize) {
    let mut words = 0usize;
    let mut in_word = false;
    let mut chars = 0usize;
    for c in text.chars() {
        chars += 1;
        if is_cjk_word(c) {
            words += 1;
            in_word = false;
        } else if c.is_alphanumeric() || c == '_' {
            if !in_word {
                words += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    (chars, words)
}

/// Byte offset for an LSP position (0-based line, UTF-16 column). A column past the end of the
/// line clamps to the line end; a line past the end clamps to the end of the text. A column that
/// splits a surrogate pair lands after the whole character.
pub fn pos_byte(text: &str, starts: &[usize], line: u32, col_utf16: u32) -> usize {
    let idx = line as usize;
    let Some(&start) = starts.get(idx) else { return text.len() };
    let end = starts.get(idx + 1).copied().unwrap_or(text.len());
    let slice = &text[start..end.min(text.len())];
    let mut units = 0u32;
    let mut off = 0usize;
    for (bi, ch) in slice.char_indices() {
        if units >= col_utf16 {
            return (start + bi).min(text.len());
        }
        units += ch.len_utf16() as u32;
        off = bi + ch.len_utf8();
    }
    (start + off).min(text.len())
}

/// LSP position (0-based line, UTF-16 column) for a byte offset.
pub fn byte_line_col(text: &str, byte: usize) -> (u32, u32) {
    let byte = clamp_char_boundary(text, byte);
    let mut line = 0u32;
    let mut start = 0usize;
    for (i, b) in text.bytes().enumerate() {
        if i >= byte {
            break;
        }
        if b == b'\n' {
            line += 1;
            start = i + 1;
        }
    }
    let col = text[start..byte].chars().map(|c| c.len_utf16() as u32).sum();
    (line, col)
}

/// Same as [`byte_line_col`] when the line index is already available.
pub fn byte_line_col_with_starts(text: &str, starts: &[usize], byte: usize) -> (u32, u32) {
    let byte = clamp_char_boundary(text, byte.min(text.len()));
    let line = starts.partition_point(|&s| s <= byte).saturating_sub(1);
    let start = starts.get(line).copied().unwrap_or(0);
    let col = text[start..byte].chars().map(|c| c.len_utf16() as u32).sum();
    (line as u32, col)
}

/// Start and end byte offsets of a line: `end` excludes the trailing newline.
pub fn line_bounds(text: &str, line: usize) -> (usize, usize) {
    let mut cur = 0usize;
    let mut start = 0usize;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            if cur == line {
                return (start, i);
            }
            cur += 1;
            start = i + 1;
        }
    }
    (start, text.len())
}

/// Start and end of a line including its trailing newline, if any.
pub fn line_bounds_with_newline(text: &str, line: usize) -> (usize, usize) {
    let (start, end) = line_bounds(text, line);
    let end = if end < text.len() && text.as_bytes()[end] == b'\n' { end + 1 } else { end };
    (start, end)
}

/// The text of a line without its newline.
pub fn line_text(text: &str, line: usize) -> &str {
    let (start, end) = line_bounds(text, line);
    &text[start..end.min(text.len())]
}

/// Number of lines (0-based `line` clamped to the last line).
pub fn line_of_byte(text: &str, byte: usize) -> usize {
    text[..clamp_char_boundary(text, byte.min(text.len()))].bytes().filter(|b| *b == b'\n').count()
}

/// 0-based character column of `byte` inside its line (used by the status bar).
pub fn char_col(text: &str, byte: usize) -> usize {
    let byte = clamp_char_boundary(text, byte.min(text.len()));
    let start = text[..byte].rfind('\n').map(|i| i + 1).unwrap_or(0);
    text[start..byte].chars().count()
}

/// Clamp `byte` to a UTF-8 character boundary of `text` (never past the end).
pub fn clamp_char_boundary(text: &str, byte: usize) -> usize {
    let mut b = byte.min(text.len());
    while b > 0 && !text.is_char_boundary(b) {
        b -= 1;
    }
    b
}

/// Move `n` characters forward (or backward when negative) from `pos`, clamping at the ends.
pub fn step_chars(text: &str, pos: usize, n: isize) -> usize {
    let mut p = clamp_char_boundary(text, pos.min(text.len()));
    if n >= 0 {
        for _ in 0..n {
            match text[p..].chars().next() {
                Some(c) => p += c.len_utf8(),
                None => break,
            }
        }
    } else {
        for _ in 0..(-n) {
            match text[..p].chars().next_back() {
                Some(c) => p -= c.len_utf8(),
                None => break,
            }
        }
    }
    p
}

/// The changed middle between two buffers as `(start, end, replacement)` in byte offsets of
/// `old`. Used to send minimal range `didChange` notifications.
pub fn text_diff(old: &str, new: &str) -> (usize, usize, String) {
    let mut prefix = 0usize;
    for (a, b) in old.bytes().zip(new.bytes()) {
        if a != b {
            break;
        }
        prefix += 1;
    }
    while prefix > 0 && (!old.is_char_boundary(prefix) || !new.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let mut suffix = 0usize;
    let max = (old.len() - prefix).min(new.len() - prefix);
    while suffix < max {
        let a = old.as_bytes()[old.len() - 1 - suffix];
        let b = new.as_bytes()[new.len() - 1 - suffix];
        if a != b {
            break;
        }
        suffix += 1;
    }
    while suffix > 0 && (!old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix)) {
        suffix -= 1;
    }
    let end = old.len() - suffix;
    (prefix, end, new[prefix..new.len() - suffix].to_string())
}

pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The identifier-like word under (or immediately before) a byte offset.
pub fn word_range_at(text: &str, at: usize) -> Option<(usize, usize)> {
    let mut start = clamp_char_boundary(text, at.min(text.len()));
    let mut end = start;
    while start > 0 {
        let c = text[..start].chars().next_back()?;
        if !is_word_char(c) {
            break;
        }
        start -= c.len_utf8();
    }
    while end < text.len() {
        let c = text[end..].chars().next()?;
        if !is_word_char(c) {
            break;
        }
        end += c.len_utf8();
    }
    if start == end { None } else { Some((start, end)) }
}

/// Split Markdown into sections that each begin at a heading line, for incremental preview
/// rendering. Returns `(section index, markdown chunk)` pairs.
pub fn markdown_sections(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut section = 0usize;
    for line in text.split_inclusive('\n') {
        if line.starts_with('#') && !current.trim().is_empty() {
            out.push((section, std::mem::take(&mut current)));
            section += 1;
        }
        current.push_str(line);
    }
    if !current.is_empty() {
        out.push((section, current));
    }
    out
}

/// Which Markdown section a byte offset falls in.
pub fn section_at(text: &str, byte: usize) -> usize {
    let mut section = 0usize;
    let mut pos = 0usize;
    for line in text.split_inclusive('\n') {
        if pos > byte {
            break;
        }
        if line.starts_with('#') && pos > 0 {
            section += 1;
        }
        pos += line.len();
    }
    section
}

/// Byte range of lines with `\r\n` normalized to `\n`; returns the LF text and whether the
/// original contained a CRLF pair.
pub fn normalize_newlines(text: &str) -> (String, bool) {
    if text.contains("\r\n") {
        (text.replace("\r\n", "\n"), true)
    } else {
        (text.to_string(), false)
    }
}

/// Apply a line ending style to LF-normalized text.
pub fn with_eol(text: &str, eol: Eol) -> String {
    match eol {
        Eol::Lf => text.to_string(),
        Eol::Crlf => text.replace('\n', "\r\n"),
    }
}

/// Remove trailing spaces and tabs from every line. Returns `None` when nothing changes.
pub fn trim_trailing_whitespace(text: &str) -> Option<String> {
    let mut changed = false;
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_end_matches(|c| c == ' ' || c == '\t');
        if trimmed.len() != line.len() {
            changed = true;
        }
        out.push_str(trimmed);
    }
    if changed { Some(out) } else { None }
}

/// Returns `text` with one trailing `\n` appended when it is non-empty and lacks one.
pub fn ensure_final_newline(text: &str) -> Option<String> {
    if text.is_empty() || text.ends_with('\n') {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 1);
    out.push_str(text);
    out.push('\n');
    Some(out)
}

/// Byte range of a line, including its trailing newline.
pub fn line_span_with_newline(text: &str, line: usize) -> Range<usize> {
    let (a, b) = line_bounds_with_newline(text, line);
    a..b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_starts_and_bounds() {
        let text = "one\ntwo\nthree";
        assert_eq!(line_starts(text), vec![0, 4, 8]);
        assert_eq!(line_bounds(text, 0), (0, 3));
        assert_eq!(line_bounds(text, 1), (4, 7));
        assert_eq!(line_bounds(text, 2), (8, 13));
        assert_eq!(line_text(text, 1), "two");
        assert_eq!(line_count(text), 3);
        assert_eq!(line_bounds("a\n", 1), (2, 2));
        assert_eq!(line_count("a\n"), 1);
    }

    #[test]
    fn utf16_positions_round_trip() {
        // "a😀b" — the emoji is 4 UTF-8 bytes and 2 UTF-16 units.
        let text = "a😀b\nnext";
        let starts = line_starts(text);
        assert_eq!(pos_byte(text, &starts, 0, 0), 0);
        assert_eq!(pos_byte(text, &starts, 0, 1), 1);
        assert_eq!(pos_byte(text, &starts, 0, 2), 5);
        assert_eq!(pos_byte(text, &starts, 0, 3), 5);
        assert_eq!(pos_byte(text, &starts, 0, 4), 6);
        assert_eq!(pos_byte(text, &starts, 1, 2), 9);
        assert_eq!(pos_byte(text, &starts, 1, 4), 11);
        assert_eq!(pos_byte(text, &starts, 9, 0), text.len());
        let (l, c) = byte_line_col(text, 5);
        assert_eq!((l, c), (0, 3));
        let (l, c) = byte_line_col(text, 8);
        assert_eq!((l, c), (1, 1));
        let starts = line_starts(text);
        assert_eq!(byte_line_col_with_starts(text, &starts, 8), (1, 1));
    }

    #[test]
    fn byte_line_col_clamps_between_chars() {
        let text = "é";
        assert_eq!(byte_line_col(text, 0), (0, 0));
        assert_eq!(byte_line_col(text, 1), (0, 0));
        assert_eq!(byte_line_col(text, 2), (0, 1));
    }

    #[test]
    fn diff_finds_the_changed_middle() {
        assert_eq!(text_diff("hello world", "hello brave world"), (6, 6, "brave ".into()));
        assert_eq!(text_diff("abc", "abc"), (3, 3, String::new()));
        assert_eq!(text_diff("abc", ""), (0, 3, String::new()));
        assert_eq!(text_diff("", "xyz"), (0, 0, "xyz".into()));
        // Multi-byte boundaries are never split.
        let (a, b, rep) = text_diff("aé", "aè");
        assert_eq!((a, b), (1, 3));
        assert_eq!(rep, "è");
        let (start, end, replacement) = text_diff("甲乙丙", "甲丁丙");
        assert_eq!((start, end), (3, 6));
        assert_eq!(replacement, "丁");
    }

    #[test]
    fn word_range_handles_unicode_and_punctuation() {
        assert_eq!(word_range_at("let rune = 1;", 5), Some((4, 8)));
        assert_eq!(word_range_at("let rune = 1;", 8), Some((4, 8)));
        assert_eq!(word_range_at("let rune = 1;", 3), Some((0, 3)));
        assert_eq!(word_range_at("x + y", 2), None);
        assert_eq!(word_range_at("变量名+1", 2), Some((0, 9)));
    }

    #[test]
    fn markdown_sections_split_on_headings() {
        let text = "# One\nbody\n## Two\nmore\n# Three\n";
        let sections = markdown_sections(text);
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].1, "# One\nbody\n");
        assert_eq!(sections[1].1, "## Two\nmore\n");
        assert_eq!(sections[2].1, "# Three\n");
        assert_eq!(section_at(text, 0), 0);
        assert_eq!(section_at(text, text.find("body").unwrap()), 0);
        assert_eq!(section_at(text, text.find("## Two").unwrap()), 1);
        assert_eq!(section_at(text, text.find("# Three").unwrap()), 2);
    }

    #[test]
    fn newline_normalization() {
        assert_eq!(normalize_newlines("a\r\nb"), ("a\nb".to_string(), true));
        assert_eq!(normalize_newlines("a\nb"), ("a\nb".to_string(), false));
        assert_eq!(with_eol("a\nb", Eol::Crlf), "a\r\nb");
        assert_eq!(with_eol("a\nb", Eol::Lf), "a\nb");
        assert_eq!(Eol::Lf.next(), Eol::Crlf);
        assert_eq!(Eol::from_label("CRLF"), Eol::Crlf);
    }


    #[test]
    fn trimming_trailing_whitespace() {
        assert_eq!(trim_trailing_whitespace("a  \nb\t\nc"), Some("a\nb\nc".to_string()));
        assert_eq!(trim_trailing_whitespace("a\nb\n"), None);
        assert_eq!(trim_trailing_whitespace("  a\n   \n"), Some("  a\n\n".to_string()));
        assert_eq!(ensure_final_newline("abc"), Some("abc\n".to_string()));
        assert_eq!(ensure_final_newline("abc\n"), None);
        assert_eq!(ensure_final_newline(""), None);
        assert_eq!(ensure_final_newline("a\nb"), Some("a\nb\n".to_string()));
    }

    #[test]
    fn step_chars_walks_characters() {
        let text = "a😀b";
        assert_eq!(step_chars(text, 0, 1), 1);
        assert_eq!(step_chars(text, 0, 2), 5);
        assert_eq!(step_chars(text, text.len(), -1), 5);
        assert_eq!(step_chars(text, 1, -5), 0);
        assert_eq!(step_chars(text, 1, 99), text.len());
    }

    #[test]
    fn text_stats_counts_chars_and_mixed_words() {
        assert_eq!(text_stats(""), (0, 0));
        assert_eq!(text_stats("hello world"), (11, 2));
        assert_eq!(text_stats("变量名 abc_1 + 2"), (13, 5));
        assert_eq!(text_stats("你好，世界！"), (6, 4));
        let alpha = "# Alpha\n\nRune is here.\n\n```mermaid\ngraph LR\n  A --> B\n```\n";
        assert_eq!(text_stats(alpha), (58, 9));
    }
}
