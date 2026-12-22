//! Line-comment toggling: the token table per language and a pure algorithm over whole lines.
//!
//! 中文模块导读（切换行注释 `Ctrl+/`）：
//! - 纯函数实现，输入全文和选区字节区间，输出新文本与调整后的选区，方便直接做单测（不依赖 `App`）。
//! - 规则：选中非空行「全部已带注释符」→ 去掉注释符（及紧跟的一个空格）；否则 → 在组内最小缩进列处统一插入「注释符 + 空格」。

/// The line-comment token for a Rune language name, or `None` when the language has none.
/// 按 Rune 的语言名返回对应的单行注释符：C 系/Rust/JS 用 `//`，Python/Shell/TOML 用 `#`，Lua/SQL 用 `--`，MATLAB 用 `%`；未知语言返回 `None` 表示不支持。
pub fn line_comment_token(lang: &str) -> Option<&'static str> {
    match lang {
        "rust" | "c" | "cpp" | "javascript" | "typescript" | "go" | "json" | "css" | "java" => Some("//"),
        "python" | "shellscript" | "ruby" | "yaml" | "toml" | "bash" | "sh" => Some("#"),
        "lua" => Some("--"),
        "matlab" => Some("%"),
        "sql" => Some("--"),
        _ => None,
    }
}

/// The result of toggling line comments over a selection.
#[derive(Clone, Debug, PartialEq, Eq)]
/// 注释切换结果：新文本、新的选区字节范围（保证切换后选区依然覆盖原来的那几整行）、是否处于加注释方向、修改行数。
pub struct CommentEdit {
    pub text: String,
    /// Byte range to select afterwards (the same whole lines, adjusted for the edit).
    pub sel_start: usize,
    pub sel_end: usize,
    /// True when lines were commented, false when comments were removed.
    pub commented: bool,
    /// How many lines changed.
    pub lines: usize,
}

/// Toggle line comments on the lines touched by the byte selection `sel_start..sel_end`.
///
/// When every non-blank touched line already carries `token` (after its indentation), the token
/// and one following space are removed; otherwise every non-blank line gets `token` inserted at
/// the smallest indentation of the group. Returns `None` when no line changes (blank selection or
/// a single-line empty file).
/// 切换选区内所有非空行的注释状态。
/// 细节 1：`scan_to` 处理「选区刚好结束在换行符后」的情况——末尾的 `\n` 属于上一行，不应把下一行也卷进注释范围。
/// 细节 2：统一加在 `min_indent`（组内最小缩进）而不是第 0 列，缩进整齐的代码加注释后视觉依然对齐。
pub fn toggle_comment_lines(text: &str, sel_start: usize, sel_end: usize, token: &str) -> Option<CommentEdit> {
    if token.is_empty() {
        return None;
    }
    let first = sel_start.min(sel_end).min(text.len());
    let last_b = sel_end.max(sel_start).min(text.len());
    // The line containing the last selected byte; a selection ending right after a newline does
    // not pull in the next line.
    let mut first_line = 0usize;
    for (i, b) in text.bytes().enumerate() {
        if i >= first {
            break;
        }
        if b == b'\n' {
            first_line += 1;
        }
    }
    let scan_to = if last_b > first && last_b > 0 && text.as_bytes().get(last_b - 1) == Some(&b'\n') { last_b - 1 } else { last_b };
    let mut last_line = 0usize;
    for (i, b) in text.bytes().enumerate() {
        if i >= scan_to {
            break;
        }
        if b == b'\n' {
            last_line += 1;
        }
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let last_line = last_line.min(lines.len().saturating_sub(1));
    let non_blank: Vec<usize> = (first_line..=last_line).filter(|&i| !lines.get(i).is_some_and(|l| l.trim().is_empty())).collect();
    if non_blank.is_empty() {
        return None;
    }
    let indent_of = |l: &str| l.bytes().take_while(|b| *b == b' ' || *b == b'\t').count();
    // 判断所有非空行是否都已注释：跳过各自前导空白后再比前缀；空行不参与判断也不被动刀。
    let all_commented = non_blank.iter().all(|&i| lines[i][indent_of(lines[i])..].starts_with(token));
    let min_indent = non_blank.iter().map(|&i| indent_of(lines[i])).min().unwrap_or(0);

    let mut out_lines: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
    for &i in &non_blank {
        let line = &lines[i];
        // 去注释分支：保留原缩进，去掉 `token` 及紧跟的一个可选空格（避免误吃用户代码原有的缩进空格）。
        if all_commented {
            let ind = indent_of(line);
            let rest = &line[ind + token.len()..];
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            out_lines[i] = format!("{}{}", &line[..ind], rest);
        } else {
            out_lines[i] = format!("{}{} {}", &line[..min_indent], token, &line[min_indent..]);
        }
    }
    let new_text = out_lines.join("\n");
    if new_text == text {
        return None;
    }
    // Recompute the line bounds inside the new text.
    let mut starts = vec![0usize];
    for (i, b) in new_text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    let sel_start = starts.get(first_line).copied().unwrap_or(0);
    let sel_end = starts.get(last_line + 1).copied().unwrap_or(new_text.len());
    let trailing = if sel_end > sel_start && new_text.as_bytes().get(sel_end - 1) == Some(&b'\n') { 1 } else { 0 };
    let sel_end = sel_end.saturating_sub(trailing);
    Some(CommentEdit { text: new_text, sel_start, sel_end, commented: !all_commented, lines: non_blank.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_by_language() {
        assert_eq!(line_comment_token("rust"), Some("//"));
        assert_eq!(line_comment_token("python"), Some("#"));
        assert_eq!(line_comment_token("lua"), Some("--"));
        assert_eq!(line_comment_token("markdown"), None);
    }

    #[test]
    fn comments_at_min_indent_and_uncomments() {
        let text = "fn main() {\n    let a = 1;\n      let b = 2;\n}\n";
        let start = text.find("let a").unwrap();
        let end = text.find("let b").unwrap();
        let edit = toggle_comment_lines(text, start, end, "//").unwrap();
        assert!(edit.commented);
        assert_eq!(edit.text, "fn main() {\n    // let a = 1;\n    //   let b = 2;\n}\n");
        assert_eq!(edit.lines, 2);
        // Toggling again removes the markers.
        let back = toggle_comment_lines(&edit.text, edit.sel_start, edit.sel_end, "//").unwrap();
        assert!(!back.commented);
        assert_eq!(back.text, text);
    }

    #[test]
    fn single_line_and_blank_lines() {
        let text = "one\ntwo\n";
        let edit = toggle_comment_lines(text, 4, 4, "//").unwrap();
        assert_eq!(edit.text, "one\n// two\n");
        assert!(toggle_comment_lines("   \n\n", 0, 4, "//").is_none());
        // Selection ending just after a newline does not include the next line.
        let two = toggle_comment_lines("a\nb\nc\n", 0, 2, "#").unwrap();
        assert_eq!(two.text, "# a\nb\nc\n");
        let sel = toggle_comment_lines("a\nb\nc\n", 2, 4, "#").unwrap();
        assert_eq!(sel.text, "a\n# b\nc\n");
    }

    #[test]
    fn existing_comment_without_space() {
        let edit = toggle_comment_lines("//x\ny", 0, 5, "//").unwrap();
        assert!(edit.commented);
        assert_eq!(edit.text, "// //x\n// y");
        let edit = toggle_comment_lines("//x\n//y", 0, 7, "//").unwrap();
        assert!(!edit.commented);
        assert_eq!(edit.text, "x\ny");
    }
}
