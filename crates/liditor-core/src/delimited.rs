//! Delimited text (CSV / TSV) parser backing the read-only table preview.
//!
//! 中文模块导读（CSV/TSV 解析）：`parse_table` 用状态机逐字符解析——双引号包裹的字段可以包含
//! 分隔符、换行与转义引号 `""`，行终止符兼容 `\n`、`\r\n` 与单独 `\r`；达到行/列上限后立即停止并
//! 置 `truncated_*` 标志，因此预览超大文件也不会卡住。

/// Parsed preview table plus truncation flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// Rows within the row/column budget; row 0 is the header row shown by the preview.
    pub rows: Vec<Vec<String>>,
    pub truncated_rows: bool,
    pub truncated_cols: bool,
}

impl Table {
    /// Widest kept row, in columns.
    pub fn cols(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }
}

/// Parse `text` into rows of cells using `delimiter`, keeping at most `max_rows` rows and
/// `max_cols` columns per row. A trailing newline does not create an extra empty row.
pub fn parse_table(text: &str, delimiter: char, max_rows: usize, max_cols: usize) -> Table {
    let mut rows: Vec<Vec<String>> = Vec::new();
    if max_rows == 0 || max_cols == 0 || text.is_empty() {
        return Table { rows, truncated_rows: false, truncated_cols: false };
    }
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut at_field_start = true;
    let mut row_started = false;
    let mut truncated_rows = false;
    let mut truncated_cols = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == '"' && at_field_start {
            in_quotes = true;
            at_field_start = false;
            row_started = true;
            continue;
        }
        if c == delimiter {
            if row.len() < max_cols {
                row.push(std::mem::take(&mut field));
            } else {
                field.clear();
                truncated_cols = true;
            }
            at_field_start = true;
            row_started = true;
            continue;
        }
        if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            if row.len() < max_cols {
                row.push(std::mem::take(&mut field));
            } else {
                field.clear();
                truncated_cols = true;
            }
            if rows.len() < max_rows {
                rows.push(std::mem::take(&mut row));
            } else {
                truncated_rows = true;
                break;
            }
            at_field_start = true;
            row_started = false;
            continue;
        }
        field.push(c);
        at_field_start = false;
        row_started = true;
    }
    if row_started || !field.is_empty() || !row.is_empty() {
        if row.len() < max_cols {
            row.push(field);
        } else {
            truncated_cols = true;
        }
        if rows.len() < max_rows {
            rows.push(row);
        } else {
            truncated_rows = true;
        }
    }
    Table { rows, truncated_rows, truncated_cols }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_fields_commas_and_escaped_quotes() {
        let text = "name,note\n\"Alice\",\"hello, world\"\n\"Bob\",\"say \"\"hi\"\"\"\n";
        let t = parse_table(text, ',', 100, 10);
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.rows[0], vec!["name", "note"]);
        assert_eq!(t.rows[1], vec!["Alice", "hello, world"]);
        assert_eq!(t.rows[2], vec!["Bob", "say \"hi\""]);
        assert!(!t.truncated_rows && !t.truncated_cols);
        assert_eq!(t.cols(), 2);
    }

    #[test]
    fn keeps_newlines_inside_quoted_cells_and_handles_crlf() {
        let text = "a,b\r\n\"line1\nline2\",x\r\n";
        let t = parse_table(text, ',', 10, 10);
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[1], vec!["line1\nline2", "x"]);
    }

    #[test]
    fn parses_tsv_and_empty_cells() {
        let t = parse_table("a\t\tc\n1\t2\t3\n", '\t', 10, 10);
        assert_eq!(t.rows[0], vec!["a", "", "c"]);
        assert_eq!(t.rows[1], vec!["1", "2", "3"]);
    }

    #[test]
    fn trailing_newline_adds_no_phantom_row_and_empty_text_is_empty() {
        assert_eq!(parse_table("a,b\n", ',', 10, 10).rows, vec![vec!["a", "b"]]);
        assert!(parse_table("", ',', 10, 10).rows.is_empty());
        assert_eq!(parse_table("a,", ',', 10, 10).rows, vec![vec!["a", ""]]);
    }

    #[test]
    fn caps_rows_and_reports_truncation() {
        let t = parse_table("h\n1\n2\n3\n", ',', 2, 10);
        assert_eq!(t.rows, vec![vec!["h"], vec!["1"]]);
        assert!(t.truncated_rows);
        let c = parse_table("a,b,c\n", ',', 10, 2);
        assert_eq!(c.rows, vec![vec!["a", "b"]]);
        assert!(c.truncated_cols);
        assert!(!c.truncated_rows);
    }
}
