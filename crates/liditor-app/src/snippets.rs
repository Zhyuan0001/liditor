//! Built-in code snippets: type a short prefix at the caret and press Tab to expand it.
//! Templates use `\u{1}` as the final caret marker; continuation lines inherit the line's indent.

const M: char = '\u{1}';

struct Def {
    lang: &'static str,
    prefix: &'static str,
    body: &'static str,
}

const DEFS: &[Def] = &[
    // Rust
    Def { lang: "rust", prefix: "fn", body: "fn name() {\n    \u{1}\n}" },
    Def { lang: "rust", prefix: "main", body: "fn main() {\n    \u{1}\n}" },
    Def { lang: "rust", prefix: "for", body: "for i in 0..n {\n    \u{1}\n}" },
    Def { lang: "rust", prefix: "if", body: "if cond {\n    \u{1}\n}" },
    Def { lang: "rust", prefix: "match", body: "match x {\n    _ => \u{1},\n}" },
    Def { lang: "rust", prefix: "test", body: "#[test]\nfn test_name() {\n    \u{1}\n}" },
    // Python
    Def { lang: "python", prefix: "def", body: "def name():\n    \u{1}" },
    Def { lang: "python", prefix: "main", body: "if __name__ == \"__main__\":\n    \u{1}" },
    Def { lang: "python", prefix: "class", body: "class Name:\n    def __init__(self):\n        \u{1}" },
    Def { lang: "python", prefix: "for", body: "for i in range(n):\n    \u{1}" },
    Def { lang: "python", prefix: "if", body: "if cond:\n    \u{1}" },
    // JavaScript / TypeScript
    Def { lang: "javascript", prefix: "fn", body: "function name() {\n    \u{1}\n}" },
    Def { lang: "javascript", prefix: "log", body: "console.log(\u{1});" },
    Def { lang: "javascript", prefix: "for", body: "for (let i = 0; i < n; i++) {\n    \u{1}\n}" },
    Def { lang: "javascript", prefix: "if", body: "if (cond) {\n    \u{1}\n}" },
    Def { lang: "typescript", prefix: "fn", body: "function name(): void {\n    \u{1}\n}" },
    Def { lang: "typescript", prefix: "log", body: "console.log(\u{1});" },
    Def { lang: "typescript", prefix: "for", body: "for (let i = 0; i < n; i++) {\n    \u{1}\n}" },
    Def { lang: "typescript", prefix: "if", body: "if (cond) {\n    \u{1}\n}" },
    // C / C++
    Def { lang: "c", prefix: "main", body: "int main(void) {\n    \u{1}\n    return 0;\n}" },
    Def { lang: "c", prefix: "for", body: "for (int i = 0; i < n; i++) {\n    \u{1}\n}" },
    Def { lang: "c", prefix: "if", body: "if (cond) {\n    \u{1}\n}" },
    Def { lang: "cpp", prefix: "main", body: "int main() {\n    \u{1}\n    return 0;\n}" },
    Def { lang: "cpp", prefix: "for", body: "for (int i = 0; i < n; i++) {\n    \u{1}\n}" },
    Def { lang: "cpp", prefix: "if", body: "if (cond) {\n    \u{1}\n}" },
    Def { lang: "cpp", prefix: "class", body: "class Name {\npublic:\n    \u{1}\n};" },
    // Go
    Def { lang: "go", prefix: "func", body: "func name() {\n    \u{1}\n}" },
    Def { lang: "go", prefix: "for", body: "for i := 0; i < n; i++ {\n    \u{1}\n}" },
    Def { lang: "go", prefix: "if", body: "if cond {\n    \u{1}\n}" },
    // Shell
    Def { lang: "shell", prefix: "if", body: "if [ cond ]; then\n    \u{1}\nfi" },
    Def { lang: "shell", prefix: "for", body: "for x in list; do\n    \u{1}\ndone" },
    // Markdown
    Def { lang: "markdown", prefix: "table", body: "| Column | Column |\n| --- | --- |\n| \u{1} |  |" },
    Def { lang: "markdown", prefix: "todo", body: "- [ ] \u{1}" },
    Def { lang: "markdown", prefix: "code", body: "```\n\u{1}\n```" },
];

fn norm_lang(lang: &str) -> &str {
    let l = lang.trim().to_ascii_lowercase();
    match l.as_str() {
        "rust" | "rs" => "rust",
        "python" | "py" => "python",
        "javascript" | "js" | "jsx" => "javascript",
        "typescript" | "ts" | "tsx" => "typescript",
        "c" | "h" => "c",
        "cpp" | "c++" | "cc" | "cxx" | "hpp" => "cpp",
        "go" => "go",
        "shell" | "bash" | "sh" | "zsh" => "shell",
        "markdown" | "md" => "markdown",
        _ => "",
    }
}

/// Expand a snippet for `lang` with body indented by `indent` on continuation lines.
/// Returns the replacement text and the final caret byte offset inside it.
pub(crate) fn expand(lang: Option<&str>, prefix: &str, indent: &str) -> Option<(String, usize)> {
    let l = norm_lang(lang?);
    let def = DEFS.iter().find(|d| d.lang == l && d.prefix == prefix)?;
    let mut out = String::new();
    let mut caret = None;
    for (li, line) in def.body.split('\n').enumerate() {
        if li > 0 {
            out.push('\n');
            if !line.is_empty() {
                out.push_str(indent);
            }
        }
        if let Some(pos) = line.find(M) {
            out.push_str(&line[..pos]);
            caret = Some(out.len());
            out.push_str(&line[pos + M.len_utf8()..]);
        } else {
            out.push_str(line);
        }
    }
    let c = caret.unwrap_or(out.len());
    Some((out, c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_rust_fn_with_indented_caret() {
        let (text, caret) = expand(Some("rust"), "fn", "    ").unwrap();
        assert_eq!(text, "fn name() {\n        \n    }");
        assert_eq!(&text[caret..], "\n    }");
    }

    #[test]
    fn unknown_language_or_prefix_has_no_snippet() {
        assert!(expand(Some("rust"), "zzz", "").is_none());
        assert!(expand(Some("plain"), "fn", "").is_none());
        assert!(expand(None, "fn", "").is_none());
        let (t, c) = expand(Some("markdown"), "todo", "").unwrap();
        assert_eq!(&t[..c], "- [ ] ");
    }
}
