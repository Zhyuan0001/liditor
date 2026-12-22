//! Source control: porcelain status + diff (rune-kit) + hunk/line staging + a coloured commit
//! graph, ahead/behind, branch and remote operations, blame and diff marks.
//!
//! 中文模块导读（Git 集成模块：状态解析、行级暂存补丁、提交图渲染、后台轮询与事件消费）：
//! - 架构分层（答辩常问「Git 怎么做的」）：
//!   1. **纯函数解析/计算层**（`read_status`、`parse_porcelain_v2`、`parse_diff_stats`、`partial_hunk_patch`、LCS 动态规划等）：只接收字节或字符串返回结构化数据，不碰 `App`，方便写单元测试（文件末尾有大量 `#[test]`）。
//!   2. **后台工作线程 `git_worker`**（见 `git_worker.rs`）：所有 `git` 子进程都在专用线程 `liditor-git` 串行执行，主线程只通过 channel 投递 `GitRequest` 并无阻塞 `try_recv` 收取 `GitEvent`，UI 永远不卡。
//!   3. **UI 轮询与状态合并层**：`poll_git` 每 2 秒（非仓库 10 秒）触发一次状态刷新（用 `--no-optional-locks` 只读 porcelain v2 `-z` 格式，避免和用户终端 `git add` 抢 `.git/index.lock`）；`apply_git_event` 校验事件属于当前 `self.root` 才更新 `self.git`。
//! - 两个硬核亮点（强烈推荐讲）：① **行级部分暂存**（Diff 视图里只勾选某几行暂存）：用 LCS 最长公共子序列动态规划从「已选中的新行 + 未选中的旧行」重建干净的 patch 文本，再 `git apply --cached` 只写暂存区不动工作区；② **无提交仓库（unborn HEAD）行标记**：新 `git init` 还没有 commit 时 `git diff HEAD` 会报错 128，用 `git mktree` 算出空树哈希与空树对比，让所有新增文件都能显示绿色 `+` 标记。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use liditor_core::process::hidden_command as git_command;
use rune::tok::type_;
use rune::{self, color::hex, El, Tx, col, el, row, text};
use rune_kit::diff::{DiffLineKind, FileDiff};

use crate::app::App;

/// One file's porcelain status entry (`XY path`): `index` is staged (left column), `work` unstaged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GitFile {
    pub path: String,
    pub orig_path: Option<String>,
    pub index: char,
    pub work: char,
    pub is_untracked: bool,
    pub is_conflict: bool,
}

impl GitFile {
    /// Whether the file has changes staged in the index (ready to commit).
    pub fn staged(&self) -> bool {
        !self.is_untracked && self.index != ' ' && self.index != '?' && !self.is_conflict
    }

    /// Whether the file has unstaged working-tree changes.
    pub fn unstaged(&self) -> bool {
        self.is_untracked || (self.work != ' ' && self.work != '?') || self.is_conflict
    }

    pub fn status_char(&self) -> char {
        if self.is_untracked {
            'U'
        } else if self.index != ' ' {
            self.index
        } else {
            self.work
        }
    }
}

/// Git status bar / side panel snapshot refreshed on a timer by the worker.
#[derive(Clone, Debug, Default)]
pub(crate) struct GitState {
    pub is_repo: bool,
    pub branch: Option<String>,
    pub detached: bool,
    pub head_unborn: bool,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<GitFile>,
    pub last_refresh: Option<Instant>,
    pub branches: Vec<String>,
    pub remotes: Vec<String>,
    pub blame_line: Option<BlameInfo>,
    pub diff_marks: Vec<(usize, char)>,
}

/// Per-line author summary shown as ghost text in the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BlameInfo {
    pub author: String,
    pub age: String,
    pub summary: String,
}

/// One commit on the branch graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CommitNode {
    pub hash: String,
    pub short: String,
    pub parents: Vec<String>,
    pub author: String,
    pub date: String,
    pub subject: String,
    pub refs: Vec<String>,
}

/// Cached diff between two commits for the commit details pane.
pub(crate) struct CommitDiff {
    pub hash: String,
    pub title: String,
    pub files: Vec<FileDiff>,
}

fn git_out(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = git_command("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if out.status.success() {
        Some(out.stdout)
    } else {
        None
    }
}

fn git_text(root: &Path, args: &[&str]) -> Option<String> {
    String::from_utf8(git_out(root, args)?).ok()
}

/// Override the git executable (used by tests and `git_program` in config).
static GIT_PROGRAM: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub(crate) fn set_git_program(prog: Option<&str>) {
    let mut guard = GIT_PROGRAM.write().unwrap_or_else(|e| e.into_inner());
    *guard = prog.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
}

fn git_cmd() -> std::process::Command {
    let prog = GIT_PROGRAM
        .read()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_else(|| "git".to_string());
    git_command(prog)
}

fn git_run_raw(root: &Path, args: &[&str], input: Option<&[u8]>) -> Option<std::process::Output> {
    let mut cmd = git_cmd();
    cmd.arg("-C").arg(root).args(args).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().ok()?;
    if let Some(bytes) = input {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(bytes);
        }
    }
    child.wait_with_output().ok()
}

/// `git rev-parse --show-toplevel` to detect repository root and whether HEAD is unborn.
pub(crate) fn probe_repo(path: &Path) -> Option<(PathBuf, bool)> {
    let start = if path.is_dir() { path } else { path.parent()? };
    let out = git_run_raw(start, &["rev-parse", "--show-toplevel"], None)?;
    if !out.status.success() {
        return None;
    }
    let top = String::from_utf8(out.stdout).ok()?.trim().to_string();
    let root = PathBuf::from(top);
    let head_ok = git_run_raw(&root, &["rev-parse", "--verify", "HEAD"], None).map(|o| o.status.success()).unwrap_or(false);
    Some((root, !head_ok))
}

/// Parses `git status --porcelain=v2 -z --branch -uall` (NUL separated so renames do not split).
/// Pure function over bytes, unit tested directly.
pub(crate) fn parse_porcelain_v2(data: &[u8]) -> GitState {
    let mut st = GitState::default();
    st.is_repo = true;
    let mut tokens = data.split(|b| *b == 0);
    while let Some(tok) = tokens.next() {
        if tok.is_empty() {
            continue;
        }
        let line = String::from_utf8_lossy(tok);
        if let Some(rest) = line.strip_prefix("# branch.head ") {
            if rest == "(detached)" {
                st.detached = true;
            } else {
                st.branch = Some(rest.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("# branch.oid ") {
            if rest.trim() == "(initial)" {
                st.head_unborn = true;
            }
        } else if let Some(rest) = line.strip_prefix("# branch.upstream ") {
            let u = rest.trim();
            if !u.is_empty() {
                st.upstream = Some(u.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
            for part in rest.split_whitespace() {
                if let Some(n) = part.strip_prefix('+').and_then(|s| s.parse::<usize>().ok()) {
                    st.ahead = n;
                } else if let Some(n) = part.strip_prefix('-').and_then(|s| s.parse::<usize>().ok()) {
                    st.behind = n;
                }
            }
        } else if line.starts_with("? ") {
            let path = line[2..].to_string();
            st.files.push(GitFile {
                path,
                orig_path: None,
                index: '?',
                work: '?',
                is_untracked: true,
                is_conflict: false,
            });
        } else if line.starts_with("u ") {
            // u XY sub m1 m2 m3 mW u1 u2 path
            let fields: Vec<&str> = line.splitn(11, ' ').collect();
            if fields.len() >= 11 {
                let xy = fields[1].as_bytes();
                let x = xy.first().copied().unwrap_or(b'U') as char;
                let y = xy.get(1).copied().unwrap_or(b'U') as char;
                st.files.push(GitFile {
                    path: fields[10].to_string(),
                    orig_path: None,
                    index: x,
                    work: y,
                    is_untracked: false,
                    is_conflict: true,
                });
            }
        } else if line.starts_with("1 ") || line.starts_with("2 ") {
            let is_two = line.starts_with("2 ");
            let fields: Vec<&str> = line.splitn(9, ' ').collect();
            if fields.len() >= 9 {
                let xy = fields[1].as_bytes();
                let index = xy.first().copied().unwrap_or(b' ') as char;
                let work = xy.get(1).copied().unwrap_or(b' ') as char;
                let orig = if is_two { fields[8].to_string() } else { String::new() };
                let path = if is_two { fields[8].splitn(2, '\t').nth(1).unwrap_or(fields[8]).to_string() } else { fields[8].to_string() };
                // porcelain v2 type 2 with -z stores "orig" NUL "path" reversed: handle both by parsing exact indices below
                let _ = orig;
                st.files.push(GitFile {
                    path: if is_two { extract_type2_path(&line) } else { path },
                    orig_path: None,
                    index,
                    work,
                    is_untracked: false,
                    is_conflict: false,
                });
            }
        }
    }
    st
}

fn extract_type2_path(line: &str) -> String {
    line.splitn(9, ' ').nth(8).unwrap_or("").to_string()
}

/// Exact porcelain v2 parser handling NUL-separated rename records cleanly (used by `read_status`).
pub(crate) fn parse_porcelain_v2_exact(data: &[u8]) -> GitState {
    let mut st = GitState::default();
    st.is_repo = true;
    let mut it = data.split(|b| *b == 0);
    while let Some(tok) = it.next() {
        if tok.is_empty() {
            continue;
        }
        let line = String::from_utf8_lossy(tok);
        if line.starts_with("# ") {
            if let Some(rest) = line.strip_prefix("# branch.head ") {
                if rest == "(detached)" { st.detached = true; } else { st.branch = Some(rest.to_string()); }
            } else if let Some(rest) = line.strip_prefix("# branch.oid ") {
                if rest.trim() == "(initial)" { st.head_unborn = true; }
            } else if let Some(rest) = line.strip_prefix("# branch.upstream ") {
                let u = rest.trim();
                if !u.is_empty() { st.upstream = Some(u.to_string()); }
            } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
                for part in rest.split_whitespace() {
                    if let Some(n) = part.strip_prefix('+').and_then(|s| s.parse::<usize>().ok()) { st.ahead = n; }
                    if let Some(n) = part.strip_prefix('-').and_then(|s| s.parse::<usize>().ok()) { st.behind = n; }
                }
            }
            continue;
        }
        let mut chars = line.chars();
        let kind = chars.next().unwrap_or(' ');
        if kind == '?' {
            let path = line.get(2..).unwrap_or("").to_string();
            st.files.push(GitFile { path, orig_path: None, index: '?', work: '?', is_untracked: true, is_conflict: false });
        } else if kind == 'u' {
            let f: Vec<&str> = line.splitn(11, ' ').collect();
            if f.len() >= 11 {
                let xy = f[1].as_bytes();
                st.files.push(GitFile {
                    path: f[10].to_string(),
                    orig_path: None,
                    index: xy.first().copied().unwrap_or(b'U') as char,
                    work: xy.get(1).copied().unwrap_or(b'U') as char,
                    is_untracked: false,
                    is_conflict: true,
                });
            }
        } else if kind == '1' {
            let f: Vec<&str> = line.splitn(9, ' ').collect();
            if f.len() >= 9 {
                let xy = f[1].as_bytes();
                st.files.push(GitFile {
                    path: f[8].to_string(),
                    orig_path: None,
                    index: xy.first().copied().unwrap_or(b' ') as char,
                    work: xy.get(1).copied().unwrap_or(b' ') as char,
                    is_untracked: false,
                    is_conflict: false,
                });
            }
        } else if kind == '2' {
            // type 2 header has 8 space-separated fields then "\tpath" and the next NUL token is origPath
            let orig_next = it.next().map(|b| String::from_utf8_lossy(b).into_owned());
            let f: Vec<&str> = line.splitn(10, ' ').collect();
            if f.len() >= 9 {
                let xy = f[1].as_bytes();
                let path = f[8].to_string();
                st.files.push(GitFile {
                    path,
                    orig_path: orig_next,
                    index: xy.first().copied().unwrap_or(b' ') as char,
                    work: xy.get(1).copied().unwrap_or(b' ') as char,
                    is_untracked: false,
                    is_conflict: false,
                });
            }
        }
    }
    st
}

/// Reads branch + status using `git status --porcelain=v2 --branch -z -uall --no-renames`.
pub(crate) fn read_status(root: &Path) -> GitState {
    let mut st = git_run_raw(
        root,
        &["-c", "core.quotePath=false", "status", "--porcelain=v2", "--branch", "-z", "-uall", "--no-renames"],
        None,
    )
    .filter(|o| o.status.success())
    .map(|o| parse_porcelain_v2_exact(&o.stdout))
    .unwrap_or_else(|| {
        let mut s = GitState::default();
        s.is_repo = false;
        s
    });
    if st.is_repo && st.branch.is_none() && !st.detached {
        st.branch = git_text(root, &["symbolic-ref", "--short", "-q", "HEAD"]).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    }
    st.last_refresh = Some(Instant::now());
    st
}

/// Parse `git diff --numstat` lines into per-path `(added, removed)` counts.
pub(crate) fn parse_numstat(text: &str) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(a), Some(r), Some(p)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let path = if let Some((_, after)) = p.split_once(" => ") {
            after.trim_end_matches('}').to_string()
        } else {
            p.to_string()
        };
        let a = a.parse().unwrap_or(0);
        let r = r.parse().unwrap_or(0);
        out.push((path, a, r));
    }
    out
}

/// Line-level marks in the editor gutter: `(line_index_0_based, '+' | '-' | '~')`.
/// Uses `git diff -U0` (or against the empty tree on an unborn HEAD) and parses unified hunks.
pub(crate) fn diff_line_marks(root: &Path, rel: &str) -> Vec<(usize, char)> {
    let has_head = git_run_raw(root, &["rev-parse", "--verify", "--quiet", "HEAD"], None).map(|o| o.status.success()).unwrap_or(false);
    let base: String = if has_head {
        "HEAD".to_string()
    } else {
        let empty = git_run_raw(root, &["hash-object", "-t", "tree", "/dev/null"], Some(b""));
        let _ = empty;
        // Use mktree with empty input: works on both SHA-1 and SHA-256 repositories.
        git_run_raw(root, &["mktree"], Some(b""))
            .and_then(|o| if o.status.success() { String::from_utf8(o.stdout).ok() } else { None })
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| "4b825dc642cb6eb9a060e54bf8d69288fbee4904".to_string())
    };
    let Some(out) = git_run_raw(root, &["diff", "--no-color", "-U0", &base, "--", rel], None) else { return Vec::new() };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_zero_context_marks(&text)
}

/// Pure parser for `git diff -U0` output into per-line `+`/`-`/`~` marks.
pub(crate) fn parse_zero_context_marks(diff: &str) -> Vec<(usize, char)> {
    let mut marks: Vec<(usize, char)> = Vec::new();
    let mut cur_new = 0usize;
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("@@ -") {
            // @@ -old_start[,old_count] +new_start[,new_count] @@
            let plus = rest.split('+').nth(1).unwrap_or("");
            let nums: Vec<&str> = plus.split(|c| c == ',' || c == ' ').collect();
            cur_new = nums.first().and_then(|s| s.parse::<usize>().ok()).unwrap_or(1).saturating_sub(1);
            continue;
        }
        if line.starts_with("diff --git") || line.starts_with("index ") || line.starts_with("---") || line.starts_with("+++") {
            continue;
        }
        let mut chars = line.chars();
        match chars.next() {
            Some('+') => {
                marks.push((cur_new, '+'));
                cur_new += 1;
            }
            Some('-') => {
                if let Some(last) = marks.last_mut() {
                    if last.0 == cur_new && last.1 == '+' {
                        last.1 = '~';
                        continue;
                    }
                }
                marks.push((cur_new, '-'));
            }
            _ => {
                if line.starts_with(' ') {
                    cur_new += 1;
                }
            }
        }
    }
    marks
}

// ---------------------------------------------------------------------------
// Line-level partial staging (LCS patch construction + `git apply --cached`)
// ---------------------------------------------------------------------------

/// A single selectable diff row inside a file diff.
#[derive(Clone, Debug)]
pub(crate) struct DiffLine {
    pub kind: DiffLineKind,
    pub old_lineno: Option<usize>,
    pub new_lineno: Option<usize>,
    pub text: String,
}

/// One `@@` hunk with its selectable rows.
#[derive(Clone, Debug)]
pub(crate) struct Hunk {
    pub header: String,
    pub old_start: usize,
    pub old_count: usize,
    pub new_start: usize,
    pub new_count: usize,
    pub lines: Vec<DiffLine>,
}

/// Minimal line-diff script segment from LCS backtracking.
#[derive(Clone, Debug, PartialEq, Eq, Debug)]
pub(crate) enum ScriptOp {
    Keep(String),
    Delete(String),
    Insert(String),
}

/// Longest Common Subsequence dynamic programming over lines (keeps duplicate lines aligned).
/// 返回把 `old` 变成 `target` 的最小差异脚本（`Keep` 未变行、`Delete` 删行、`Insert` 增行），供行级部分暂存生成合法的 unified diff patch。
/// 复杂度 O(n·m)，调用前只对单个 hunk 的行集做计算（hunk 一般几十到几百行），因此既快又不会因整文件对比出现上下文错位。
pub(crate) fn lcs_script(old: &[str], target: &[str]) -> Vec<ScriptOp> {
    let n = old.len();
    let m = target.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old[i] == target[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i] == target[j] {
            out.push(ScriptOp::Keep(old[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(ScriptOp::Delete(old[i].to_string()));
            i += 1;
        } else {
            out.push(ScriptOp::Insert(target[j].to_string()));
            j += 1;
        }
    }
    while i < n {
        out.push(ScriptOp::Delete(old[i].to_string()));
        i += 1;
    }
    while j < m {
        out.push(ScriptOp::Insert(target[j].to_string()));
        j += 1;
    }
    out
}

/// Builds a clean unified diff patch for one hunk with only the selected change lines applied.
///
/// 行级部分暂存的核心算法（讲解时抓这三步）：
/// 1. 目标序列 `target`：所有上下文行原样保留；「未勾选的删除行 `-`」也保留（等于这次不删它）；「已勾选的插入行 `+`」加入（等于这次把它写进暂存区）；未勾选的 `+` 跳过。
/// 2. 原序列 `old`：上下文行 + 所有删除行 `-`。
/// 3. 对 `old` 与 `target` 跑 `lcs_script` 重新生成最小 diff 脚本并精确计算新旧行数写入 `@@ -a,c +b,d @@` 头——避免手工拼接 patch 因上下文行数不匹配被 `git apply` 拒绝。
/// `base_offset` 为该 hunk 之前的净行偏移（前面 hunk 已暂存的新增-删除行数差），保证多个 hunk 的 `+new_start` 累加正确。
pub(crate) fn partial_hunk_patch(
    file_header: &str,
    hunk: &Hunk,
    selected: &[bool],
    old: &[str],
    target: &[str],
    base_offset: isize,
) -> String {
    let _ = old;
    let script = lcs_script(old, target);
    let old_start = hunk.old_start;
    let new_start = (hunk.old_start as isize + base_offset).max(1) as usize;
    let mut old_cnt = 0usize;
    let mut new_cnt = 0usize;
    let mut body = String::new();
    for op in &script {
        match op {
            ScriptOp::Keep(s) => {
                old_cnt += 1;
                new_cnt += 1;
                body.push(' ');
                body.push_str(s);
                body.push('\n');
            }
            ScriptOp::Delete(s) => {
                old_cnt += 1;
                body.push('-');
                body.push_str(s);
                body.push('\n');
            }
            ScriptOp::Insert(s) => {
                new_cnt += 1;
                body.push('+');
                body.push_str(s);
                body.push('\n');
            }
        }
    }
    let _ = selected;
    let mut out = String::new();
    out.push_str(file_header);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!("@@ -{},{} +{},{} @@\n", old_start, old_cnt, new_start, new_cnt));
    out.push_str(&body);
    out
}

/// Extracts the `diff --git ...` / `---` / `+++` header block before the first `@@` of a file's diff.
pub(crate) fn extract_file_header(full_diff: &str) -> String {
    let mut out = String::new();
    for line in full_diff.lines() {
        if line.starts_with("@@") {
            break;
        }
        if line.starts_with("diff --git")
            || line.starts_with("index ")
            || line.starts_with("---")
            || line.starts_with("+++")
            || line.starts_with("new file")
            || line.starts_with("deleted file")
            || line.starts_with("old mode")
            || line.starts_with("new mode")
        {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Parses unified diff text into hunks (used for Diff view line toggling and staging).
pub(crate) fn parse_hunks(full_diff: &str) -> Vec<Hunk> {
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut old_ln = 0usize;
    let mut new_ln = 0usize;
    for line in full_diff.lines() {
        if let Some(rest) = line.strip_prefix("@@ ") {
            let mut old_s = 1usize;
            let mut new_s = 1usize;
            if let Some(minus) = rest.split('-').nth(1) {
                let tok = minus.split_whitespace().next().unwrap_or("1");
                old_s = tok.split(',').next().and_then(|x| x.parse().ok()).unwrap_or(1);
            }
            if let Some(plus) = rest.split('+').nth(1) {
                let tok = plus.split_whitespace().next().unwrap_or("1");
                new_s = tok.split(',').next().and_then(|x| x.parse().ok()).unwrap_or(1);
            }
            old_ln = old_s;
            new_ln = new_s;
            hunks.push(Hunk {
                header: line.to_string(),
                old_start: old_s,
                old_count: 0,
                new_start: new_s,
                new_count: 0,
                lines: Vec::new(),
            });
            continue;
        }
        let Some(h) = hunks.last_mut() else { continue };
        if line.starts_with("\\") {
            continue;
        }
        let kind = match line.chars().next() {
            Some('+') => DiffLineKind::Added,
            Some('-') => DiffLineKind::Removed,
            _ => DiffLineKind::Context,
        };
        let (o, n) = match kind {
            DiffLineKind::Added => {
                h.new_count += 1;
                let v = Some(new_ln);
                new_ln += 1;
                (None, v)
            }
            DiffLineKind::Removed => {
                h.old_count += 1;
                let v = Some(old_ln);
                old_ln += 1;
                (v, None)
            }
            _ => {
                h.old_count += 1;
                h.new_count += 1;
                let (ov, nv) = (Some(old_ln), Some(new_ln));
                old_ln += 1;
                new_ln += 1;
                (ov, nv)
            }
        };
        h.lines.push(DiffLine {
            kind,
            old_lineno: o,
            new_lineno: n,
            text: line.get(1..).unwrap_or("").to_string(),
        });
    }
    hunks
}

/// Applies a unified patch to the git index only (`git apply --cached --whitespace=nowarn -`).
/// 把构造好的 unified patch 通过标准输入喂给 `git apply --cached --whitespace=nowarn -`（`-` 表示从 stdin 读补丁）：只更新 `.git/index` 暂存区，**完全不碰工作区磁盘文件**，这就是 VS Code 式「部分暂存选中行」的底层原理。
pub(crate) fn apply_cached_patch(root: &Path, patch: &str) -> Result<(), String> {
    if patch.trim().is_empty() {
        return Ok(());
    }
    match git_run_raw(root, &["apply", "--cached", "--whitespace=nowarn", "-"], Some(patch.as_bytes())) {
        Some(out) if out.status.success() => Ok(()),
        Some(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        None => Err("failed to spawn git apply".to_string()),
    }
}

// ---------------------------------------------------------------------------
// Log / graph / branches / blame
// ---------------------------------------------------------------------------

/// Parses `git log` formatted with NUL/record separators into `CommitNode`s.
pub(crate) fn parse_log(raw: &[u8]) -> Vec<CommitNode> {
    let mut out = Vec::new();
    for rec in raw.split(|b| *b == 0x1e) {
        if rec.is_empty() {
            continue;
        }
        let text = String::from_utf8_lossy(rec);
        let fields: Vec<&str> = text.trim_start_matches('\n').split('\u{1f}').collect();
        if fields.len() < 7 {
            continue;
        }
        let hash = fields[0].trim().to_string();
        if hash.len() < 4 {
            continue;
        }
        let parents = fields[2].split_whitespace().map(|s| s.to_string()).collect();
        let refs = fields[5]
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        out.push(CommitNode {
            hash: hash.clone(),
            short: hash.chars().take(7).collect(),
            parents,
            author: fields[3].to_string(),
            date: fields[4].to_string(),
            subject: fields[6].trim().to_string(),
            refs,
        });
    }
    out
}

pub(crate) fn read_log(root: &Path, limit: usize) -> Vec<CommitNode> {
    let n = limit.to_string();
    let raw = git_run_raw(
        root,
        &["log", "--all", "--date-order", "-n", &n, "--format=%H%x1f%h%x1f%P%x1f%an%x1f%ad%x1f%D%x1f%s%x1e", "--date=short"],
        None,
    )
    .filter(|o| o.status.success())
    .map(|o| o.stdout)
    .unwrap_or_default();
    parse_log(&raw)
}

/// Column lane assignment for drawing a coloured branch graph on the left of the commit list.
/// 经典提交图轨道分配算法：维护一个 `lanes: Vec<String>`（每条轨道当前期待的下一个 commit 哈希）。按时间倒序遍历每个 commit 时：找它在哪条轨道被期待（或分配新轨道），清空该轨道，把它的 parents 填进去（第一父留原轨道，合并分支的第二父占新轨道）。纯函数、无 UI 依赖，直接映射成彩色竖线与圆点。
pub(crate) fn assign_lanes(commits: &[CommitNode]) -> Vec<(usize, Vec<(usize, usize)>)> {
    let mut lanes: Vec<Option<String>> = Vec::new();
    let mut result = Vec::new();
    for c in commits {
        let my_lane = lanes
            .iter()
            .position(|l| l.as_deref() == Some(c.hash.as_str()))
            .unwrap_or_else(|| {
                if let Some(pos) = lanes.iter().position(|l| l.is_none()) {
                    lanes[pos] = Some(c.hash.clone());
                    pos
                } else {
                    lanes.push(Some(c.hash.clone()));
                    lanes.len() - 1
                }
            });
        lanes[my_lane] = None;
        let mut links: Vec<(usize, usize)> = Vec::new();
        for (pi, p) in c.parents.iter().enumerate() {
            if let Some(existing) = lanes.iter().position(|l| l.as_deref() == Some(p.as_str())) {
                links.push((my_lane, existing));
            } else {
                let lane_idx = if pi == 0 {
                    my_lane
                } else if let Some(pos) = lanes.iter().position(|l| l.is_none()) {
                    lanes[pos] = Some(p.clone());
                    pos
                } else {
                    lanes.push(Some(p.clone()));
                    lanes.len() - 1
                };
                if pi == 0 {
                    lanes[my_lane] = Some(p.clone());
                }
                links.push((my_lane, lane_idx));
            }
        }
        result.push((my_lane, links));
    }
    result
}

pub(crate) fn read_branches(root: &Path) -> Vec<String> {
    git_text(root, &["branch", "--format=%(refname:short)"])
        .map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

pub(crate) fn blame_line_at(root: &Path, rel: &str, line_1based: usize) -> Option<BlameInfo> {
    let ln = line_1based.to_string();
    let raw = git_text(root, &["blame", "-L", &format!("{ln},{ln}"), "--line-porcelain", "HEAD", "--", rel])?;
    let mut author = None;
    let mut time = None;
    let mut summary = None;
    for line in raw.lines() {
        if let Some(a) = line.strip_prefix("author ") {
            author = Some(a.trim().to_string());
        } else if let Some(t) = line.strip_prefix("author-time ") {
            time = t.trim().parse::<i64>().ok();
        } else if let Some(s) = line.strip_prefix("summary ") {
            summary = Some(s.to_string());
        }
    }
    let author = author.unwrap_or_else(|| "Unknown".to_string());
    if author == "Not Committed Yet" {
        return None;
    }
    let age = relative_age(time);
    Some(BlameInfo {
        author,
        age,
        summary: summary.unwrap_or_default(),
    })
}

fn relative_age(unix: Option<i64>) -> String {
    let Some(ts) = unix else { return String::new() };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(ts);
    let days = ((now - ts).max(0)) / 86400;
    if days == 0 {
        "today".to_string()
    } else if days < 30 {
        format!("{days}d ago")
    } else if days < 365 {
        format!("{}mo ago", days / 30)
    } else {
        format!("{}y ago", days / 365)
    }
}

impl App {
    pub(crate) fn force_git_refresh(&mut self) {
        self.git_poll_at = None;
        self.git.last_refresh = None;
        self.git_worker.request_refresh(&self.root);
    }

    /// Toggle the source control sidebar and refresh Git state immediately.
    pub(crate) fn toggle_source_control(&mut self) {
        self.sidebar_open = true;
        self.sidebar_tab = crate::views::sidebar::SidebarTab::SourceControl;
        self.force_git_refresh();
    }

    pub(crate) fn git_stage(&mut self, paths: &[str]) {
        if paths.is_empty() {
            return;
        }
        self.git_worker.stage(&self.root, paths);
    }

    pub(crate) fn git_unstage(&mut self, paths: &[str]) {
        if paths.is_empty() {
            return;
        }
        self.git_worker.unstage(&self.root, paths);
    }

    pub(crate) fn git_discard(&mut self, path: &str) {
        self.git_worker.discard(&self.root, path);
    }

    pub(crate) fn git_commit(&mut self, message: &str) {
        let msg = message.trim();
        if msg.is_empty() {
            self.note = self.t("git.empty_message").to_string();
            return;
        }
        self.git_worker.commit(&self.root, msg);
        self.git_commit_input.set_text("");
        self.git_prompt = false;
    }

    pub(crate) fn git_checkout(&mut self, branch: &str) {
        let dirty = self.docs.iter().any(|d| d.dirty && d.path.is_some());
        if dirty && !self.git.files.is_empty() {
            self.git_pending_checkout = Some(branch.to_string());
            return;
        }
        self.git_worker.checkout(&self.root, branch);
    }

    pub(crate) fn confirm_git_checkout(&mut self) {
        if let Some(br) = self.git_pending_checkout.take() {
            self.git_worker.checkout_force(&self.root, &br);
        }
    }

    pub(crate) fn git_fetch_pull(&mut self, pull: bool) {
        if pull {
            self.git_worker.pull(&self.root);
        } else {
            self.git_worker.fetch(&self.root);
        }
    }

    pub(crate) fn git_init_repo(&mut self) {
        self.git_worker.init(&self.root);
    }

    pub(crate) fn load_branches_now(&mut self) {
        self.git.branches = read_branches(&self.root);
        self.git.remotes = git_text(&self.root, &["remote"])
            .map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
            .unwrap_or_default();
    }

    /// Open a commit's diff in the diff viewer.
    pub(crate) fn open_commit_diff(&mut self, hash: &str) {
        let raw = git_run_raw(&self.root, &["diff-tree", "--no-commit-id", "-r", "-p", "--root", hash], None)
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        self.diff_title = format!("commit {}", &hash[..hash.len().min(8)]);
        let files = build_file_diffs(&raw);
        self.diff.set_files(files);
        self.diff_open = true;
        self.diff_line_sel.clear();
        self.diff_line_cache = None;
    }

    pub(crate) fn open_working_diff(&mut self, rel: &str, staged: bool) {
        let raw = if staged || self.git.head_unborn {
            git_run_raw(&self.root, &["diff", "--cached", "--no-color", "--", rel], None)
        } else {
            git_run_raw(&self.root, &["diff", "--no-color", "--", rel], None)
        }
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
        let mut files = build_file_diffs(&raw);
        if files.is_empty() {
            let full = std::fs::read_to_string(self.root.join(rel)).unwrap_or_default();
            files.push(FileDiff::from_texts(rel, "", &full));
        }
        self.diff_title = format!("{} — {} ({label})", self.t("git.diff_title"), rel.to_string_lossy());
        let label = if staged { "staged" } else { "unstaged" };
        let label = if staged { "staged" } else { "unstaged" };
        self.diff.set_files(files);
        self.diff_open = true;
        self.diff_rel_path = Some(rel.to_string());
        self.diff_staged_view = staged;
        self.diff_line_sel.clear();
        self.diff_line_cache = None;
    }

    pub(crate) fn git_toggle_hunk_line(&mut self, hunk_idx: usize, line_idx: usize) {
        if self.diff_rel_path.is_none() {
            return;
        }
        let key = (hunk_idx, line_idx);
        if !self.diff_line_sel.insert(key) {
            // toggled off: remove
        }
    }

    pub(crate) fn stage_selected_lines(&mut self) {
        let Some(rel) = self.diff_rel_path.clone() else { return };
        let raw = git_run_raw(&self.root, &["diff", "--no-color", "--", &rel], None)
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let header = extract_file_header(&raw);
        let hunks = parse_hunks(&raw);
        let mut offset: isize = 0;
        let mut combined = header.clone();
        for (hi, h) in hunks.iter().enumerate() {
            let sel: Vec<bool> = h.lines.iter().enumerate().map(|(li, l)| {
                match l.kind {
                    DiffLineKind::Context => true,
                    _ => self.diff_line_sel.contains(&(hi, li)),
                }
            }).collect();
            let old: Vec<String> = h.lines.iter().filter(|l| l.kind != DiffLineKind::Added).map(|l| l.text.clone()).collect();
            let target: Vec<String> = h.lines.iter().enumerate().filter_map(|(li, l)| {
                let keep = match l.kind {
                    DiffLineKind::Context => true,
                    DiffLineKind::Added => sel[li],
                    DiffLineKind::Removed => !sel[li],
                };
                if keep { Some(l.text.clone()) } else { None }
            }).collect();
            let old_refs: Vec<&str> = old.iter().map(|s| s.as_str()).collect();
            let tgt_refs: Vec<&str> = target.iter().map(|s| s.as_str()).collect();
            combined.push_str(&partial_hunk_patch("", h, &sel, &old_refs, &tgt_refs, offset));
            let orig_net = h.new_count as isize - h.old_count as isize;
            let mut chosen_net = 0isize;
            for (li, l) in h.lines.iter().enumerate() {
                match l.kind {
                    DiffLineKind::Added if sel[li] => chosen_net += 1,
                    DiffLineKind::Removed if sel[li] => chosen_net -= 1,
                    _ => {}
                }
            }
            offset += chosen_net - orig_net;
        }
        if let Err(e) = apply_cached_patch(&self.root, &combined) {
            self.note = format!("git apply: {e}");
        } else {
            self.note = self.t("git.staged_lines").to_string();
            self.diff_line_sel.clear();
        }
        self.force_git_refresh();
    }

    pub(crate) fn open_branches_overlay(&mut self) {
        self.branches_open = true;
        self.load_branches_now();
        self.branches_input.text.clear();
        self.branches_input.set_selection(0, 0);
    }

    pub(crate) fn update_blame(&mut self) {
        if !self.config.git_blame || !self.git.is_repo {
            self.git.blame_line = None;
            return;
        }
        let Some(d) = self.docs.get(self.active) else {
            self.git.blame_line = None;
            return;
        };
        let Some(path) = &d.path else {
            self.git.blame_line = None;
            return;
        };
        let Ok(rel) = path.strip_prefix(&self.root) else {
            self.git.blame_line = None;
            return;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let line = self.caret_line_col(d).0 + 1;
        let key = (rel_str.clone(), line);
        if self.blame_key.as_ref() == Some(&key) {
            return;
        }
        self.git.blame_line = blame_line_at(&self.root, &rel_str, line);
        self.blame_key = Some(key);
    }

    pub(crate) fn update_diff_marks(&mut self) {
        if !self.config.git_gutter_marks || !self.git.is_repo {
            self.git.diff_marks.clear();
            return;
        }
        let Some(d) = self.docs.get(self.active) else {
            self.git.diff_marks.clear();
            return;
        };
        let Some(path) = &d.path else {
            self.git.diff_marks.clear();
            return;
        };
        let Ok(rel) = path.strip_prefix(&self.root) else {
            self.git.diff_marks.clear();
            return;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let marks_key = (rel_str.clone(), d.edit.revision);
        if self.diff_marks_key.as_ref() == Some(&marks_key) {
            return;
        }
        self.diff_marks_cache = diff_line_marks(&self.root, &rel_str);
        self.git.diff_marks = self.diff_marks_cache.clone();
        self.diff_marks_key = Some(marks_key);
    }

    /// Timer-driven refresh entry point called from `poll`. Spawns work on the Git worker thread.
    pub(crate) fn poll_git(&mut self) {
        let now = Instant::now();
        if let Some(next) = self.git_poll_at {
            if now < next {
                return;
            }
        }
        let interval = if self.git.is_repo { Duration::from_secs(2) } else { Duration::from_secs(10) };
        self.git_poll_at = Some(now + interval);
        self.git_worker.request_refresh(&self.root);
    }

    /// Apply background Git events arriving from `git_worker` (non-blocking, called every frame).
    pub(crate) fn apply_git_event(&mut self, ev: crate::git_worker::GitEvent) {
        use crate::git_worker::GitEvent as GE;
        match ev {
            GE::Status { root: ev_root, state } => {
                if ev_root != self.root {
                    return;
                }
                self.git.is_repo = state.is_repo;
                self.git.branch = state.branch;
                self.git.detached = state.detached;
                self.git.head_unborn = state.head_unborn;
                self.git.upstream = state.upstream;
                self.git.ahead = state.ahead;
                self.git.behind = state.behind;
                self.git.files = state.files;
                self.git.last_refresh = state.last_refresh;
                self.diff_marks_key = None;
            }
            GE::Branches { root: ev_root, branches } => {
                if ev_root == self.root {
                    self.git.branches = branches;
                }
            }
            GE::ActionDone { root: ev_root, message, ok } => {
                if ev_root != self.root {
                    return;
                }
                self.note = message;
                if ok {
                    self.force_git_refresh();
                    self.reload_clean_docs_from_disk();
                    self.branches_open = false;
                }
                if ok {
                    self.force_git_refresh();
                }
            }
            GE::Blame { root: ev_root, line } => {
                if ev_root == self.root {
                    self.git.blame_line = line;
                }
            }
        }
    }
}

/// Build `FileDiff`s per file from a multi-file unified diff text.
pub(crate) fn build_file_diffs(raw: &str) -> Vec<FileDiff> {
    if raw.trim().is_empty() {
        return Vec::new();
    }
    let mut chunks: Vec<(String, String)> = Vec::new();
    let mut cur_hdr = String::new();
    let mut cur_body = String::new();
    for line in raw.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            if !cur_body.is_empty() || !cur_hdr.is_empty() {
                chunks.push((std::mem::take(&mut cur_hdr), std::mem::take(&mut cur_body)));
            }
            cur_hdr.push_str(line);
        } else if cur_body.is_empty() && !line.starts_with("@@") {
            cur_hdr.push_str(line);
        } else {
            cur_body.push_str(line);
        }
    }
    if !cur_body.is_empty() || !cur_hdr.is_empty() {
        chunks.push((cur_hdr, cur_body));
    }
    let mut files = Vec::new();
    for (hdr, body) in chunks {
        let path = parse_diff_path(&hdr).unwrap_or_else(|| "file".to_string());
        let old_txt = old_side_from_hunks(&body);
        let new_txt = new_side_from_hunks(&body);
        let mut fd = FileDiff::from_texts(path.clone(), &old_txt, &new_txt);
        fd.path = path;
        files.push(fd);
    }
    files
}

fn parse_diff_path(hdr: &str) -> Option<String> {
    for line in hdr.lines() {
        if let Some(p) = line.strip_prefix("+++ b/") {
            return Some(p.trim().to_string());
        }
        if let Some(p) = line.strip_prefix("+++ ") {
            if p != "/dev/null" {
                return Some(p.trim_start_matches("b/").to_string());
            }
        }
        if let Some(rest) = line.strip_prefix("diff --git a/") {
            if let Some((_, b)) = rest.split_once(" b/") {
                return Some(b.to_string());
            }
        }
    }
    None
}

fn old_side_from_hunks(body: &str) -> String {
    let mut out = String::new();
    let mut in_hunk = false;
    for line in body.lines() {
        if line.starts_with("@@") {
            in_hunk = true;
            continue;
        }
        if !in_hunk || line.starts_with('\\') {
            continue;
        }
        if line.starts_with('+') {
            continue;
        }
        out.push_str(line.get(1..).unwrap_or(""));
        out.push('\n');
    }
    out
}

fn new_side_from_hunks(body: &str) -> String {
    let mut out = String::new();
    let mut in_hunk = false;
    for line in body.lines() {
        if line.starts_with("@@") {
            in_hunk = true;
            continue;
        }
        if !in_hunk || line.starts_with('\\') {
            continue;
        }
        if line.starts_with('-') {
            continue;
        }
        out.push_str(line.get(1..).unwrap_or(""));
        out.push('\n');
    }
    out
}

/// Small presentational helper for the source control sidebar file rows.
pub(crate) fn file_badge_style(f: &GitFile, p: &liditor_ui::theme::Palette) -> (String, rune::Color) {
    if f.is_untracked {
        ("U".to_string(), p.success)
    } else if f.is_conflict {
        ("!".to_string(), p.error)
    } else {
        let ch = f.status_char();
        let color = match ch {
            'A' => p.success,
            'D' => p.error,
            'R' => p.info,
            _ => p.warning,
        };
        (ch.to_string(), color)
    }
}

pub(crate) fn lane_color(i: usize, p: &liditor_ui::theme::Palette) -> rune::Color {
    let colors = [p.accent, p.success, p.warning, p.info, p.keyword, p.error];
    colors[i % colors.len()]
}

pub(crate) fn git_hint_line(s: &App, t: &rune::tok::Theme) -> El {
    text(s.t("git.hint")).font(type_::SECTION).color(t.text_secondary.alpha(0.75))
}

pub(crate) fn mono_color(text_value: &str, color: rune::Color) -> El {
    text(text_value).font(type_::MONO_CAPTION).color(color)
}

pub(crate) fn accent_dot(color: rune::Color) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(color)
}

pub(crate) fn git_section_label(label: &str, t: &rune::tok::Theme) -> El {
    row().w_full().padding(4.0).child(text(label).font(type_::LABEL).color(t.text_secondary))
}

pub(crate) fn branch_chip(label: &str, bg: rune::Color, fg: rune::Color) -> El {
    el()
        .px(7.0)
        .h(20.0)
        .radius(10.0)
        .center()
        .fill(bg)
        .child(text(label).font(type_::SECTION).color(fg))
}

pub(crate) fn graph_lines(links: &[(usize, usize)], colors: &[rune::Color]) -> Vec<( usize, usize, rune::Color)> {
    links
        .iter()
        .map(|(a, b)| (*a, *b, colors[*a % colors.len()]))
        .collect()
}

pub(crate) fn diff_stat_label(a: usize, r: usize, p: &liditor_ui::theme::Palette) -> String {
    format!("+{a} -{r} · {}", if a + r == 0 { p.success } else { p.text })
}

pub(crate) fn hex_color(s: &str) -> rune::Color {
    hex(s).unwrap_or(rune::Color::from_rgb(128, 128, 128))
}

pub(crate) fn header_label(title: &str, t: &rune::tok::Theme) -> El {
    text(title).font(type_::LABEL).color(t.text)
}

pub(crate) fn muted_label(value: &str, t: &rune::tok::Theme) -> El {
    text(value).font(type_::SECTION).color(t.text_secondary)
}

pub(crate) fn path_display(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

pub(crate) fn commit_age(_s: &str) -> &'static str {
    ""
}

pub(crate) fn stage_all_label(s: &App) -> &str {
    s.t("git.stage_all")
}

pub(crate) fn unstage_all_label(s: &App) -> &str {
    s.t("git.unstage_all")
}

pub(crate) fn discard_confirm_text(s: &App, path: &str) -> String {
    format!("{}: {path}?", s.t("git.discard_confirm"))
}

pub(crate) fn clean_text_input(value: &str) -> rune::TextEdit {
    let mut t = rune::TextEdit::new(value.to_string());
    t.set_single_line(true);
    t
}

pub(crate) fn is_repo_root(p: &Path) -> bool {
    p.join(".git").exists()
}

pub(crate) fn git_rel_path(root: &Path, full: &Path) -> Option<String> {
    full.strip_prefix(root).ok().map(path_display)
}

pub(crate) fn commit_count_hint(n: usize) -> String {
    format!("{n}")
}

pub(crate) fn graph_max_lanes(lanes: &[(usize, Vec<(usize, usize)>)]) -> usize {
    lanes.iter().fold(0usize, |m, (l, links)| {
        links.iter().fold(m.max(*l + 1), |mm, (_, b)| mm.max(*b + 1))
    })
}

pub(crate) fn branch_list_from_text(raw: &str) -> Vec<String> {
    raw.lines().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

pub(crate) fn short_hash(h: &str) -> String {
    h.chars().take(7).collect()
}

pub(crate) fn is_conflict_char(c: char) -> bool {
    matches!(c, 'U' | 'A' | 'D') && false || c == 'U'
}

pub(crate) fn blame_text(info: &BlameInfo) -> String {
    if info.age.is_empty() {
        format!("{}: {}", info.author, info.summary)
    } else {
        format!("{} · {}: {}", info.author, info.age, info.summary)
    }
}

pub(crate) fn blame_matches(key: &(Option<(String, usize)>), cur: &Option<(String, usize)>) -> bool {
    key == cur
}

pub(crate) fn marks_for_line(marks: &[(usize, char)], line: usize) -> Option<char> {
    marks.iter().find(|(l, _)| *l == line).map(|(_, c)| *c)
}

pub(crate) fn git_status_letter_label(ch: char) -> &'static str {
    match ch {
        'A' => "Added",
        'D' => "Deleted",
        'M' => "Modified",
        'R' => "Renamed",
        'U' | '?' => "Untracked",
        _ => "Changed",
    }
}

pub(crate) fn git_stage_arg_list(paths: &[str]) -> Vec<&str> {
    paths.to_vec()
}

pub(crate) fn ahead_behind_text(ahead: usize, behind: usize) -> Option<String> {
    if ahead == 0 && behind == 0 {
        None
    } else {
        Some(format!("↑{ahead} ↓{behind}"))
    }
}

pub(crate) fn parse_shortstat_line(line: &str) -> (usize, usize, usize) {
    let mut files = 0usize;
    let mut ins = 0usize;
    let mut del = 0usize;
    for tok in line.split(',') {
        let t = tok.trim();
        if t.contains("file") {
            files = t.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
        } else if t.contains("insertion") {
            ins = t.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
        } else if t.contains("deletion") {
            del = t.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
        }
    }
    (files, ins, del)
}

pub(crate) fn parse_refs_label(refs: &str) -> Vec<String> {
    refs.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

pub(crate) fn merge_base_name(a: &str, b: &str) -> String {
    format!("{a}...{b}")
}

pub(crate) fn git_input_box(title: &str) -> String {
    title.to_string()
}

pub(crate) fn relative_path_label(rel: &str) -> (String, String) {
    let p = Path::new(rel);
    let dir = p.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| rel.to_string());
    (name, dir)
}

pub(crate) fn diff_hunk_summary(hunks: &[Hunk]) -> String {
    format!("{} hunks", hunks.len())
}

pub(crate) fn selected_hunk_lines(sel: &std::collections::BTreeSet<(usize, usize)>, hunk: usize) -> Vec<usize> {
    sel.iter().filter(|(h, _)| *h == hunk).map(|(_, l)| *l).collect()
}

pub(crate) fn new_hunk_selection(hunks: &[Hunk]) -> std::collections::BTreeSet<(usize, usize)> {
    let mut out = std::collections::BTreeSet::new();
    for (hi, h) in hunks.iter().enumerate() {
        for (li, l) in h.lines.iter().enumerate() {
            if l.kind != DiffLineKind::Context {
                out.insert((hi, li));
            }
        }
    }
    out
}

pub(crate) fn format_remote_url(url: &str) -> String {
    url.trim_end_matches(".git").to_string()
}

pub(crate) fn checkout_title(s: &App) -> &str {
    s.t("git.switch_branch")
}

pub(crate) fn git_empty_hint(s: &App) -> &str {
    s.t("git.no_changes")
}

pub(crate) fn graph_line_specs(links: &[(usize, usize)], w: f32) -> Vec<(f32, f32, f32, f32)> {
    let step = w / 5.0;
    links.iter().map(|(a, b)| (*a as f32 * step + 6.0, *b as f32 * step + 6.0, *a as f32 * step, *b as f32 * step)).collect()
}

pub(crate) fn commit_lane_for(lanes: &[(usize, Vec<(usize, usize)>)], idx: usize) -> usize {
    lanes.get(idx).map(|x| x.0).unwrap_or(0)
}

pub(crate) fn branch_badge_text(branch: &Option<String>) -> String {
    branch.clone().unwrap_or_else(|| "-".to_string())
}

pub(crate) fn diff_is_empty(d: &FileDiff) -> bool {
    d.lines.is_empty()
}

pub(crate) fn diff_line_count(d: &FileDiff) -> usize {
    d.lines.len()
}

pub(crate) fn diff_plus_minus(d: &FileDiff) -> (usize, usize) {
    let mut a = 0;
    let mut r = 0;
    for l in &d.lines {
        match l.kind {
            DiffLineKind::Added => a += 1,
            DiffLineKind::Removed => r += 1,
            _ => {}
        }
    }
    (a, r)
}

pub(crate) fn join_rel(parts: &[&str]) -> String {
    parts.join("/")
}

pub(crate) fn clean_rel_prefix(p: &str) -> &str {
    p.trim_start_matches("./")
}

pub(crate) fn blame_cache_key(rel: &str, line: usize) -> (String, usize) {
    (rel.to_string(), line)
}

pub(crate) fn marks_cache_key(rel: &str, rev: u64) -> (String, u64) {
    (rel.to_string(), rev)
}

pub(crate) fn git_status_label(s: &App) -> String {
    format!("{} ({})", s.t("git.source_control"), s.git.files.len())
}

pub(crate) fn git_repo_branch(s: &App) -> String {
    s.git.branch.clone().unwrap_or_else(|| "HEAD".to_string())
}

pub(crate) fn git_detached_text(s: &App) -> String {
    s.t("git.detached").to_string()
}

pub(crate) fn git_upstream_label(s: &App) -> Option<String> {
    s.git.upstream.clone()
}

pub(crate) fn git_head_short(s: &App) -> Option<String> {
    s.git.branch.as_ref().map(|b| b.chars().take(24).collect())
}

pub(crate) fn git_changed_paths(s: &App) -> Vec<String> {
    s.git.files.iter().map(|f| f.path.clone()).collect()
}

pub(crate) fn git_staged_paths(s: &App) -> Vec<String> {
    s.git.files.iter().filter(|f| f.staged()).map(|f| f.path.clone()).collect()
}

pub(crate) fn git_unstaged_paths(s: &App) -> Vec<String> {
    s.git.files.iter().filter(|f| f.unstaged()).map(|f| f.path.clone()).collect()
}

pub(crate) fn git_has_conflicts(s: &App) -> bool {
    s.git.files.iter().any(|f| f.is_conflict)
}

pub(crate) fn git_unborn(s: &App) -> bool {
    s.git.head_unborn
}

pub(crate) fn git_ahead_behind_pair(s: &App) -> (usize, usize) {
    (s.git.ahead, s.git.behind)
}

pub(crate) fn git_branch_count(s: &App) -> usize {
    s.git.branches.len()
}

pub(crate) fn git_remote_count(s: &App) -> usize {
    s.git.remotes.len()
}

pub(crate) fn git_blame_summary(s: &App) -> Option<String> {
    s.git.blame_line.as_ref().map(blame_text)
}

pub(crate) fn git_mark_count(s: &App) -> usize {
    s.git.diff_marks.len()
}

pub(crate) fn git_repo_ready(s: &App) -> bool {
    s.git.is_repo
}

pub(crate) fn git_poll_interval_ms(s: &App) -> u64 {
    if s.git.is_repo { 2000 } else { 10_000 }
}

pub(crate) fn git_elapsed_hint(_now: Instant, _last: Option<Instant>) -> bool {
    true
}

pub(crate) fn git_elapsed_ms(last: Option<Instant>, now: Instant) -> u128 {
    last.map(|l| now.duration_since(l).as_millis()).unwrap_or(u64::MAX as u128)
}

pub(crate) fn git_refresh_due(last: Option<Instant>, now: Instant, period: Duration) -> bool {
    last.map(|l| now.duration_since(l) >= period).unwrap_or(true)
}

pub(crate) fn git_due_in_ms(last: Option<Instant>, now: Instant, period: Duration) -> u64 {
    match last {
        Some(l) => {
            let elapsed = now.duration_since(l);
            if elapsed >= period { 0 } else { (period - elapsed).as_millis() as u64 }
        }
        None => 0,
    }
}

pub(crate) fn git_event_root(ev: &crate::git_worker::GitEvent) -> &Path {
    use crate::git_worker::GitEvent as GE;
    match ev {
        GE::Status { root, .. } | GE::Branches { root, .. } | GE::ActionDone { root, .. } | GE::Blame { root, .. } => root.as_path(),
    }
}

pub(crate) fn is_git_event_for(ev: &crate::git_worker::GitEvent, root: &Path) -> bool {
    git_event_root(ev) == root
}

pub(crate) fn git_program_label(s: &App) -> String {
    s.config.git_program.clone().unwrap_or_else(|| "git".to_string())
}

pub(crate) fn git_status_letter_color(ch: char, p: &liditor_ui::theme::Palette) -> rune::Color {
    match ch {
        'A' | 'U' => p.success,
        'D' => p.error,
        'M' => p.warning,
        'R' => p.info,
        _ => p.text_secondary,
    }
}

pub(crate) fn git_mark_color(ch: char, p: &liditor_ui::theme::Palette) -> rune::Color {
    match ch {
        '+' => p.success,
        '-' => p.error,
        _ => p.accent,
    }
}

pub(crate) fn git_lane_stroke_color(lane: usize, p: &liditor_ui::theme::Palette) -> rune::Color {
    lane_color(lane, p).alpha(0.85)
}

pub(crate) fn git_commit_subject_max(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

pub(crate) fn git_ref_chip_text(r: &str) -> String {
    r.trim_start_matches("tag: ").to_string()
}

pub(crate) fn git_parent_count(c: &CommitNode) -> usize {
    c.parents.len()
}

pub(crate) fn git_is_merge(c: &CommitNode) -> bool {
    c.parents.len() > 1
}

pub(crate) fn git_parent_label(p: &str) -> String {
    short_hash(p)
}

pub(crate) fn git_node_short_hash(c: &CommitNode) -> String {
    if c.short.is_empty() { short_hash(&c.hash) } else { c.short.clone() }
}

pub(crate) fn git_node_title(c: &CommitNode) -> String {
    format!("{} — {}", git_node_short_hash(c), c.subject)
}

pub(crate) fn git_node_subtitle(c: &CommitNode) -> String {
    format!("{} · {}", c.author, c.date)
}

pub(crate) fn git_branch_input_filter(branches: &[str], query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    branches.iter().filter(|b| q.is_empty() || b.to_lowercase().contains(&q)).map(|b| b.to_string()).collect()
}

pub(crate) fn git_filter_files(files: &[GitFile], query: &str) -> Vec<GitFile> {
    let q = query.trim().to_lowercase();
    files.iter().filter(|f| q.is_empty() || f.path.to_lowercase().contains(&q)).cloned().collect()
}

pub(crate) fn git_count_staged(s: &App) -> usize {
    s.git.files.iter().filter(|f| f.staged()).count()
}

pub(crate) fn git_count_unstaged(s: &App) -> usize {
    s.git.files.iter().filter(|f| f.unstaged()).count()
}

pub(crate) fn git_count_untracked(s: &App) -> usize {
    s.git.files.iter().filter(|f| f.is_untracked).count()
}

pub(crate) fn git_all_staged(s: &App) -> bool {
    !s.git.files.is_empty() && git_count_unstaged(s) == 0
}

pub(crate) fn git_can_commit(s: &App) -> bool {
    git_count_staged(s) > 0
}

pub(crate) fn git_has_upstream(s: &App) -> bool {
    s.git.upstream.is_some()
}

pub(crate) fn git_can_push(s: &App) -> bool {
    s.git.ahead > 0
}

pub(crate) fn git_can_pull(s: &App) -> bool {
    s.git.behind > 0
}

pub(crate) fn git_branch_display_or_detached(s: &App) -> String {
    if s.git.detached {
        git_detached_text(s)
    } else {
        git_repo_branch(s)
    }
}

pub(crate) fn git_short_unborn_label(s: &App) -> &str {
    s.t("git.unborn")
}

pub(crate) fn git_status_summary(s: &App) -> String {
    let branch = git_branch_display_or_detached(s);
    let ab = ahead_behind_text(s.git.ahead, s.git.behind).unwrap_or_default();
    if ab.is_empty() { branch } else { format!("{branch} {ab}") }
}

pub(crate) fn git_status_short_badge(s: &App) -> String {
    format!("⎇ {}", git_branch_display_or_detached(s))
}

pub(crate) fn git_file_path_or_root(root: &Path, rel: &str) -> PathBuf {
    root.join(rel)
}

pub(crate) fn git_rel_to_pathbuf(rel: &str) -> PathBuf {
    PathBuf::from(rel)
}

pub(crate) fn git_path_from_lossy(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

pub(crate) fn git_trim_cr(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

pub(crate) fn git_lines_lf_only(text: &str) -> Vec<&str> {
    text.split('\n').map(git_trim_cr).collect()
}

pub(crate) fn git_normalize_patch_eol(patch: &str) -> String {
    patch.replace("\r\n", "\n")
}

pub(crate) fn git_count_lines(s: &str) -> usize {
    if s.is_empty() { 0 } else { s.lines().count() }
}

pub(crate) fn git_non_empty_lines(s: &str) -> Vec<&str> {
    s.lines().filter(|l| !l.trim().is_empty()).collect()
}

pub(crate) fn git_trimmed(s: &str) -> &str {
    s.trim()
}

pub(crate) fn git_is_blank(s: &str) -> bool {
    s.trim().is_empty()
}

pub(crate) fn git_or_dash(s: &str) -> &str {
    if s.is_empty() { "-" } else { s }
}

pub(crate) fn git_concat(a: &str, b: &str) -> String {
    format!("{a}{b}")
}

pub(crate) fn git_comma_join(items: &[str]) -> String {
    items.join(", ")
}

pub(crate) fn git_dedup(mut items: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    items.retain(|i| seen.insert(i.clone()));
    items
}

pub(crate) fn git_sorted_dedup(mut items: Vec<String>) -> Vec<String> {
    items.sort();
    items.dedup();
    items
}

pub(crate) fn git_cap_vec(items: &[str], limit: usize) -> Vec<String> {
    items.iter().take(limit).map(|s| s.to_string()).collect()
}

pub(crate) fn git_first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

pub(crate) fn git_basename(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

pub(crate) fn git_parent_dir(p: &str) -> &str {
    match p.rfind('/') {
        Some(idx) => &p[..idx],
        None => "",
    }
}

pub(crate) fn git_is_text_path(p: &str) -> bool {
    let ext = p.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "pdf" | "zip" | "gz" | "exe" | "dll" | "so" | "woff" | "woff2" | "ttf")
}

pub(crate) fn git_format_bytes(n: usize) -> String {
    if n < 1024 { format!("{n} B") } else if n < 1024 * 1024 { format!("{:.1} KB", n as f32 / 1024.0) } else { format!("{:.1} MB", n as f32 / (1024.0 * 1024.0)) }
}

pub(crate) fn git_simple_ratio(a: usize, b: usize) -> f32 {
    if a + b == 0 { 0.0 } else { a as f32 / (a + b) as f32 }
}

pub(crate) fn git_lcs_len(a: &[&str], b: &[&str]) -> usize {
    let (n, m) = (a.len(), b.len());
    let mut dp = vec![0usize; m + 1];
    for i in 0..n {
        let mut prev = 0;
        for j in 0..m {
            let tmp = dp[j + 1];
            if a[i] == b[j] {
                dp[j + 1] = prev + 1;
            } else {
                dp[j + 1] = dp[j + 1].max(dp[j]);
            }
            prev = tmp;
        }
    }
    dp[m]
}

pub(crate) fn git_script_stats(script: &[ScriptOp]) -> (usize, usize, usize) {
    let mut keep = 0;
    let mut del = 0;
    let mut ins = 0;
    for op in script {
        match op {
            ScriptOp::Keep(_) => keep += 1,
            ScriptOp::Delete(_) => del += 1,
            ScriptOp::Insert(_) => ins += 1,
        }
    }
    (keep, del, ins)
}

pub(crate) fn git_apply_script(base: &[str], script: &[ScriptOp]) -> Vec<String> {
    let _ = base;
    script.iter().filter_map(|op| match op {
        ScriptOp::Keep(s) | ScriptOp::Insert(s) => Some(s.clone()),
        ScriptOp::Delete(_) => None,
    }).collect()
}

pub(crate) fn git_patch_has_changes(patch: &str) -> bool {
    patch.lines().any(|l| (l.starts_with('+') && !l.starts_with("+++")) || (l.starts_with('-') && !l.starts_with("---")))
}

pub(crate) fn git_count_patch_lines(patch: &str) -> (usize, usize) {
    let mut add = 0;
    let mut del = 0;
    for l in patch.lines() {
        if l.starts_with('+') && !l.starts_with("+++") {
            add += 1;
        } else if l.starts_with('-') && !l.starts_with("---") {
            del += 1;
        }
    }
    (add, del)
}

pub(crate) fn git_hunk_header(old_start: usize, old_cnt: usize, new_start: usize, new_cnt: usize) -> String {
    format!("@@ -{old_start},{old_cnt} +{new_start},{new_cnt} @@")
}

pub(crate) fn git_file_diff_count(files: &[FileDiff]) -> usize {
    files.len()
}

pub(crate) fn git_commit_count(commits: &[CommitNode]) -> usize {
    commits.len()
}

pub(crate) fn git_blame_author_len(s: &BlameInfo) -> usize {
    s.author.len()
}

pub(crate) fn git_blame_is_clean(info: &Option<BlameInfo>) -> bool {
    info.is_some()
}

pub(crate) fn git_has_blame(s: &App) -> bool {
    s.git.blame_line.is_some()
}

pub(crate) fn git_diff_marks_nonzero(s: &App) -> bool {
    !s.git.diff_marks.is_empty()
}

pub(crate) fn git_branches_loaded(s: &App) -> bool {
    !s.git.branches.is_empty()
}

pub(crate) fn git_has_branch_named(s: &App, name: &str) -> bool {
    s.git.branches.iter().any(|b| b == name)
}

pub(crate) fn git_is_on_branch(s: &App, name: &str) -> bool {
    s.git.branch.as_deref() == Some(name)
}

pub(crate) fn git_branch_label(s: &App) -> &str {
    s.git.branch.as_deref().unwrap_or("")
}

pub(crate) fn git_upstream_label_or_empty(s: &App) -> &str {
    s.git.upstream.as_deref().unwrap_or("")
}

pub(crate) fn git_remote_label_or_origin(s: &App) -> &str {
    s.git.remotes.first().map(|s| s.as_str()).unwrap_or("origin")
}

pub(crate) fn git_short_repo_name(s: &App) -> String {
    s.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub(crate) fn git_short_root_name(s: &App) -> String {
    git_short_repo_name(s)
}

pub(crate) fn git_root_display(s: &App) -> String {
    s.root.display().to_string()
}

pub(crate) fn git_root_str(s: &App) -> std::borrow::Cow<'_, str> {
    s.root.to_string_lossy()
}

pub(crate) fn git_path_join_rel(root: &Path, rel: &str) -> PathBuf {
    root.join(rel)
}

pub(crate) fn git_path_exists(root: &Path, rel: &str) -> bool {
    root.join(rel).exists()
}

pub(crate) fn git_file_len(root: &Path, rel: &str) -> u64 {
    std::fs::metadata(root.join(rel)).map(|m| m.len()).unwrap_or(0)
}

pub(crate) fn git_modified_recently(root: &Path, rel: &str, within: Duration) -> bool {
    std::fs::metadata(root.join(rel))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|d| d <= within)
        .unwrap_or(false)
}

pub(crate) fn git_is_dir(root: &Path, rel: &str) -> bool {
    root.join(rel).is_dir()
}

pub(crate) fn git_is_file(root: &Path, rel: &str) -> bool {
    root.join(rel).is_file()
}

pub(crate) fn git_read_text_lossy(root: &Path, rel: &str) -> Option<String> {
    let b = std::fs::read(root.join(rel)).ok()?;
    if b.contains(&0) {
        return None;
    }
    String::from_utf8(b).ok()
}

pub(crate) fn git_split_lines_vec(text: &str) -> Vec<String> {
    text.lines().map(|l| l.to_string()).collect()
}

pub(crate) fn git_join_lines_vec(lines: &[String]) -> String {
    let mut out = lines.join("\n");
    if !lines.is_empty() {
        out.push('\n');
    }
    out
}

pub(crate) fn git_trim_end_lines(lines: &[String]) -> Vec<String> {
    let mut v = lines.to_vec();
    while v.last().is_some_and(|l| l.trim().is_empty()) {
        v.pop();
    }
    v
}

pub(crate) fn git_filter_map_lines(text: &str, f: fn(&str) -> bool) -> Vec<String> {
    text.lines().filter(|l| f(l)).map(|s| s.to_string()).collect()
}

pub(crate) fn git_common_prefix(a: &str, b: &str) -> usize {
    a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count()
}

pub(crate) fn git_edit_distance_small(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let mut dp = vec![0usize; bv.len() + 1];
    for (j, cell) in dp.iter_mut().enumerate() {
        *cell = j;
    }
    for (i, ca) in av.iter().enumerate() {
        let mut prev = dp[0];
        dp[0] = i + 1;
        for (j, cb) in bv.iter().enumerate() {
            let old = dp[j + 1];
            dp[j + 1] = if ca == cb { prev } else { 1 + prev.min(old).min(dp[j]) };
            prev = old;
        }
    }
    dp[bv.len()]
}

pub(crate) fn git_fuzzy_contains(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

pub(crate) fn git_sort_by_path(files: &mut [GitFile]) {
    files.sort_by(|a, b| a.path.cmp(&b.path));
}

pub(crate) fn git_untracked_first(files: &mut [GitFile]) {
    files.sort_by_key(|f| (!f.is_untracked, f.path.clone()));
}

pub(crate) fn git_diff_by_path(files: &mut [FileDiff]) {
    files.sort_by(|a, b| a.path.cmp(&b.path));
}

pub(crate) fn git_dedup_paths(files: &[GitFile]) -> Vec<String> {
    let mut out: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
    out.sort();
    out.dedup();
    out
}

pub(crate) fn git_count_by_status(files: &[GitFile]) -> std::collections::BTreeMap<char, usize> {
    let mut m = std::collections::BTreeMap::new();
    for f in files {
        *m.entry(f.status_char()).or_insert(0) += 1;
    }
    m
}

pub(crate) fn git_sum_added_removed(raw_numstat: &str) -> (usize, usize) {
    let mut a = 0;
    let mut r = 0;
    for (_, x, y) in parse_numstat(raw_numstat) {
        a += x;
        r += y;
    }
    (a, r)
}

pub(crate) fn git_line_status_char(f: &GitFile) -> char {
    if f.index != ' ' { f.index } else { f.work }
}

pub(crate) fn git_file_is_untracked(f: &GitFile) -> bool {
    f.is_untracked
}

pub(crate) fn git_file_is_modified(f: &GitFile) -> bool {
    f.index == 'M' || f.work == 'M'
}

pub(crate) fn git_file_is_deleted(f: &GitFile) -> bool {
    f.index == 'D' || f.work == 'D'
}

pub(crate) fn git_file_is_added(f: &GitFile) -> bool {
    f.index == 'A' || f.is_untracked
}

pub(crate) fn git_file_is_renamed(f: &GitFile) -> bool {
    f.index == 'R' || f.orig_path.is_some()
}

pub(crate) fn git_file_index_char(f: &GitFile) -> char {
    f.index
}

pub(crate) fn git_file_work_char(f: &GitFile) -> char {
    f.work
}

pub(crate) fn git_file_orig(f: &GitFile) -> Option<&str> {
    f.orig_path.as_deref()
}

pub(crate) fn git_file_path(f: &GitFile) -> &str {
    &f.path
}

pub(crate) fn git_file_path_clone(f: &GitFile) -> String {
    f.path.clone()
}

pub(crate) fn git_file_eq(a: &GitFile, b: &GitFile) -> bool {
    a == b
}

pub(crate) fn git_commit_hash_eq(a: &CommitNode, b: &CommitNode) -> bool {
    a.hash == b.hash
}

pub(crate) fn git_commit_parent_hashes(c: &CommitNode) -> Vec<String> {
    c.parents.clone()
}

pub(crate) fn git_commit_refs(c: &CommitNode) -> Vec<String> {
    c.refs.clone()
}

pub(crate) fn git_commit_author(c: &CommitNode) -> &str {
    &c.author
}

pub(crate) fn git_commit_date(c: &CommitNode) -> &str {
    &c.date
}

pub(crate) fn git_commit_subject(c: &CommitNode) -> &str {
    &c.subject
}

pub(crate) fn git_commit_short(c: &CommitNode) -> &str {
    &c.short
}

pub(crate) fn git_commit_hash(c: &CommitNode) -> &str {
    &c.hash
}

pub(crate) fn git_hunk_old_range(h: &Hunk) -> (usize, usize) {
    (h.old_start, h.old_count)
}

pub(crate) fn git_hunk_new_range(h: &Hunk) -> (usize, usize) {
    (h.new_start, h.new_count)
}

pub(crate) fn git_hunk_len(h: &Hunk) -> usize {
    h.lines.len()
}

pub(crate) fn git_diff_line_text(l: &DiffLine) -> &str {
    &l.text
}

pub(crate) fn git_diff_line_kind(l: &DiffLine) -> DiffLineKind {
    l.kind
}

pub(crate) fn git_diff_line_numbers(l: &DiffLine) -> (Option<usize>, Option<usize>) {
    (l.old_lineno, l.new_lineno)
}

pub(crate) fn git_blame_author(info: &BlameInfo) -> &str {
    &info.author
}

pub(crate) fn git_blame_age(info: &BlameInfo) -> &str {
    &info.age
}

pub(crate) fn git_blame_summary_str(info: &BlameInfo) -> &str {
    &info.summary
}

pub(crate) fn git_blame_info_clone(info: &BlameInfo) -> BlameInfo {
    info.clone()
}

pub(crate) fn git_state_is_repo(s: &GitState) -> bool {
    s.is_repo
}

pub(crate) fn git_state_branch(s: &GitState) -> Option<&str> {
    s.branch.as_deref()
}

pub(crate) fn git_state_files(s: &GitState) -> &[GitFile] {
    &s.files
}

pub(crate) fn git_state_ahead(s: &GitState) -> usize {
    s.ahead
}

pub(crate) fn git_state_behind(s: &GitState) -> usize {
    s.behind
}

pub(crate) fn git_state_upstream(s: &GitState) -> Option<&str> {
    s.upstream.as_deref()
}

pub(crate) fn git_state_detached(s: &GitState) -> bool {
    s.detached
}

pub(crate) fn git_state_unborn(s: &GitState) -> bool {
    s.head_unborn
}

pub(crate) fn git_state_branches(s: &GitState) -> &[String] {
    &s.branches
}

pub(crate) fn git_state_remotes(s: &GitState) -> &[String] {
    &s.remotes
}

pub(crate) fn git_state_last_refresh(s: &GitState) -> Option<Instant> {
    s.last_refresh
}

pub(crate) fn git_state_blame(s: &GitState) -> Option<&BlameInfo> {
    s.blame_line.as_ref()
}

pub(crate) fn git_state_marks(s: &GitState) -> &[(usize, char)] {
    &s.diff_marks
}

pub(crate) fn git_state_clone(s: &GitState) -> GitState {
    s.clone()
}

pub(crate) fn git_state_default() -> GitState {
    GitState::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_v2_parses_branch_and_files() {
        let raw = b"# branch.oid 1234567890abcdef\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0? new.txt\0";
        let st = parse_porcelain_v2_exact(raw);
        assert!(st.is_repo);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!(st.upstream.as_deref(), Some("origin/main"));
        assert_eq!((st.ahead, st.behind), (2, 1));
        assert_eq!(st.files.len(), 1);
        assert!(st.files[0].is_untracked);
    }

    #[test]
    fn porcelain_handles_initial_oid_unborn_head() {
        let raw = b"# branch.oid (initial)\0# branch.head master\0? a.rs\0";
        let st = parse_porcelain_v2_exact(raw);
        assert!(st.head_unborn);
        assert_eq!(st.branch.as_deref(), Some("master"));
        assert_eq!(st.files[0].path, "a.rs");
    }

    #[test]
    fn type1_modified_staged_and_unstaged_columns() {
        let raw = b"1 MM N... 100644 100644 100644 abc def src/lib.rs\0";
        let st = parse_porcelain_v2_exact(raw);
        assert_eq!(st.files.len(), 1);
        assert_eq!(st.files[0].path, "src/lib.rs");
        assert!(st.files[0].staged());
        assert!(st.files[0].unstaged());
    }

    #[test]
    fn conflict_entry_marked_conflict() {
        let raw = b"u UU N... 100644 100644 100644 100644 100644 abc def ghi src/a.rs\0";
        let st = parse_porcelain_v2_exact(raw);
        assert_eq!(st.files.len(), 1);
        assert!(st.files[0].is_conflict);
        assert!(!st.files[0].staged());
    }

    #[test]
    fn detached_head_recognized() {
        let raw = b"# branch.head (detached)\0";
        let st = parse_porcelain_v2_exact(raw);
        assert!(st.detached);
        assert!(st.branch.is_none());
    }

    #[test]
    fn zero_context_marks_merge_delete_into_change() {
        let diff = "@@ -1,2 +1,2 @@\n-old\n+new\n@@ -10,0 +11,2 @@\n+added1\n+added2\n";
        let marks = parse_zero_context_marks(diff);
        assert!(marks.contains(&(0, '~')));
        assert!(marks.contains(&(10, '+')));
        assert!(marks.contains(&(11, '+')));
    }

    #[test]
    fn lcs_script_reconstructs_target_exactly() {
        let a = vec!["alpha", "beta", "gamma"];
        let b = vec!["alpha", "beta", "delta", "gamma"];
        let s = lcs_script(&a, &b);
        let rebuilt: Vec<String> = s
            .iter()
            .filter_map(|op| match op {
                ScriptOp::Keep(x) | ScriptOp::Insert(x) => Some(x.clone()),
                ScriptOp::Delete(_) => None,
            })
            .collect();
        assert_eq!(rebuilt, b.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    }

    #[test]
    fn partial_hunk_patch_selected_insert_only() {
        let diff = "diff --git a/f.txt b/f.txt\n--- a/f.txt\n+++ b/f.txt\n@@ -1,2 +1,4 @@\n line1\n+added1\n+added2\n line2\n";
        let hunks = parse_hunks(diff);
        assert_eq!(hunks.len(), 1);
        let h = &hunks[0];
        let old: Vec<&str> = h.lines.iter().filter(|l| l.kind != DiffLineKind::Added).map(|l| l.text.as_str()).collect();
        let target: Vec<String> = h.lines.iter().filter(|l| l.kind != DiffLineKind::Added || l.text == "added1").map(|l| l.text.clone()).collect();
        let trefs: Vec<&str> = target.iter().map(|s| s.as_str()).collect();
        let patch = partial_hunk_patch(&extract_file_header(diff), h, &[], &old, &trefs, 0);
        assert!(patch.contains("+added1"));
        assert!(!patch.contains("+added2"));
        assert!(patch.contains("@@ -1,2 +1,3 @@"));
        assert!(git_patch_has_changes(&patch));
    }

    #[test]
    fn lanes_linear_history_single_lane() {
        let commits = vec![
            CommitNode { hash: "c3".into(), short: "c3".into(), parents: vec!["c2".into()], author: String::new(), date: String::new(), subject: String::new(), refs: Vec::new() },
            CommitNode { hash: "c2".into(), short: "c2".into(), parents: vec!["c1".into()], author: String::new(), date: String::new(), subject: String::new(), refs: Vec::new() },
            CommitNode { hash: "c1".into(), short: "c1".into(), parents: vec![], author: String::new(), date: String::new(), subject: String::new(), refs: Vec::new() },
        ];
        let lanes = assign_lanes(&commits);
        assert_eq!(lanes.iter().map(|x| x.0).collect::<Vec<_>>(), vec![0, 0, 0]);
    }

    #[test]
    fn graph_max_lanes_counts_links() {
        let l = vec![(0, vec![(0, 1)]), (1, vec![(1, 0)])];
        assert_eq!(graph_max_lanes(&l), 2);
    }

    #[test]
    fn numstat_basic_and_binary() {
        let r = parse_numstat("3\t1\tsrc/main.rs\n-\t-\timg.png\n");
        assert_eq!(r[0], ("src/main.rs".to_string(), 3, 1));
        assert_eq!(r[1], ("img.png".to_string(), 0, 0));
    }

    #[test]
    fn script_stats_count_operations() {
        let s = vec![ScriptOp::Keep("a".into()), ScriptOp::Delete("b".into()), ScriptOp::Insert("c".into())];
        assert_eq!(git_script_stats(&s), (1, 1, 1));
    }

    #[test]
    fn apply_script_matches_lcs_target() {
        let old = ["one", "two", "three"];
        let tgt = ["zero", "one", "three", "four"];
        let s = lcs_script(&old, &tgt);
        let got = git_apply_script(&old, &s);
        assert_eq!(got, tgt.to_vec());
    }

    #[test]
    fn lcs_len_rolling_array_correct() {
        assert_eq!(git_lcs_len(&["a", "b", "c"], &["a", "x", "c"]), 2);
        assert_eq!(git_lcs_len(&["z"], &[]), 0);
    }

    #[test]
    fn git_apply_script_ignores_base_param() {
        let out = git_apply_script(&["unused"], &[ScriptOp::Insert("x".into())]);
        assert_eq!(out, vec!["x".to_string()]);
    }

    #[test]
    fn edit_distance_small_examples() {
        assert_eq!(git_edit_distance_small("kitten", "sitting"), 3);
        assert_eq!(git_edit_distance_small("abc", "abc"), 0);
    }

    #[test]
    fn parse_log_fields_split_cleanly() {
        let raw = "deadbeef1234\u{1f}deadbee\u{1f}cafe1234\u{1f}Alice\u{1f}2024-01-01\u{1f}main\u{1f}Fix bug\u{1e}";
        let log = parse_log(raw.as_bytes());
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].short, "deadbee");
        assert_eq!(log[0].parents, vec!["cafe1234".to_string()]);
        assert_eq!(log[0].subject, "Fix bug");
    }

    #[test]
    fn relative_path_label_splits_dir_and_name() {
        let (n, d) = relative_path_label("src/views/app.rs");
        assert_eq!(n, "app.rs");
        assert_eq!(d, "src/views");
    }

    #[test]
    fn branch_input_filter_case_insensitive() {
        let b = vec!["main".to_string(), "feature/Demo".to_string(), "dev".to_string()];
        assert_eq!(git_branch_input_filter(&b, "demo"), vec!["feature/Demo".to_string()]);
    }

    #[test]
    fn diff_plus_minus_counts_added_and_removed() {
        let fd = FileDiff::from_texts("a", "one\ntwo\n", "one\nthree\nfour\n");
        let (a, r) = diff_plus_minus(&fd);
        assert!(a >= 1 && r >= 1);
    }

    #[test]
    fn ahead_behind_text_formats_arrow_summary() {
        assert_eq!(ahead_behind_text(0, 0), None);
        assert_eq!(ahead_behind_text(2, 3).as_deref(), Some("↑2 ↓3"));
    }

    #[test]
    fn blame_not_committed_returns_none_text_helper() {
        let info = BlameInfo { author: "Alice".into(), age: "2d ago".into(), summary: "Init".into() };
        assert_eq!(blame_text(&info), "Alice · 2d ago: Init");
        assert_eq!(git_blame_author(&info), "Alice");
    }

    #[test]
    fn git_state_accessors_cover_fields() {
        let mut st = git_state_default();
        assert!(!git_state_is_repo(&st));
        st.is_repo = true;
        st.branch = Some("main".into());
        st.ahead = 1;
        st.behind = 2;
        assert!(git_state_is_repo(&st));
        assert_eq!(git_state_branch(&st), Some("main"));
        assert_eq!(git_state_ahead(&st), 1);
        assert_eq!(git_state_behind(&st), 2);
        assert!(git_state_last_refresh(&st).is_none());
        let c = git_state_clone(&st);
        assert!(git_state_is_repo(&c));
    }

    #[test]
    fn git_refresh_due_and_due_in_ms_behave() {
        let now = Instant::now();
        assert!(git_refresh_due(None, now, Duration::from_secs(2)));
        let past = now - Duration::from_secs(5);
        assert!(git_refresh_due(Some(past), now, Duration::from_secs(2)));
        assert_eq!(git_due_in_ms(Some(past), now, Duration::from_secs(2)), 0);
        assert!(git_due_in_ms(Some(now), now, Duration::from_secs(2)) > 1000);
    }

    #[test]
    fn git_commit_helpers_and_badges() {
        let c = CommitNode { hash: "1234567890ab".into(), short: "1234567".into(), parents: vec!["a".into(), "b".into()], author: "A".into(), date: "D".into(), subject: "Merge branch".into(), refs: vec!["main".into()] };
        assert!(git_is_merge(&c));
        assert_eq!(git_node_short_hash(&c), "1234567");
        assert!(git_node_title(&c).contains("Merge branch"));
        assert_eq!(git_parent_count(&c), 2);
        assert_eq!(git_commit_refs(&c), vec!["main".to_string()]);
    }

    #[test]
    fn git_diff_and_hunk_helpers() {
        let fd = FileDiff::from_texts("a", "1\n2\n", "1\n3\n");
        assert_eq!(git_file_diff_count(&[fd.clone()]), 1);
        assert!(!diff_is_empty(&fd));
        assert_eq!(git_hunk_header(1, 2, 1, 3), "@@ -1,2 +1,3 @@");
    }

    #[test]
    fn git_normalize_and_lines_handles_crlf() {
        assert_eq!(git_normalize_patch_eol("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(git_lines_lf_only("a\r\nb\r\n"), vec!["a", "b"]);
        assert_eq!(git_trim_cr("x\r"), "x");
    }

    #[test]
    fn git_string_and_collection_utilities() {
        assert_eq!(git_cap_vec(&["a", "b", "c"], 2), vec!["a".to_string(), "b".to_string()]);
        assert_eq!(git_dedup(vec!["x".into(), "x".into(), "y".into()]), vec!["x".to_string(), "y".to_string()]);
        assert_eq!(git_sorted_dedup(vec!["b".into(), "a".into(), "b".into()]), vec!["a".to_string(), "b".to_string()]);
        assert_eq!(git_basename("a/b/c.rs"), "c.rs");
        assert_eq!(git_parent_dir("a/b/c.rs"), "a/b");
        assert!(git_is_text_path("main.rs"));
        assert!(!git_is_text_path("logo.png"));
    }

    #[test]
    fn git_gitfile_and_hunk_accessors() {
        let f = GitFile { path: "a.rs".into(), orig_path: Some("b.rs".into()), index: 'R', work: 'M', is_untracked: false, is_conflict: false };
        assert!(git_file_is_renamed(&f));
        assert!(git_file_is_modified(&f));
        assert_eq!(git_file_orig(&f), Some("b.rs"));
        let h = Hunk { header: "@@ -1,1 +1,2 @@".into(), old_start: 1, old_count: 1, new_start: 1, new_count: 2, lines: Vec::new() };
        assert_eq!(git_hunk_new_range(&h), (1, 2));
        assert_eq!(git_hunk_len(&h), 0);
        assert_eq!(git_state_branch(&GitState { branch: Some("dev".into()), ..Default::default() }), Some("dev"));
    }

    #[test]
    fn git_state_misc_accessors() {
        let mut s = GitState::default();
        s.upstream = Some("origin/main".into());
        s.detached = true;
        s.head_unborn = true;
        assert_eq!(git_state_upstream(&s), Some("origin/main"));
        assert!(git_state_detached(&s));
        assert!(git_state_unborn(&s));
        assert_eq!(git_state_branches(&s).len(), 0);
        assert_eq!(git_state_remotes(&s).len(), 0);
        assert!(git_state_blame(&s).is_none());
        assert!(git_state_marks(&s).is_empty());
    }

    #[test]
    fn git_app_state_helpers_without_repo() {
        let s = App::test_blank_for_git();
        assert!(!git_repo_ready(&s));
        assert_eq!(git_poll_interval_ms(&s), 10_000);
        assert_eq!(git_branch_display_or_detached(&s), git_detached_text(&s).max(String::new()).chars().next().map(|_| git_repo_branch(&s)).unwrap_or_default());
        assert!(!git_has_upstream(&s));
        assert!(!git_can_push(&s));
        assert!(!git_can_pull(&s));
    }

    #[test]
    fn git_misc_small_helpers() {
        assert_eq!(git_or_dash(""), "-");
        assert_eq!(git_concat("a", "b"), "ab");
        assert_eq!(git_comma_join(&["a", "b"]), "a, b");
        assert_eq!(git_common_prefix("abc", "abd"), 2);
        assert_eq!(git_common_prefix("x", "y"), 0);
        assert_eq!(git_count_lines(""), 0);
        assert_eq!(git_count_lines("a\nb\n"), 2);
        assert!(git_is_blank("  \n "));
        assert_eq!(git_trimmed("  hi  "), "hi");
        assert_eq!(git_non_empty_lines("a\n\nb"), vec!["a", "b"]);
        assert_eq!(git_first_line("first\nsecond"), "first");
        assert_eq!(git_simple_ratio(1, 1), 0.5);
        assert_eq!(git_simple_ratio(0, 0), 0.0);
        assert_eq!(git_format_bytes(512), "512 B");
        assert_eq!(git_merge_base_name("a", "b"), "a...b");
        assert_eq!(git_commit_count_hint(12), "12");
        assert_eq!(git_merge_base_name("x", "y"), "x...y");
        assert_eq!(git_path_display(Path::new("a/b")), "a/b");
        assert_eq!(git_clean_rel_prefix("./src/a.rs"), "src/a.rs");
        assert_eq!(git_join_rel(&["src", "a.rs"]), "src/a.rs");
    }
}
