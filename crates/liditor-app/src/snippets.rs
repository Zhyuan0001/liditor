//! Built-in code snippets: type a short prefix at the caret and press Tab to expand it.
//! Templates use `\u{1}` as the final caret marker; continuation lines inherit the line's indent.
//!
//! 中文模块导读（内置离线代码片段库：不依赖 LSP 的轻量模板补全，如输入 `fn` + Tab 展开函数骨架）：
//! - 模板里用特殊控制字符 `U+0001`（常量 `M`，源码里写作转义字符字面量）作为**展开后的最终光标落点标记**——选 `U+0001` 是因为它永远不会出现在正常代码模板文本里，不会与 `$0` 等 snippet 语法混淆，查找位置只需 `line.find(M)`。
//! - 覆盖语言：Rust、Python、JS/TS、C/C++、Go、Shell、Markdown（如 `table` 直接展开 Markdown 表格骨架）。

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

/// 语言名别名归一：把扩展名或常见别名统一映射到片段表用的标准语言名（如 `py`→`python`、`tsx`/`ts`→`typescript`、`c++`/`hpp`→`cpp`、`bash`→`shell`）。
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
/// 查找并展开代码片段，返回 `(展开后的文本, 光标在新文本中的相对字节偏移)`。
/// 两个细节：① **续行自动继承缩进**——模板第二行起若不为空行，行首都拼上调用方传来的当前行缩进 `indent`，所以在函数内部缩进了 4 格的地方输入 `for` 展开出来的循环体也会跟着对齐；② 光标偏移 `caret` 取的是标记字符 `M` **被移除前**在 `out` 里的长度，再把 `M` 本身删掉不写入结果，因此光标正好停在标记处且文本里不含控制字符。
pub(crate) fn expand(lang: Option<&str>, prefix: &str, indent: &str) -> Option<(String, usize)> {
    let l = norm_lang(lang?);
    let def = DEFS.iter().find(|d| d.lang == l && d.prefix == prefix)?;
    let mut out = String::new();
    let mut caret = None;
    for (li, line) in def.body.split('\n').enumerate() {
        // 非首行补换行符并加当前行基础缩进：模板内部的相对缩进（如 4 空格）保留在 `line` 里，与外部 `indent` 叠加后层级自然正确。
        if li > 0 {
            out.push('\n');
            if !line.is_empty() {
                out.push_str(indent);
            }
        }
        // 在该行找到光标标记字符 `M`：先把 `M` 前面的文本推进结果，立刻记录当前字节长度 `out.len()` 作为光标位置（还没把 `M` 推入），再推入 `M` 之后的剩余文本。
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
