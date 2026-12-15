//! Find, replace, project search and fuzzy matching — pure text algorithms.

use regex::RegexBuilder;

pub const DEFAULT_FIND_LIMIT: usize = 5000;
pub const DEFAULT_HIT_LIMIT: usize = 300;
pub const SNIPPET_CHARS: usize = 110;

/// Which matching switches are on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    /// Match case.
    pub case: bool,
    /// Whole word only.
    pub word: bool,
    /// Treat the query as a regular expression.
    pub regex: bool,
}

/// Find every match of `query` in `text` as byte ranges, up to `limit` matches. An empty query or
/// an invalid regular expression yields no matches instead of an error.
pub fn find_all_limited(text: &str, query: &str, opt: FindOptions, limit: usize) -> Vec<(usize, usize)> {
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    if opt.regex {
        let pat = if opt.word { format!(r"\b(?:{query})\b") } else { query.to_string() };
        let re = match RegexBuilder::new(&pat).case_insensitive(!opt.case).size_limit(1 << 20).build() {
            Ok(r) => r,
            Err(_) => return out,
        };
        for m in re.find_iter(text) {
            if m.start() == m.end() {
                continue;
            }
            out.push((m.start(), m.end()));
            if out.len() >= limit {
                break;
            }
        }
        return out;
    }
    let (hay, needle) = if opt.case {
        (text.to_string(), query.to_string())
    } else {
        (text.to_ascii_lowercase(), query.to_ascii_lowercase())
    };
    let mut from = 0usize;
    while from + needle.len() <= hay.len() {
        let Some(off) = hay[from..].find(&needle) else { break };
        let s = from + off;
        let e = s + needle.len();
        if opt.word && !is_word_boundary(text, s, e) {
            from = s + needle.len().max(1);
            continue;
        }
        out.push((s, e));
        if out.len() >= limit {
            break;
        }
        from = e.max(s + 1);
    }
    out
}

pub fn find_all(text: &str, query: &str, opt: FindOptions) -> Vec<(usize, usize)> {
    find_all_limited(text, query, opt, DEFAULT_FIND_LIMIT)
}

pub fn find_one(text: &str, query: &str, opt: FindOptions) -> Option<(usize, usize)> {
    find_all_limited(text, query, opt, 1).into_iter().next()
}

/// Whether both ends of a range sit on a word boundary.
pub fn is_word_boundary(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start.min(text.len())].chars().next_back();
    let after = text[end.min(text.len())..].chars().next();
    let word = |c: Option<char>| c.is_some_and(crate::text::is_word_char);
    !word(before) && !word(after)
}

/// One hit inside a single file, for project search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMatch {
    /// 1-based line number.
    pub line: usize,
    /// Byte column inside the line.
    pub col: usize,
    /// Length in bytes.
    pub len: usize,
    /// Trimmed line text, truncated to [`SNIPPET_CHARS`] characters with an ellipsis.
    pub preview: String,
}

/// Search one file's text line by line, keeping the first match per line.
pub fn search_text(text: &str, query: &str, opt: FindOptions, max_hits: usize) -> Vec<LineMatch> {
    let mut out = Vec::new();
    if query.trim().is_empty() || max_hits == 0 {
        return out;
    }
    for (n, line) in text.lines().enumerate() {
        let Some((col, end)) = find_one(line, query, opt) else { continue };
        let mut preview = line.trim().to_string();
        if preview.chars().count() > SNIPPET_CHARS {
            preview = preview.chars().take(SNIPPET_CHARS).collect::<String>() + "…";
        }
        out.push(LineMatch { line: n + 1, col, len: end - col, preview });
        if out.len() >= max_hits {
            break;
        }
    }
    out
}

/// Skip binary files: a NUL byte in the first few bytes, or a control character before the first
/// printable one.
pub fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|b| *b == 0 || (*b < 9 && *b != b'\t' && *b != b'\r' && *b != b'\n'))
}

/// Subsequence scoring for quick open: contiguous runs, word starts and matches after a path
/// separator beat a scattered match. Returns the score and the matched character positions.
pub fn fuzzy_score(query: &str, text: &str) -> Option<(i64, Vec<usize>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let hay: Vec<char> = text.chars().collect();
    let needle: Vec<char> = query.chars().collect();
    let mut positions = Vec::new();
    let mut score = 0i64;
    let mut hi = 0usize;
    let mut last: Option<usize> = None;
    for nc in needle {
        let lower = nc.to_ascii_lowercase();
        let mut found = None;
        while hi < hay.len() {
            let hc = hay[hi].to_ascii_lowercase();
            if hc == lower {
                found = Some(hi);
                break;
            }
            hi += 1;
        }
        let at = found?;
        positions.push(at);
        if let Some(prev) = last {
            if at == prev + 1 {
                score += 6;
            } else if at <= prev + 3 {
                score += 2;
            }
        } else {
            score += 4;
        }
        let word_start = at == 0 || !hay[at - 1].is_alphanumeric();
        if word_start {
            score += 8;
        }
        let slash_start = at > 0 && matches!(hay[at - 1], '/' | '\\' | '_' | '-' | '.');
        if slash_start {
            score += 12;
        }
        last = Some(at);
        hi = at + 1;
    }
    if text.to_ascii_lowercase().contains(&query.to_ascii_lowercase()) {
        score += 20;
    }
    score -= (text.chars().count() as i64) / 8;
    Some((score, positions))
}

/// Find every match together with the text that replaces it. Regular-expression queries expand
/// `$1`/`${name}` capture references; literal queries use `replacement` verbatim.
pub fn find_all_replacements(text: &str, query: &str, opt: FindOptions, replacement: &str, limit: usize) -> Vec<(usize, usize, String)> {
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    if opt.regex {
        let pat = if opt.word { format!(r"\b(?:{query})\b") } else { query.to_string() };
        let Ok(re) = RegexBuilder::new(&pat).case_insensitive(!opt.case).size_limit(1 << 20).build() else { return Vec::new() };
        let mut out = Vec::new();
        for caps in re.captures_iter(text) {
            let Some(m) = caps.get(0) else { continue };
            if m.start() == m.end() {
                continue;
            }
            out.push((m.start(), m.end(), expand_replacement(replacement, &caps)));
            if out.len() >= limit {
                break;
            }
        }
        return out;
    }
    find_all_limited(text, query, opt, limit).into_iter().map(|(a, b)| (a, b, replacement.to_string())).collect()
}

/// Expand `$1`, `${1}` and `$0` in a replacement string for a regex match. Without captures the
/// replacement is returned unchanged, so literal-file semantics never surprise a regex-less find.
pub fn expand_replacement(replacement: &str, caps: &regex::Captures<'_>) -> String {
    let mut out = String::new();
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'$') {
            chars.next();
            out.push('$');
            continue;
        }
        let braced = chars.peek() == Some(&'{');
        if braced {
            chars.next();
        }
        let mut name = String::new();
        while let Some(&n) = chars.peek() {
            if n.is_ascii_alphanumeric() || n == '_' {
                name.push(n);
                chars.next();
            } else {
                break;
            }
        }
        if braced && chars.peek() == Some(&'}') {
            chars.next();
        }
        if name.is_empty() {
            out.push('$');
            continue;
        }
        let value = if let Ok(n) = name.parse::<usize>() {
            caps.get(n).map(|m| m.as_str()).unwrap_or("")
        } else {
            caps.name(&name).map(|m| m.as_str()).unwrap_or("")
        };
        out.push_str(value);
    }
    out
}

/// Keywords that introduce a definition in common languages.
const DEF_KEYWORDS: &[&str] = &[
    "fn", "def", "class", "struct", "enum", "trait", "function", "func", "const", "static", "let", "var",
    "type", "interface", "module", "namespace", "typedef", "record", "object",
];

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn prev_token(before: &str) -> &str {
    before
        .trim_end()
        .rsplit(|c: char| !(is_ident(c) || c == '#' || c == ':' || c == '*'))
        .next()
        .unwrap_or("")
        .trim_start_matches(':')
}

/// Find the first definition-like occurrence of `word` in `text` (no language server needed):
/// `word` after a definition keyword (`fn`, `def`, `class`, `struct`, `let`, `#define`, …) or a
/// C-style declaration/clone such as `int word(` / `Thing* word(` / `Type word(`. Returns the
/// 0-based line and UTF-16 column.
pub fn find_definition(text: &str, word: &str) -> Option<(u32, u32)> {
    if word.is_empty() || !word.chars().all(is_ident) {
        return None;
    }
    const TYPE_WORDS: &[&str] = &[
        "int", "void", "char", "float", "double", "bool", "long", "short", "unsigned", "signed", "auto",
        "string", "size_t", "ssize_t", "uint32_t", "int32_t", "uint64_t", "int64_t", "usize", "isize",
    ];
    for (line_no, line) in text.lines().enumerate() {
        let mut from = 0usize;
        while let Some(off) = line[from..].find(word) {
            let start = from + off;
            let end = start + word.len();
            let before_ok = line[..start].chars().next_back().is_none_or(|c| !is_ident(c));
            let after_ok = line[end..].chars().next().is_none_or(|c| !is_ident(c));
            from = end.max(start + 1);
            if !(before_ok && after_ok) {
                continue;
            }
            let before = line[..start].trim_end();
            let prev = prev_token(before);
            let prev_bare = prev.trim_start_matches('#');
            let after = line[end..].trim_start();
            let keyword_def = DEF_KEYWORDS.contains(&prev_bare)
                || (before.ends_with('#') && prev_bare == "define")
                || before.ends_with("::") && prev_token(&before[..before.len() - 2]).chars().next().is_some_and(|c| c.is_uppercase());
            let c_style = after.starts_with('(')
                && (TYPE_WORDS.contains(&prev_bare)
                    || prev.ends_with('*')
                    || before.ends_with('*')
                    || (prev.chars().next().is_some_and(|c| c.is_uppercase()) && prev.chars().any(is_ident)));
            if keyword_def || c_style {
                let col = line[..start].chars().map(|c| c.len_utf16() as u32).sum();
                return Some((line_no as u32, col));
            }
        }
    }
    None
}

/// All whole-word occurrences of `word` in `text` as `(line, UTF-16 col)`, up to `limit`.
pub fn find_usages(text: &str, word: &str, limit: usize) -> Vec<(u32, u32)> {
    if word.is_empty() {
        return Vec::new();
    }
    let opt = FindOptions { word: true, case: true, regex: false };
    let hits = find_all_limited(text, word, opt, limit);
    let starts = crate::text::line_starts(text);
    hits.into_iter().map(|(a, _)| crate::text::byte_line_col_with_starts(text, &starts, a)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(case: bool, word: bool, regex: bool) -> FindOptions {
        FindOptions { case, word, regex }
    }

    #[test]
    fn literal_search_and_case_folding() {
        let text = "Rune rune RUNE";
        assert_eq!(find_all(text, "rune", FindOptions::default()), vec![(0, 4), (5, 9), (10, 14)]);
        assert_eq!(find_all(text, "rune", opts(true, false, false)), vec![(5, 9)]);
        assert_eq!(find_one("x rune y", "rune", FindOptions::default()), Some((2, 6)));
        assert_eq!(find_all("a[", "[", FindOptions { regex: true, ..Default::default() }), vec![]);
    }

    #[test]
    fn whole_word_and_regex() {
        let text = "run rune run";
        assert_eq!(find_all(text, "run", opts(false, true, false)), vec![(0, 3), (9, 12)]);
        assert_eq!(find_all(text, r"\b[a-z]+\b", opts(false, false, true)).len(), 3);
        assert_eq!(find_all("abc", "[", FindOptions { regex: true, ..Default::default() }), vec![]);
        let mut all = find_all_limited("aaaa", "a", FindOptions::default(), 2);
        assert_eq!(all.len(), 2);
        all.clear();
        assert!(all.is_empty());
    }

    #[test]
    fn results_are_capped() {
        let text = "x ".repeat(6000);
        let hits = find_all(&text, "x", FindOptions::default());
        assert_eq!(hits.len(), DEFAULT_FIND_LIMIT);
        assert_eq!(find_all_limited(&text, "x", FindOptions::default(), 3).len(), 3);
    }

    #[test]
    fn project_search_keeps_one_hit_per_line() {
        let text = "rune rune\nnothing\nrune here\n";
        let hits = search_text(text, "rune", FindOptions::default(), 10);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].line, 1);
        assert_eq!(hits[0].col, 0);
        assert_eq!(hits[0].len, 4);
        assert_eq!(hits[0].preview, "rune rune");
        assert_eq!(hits[1].line, 3);
        let long = format!("{} tail", "a".repeat(200));
        let hits = search_text(&long, "a", FindOptions::default(), 1);
        assert!(hits[0].preview.ends_with('…'));
        assert_eq!(hits[0].preview.chars().count(), SNIPPET_CHARS + 1);
    }

    #[test]
    fn fuzzy_prefers_contiguous_and_word_starts() {
        let (a, _) = fuzzy_score("src/app", "src/app.rs").unwrap();
        let (b, _) = fuzzy_score("src/app", "xsxrxcx/xaxpxpx").unwrap();
        assert!(a > b);
        assert!(fuzzy_score("zzz", "src/app.rs").is_none());
        let (_, pos) = fuzzy_score("app", "src/app.rs").unwrap();
        assert_eq!(pos, vec![4, 5, 6]);
    }

    #[test]
    fn binary_sniffing() {
        assert!(looks_binary(b"abc\0def"));
        assert!(looks_binary(&[0x01, 0x02, 0x03]));
        assert!(!looks_binary(b"plain text\n"));
        assert!(!looks_binary("中文".as_bytes()));
    }

    #[test]
    fn replacements_expand_captures() {
        let opt = FindOptions { regex: true, ..Default::default() };
        let out = find_all_replacements("a-1 b-2", r"(\w)-(\d)", opt, "$2:$1", 10);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].2, "1:a");
        assert_eq!(out[1].2, "2:b");
        let lit = find_all_replacements("x x", "x", FindOptions::default(), "y$1", 10);
        assert_eq!(lit.iter().map(|x| x.2.as_str()).collect::<Vec<_>>(), vec!["y$1", "y$1"]);
    }

    #[test]
    fn regex_capture_replacement() {
        let re = regex::Regex::new(r"(\w+)-(\w+)").unwrap();
        let caps = re.captures("foo-bar").unwrap();
        assert_eq!(expand_replacement("$2/$1", &caps), "bar/foo");
        assert_eq!(expand_replacement("${2}_${1}_$$", &caps), "bar_foo_$");
    }

    #[test]
    fn lightweight_definition_and_usages() {
        let rs = "fn main() {\n    helper();\n}\n\npub fn helper() -> i32 { 1 }\n";
        assert_eq!(find_definition(rs, "helper"), Some((4, 7)));
        assert_eq!(find_definition(rs, "main"), Some((0, 3)));
        assert_eq!(find_definition(rs, "missing"), None);
        let c = "int compute(int x);\nstruct Point { int x; };\nint main() { return compute(1); }\n";
        assert_eq!(find_definition(c, "compute"), Some((0, 4)));
        assert_eq!(find_definition(c, "Point"), Some((1, 7)));
        let py = "class Widget:\n    def draw(self):\n        pass\n";
        assert_eq!(find_definition(py, "Widget"), Some((0, 6)));
        assert_eq!(find_definition(py, "draw"), Some((1, 8)));
        let uses = find_usages(rs, "helper", 10);
        assert_eq!(uses, vec![(1, 4), (4, 7)]);
        assert!(find_usages("helper_helper helper", "helper", 10).len() == 1);
    }
}
