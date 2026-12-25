//! 命令行参数解析（`liditor path[:line[:col]]`、`liditor -` 读取标准输入）。
//!
//! Rune 的工具参数（`--script` / `--tree` / `--at` 等）先由 `rune::extra_args()` 剥离，这里只处理
//! 剩下的应用位置参数。解析与工作区根选择都是纯函数，便于单测。

use std::path::{Path, PathBuf};

use crate::app::App;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OpenArg {
    /// 从标准输入读取全部内容到未命名缓冲区。
    Stdin,
    /// 打开文件并可选跳到 1 起的行/列。
    File { path: String, line: Option<usize>, col: Option<usize> },
}

/// 应用自己的命令行参数：非测试构建下是 Rune 未识别的进程参数；测试构建恒为空，
/// 避免 `cargo test <过滤词>` 的位置参数被当成要打开的文件。
#[cfg(not(test))]
pub(crate) fn app_args() -> &'static [String] {
    rune::extra_args()
}

#[cfg(test)]
pub(crate) fn app_args() -> &'static [String] {
    &[]
}

/// 从参数表提取打开目标：跳过 `--foo` 等选项（单独的 `-` 表示标准输入）。
pub(crate) fn parse_open_args(args: &[String]) -> Vec<OpenArg> {
    args.iter()
        .filter(|a| !a.is_empty())
        .filter(|a| *a == "-" || !a.starts_with('-'))
        .map(|a| {
            if a == "-" {
                OpenArg::Stdin
            } else {
                let (path, line, col) = split_line_col(a);
                OpenArg::File { path, line, col }
            }
        })
        .collect()
}

/// 从右侧剥掉最多两段 `:<十进制数字>`：`file:12:3` → `(file, 12, 3)`，`file:12` → `(file, 12, None)`。
/// `C:\dir\a.rs:12` 只剥掉 `:12`，盘符 `C:` 后不是纯数字，不会被误认。
fn split_line_col(raw: &str) -> (String, Option<usize>, Option<usize>) {
    fn strip_num(s: &str) -> Option<(&str, usize)> {
        let (head, tail) = s.rsplit_once(':')?;
        if head.is_empty() || tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        tail.parse::<usize>().ok().map(|n| (head, n))
    }
    let Some((rest, last)) = strip_num(raw) else {
        return (raw.to_string(), None, None);
    };
    match strip_num(rest) {
        Some((path, line)) if !path.is_empty() => (path.to_string(), Some(line), Some(last)),
        _ => (rest.to_string(), Some(last), None),
    }
}

/// 没设 `LIDITOR_ROOT`/`EDITOR_ROOT` 时，从位置参数推断工作区根：
/// 目录目标 → 该目录；文件在 cwd 之外 → 文件父目录；文件在 cwd 之内或没有文件目标 → cwd。
pub(crate) fn resolve_root(env_root: Option<PathBuf>, cwd: PathBuf, args: &[OpenArg]) -> PathBuf {
    if let Some(root) = env_root {
        return root;
    }
    let Some(OpenArg::File { path, .. }) = args.iter().find(|a| matches!(a, OpenArg::File { .. })) else {
        return cwd;
    };
    if path == "." {
        return cwd;
    }
    let target = Path::new(path);
    let abs = if target.is_absolute() { target.to_path_buf() } else { cwd.join(target) };
    if abs.is_dir() {
        return abs;
    }
    if abs.starts_with(&cwd) {
        return cwd;
    }
    abs.parent().map(Path::to_path_buf).unwrap_or(cwd)
}

impl App {
    /// 依次打开命令行给出的目标（文件或 `-` 标准输入），有行号则跳到最后一个带行号的文件位置。
    pub(crate) fn open_cli_targets(&mut self, args: &[OpenArg], cwd: &Path) {
        let mut jump: Option<(usize, usize)> = None;
        for arg in args {
            match arg {
                OpenArg::Stdin => {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    if std::io::stdin().read_to_end(&mut bytes).is_err() {
                        bytes.clear();
                    }
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    self.new_doc_with(text, None);
                    jump = None;
                }
                OpenArg::File { path, line, col } => {
                    let p = if Path::new(path).is_absolute() { PathBuf::from(path) } else { cwd.join(path) };
                    self.open(&p);
                    let opened = self.docs.get(self.active).and_then(|d| d.path.as_deref()) == Some(p.as_path());
                    jump = if opened { line.map(|l| (l, col.unwrap_or(1))) } else { None };
                }
            }
        }
        if let Some((line, col)) = jump {
            self.goto_line_col(line, col);
            self.cli_scroll = Some((line.saturating_sub(1), 2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn splits_line_and_column_suffixes() {
        assert_eq!(split_line_col("src/main.rs:12:3"), ("src/main.rs".into(), Some(12), Some(3)));
        assert_eq!(split_line_col("src/main.rs:12"), ("src/main.rs".into(), Some(12), None));
        assert_eq!(split_line_col("src/main.rs"), ("src/main.rs".into(), None, None));
        assert_eq!(split_line_col("a:b.rs"), ("a:b.rs".into(), None, None));
        assert_eq!(split_line_col("notes:final.rs:7"), ("notes:final.rs".into(), Some(7), None));
    }

    #[test]
    fn keeps_windows_drive_colons() {
        assert_eq!(split_line_col(r"C:\proj\src\main.rs:12:3"), (r"C:\proj\src\main.rs".into(), Some(12), Some(3)));
        assert_eq!(split_line_col(r"C:\proj\src\main.rs"), (r"C:\proj\src\main.rs".into(), None, None));
    }

    #[test]
    fn parse_open_args_skips_flags_but_keeps_stdin() {
        let got = parse_open_args(&args(&["--diag", "src/a.rs:5:2", "-", "-V"]));
        assert_eq!(
            got,
            vec![
                OpenArg::File { path: "src/a.rs".into(), line: Some(5), col: Some(2) },
                OpenArg::Stdin,
            ]
        );
        assert!(parse_open_args(&[]).is_empty());
    }

    #[test]
    fn resolve_root_prefers_env_and_handles_dir_file_and_fallback() {
        let cwd = PathBuf::from("/work/proj");
        assert_eq!(resolve_root(Some(PathBuf::from("/env/root")), cwd.clone(), &[]), PathBuf::from("/env/root"));
        assert_eq!(resolve_root(None, cwd.clone(), &[]), cwd);
        let inside = parse_open_args(&args(&["src/main.rs:4"]));
        assert_eq!(resolve_root(None, cwd.clone(), &inside), cwd);
        let outside = parse_open_args(&args(&["/other/proj/src/main.rs"]));
        assert_eq!(resolve_root(None, cwd.clone(), &outside), PathBuf::from("/other/proj/src"));

        let dir = std::env::temp_dir().join(format!("liditor-cli-root-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let as_dir = parse_open_args(&args(&[dir.to_str().unwrap()]));
        assert_eq!(resolve_root(None, cwd, &as_dir), dir);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
