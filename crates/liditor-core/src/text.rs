//! Text positions, line indexing and small text helpers shared by the editor and the language
//! server.
//!
//! Buffers are UTF-8 with `\n` line endings. The editor works in byte offsets; the language
//! server counts lines and UTF-16 code units. Every conversion between the two lives here.
//!
//! 中文模块导读（位置换算中心）：
//! - 本文件解决 Liditor 最核心的单位换算问题：编辑器内部用 UTF-8 字节偏移（`byte`），而 LSP 协议要求 0 起行号 + UTF-16 码元列号（`line`, `col_utf16`）。
//! - 为什么列号不能直接当字节下标？中文占 3 字节 UTF-8 但只占 1 个 UTF-16 单元；emoji（如 🦀）占 4 字节 UTF-8 但占 2 个 UTF-16 单元（代理对 surrogate pair）。
//! - 纯函数设计（不依赖 `App` 或 UI），方便单元测试。讲代码时可重点演示 `pos_byte`（LSP→编辑器）与 `byte_line_col_with_starts`（编辑器→LSP，二分查找行首）以及 `text_diff`（最小变更区间用于增量同步给语言服务器）。

use std::ops::Range;

/// Line ending style of a file on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// 磁盘换行符风格：`Lf` 是 Unix/Linux 默认的 `\n`，`Crlf` 是 Windows 传统的 `\r\n`。内存中统一存 LF，保存时按此枚举还原。
pub enum Eol {
    Lf,
    Crlf,
}

impl Eol {
    /// 返回状态栏显示的短标签（"LF" 或 "CRLF"）。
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

    /// 从会话文件恢复换行符配置；非 `crlf` 一律安全回退为 `Lf`。
    pub fn from_label(s: &str) -> Eol {
        if s.eq_ignore_ascii_case("crlf") { Eol::Crlf } else { Eol::Lf }
    }

    /// 在 LF 与 CRLF 之间切换（供状态栏点击循环切换）。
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

/// 统计逻辑行数；空文本或末尾带换行时至少算 1 行（对应状态栏最后一行的空行）。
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
    // 逐 Unicode 标量值（`char`）统计字符数和词数：CJK 汉字/假名/谚文一字算一词，英文等连续字母数字下划线串算一个词。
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
/// LSP 坐标 → 编辑器字节偏移。
/// 算法：先按 `starts[line]` 定位行首字节，再在行内逐字符累加 `ch.len_utf16()`，达到目标 UTF-16 列即返回字节下标。
/// 容错设计：列号越界则截断到行尾；若目标列恰好落在 emoji 代理对中间，落在完整字符之后，绝不落在 UTF-8 字符内部（避免切片 panic）。
pub fn pos_byte(text: &str, starts: &[usize], line: u32, col_utf16: u32) -> usize {
    let idx = line as usize;
    let Some(&start) = starts.get(idx) else { return text.len() };
    let end = starts.get(idx + 1).copied().unwrap_or(text.len());
    let slice = &text[start..end.min(text.len())];
    let mut units = 0u32;
    let mut off = 0usize;
    // `char_indices()` 同时给出字符的字节下标 `bi` 和字符本身；一旦累加的 UTF-16 单元数 ≥ 目标列，当前字符的字节位置 `bi` 就是答案。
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
/// 编辑器字节偏移 → LSP 坐标 `(行, UTF-16 列)` 的线性扫描版（无预建行首表时用）。先用 `clamp_char_boundary` 防止输入偏移落在多字节字符中间。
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
    // 注意 `len_utf16()` 而非 `len_utf8()`：BMP 字符返回 1（含中文），辅助平面字符（emoji 等）返回 2。
    let col = text[start..byte].chars().map(|c| c.len_utf16() as u32).sum();
    (line, col)
}

/// Same as [`byte_line_col`] when the line index is already available.
/// 编辑器字节偏移 → LSP 坐标的**快速版**（日常热路径使用）。
/// 关键技巧：`partition_point(|&s| s <= byte)` 在行首偏移有序数组上做**二分查找**（O(log 行数)）找到所在行，再只扫描当前行内的字符累加 UTF-16 长度，避免全文扫描。
pub fn byte_line_col_with_starts(text: &str, starts: &[usize], byte: usize) -> (u32, u32) {
    let byte = clamp_char_boundary(text, byte.min(text.len()));
    // 二分找到第一个 `> byte` 的行首位置，前一个元素就是本行行首；减 1 后仍需 `saturating_sub` 防止极端值下溢。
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
/// 把任意字节下标向左回退到最近的 UTF-8 字符边界。Rust 的 `&str[a..b]` 切片若切在多字节字符中间会直接 panic，所有外部偏移进切片前都要过这一步保护。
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
/// 计算新旧文本的最小差异三元组 `(start_byte, old_end_byte, new_replacement_text)`，供 `didChange` 增量同步给语言服务器（只发改动的那一小段而不是全文，大文件性能关键）。
/// 算法思路（前后缀剥离法）：① 从前往后找公共前缀长度 `prefix`；② 在剩余部分里从后往前找公共后缀长度 `suffix`；③ 中间不同的部分就是替换区间。
/// UTF-8 安全：前后缀对齐后检查 `is_char_boundary`，若不是字符边界就回退到完整字符边界，防止把汉字劈开。
pub fn text_diff(old: &str, new: &str) -> (usize, usize, String) {
    let mut prefix = 0usize;
    for (a, b) in old.bytes().zip(new.bytes()) {
        if a != b {
            break;
        }
        prefix += 1;
    }
    // 公共字节前缀可能停在一个多字节字符中间，必须回退到两边都完整的字符边界。
    while prefix > 0 && (!old.is_char_boundary(prefix) || !new.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let mut suffix = 0usize;
    let max = (old.len() - prefix).min(new.len() - prefix);
    // 在不超过公共前缀的前提下比对公共后缀，夹出真正变化的中段。注意 `max` 已扣除前缀，保证前后缀区间不会重叠。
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

/// Map a byte caret position through a single replacement of `old[start..old_end]` with new text
/// spanning `start..new_end` (so `new_end - start` is the inserted byte length). Callers should
/// pass the result through `clamp_char_boundary` on the new text.
/// 单区间替换后的光标智能映射（格式化/最小差异替换保持光标行与列的语义位置）：
/// - 光标在替换起点之前（`caret <= start`）：位置纹丝不动；
/// - 光标在替换终点之后（`caret >= old_end`）：按新旧区间长度差整体平移（前面格式化插入了 12 字节，后面的光标也跟着后移 12 字节，保持仍在原来的行和列！）；
/// - 光标正好落在被替换区间内部：跟随插入内容末尾 `new_end`。
pub fn map_caret_after_replace(caret: usize, start: usize, old_end: usize, new_end: usize) -> usize {
    if caret <= start {
        caret
    } else if caret >= old_end {
        new_end.saturating_add(caret.saturating_sub(old_end))
    } else {
        new_end
    }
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

/// Split Markdown into sections that each begin at an ATX heading line, for incremental preview
/// rendering. Fenced code blocks (backtick or tilde) and lines that only look like headings
/// (`#include`, `#comment`, `#hashtag`) never split a section; documents with reference-link or
/// footnote definitions are kept as one section so definitions resolve across the whole file.
/// Returns `(section index, markdown chunk)` pairs.
/// 把 Markdown 按 ATX 标题切成若干段落，用于 Markdown 预览的增量刷新：跳过围栏代码块（反引号/波浪线）里的 `#` 行与非标题行（如 `#include`），并让包含引用链接/脚注定义的文档保持单段以确保定义可解析；配合 `section_at` 定位光标所在节。
pub fn markdown_sections(text: &str) -> Vec<(usize, String)> {
    if text.is_empty() {
        return Vec::new();
    }
    let starts = markdown_section_starts(text);
    let mut out = Vec::with_capacity(starts.len());
    for (i, &start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(text.len());
        out.push((i, text[start..end].to_string()));
    }
    out
}

/// Opening fence: up to 3 spaces, then at least 3 backticks or tildes; a backtick fence's info
/// string may not contain another backtick.
fn fence_open(line: &str) -> Option<(u8, usize)> {
    let indent = line.bytes().take_while(|b| *b == b' ').count();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let ch = *rest.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let n = rest.bytes().take_while(|b| *b == ch).count();
    if n < 3 {
        return None;
    }
    if ch == b'`' && rest[n..].contains('`') {
        return None;
    }
    Some((ch, n))
}

fn fence_closes(line: &str, ch: u8, n: usize) -> bool {
    let indent = line.bytes().take_while(|b| *b == b' ').count();
    if indent > 3 {
        return false;
    }
    let rest = &line[indent..];
    let count = rest.bytes().take_while(|b| *b == ch).count();
    count >= n && rest[count..].bytes().all(|b| b == b' ' || b == b'\t')
}

fn atx_heading(line: &str) -> bool {
    let indent = line.bytes().take_while(|b| *b == b' ').count();
    if indent > 3 {
        return false;
    }
    let rest = &line[indent..];
    let hashes = rest.bytes().take_while(|b| *b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return false;
    }
    matches!(rest.as_bytes().get(hashes), None | Some(b' ' | b'\t'))
}

fn reference_definition(line: &str) -> bool {
    let indent = line.bytes().take_while(|b| *b == b' ').count();
    if indent > 3 {
        return false;
    }
    let rest = &line[indent..];
    rest.starts_with('[') && rest.find("]:").is_some_and(|i| i > 1)
}

fn markdown_section_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    let mut open: Option<(u8, usize)> = None;
    let mut has_content = false;
    let mut has_refs = false;
    let mut pos = 0usize;
    for raw in text.split_inclusive('\n') {
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some((ch, n)) = open {
            if fence_closes(line, ch, n) {
                open = None;
            }
        } else if let Some(f) = fence_open(line) {
            open = Some(f);
        } else {
            if reference_definition(line) {
                has_refs = true;
            }
            if atx_heading(line) && has_content && pos > *starts.last().unwrap() {
                starts.push(pos);
                has_content = false;
            }
        }
        if !line.trim().is_empty() {
            has_content = true;
        }
        pos += raw.len();
    }
    if has_refs {
        vec![0]
    } else {
        starts
    }
}

/// Which Markdown section a byte offset falls in.
pub fn section_at(text: &str, byte: usize) -> usize {
    if text.is_empty() {
        return 0;
    }
    let starts = markdown_section_starts(text);
    starts.iter().filter(|&&start| start <= byte).count().saturating_sub(1)
}

/// Byte range of lines with `\r\n` normalized to `\n`; returns the LF text and whether the
/// original contained a CRLF pair.
/// 读取文件后的归一化：把磁盘上的 `\r\n` 统一转成内存中的 `\n`，同时返回原文是否包含 CRLF（用来推断默认 EOL 风格）。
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
/// 保存前清理每行末尾空格/Tab 的纯函数；无变化时返回 `None`，调用方据此避免产生无意义的撤销记录。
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
    fn markdown_sections_skip_fences_non_headings_and_keep_reference_docs_whole() {
        let text = "# Top\n\n```python\n# not a heading\ndef f():\n    pass\n```\n\n#include <x.h>\n#hashtag\n\n## Real\nbody\n";
        let sections = markdown_sections(text);
        assert_eq!(sections.len(), 2, "fence comments and non-headings must not split: {sections:?}");
        assert_eq!(sections[0].1, "# Top\n\n```python\n# not a heading\ndef f():\n    pass\n```\n\n#include <x.h>\n#hashtag\n\n");
        assert_eq!(sections[1].1, "## Real\nbody\n");
        assert_eq!(section_at(text, text.find("# not a heading").unwrap()), 0);
        assert_eq!(section_at(text, text.find("## Real").unwrap()), 1);
        // Reference definitions anywhere in the document keep it in one rendered section.
        let linked = "Intro\n\n[site][s]\n\n# Later\n\n[s]: https://example.com\n";
        let linked_sections = markdown_sections(linked);
        assert_eq!(linked_sections.len(), 1);
        assert_eq!(linked_sections[0].1, linked);
        assert_eq!(section_at(linked, linked.find("# Later").unwrap()), 0);
        assert_eq!(markdown_sections("").len(), 0);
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
    fn map_caret_after_replace_keeps_relative_position() {
        // 在顶部 [0, 0) 插入 10 字节：前面的 0 不动，后面的 25 跟着平移到 35（同列新行号由文本行首自然决定）。
        assert_eq!(map_caret_after_replace(0, 0, 0, 10), 0);
        assert_eq!(map_caret_after_replace(25, 0, 0, 10), 35);
        // 收缩替换 [10, 20) -> [10, 15)：后面的光标 30 变为 25；区间内的光标 12 落到新区间末尾 15；前面的 5 不动。
        assert_eq!(map_caret_after_replace(30, 10, 20, 15), 25);
        assert_eq!(map_caret_after_replace(12, 10, 20, 15), 15);
        assert_eq!(map_caret_after_replace(5, 10, 20, 15), 5);
        // 与 text_diff 联调：在中文文本首行插入一行注释，第 3 行的光标偏移后仍在原行原列。
        let old = "fn a() {}\nfn b() { let 中文 = 1; }\n";
        let new = "// header\nfn a() {}\nfn b() { let 中文 = 1; }\n";
        let caret_old = old.find("中文").unwrap();
        let (s, e, repl) = text_diff(old, new);
        let mapped = map_caret_after_replace(caret_old, s, e, s + repl.len());
        let mapped = clamp_char_boundary(new, mapped);
        assert_eq!(&new[mapped..mapped + 6], "中文");
        // 光标若在「中文」之后（" = " 前），顶部插入注释后仍停在「 = 」之前，不会落在词内部。
        let caret_after_word = caret_old + "中文".len();
        let mapped_after = map_caret_after_replace(caret_after_word, s, e, s + repl.len());
        assert_eq!(&new[mapped_after..mapped_after + 3], " = ");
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
