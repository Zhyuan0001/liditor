//! Working-tree status read from the system `git` CLI (`status --porcelain=v2`), used by the
//! Source Control sidebar and the branch indicator in the status bar.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::app::Doc;
use liditor_core::encoding::TextEncoding;
use liditor_core::process::hidden_command;
use liditor_core::text::Eol;

/// One changed path. `index` is the staged status letter, `work` the worktree status letter;
/// `.` means unchanged on that side and `?` marks an untracked file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GitFile {
    pub path: PathBuf,
    pub index: char,
    pub work: char,
    pub untracked: bool,
    pub orig: Option<PathBuf>,
}

/// One line inside a [`DiffHunk`]: `tag` is `' '` (context), `'+'`, `'-'` or `'\\'` for the
/// `\ No newline at end of file` marker. `selected` drives per-line staging.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HunkLine {
    pub tag: char,
    pub text: String,
    pub selected: bool,
}

/// One hunk of a single-file unstaged diff, with the file header already folded into `patch`
/// so it can be fed straight to `git apply --cached`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiffHunk {
    pub summary: String,
    pub adds: usize,
    pub dels: usize,
    pub patch: String,
    /// 1-based old-file start line from the `@@ -start,count +start,count @@` header.
    pub old_start: u32,
    /// Text after the closing `@@` on the hunk header (enclosing function), if any.
    pub tail: String,
    /// Every line of the hunk body, in order (used for per-line staging).
    pub lines: Vec<HunkLine>,
}

/// One cell of a commit row's lane graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GraphCell {
    pub glyph: char,
    pub lane: usize,
}

/// One commit row in the history list, with its lane graph prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GitLogEntry {
    pub hash: String,
    pub author: String,
    pub subject: String,
    pub graph: Vec<GraphCell>,
}

/// One local branch row in the branch picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GitBranch {
    pub name: String,
    pub current: bool,
    pub upstream: Option<String>,
}

/// Repository status snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GitStatus {
    /// False when the workspace is not inside a git repository (or git is missing).
    pub is_repo: bool,
    pub branch: Option<String>,
    pub files: Vec<GitFile>,
}

impl GitFile {
    /// The single-letter badge shown in the SCM list.
    pub(crate) fn badge(&self) -> char {
        if self.untracked {
            return 'U';
        }
        if self.index == 'U' || self.work == 'U' {
            return '!';
        }
        for ch in [self.work, self.index] {
            if ch != '.' {
                return ch;
            }
        }
        'M'
    }

    pub(crate) fn staged(&self) -> bool {
        !self.untracked && self.index != '.'
    }

    pub(crate) fn unstaged(&self) -> bool {
        self.untracked || self.work != '.'
    }
}

/// Run `git status` in `root` and parse it. Never panics; a missing git or non-repository
/// workspace yields `is_repo: false`.
pub(crate) fn read_status(root: &Path) -> GitStatus {
    let out = hidden_command(git_program())
        .arg("-C")
        .arg(root)
        .args(["--no-optional-locks", "status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"])
        .output();
    let Ok(out) = out else { return GitStatus::default() };
    if !out.status.success() {
        return GitStatus::default();
    }
    parse_porcelain_v2(&out.stdout)
}

pub(crate) fn parse_porcelain_v2(raw: &[u8]) -> GitStatus {
    let tokens: Vec<&[u8]> = raw.split(|b| *b == 0).filter(|t| !t.is_empty()).collect();
    let mut st = GitStatus { is_repo: true, ..Default::default() };
    let mut i = 0usize;
    while i < tokens.len() {
        let tok = String::from_utf8_lossy(tokens[i]).to_string();
        i += 1;
        if let Some(rest) = tok.strip_prefix("# branch.head ") {
            st.branch = Some(rest.to_string());
        } else if let Some(rest) = tok.strip_prefix("1 ") {
            let parts: Vec<&str> = rest.splitn(8, ' ').collect();
            if parts.len() == 8 {
                let xy: Vec<char> = parts[0].chars().collect();
                st.files.push(GitFile {
                    path: PathBuf::from(parts[7]),
                    index: xy.first().copied().unwrap_or('.'),
                    work: xy.get(1).copied().unwrap_or('.'),
                    untracked: false,
                    orig: None,
                });
            }
        } else if let Some(rest) = tok.strip_prefix("2 ") {
            let parts: Vec<&str> = rest.splitn(9, ' ').collect();
            if parts.len() == 9 {
                let xy: Vec<char> = parts[0].chars().collect();
                let (path, orig) = match parts[8].split_once('\t') {
                    Some((p, o)) => (PathBuf::from(p), Some(PathBuf::from(o))),
                    None => {
                        // With -z the original path is its own NUL-terminated token.
                        let orig = tokens.get(i).map(|t| PathBuf::from(String::from_utf8_lossy(t).to_string()));
                        if orig.is_some() {
                            i += 1;
                        }
                        (PathBuf::from(parts[8]), orig)
                    }
                };
                st.files.push(GitFile {
                    path,
                    index: xy.first().copied().unwrap_or('.'),
                    work: xy.get(1).copied().unwrap_or('.'),
                    untracked: false,
                    orig,
                });
            }
        } else if let Some(rest) = tok.strip_prefix("u ") {
            let parts: Vec<&str> = rest.splitn(10, ' ').collect();
            if parts.len() == 10 {
                st.files.push(GitFile { path: PathBuf::from(parts[9]), index: 'U', work: 'U', untracked: false, orig: None });
            }
        } else if let Some(rest) = tok.strip_prefix("? ") {
            st.files.push(GitFile { path: PathBuf::from(rest), index: '.', work: '?', untracked: true, orig: None });
        }
    }
    st
}

/// Score a `git.exe` candidate on Windows: prefer Git for Windows' cmd/bin entry points over
/// an MSYS2 `usr\bin\git.exe`, whose POSIX path conversion can mangle Windows paths.
fn pick_git_candidate(candidates: &[(String, std::path::PathBuf)]) -> Option<std::path::PathBuf> {
    let mut best: Option<(u8, &std::path::PathBuf)> = None;
    for (path, full) in candidates {
        let lower = path.to_ascii_lowercase().replace('/', "\\");
        let score = if lower.contains("\\git\\cmd\\") || lower.contains("\\git\\bin\\") {
            3
        } else if lower.contains("\\msys") {
            0
        } else {
            1
        };
        if score == 0 {
            continue;
        }
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, full));
        }
    }
    best.map(|(_, p)| p.clone())
}

fn resolve_git_binary() -> std::path::PathBuf {
    if !cfg!(windows) {
        return std::path::PathBuf::from("git");
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut found = Vec::new();
    for dir in std::env::split_paths(&path) {
        let cand = dir.join("git.exe");
        if cand.is_file() {
            found.push((cand.to_string_lossy().to_string(), cand.clone()));
        }
    }
    pick_git_candidate(&found).unwrap_or_else(|| std::path::PathBuf::from("git"))
}

fn git_override() -> &'static std::sync::Mutex<Option<std::path::PathBuf>> {
    static OVERRIDE: std::sync::OnceLock<std::sync::Mutex<Option<std::path::PathBuf>>> = std::sync::OnceLock::new();
    OVERRIDE.get_or_init(|| std::sync::Mutex::new(None))
}

/// Point every git call at `prog` (the `git_program` config key); `None` restores auto-detection.
pub(crate) fn set_git_program(prog: Option<&str>) {
    let v = prog
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto") && !s.eq_ignore_ascii_case("default"));
    if let Ok(mut slot) = git_override().lock() {
        *slot = v.map(std::path::PathBuf::from);
    }
}

pub(crate) fn resolved_git_binary() -> std::path::PathBuf {
    git_program()
}

fn git_program() -> std::path::PathBuf {
    if let Ok(slot) = git_override().lock() {
        if let Some(p) = slot.as_ref() {
            return p.clone();
        }
    }
    static GIT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    GIT.get_or_init(resolve_git_binary).clone()
}

/// Strip a Windows `\\?\` verbatim prefix before handing a path to `git -C`.
fn clean_root(root: &Path) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        let s = root.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return std::path::PathBuf::from(rest);
        }
    }
    root.to_path_buf()
}

/// Normalize a workspace-relative path to forward slashes (matching git's porcelain output).
fn rel_posix(path: &Path) -> std::path::PathBuf {
    std::path::PathBuf::from(path.to_string_lossy().replace('\\', "/"))
}

fn stderr_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("git error")
        .trim()
        .to_string()
}

fn run_git(root: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    hidden_command(git_program()).arg("-C").arg(clean_root(root)).args(args).output().map_err(|e| e.to_string())
}

fn rel_str(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

/// Stage the given workspace-relative paths.
pub(crate) fn stage_paths(root: &Path, paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let rels: Vec<String> = paths.iter().map(|p| rel_str(p)).collect();
    let mut args = vec!["add", "--"];
    args.extend(rels.iter().map(String::as_str));
    let out = run_git(root, &args)?;
    if out.status.success() { Ok(()) } else { Err(stderr_line(&out.stderr)) }
}

/// Remove the given workspace-relative paths from the index (keep worktree changes).
pub(crate) fn unstage_paths(root: &Path, paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let rels: Vec<String> = paths.iter().map(|p| rel_str(p)).collect();
    let mut args = vec!["reset", "-q", "HEAD", "--"];
    args.extend(rels.iter().map(String::as_str));
    let out = run_git(root, &args)?;
    if out.status.success() { Ok(()) } else { Err(stderr_line(&out.stderr)) }
}

/// Discard worktree changes: tracked paths are restored from the index (`git restore --worktree`),
/// untracked paths are deleted from disk. Returns the number of untracked files removed.
pub(crate) fn discard_paths(root: &Path, files: &[(PathBuf, bool)]) -> Result<usize, String> {
    let mut tracked: Vec<PathBuf> = Vec::new();
    let mut removed = 0usize;
    for (path, untracked) in files {
        if *untracked {
            match std::fs::remove_file(root.join(path)) {
                Ok(()) => removed += 1,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
        } else {
            tracked.push(path.clone());
        }
    }
    if !tracked.is_empty() {
        let rels: Vec<String> = tracked.iter().map(|p| rel_str(p)).collect();
        let mut args = vec!["restore", "--worktree", "--"];
        args.extend(rels.iter().map(String::as_str));
        let out = run_git(root, &args)?;
        if !out.status.success() {
            return Err(stderr_line(&out.stderr));
        }
    }
    Ok(removed)
}

pub(crate) fn stage_all(root: &Path) -> Result<(), String> {
    let out = run_git(root, &["add", "-A"])?;
    if out.status.success() { Ok(()) } else { Err(stderr_line(&out.stderr)) }
}

pub(crate) fn unstage_all(root: &Path) -> Result<(), String> {
    let out = run_git(root, &["reset", "-q"])?;
    if out.status.success() { Ok(()) } else { Err(stderr_line(&out.stderr)) }
}

/// Commit the index with `message` (stdin), optionally amending the previous commit.
pub(crate) fn commit(root: &Path, message: &str, amend: bool) -> Result<(), String> {
    let mut cmd = hidden_command(git_program());
    cmd.arg("-C").arg(clean_root(root)).args(["commit", "-q", "-F", "-"]);
    if amend {
        cmd.arg("--amend");
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(message.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(stderr_line(&out.stderr)) }
}

fn git_show(root: &Path, spec: &str) -> Option<String> {
    let out = hidden_command(git_program()).arg("-C").arg(clean_root(root)).args(["show", spec]).output().ok()?;
    if out.status.success() { Some(String::from_utf8_lossy(&out.stdout).into_owned()) } else { None }
}

/// Text of `rel` at HEAD, in the index, or in the worktree.
pub(crate) fn head_text(root: &Path, rel: &Path) -> String {
    git_show(root, &format!("HEAD:{}", rel_str(rel))).unwrap_or_default()
}

pub(crate) fn index_text(root: &Path, rel: &Path) -> String {
    git_show(root, &format!(":{}", rel_str(rel))).unwrap_or_default()
}

pub(crate) fn worktree_text(root: &Path, rel: &Path) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap_or_default()
}

/// Old/new texts for a diff view: staged compares HEAD → index, unstaged compares index → worktree.
pub(crate) fn diff_versions(root: &Path, rel: &Path, staged: bool) -> (String, String) {
    if staged {
        (head_text(root, rel), index_text(root, rel))
    } else {
        (index_text(root, rel), worktree_text(root, rel))
    }
}

/// Split a single-file `git diff` into hunks; every hunk carries the shared file header so its
/// patch applies on its own with `git apply --cached`.
fn parse_hunk_old_start(line: &str) -> u32 {
    line.strip_prefix("@@ -")
        .and_then(|rest| rest.split([' ', ',']).next())
        .and_then(|spec| spec.parse().ok())
        .unwrap_or(0)
}

fn parse_hunk_tail(line: &str) -> String {
    line.strip_prefix("@@")
        .and_then(|rest| rest.find("@@").map(|i| rest[i + 2..].trim().to_string()))
        .unwrap_or_default()
}

pub(crate) fn parse_file_hunks(diff: &str) -> Vec<DiffHunk> {
    let mut header = String::new();
    let mut raw: Vec<(String, String, u32, String, Vec<HunkLine>, usize, usize)> = Vec::new();
    // Split strictly on '\n' (not `lines()`, which eats '\r'): content lines in CRLF files keep
    // their '\r' so both whole-hunk and per-line patches apply byte-for-byte against CRLF blobs.
    for line in diff.split_terminator('\n') {
        if line.starts_with("@@ ") {
            let summary: String = line.chars().take(36).collect();
            raw.push((summary, format!("{line}\n"), parse_hunk_old_start(line), parse_hunk_tail(line), Vec::new(), 0, 0));
        } else if let Some(last) = raw.last_mut() {
            last.1.push_str(line);
            last.1.push('\n');
            let tag = match line.as_bytes().first() {
                Some(b'+') => '+',
                Some(b'-') => '-',
                Some(b'\\') => '\\',
                _ => ' ',
            };
            let text = if tag == '\\' { line.to_string() } else { line.get(1..).unwrap_or("").to_string() };
            last.4.push(HunkLine { tag, text, selected: false });
            if tag == '+' {
                last.5 += 1;
            } else if tag == '-' {
                last.6 += 1;
            }
        } else {
            header.push_str(line);
            header.push('\n');
        }
    }
    raw.into_iter()
        .map(|(summary, body, old_start, tail, lines, adds, dels)| DiffHunk {
            summary,
            adds,
            dels,
            patch: format!("{header}{body}"),
            old_start,
            tail,
            lines,
        })
        .collect()
}

/// Build a patch for `hunk` that stages only the lines whose `selected` flag is set.
///
/// Unselected `-` lines are kept, selected `+` lines are added. A unified diff lists every `-` of
/// a change block before its `+` lines, so we first build the desired staged line sequence in
/// logical (slot-paired) order per block and then diff `old` → `staged` with LCS to emit a minimal,
/// position-consistent patch. Lines keep their `\r` (CRLF) and `\ No newline at end of file`
/// markers (attached to their owning line, never dangling on a context line that is followed by
/// another line). Returns `None` when no `+`/`-` lines are selected.
pub(crate) fn partial_hunk_patch(hunk: &DiffHunk) -> Option<String> {
    let no_eol_at = |i: usize| hunk.lines.get(i + 1).is_some_and(|next| next.tag == '\\');
    let selected_any = hunk.lines.iter().any(|l| matches!(l.tag, '+' | '-') && l.selected);
    if !selected_any {
        return None;
    }

    // Old side of the hunk: every context and '-' line in order (`text` keeps '\r' on CRLF lines).
    let mut old_items: Vec<(String, bool)> = Vec::new();
    for (i, l) in hunk.lines.iter().enumerate() {
        if matches!(l.tag, ' ' | '-') {
            old_items.push((l.text.clone(), no_eol_at(i)));
        }
    }

    // New side: per contiguous change block, pair deletions and additions by slot so kept old
    // lines stay at their position and staged additions replace/insert in their own slot.
    let mut new_items: Vec<(String, bool)> = Vec::new();
    let mut i = 0usize;
    while i < hunk.lines.len() {
        if hunk.lines[i].tag == '\\' {
            i += 1;
            continue;
        }
        if hunk.lines[i].tag == ' ' {
            new_items.push((hunk.lines[i].text.clone(), no_eol_at(i)));
            i += 1;
            continue;
        }
        let mut dels: Vec<usize> = Vec::new();
        let mut adds: Vec<usize> = Vec::new();
        while i < hunk.lines.len() && hunk.lines[i].tag != ' ' {
            match hunk.lines[i].tag {
                '-' => dels.push(i),
                '+' => adds.push(i),
                _ => {}
            }
            i += 1;
        }
        for p in 0..dels.len().max(adds.len()) {
            if p < dels.len() && !hunk.lines[dels[p]].selected {
                new_items.push((hunk.lines[dels[p]].text.clone(), no_eol_at(dels[p])));
            }
            if p < adds.len() && hunk.lines[adds[p]].selected {
                new_items.push((hunk.lines[adds[p]].text.clone(), no_eol_at(adds[p])));
            }
        }
    }
    // Only the final line of the staged content can lack a terminator.
    let last_new = new_items.len().saturating_sub(1);
    for item in new_items.iter_mut().take(last_new) {
        item.1 = false;
    }

    // LCS over `(text, no_eol)` tokens yields a minimal, position-consistent diff body.
    let m = old_items.len();
    let n = new_items.len();
    let mut dp = vec![vec![0u32; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if old_items[i] == new_items[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut body: Vec<String> = Vec::new();
    let push_marked = |body: &mut Vec<String>, tag: char, item: &(String, bool)| {
        body.push(format!("{tag}{}", item.0));
        if item.1 {
            body.push("\\ No newline at end of file".to_string());
        }
    };
    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if old_items[i] == new_items[j] {
            push_marked(&mut body, ' ', &old_items[i]);
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            push_marked(&mut body, '-', &old_items[i]);
            i += 1;
        } else {
            push_marked(&mut body, '+', &new_items[j]);
            j += 1;
        }
    }
    while i < m {
        push_marked(&mut body, '-', &old_items[i]);
        i += 1;
    }
    while j < n {
        push_marked(&mut body, '+', &new_items[j]);
        j += 1;
    }

    let file_header = match hunk.patch.find("@@ ") {
        Some(pos) => &hunk.patch[..pos],
        None => "",
    };
    let tail = if hunk.tail.is_empty() { String::new() } else { format!(" {}", hunk.tail) };
    let mut out = String::with_capacity(file_header.len() + hunk.patch.len());
    out.push_str(file_header);
    out.push_str(&format!("@@ -{0},{m} +{0},{n} @@{tail}\n", hunk.old_start));
    for line in body {
        out.push_str(&line);
        out.push('\n');
    }
    Some(out)
}

/// Unstaged hunks of `rel` (`git diff` with 3 lines of context).
pub(crate) fn file_hunks(root: &Path, rel: &Path) -> Vec<DiffHunk> {
    let rel = rel_str(rel);
    let Ok(out) = hidden_command(git_program())
        .arg("-C")
        .arg(clean_root(root))
        .args(["diff", "--no-ext-diff", "--no-color", "--unified=3", "--", &rel])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_file_hunks(&String::from_utf8_lossy(&out.stdout))
}

/// Apply a patch to the index only (`git apply --cached`), leaving the worktree untouched.
pub(crate) fn apply_cached_patch(root: &Path, patch: &str) -> Result<(), String> {
    let mut cmd = hidden_command(git_program());
    cmd.arg("-C").arg(clean_root(root)).args(["apply", "--cached", "--whitespace=nowarn", "-"]);
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(patch.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(stderr_line(&out.stderr)) }
}

/// Parse `git diff --unified=0` output into `(0-based line, kind)` marks: 0 = modified,
/// 1 = added, 2 = deleted (anchored to the line before the deletion point).
pub(crate) fn parse_unified0_marks(diff: &str) -> Vec<(u32, u8)> {
    let mut marks: Vec<(u32, u8)> = Vec::new();
    for line in diff.lines() {
        let Some(rest) = line.strip_prefix("@@ -") else { continue };
        let Some((old_spec, after)) = rest.split_once(" +") else { continue };
        let Some(new_spec) = after.split(' ').next() else { continue };
        let parse = |spec: &str| -> Option<(u32, u32)> {
            let mut it = spec.split(',');
            let start: u32 = it.next()?.parse().ok()?;
            let count: u32 = it.next().and_then(|c| c.parse().ok()).unwrap_or(1);
            Some((start, count))
        };
        let (Some((_, old_count)), Some((new_start, new_count))) = (parse(old_spec), parse(new_spec)) else { continue };
        if new_count == 0 {
            marks.push((new_start.saturating_sub(1), 2));
        } else {
            let start = new_start.saturating_sub(1);
            let kind = if old_count == 0 { 1 } else { 0 };
            for l in start..start + new_count.min(5000) {
                marks.push((l, kind));
            }
        }
    }
    marks.sort_by_key(|(l, _)| *l);
    marks.dedup_by_key(|(l, _)| *l);
    marks
}

/// Change marks of `rel` against HEAD (`git diff --unified=0 HEAD -- rel`), or against the empty
/// tree when HEAD is unborn so staged new files in a fresh repo still show gutter marks.
pub(crate) fn diff_line_marks(root: &Path, rel: &Path) -> Vec<(u32, u8)> {
    // Freshly `git init`ed repositories have an unborn HEAD (`git diff HEAD` exits 128), which hid
    // gutter marks for staged new files. Fall back to the repo's empty tree object id so staged
    // lines are diffed against an empty baseline; untracked files still use the caller's fallback.
    let has_head = run_git(root, &["rev-parse", "--verify", "--quiet", "HEAD"])
        .map(|o| o.status.success())
        .unwrap_or(false);
    let empty_tree: String;
    let base: &str = if has_head {
        "HEAD"
    } else {
        // `mktree` with null stdin sees immediate EOF and prints the empty tree id in the repo's
        // hash format (SHA-1 `4b825dc…` or SHA-256).
        let Ok(mt) = run_git(root, &["mktree"]) else { return Vec::new() };
        if !mt.status.success() {
            return Vec::new();
        }
        empty_tree = String::from_utf8_lossy(&mt.stdout).trim().to_string();
        if empty_tree.is_empty() {
            return Vec::new();
        }
        &empty_tree
    };
    let Ok(out) = run_git(
        root,
        &["diff", "--no-ext-diff", "--no-color", "--unified=0", base, "--", &rel_str(rel)],
    ) else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_unified0_marks(&String::from_utf8_lossy(&out.stdout))
}

struct RawLogRow {
    short: String,
    full: String,
    parents: Vec<String>,
    author: String,
    subject: String,
}

/// Parse `git log --pretty=format:%h%x1f%H%x1f%P%x1f%an%x1f%s` output into history rows with a
/// lane graph: active lanes track the commit each column is waiting for; a commit replaces its
/// lane with its first parent and opens extra lanes (drawn `╮`) for merge parents.
pub(crate) fn parse_log(raw: &str) -> Vec<GitLogEntry> {
    let rows: Vec<RawLogRow> = raw
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\x1f');
            let short = parts.next()?.trim().to_string();
            if short.is_empty() {
                return None;
            }
            let full = parts.next().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&short).to_string();
            let parents: Vec<String> = parts.next().unwrap_or("").split_whitespace().map(str::to_string).collect();
            let author = parts.next().unwrap_or("").trim().to_string();
            let subject = parts.next().unwrap_or("").trim().to_string();
            Some(RawLogRow { short, full, parents, author, subject })
        })
        .collect();
    let mut lanes: Vec<Option<String>> = Vec::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let col = match lanes.iter().position(|h| h.as_deref() == Some(row.full.as_str())) {
            Some(c) => c,
            None => {
                let c = lanes.iter().position(|h| h.is_none()).unwrap_or(lanes.len());
                if c == lanes.len() {
                    lanes.push(None);
                }
                lanes[c] = Some(row.full.clone());
                c
            }
        };
        let mut next = lanes.clone();
        let mut extra: Vec<usize> = Vec::new();
        match row.parents.first() {
            Some(first) => {
                let already = lanes.iter().enumerate().any(|(i, h)| i != col && h.as_deref() == Some(first.as_str()));
                next[col] = if already { None } else { Some(first.clone()) };
            }
            None => next[col] = None,
        }
        for parent in row.parents.iter().skip(1) {
            if let Some(p) = next.iter().position(|h| h.as_deref() == Some(parent.as_str())) {
                extra.push(p);
                continue;
            }
            let lane = next
                .iter()
                .enumerate()
                .position(|(i, h)| i >= col && h.is_none())
                .or_else(|| next.iter().position(|h| h.is_none()))
                .unwrap_or(next.len());
            if lane == next.len() {
                next.push(Some(parent.clone()));
            } else {
                next[lane] = Some(parent.clone());
            }
            extra.push(lane);
        }
        let width = lanes.len().max(next.len()).max(col + 1);
        let mut cells: Vec<GraphCell> = (0..width)
            .map(|lane| {
                let glyph = if lane == col {
                    '●'
                } else if extra.contains(&lane) {
                    if lane < col { '╭' } else { '╮' }
                } else if lanes.get(lane).is_some_and(|h| h.is_some()) || next.get(lane).is_some_and(|h| h.is_some()) {
                    '│'
                } else {
                    ' '
                };
                GraphCell { glyph, lane }
            })
            .collect();
        while cells.last().is_some_and(|c| c.glyph == ' ') {
            cells.pop();
        }
        lanes = next;
        while lanes.last().is_some_and(|h| h.is_none()) {
            lanes.pop();
        }
        out.push(GitLogEntry { hash: row.short, author: row.author, subject: row.subject, graph: cells });
    }
    out
}

/// Recent commits on HEAD, newest first, with lane graph data for merges.
pub(crate) fn log_entries(root: &Path, limit: usize) -> Vec<GitLogEntry> {
    let Ok(out) = hidden_command(git_program())
        .arg("-C")
        .arg(root)
        .args(["log", &format!("-n{limit}"), "--pretty=format:%h%x1f%H%x1f%P%x1f%an%x1f%s"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_log(&String::from_utf8_lossy(&out.stdout))
}

/// Parse `git for-each-ref --format=%(refname:short)\t%(HEAD)\t%(upstream:short)` output.
pub(crate) fn parse_branches(raw: &str) -> Vec<GitBranch> {
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let name = parts.next()?.trim();
            if name.is_empty() {
                return None;
            }
            let head = parts.next().unwrap_or("").trim();
            let upstream = parts.next().unwrap_or("").trim();
            Some(GitBranch {
                name: name.to_string(),
                current: head == "*",
                upstream: (!upstream.is_empty()).then(|| upstream.to_string()),
            })
        })
        .collect()
}

/// Local branches with the current one first, then alphabetical.
pub(crate) fn list_branches(root: &Path) -> Vec<GitBranch> {
    let Ok(out) = run_git(root, &["for-each-ref", "--format=%(refname:short)\t%(HEAD)\t%(upstream:short)", "refs/heads"]) else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let mut list = parse_branches(&String::from_utf8_lossy(&out.stdout));
    list.sort_by(|a, b| b.current.cmp(&a.current).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    list
}

/// Switch the worktree to an existing local branch.
pub(crate) fn switch_branch(root: &Path, name: &str) -> Result<(), String> {
    let out = run_git(root, &["switch", name])?;
    if out.status.success() {
        return Ok(());
    }
    let err = stderr_line(&out.stderr);
    if err.contains("is not a git command") {
        let fallback = run_git(root, &["checkout", name])?;
        return if fallback.status.success() { Ok(()) } else { Err(stderr_line(&fallback.stderr)) };
    }
    Err(err)
}

/// Full `git show` text for a commit (header, stat and patch) for the read-only patch tab.
pub(crate) fn commit_patch(root: &Path, hash: &str) -> String {
    let Ok(out) = hidden_command(git_program())
        .arg("-C")
        .arg(root)
        .args([
            "show",
            "--stat",
            "--patch",
            "--date=iso",
            "--format=commit %h%nAuthor: %an <%ae>%nDate:   %ad%n%n    %s%n",
            hash,
        ])
        .output()
    else {
        return String::new();
    };
    if !out.status.success() {
        return String::new();
    }
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Short inline blame for a 0-based line: `author · summary`. `None` when the file is not
/// tracked or git has no blame for that line.
pub(crate) fn blame_line(root: &Path, rel: &Path, line0: u32) -> Option<String> {
    let range = format!("{},{}", line0 + 1, line0 + 1);
    let out = hidden_command(git_program())
        .arg("-C")
        .arg(root)
        .args(["blame", "--line-porcelain", "-L", &range, "--", &rel_str(rel)])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut author = None;
    let mut summary = None;
    for line in text.lines() {
        if let Some(a) = line.strip_prefix("author ") {
            author = Some(a.trim().to_string());
        } else if let Some(s) = line.strip_prefix("summary ") {
            summary = Some(s.trim().to_string());
        }
    }
    let author = author?;
    let summary = summary.unwrap_or_default();
    Some(if summary.is_empty() { author } else { format!("{author} · {summary}") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn unborn_head_line_marks_diff_staged_files_against_empty_tree() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("liditor-git-unborn-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let genv = |cmd: &mut Command| {
            cmd.env("GIT_AUTHOR_NAME", "Smoke")
                .env("GIT_AUTHOR_EMAIL", "smoke@example.com")
                .env("GIT_COMMITTER_NAME", "Smoke")
                .env("GIT_COMMITTER_EMAIL", "smoke@example.com");
        };
        let mut init = Command::new("git");
        init.arg("-C").arg(&dir).args(["init", "-q", "-b", "main"]);
        genv(&mut init);
        assert!(init.status().unwrap().success());
        for (k, v) in [("user.name", "Smoke"), ("user.email", "smoke@example.com"), ("core.autocrlf", "false")] {
            let mut cfgc = Command::new("git");
            cfgc.arg("-C").arg(&dir).args(["config", k, v]);
            assert!(cfgc.status().unwrap().success());
        }

        std::fs::write(dir.join("staged.txt"), "one\ntwo\n").unwrap();
        stage_paths(&dir, &[std::path::PathBuf::from("staged.txt")]).unwrap();
        let marks = diff_line_marks(&dir, std::path::Path::new("staged.txt"));
        assert_eq!(marks, vec![(0, 1), (1, 1)], "staged new lines marked against empty tree on unborn HEAD");

        let mut commit = Command::new("git");
        commit.arg("-C").arg(&dir).args(["commit", "-qm", "init"]);
        genv(&mut commit);
        assert!(commit.status().unwrap().success());
        std::fs::write(dir.join("staged.txt"), "one\ntwo\nthree\n").unwrap();
        let marks_after = diff_line_marks(&dir, std::path::Path::new("staged.txt"));
        assert_eq!(marks_after, vec![(2, 1)], "after first commit only the added third line is marked");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_changed_staged_untracked_renamed_and_conflicted() {
        // NUL-separated porcelain v2 records.
        let raw = b"# branch.oid abc\0# branch.head main\0# branch.ab +1 -0\0\
1 .M N... 100644 100644 100644 aaa bbb src/a.rs\0\
1 M. N... 100644 100644 100644 aaa bbb src/b.rs\0\
1 MM N... 100644 100644 100644 aaa bbb src/c.rs\0\
2 R. N... 100644 100644 100644 aaa bbb R100 new.rs\0old.rs\0\
? docs/new.md\0\
u UU N... 100644 100644 100644 100644 aaa bbb ccc conflict.rs\0";
        let st = parse_porcelain_v2(raw);
        assert!(st.is_repo);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!(st.files.len(), 6);
        assert_eq!(st.files[0].path, PathBuf::from("src/a.rs"));
        assert_eq!((st.files[0].badge(), st.files[0].staged(), st.files[0].unstaged()), ('M', false, true));
        assert_eq!((st.files[1].badge(), st.files[1].staged(), st.files[1].unstaged()), ('M', true, false));
        assert_eq!((st.files[2].badge(), st.files[2].staged(), st.files[2].unstaged()), ('M', true, true));
        assert_eq!(st.files[3].path, PathBuf::from("new.rs"));
        assert_eq!(st.files[3].orig, Some(PathBuf::from("old.rs")));
        assert_eq!(st.files[3].badge(), 'R');
        assert!(st.files[4].untracked);
        assert_eq!(st.files[4].badge(), 'U');
        assert_eq!(st.files[5].badge(), '!');
        assert!(st.files[5].staged() && st.files[5].unstaged());
    }

    #[test]
    fn parses_git_log_rows_into_a_lane_graph() {
        let raw = "def5678\x1fdef5678full\x1fabc1234full\x1fAlice\x1fadd feature\nabc1234\x1fabc1234full\x1f\x1fSmoke\x1finit commit\n";
        let rows = parse_log(raw);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].hash.as_str(), rows[0].author.as_str(), rows[0].subject.as_str()), ("def5678", "Alice", "add feature"));
        assert_eq!(rows[0].graph, vec![GraphCell { glyph: '●', lane: 0 }]);
        assert_eq!(rows[1].graph, vec![GraphCell { glyph: '●', lane: 0 }]);

        // Merge commit with two parents opens a second lane, which closes when the second parent shows up.
        let merge = "mmmmmmm\x1fM\x1fA B\x1fSmoke\x1fmerge\naaaaaaa\x1fA\x1f\x1fSmoke\x1fleft\nbbbbbbb\x1fB\x1f\x1fAlice\x1fright\n";
        let rows = parse_log(merge);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].graph, vec![GraphCell { glyph: '●', lane: 0 }, GraphCell { glyph: '╮', lane: 1 }]);
        assert_eq!(rows[1].graph, vec![GraphCell { glyph: '●', lane: 0 }, GraphCell { glyph: '│', lane: 1 }]);
        assert_eq!(rows[2].graph, vec![GraphCell { glyph: ' ', lane: 0 }, GraphCell { glyph: '●', lane: 1 }]);
        assert!(parse_log("").is_empty());
    }

    #[test]
    fn parses_unified_zero_hunks_into_marks() {
        let diff = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-one\n+two\n@@ -3,0 +4,2 @@\n+x\n+y\n@@ -5,2 +6,0 @@\n-p\n-q\n";
        assert_eq!(parse_unified0_marks(diff), vec![(0, 0), (3, 1), (4, 1), (5, 2)]);
        assert!(parse_unified0_marks("no diff here").is_empty());
    }

    #[test]
    fn stage_commit_and_diff_against_a_real_repo() {
        let dir = std::env::temp_dir().join(format!("liditor-git-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let genv = |cmd: &mut Command| {
            cmd.env("GIT_AUTHOR_NAME", "Smoke")
                .env("GIT_AUTHOR_EMAIL", "smoke@example.com")
                .env("GIT_COMMITTER_NAME", "Smoke")
                .env("GIT_COMMITTER_EMAIL", "smoke@example.com");
        };
        let mut init = Command::new("git");
        init.arg("-C").arg(&dir).args(["init", "-q", "-b", "main"]);
        genv(&mut init);
        assert!(init.status().unwrap().success());
        for (k, v) in [("user.name", "Smoke"), ("user.email", "smoke@example.com"), ("core.autocrlf", "false")] {
            let mut cfgc = Command::new("git");
            cfgc.arg("-C").arg(&dir).args(["config", k, v]);
            genv(&mut cfgc);
            assert!(cfgc.status().unwrap().success());
        }
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        assert!(stage_all(&dir).is_ok());
        let mut c = Command::new("git");
        c.arg("-C").arg(&dir).args(["commit", "-qm", "init"]);
        genv(&mut c);
        assert!(c.status().unwrap().success());

        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        let st = read_status(&dir);
        assert!(st.files.iter().any(|f| f.path == PathBuf::from("a.txt") && f.work == 'M'));
        let (old, new) = diff_versions(&dir, Path::new("a.txt"), false);
        assert_eq!(old, "one\n");
        assert_eq!(new, "one\ntwo\n");
        assert!(stage_paths(&dir, &[PathBuf::from("a.txt")]).is_ok());
        let st = read_status(&dir);
        assert!(st.files.iter().any(|f| f.path == PathBuf::from("a.txt") && f.staged()));
        let (old_staged, new_staged) = diff_versions(&dir, Path::new("a.txt"), true);
        assert_eq!((old_staged.as_str(), new_staged.as_str()), ("one\n", "one\ntwo\n"));
        assert!(commit(&dir, "add two\n", false).is_ok());
        let st = read_status(&dir);
        assert!(st.files.is_empty());
        assert!(blame_line(&dir, Path::new("a.txt"), 1).is_some_and(|b| b.starts_with("Smoke")));
        // Unstage a newly staged change.
        std::fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        assert!(stage_all(&dir).is_ok());
        assert!(unstage_all(&dir).is_ok());
        let st = read_status(&dir);
        assert!(st.files.iter().any(|f| f.path == PathBuf::from("a.txt") && !f.staged() && f.work == 'M'));
        // Discard: tracked file goes back to the index text, untracked file is deleted.
        std::fs::write(dir.join("scratch.txt"), "temp\n").unwrap();
        let n = discard_paths(&dir, &[(PathBuf::from("a.txt"), false), (PathBuf::from("scratch.txt"), true)]).unwrap();
        assert_eq!(n, 1);
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "one\ntwo\n");
        assert!(!dir.join("scratch.txt").exists());
        let st = read_status(&dir);
        assert!(st.files.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_file_hunks_and_branches() {
        let diff = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n-a\n+b\n c\n@@ -8,3 +8,4 @@\n d\n+e\n f\n";
        let hunks = parse_file_hunks(diff);
        assert_eq!(hunks.len(), 2);
        assert_eq!((hunks[0].adds, hunks[0].dels), (1, 1));
        assert_eq!((hunks[1].adds, hunks[1].dels), (1, 0));
        assert!(hunks[0].patch.starts_with("diff --git a/x b/x"));
        assert!(!hunks[0].patch.contains("@@ -8"));
        assert!(parse_file_hunks("").is_empty());
        let branches = parse_branches("main\t*\torigin/main\nfeature\t\torigin/feature\nlocal\t\t\n");
        assert_eq!(branches.len(), 3);
        assert!(branches[0].current);
        assert_eq!(branches[0].upstream.as_deref(), Some("origin/main"));
        assert_eq!(branches[2].upstream, None);
    }

    #[test]
    fn stages_one_hunk_and_switches_branches_in_a_real_repo() {
        let dir = std::env::temp_dir().join(format!("liditor-git-hunks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = |args: &[&str]| {
            let mut c = Command::new("git");
            c.arg("-C").arg(&dir).args(args);
            c.env("GIT_AUTHOR_NAME", "Smoke")
                .env("GIT_AUTHOR_EMAIL", "smoke@example.com")
                .env("GIT_COMMITTER_NAME", "Smoke")
                .env("GIT_COMMITTER_EMAIL", "smoke@example.com");
            assert!(c.status().unwrap().success(), "git {args:?} failed");
        };
        run(&["init", "-q", "-b", "main"]);
        run(&["config", "user.name", "Smoke"]);
        run(&["config", "user.email", "smoke@example.com"]);
        run(&["config", "core.autocrlf", "false"]);
        let original: String = (0..14).map(|i| format!("line {i}\n")).collect();
        std::fs::write(dir.join("a.txt"), &original).unwrap();
        assert!(stage_all(&dir).is_ok());
        run(&["commit", "-qm", "init"]);
        run(&["branch", "aaa-feature"]);

        let branches = list_branches(&dir);
        assert_eq!(branches.first().map(|b| (b.name.as_str(), b.current)), Some(("main", true)));
        assert!(branches.iter().any(|b| b.name == "aaa-feature"));
        assert!(switch_branch(&dir, "aaa-feature").is_ok());
        let branches = list_branches(&dir);
        assert_eq!(branches.first().map(|b| (b.name.as_str(), b.current)), Some(("aaa-feature", true)));
        assert!(switch_branch(&dir, "main").is_ok());

        let modified = original.replacen("line 0", "line zero", 1).replacen("line 10", "line ten", 1);
        std::fs::write(dir.join("a.txt"), &modified).unwrap();
        let hunks = file_hunks(&dir, Path::new("a.txt"));
        assert_eq!(hunks.len(), 2, "hunks: {:?}", hunks.iter().map(|h| &h.summary).collect::<Vec<_>>());
        assert!(apply_cached_patch(&dir, &hunks[0].patch).is_ok());
        let idx = index_text(&dir, Path::new("a.txt"));
        assert!(idx.contains("line zero"));
        assert!(idx.contains("line 10\n"));
        assert!(!idx.contains("line ten"));
        let remaining = file_hunks(&dir, Path::new("a.txt"));
        assert_eq!(remaining.len(), 1);
        assert!(apply_cached_patch(&dir, &remaining[0].patch).is_ok());
        assert_eq!(index_text(&dir, Path::new("a.txt")), modified);
        assert_eq!(worktree_text(&dir, Path::new("a.txt")), modified);
        let st = read_status(&dir);
        assert!(st.files.iter().any(|f| f.path == PathBuf::from("a.txt") && f.staged() && !f.unstaged()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stages_selected_lines_of_a_hunk_in_a_real_repo() {
        let dir = std::env::temp_dir().join(format!("liditor-git-lines-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = |args: &[&str]| {
            let mut c = Command::new("git");
            c.arg("-C").arg(&dir).args(args);
            c.env("GIT_AUTHOR_NAME", "Smoke")
                .env("GIT_AUTHOR_EMAIL", "smoke@example.com")
                .env("GIT_COMMITTER_NAME", "Smoke")
                .env("GIT_COMMITTER_EMAIL", "smoke@example.com");
            assert!(c.status().unwrap().success(), "git {args:?} failed");
        };
        run(&["init", "-q", "-b", "main"]);
        run(&["config", "user.name", "Smoke"]);
        run(&["config", "user.email", "smoke@example.com"]);
        run(&["config", "core.autocrlf", "false"]);
        std::fs::write(dir.join("a.txt"), "alpha\nbeta\ngamma\ndelta\n").unwrap();
        assert!(stage_all(&dir).is_ok());
        run(&["commit", "-qm", "init"]);
        let modified = "ALPHA\nBETA\ngamma\ndelta\n";
        std::fs::write(dir.join("a.txt"), modified).unwrap();
        let hunks = file_hunks(&dir, Path::new("a.txt"));
        assert_eq!(hunks.len(), 1, "both replacements should share one hunk");
        assert_eq!(hunks[0].lines.iter().filter(|l| l.tag == '+').count(), 2);
        assert_eq!(hunks[0].lines.iter().filter(|l| l.tag == '-').count(), 2);
        // Select only the alpha → ALPHA pair; beta must stay untouched in the index.
        assert!(partial_hunk_patch(&hunks[0]).is_none(), "nothing selected yields no patch");
        let mut h = hunks[0].clone();
        for line in &mut h.lines {
            if (line.tag == '-' && line.text == "alpha") || (line.tag == '+' && line.text == "ALPHA") {
                line.selected = true;
            }
        }
        let patch = partial_hunk_patch(&h).unwrap();
        assert!(patch.contains("@@ -1,4 +1,4 @@"), "patch was: {patch}");
        assert!(apply_cached_patch(&dir, &patch).is_ok());
        let idx = index_text(&dir, Path::new("a.txt"));
        assert!(idx.contains("ALPHA"));
        assert!(idx.contains("beta\n"));
        assert!(!idx.contains("BETA"));
        // Stage the remaining beta → BETA change; the index now matches the worktree.
        let rest = file_hunks(&dir, Path::new("a.txt"));
        assert_eq!(rest.len(), 1);
        let mut h = rest[0].clone();
        for line in &mut h.lines {
            if matches!(line.tag, '+' | '-') {
                line.selected = true;
            }
        }
        let patch = partial_hunk_patch(&h).unwrap();
        assert!(apply_cached_patch(&dir, &patch).is_ok());
        assert_eq!(index_text(&dir, Path::new("a.txt")), modified);
        assert_eq!(worktree_text(&dir, Path::new("a.txt")), modified);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_repository_yields_default() {
        let dir = std::env::temp_dir().join(format!("liditor-git-nonrepo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let st = read_status(&dir);
        assert!(!st.is_repo || st.files.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn prefers_git_for_windows_over_msys() {
        let cands = vec![
            ("C:\\msys64\\usr\\bin\\git.exe".to_string(), PathBuf::from("msys")),
            ("C:\\Program Files\\Git\\cmd\\git.exe".to_string(), PathBuf::from("gitcmd")),
            ("D:\\tools\\git.exe".to_string(), PathBuf::from("other")),
        ];
        assert_eq!(pick_git_candidate(&cands), Some(PathBuf::from("gitcmd")));
        assert_eq!(pick_git_candidate(&cands[..1]), None);
        assert_eq!(rel_posix(Path::new("a\\b\\c.rs")), PathBuf::from("a/b/c.rs"));
    }

    use std::sync::atomic::{AtomicUsize, Ordering};

    static REPO_SEQ: AtomicUsize = AtomicUsize::new(0);

    struct TestRepo {
        dir: PathBuf,
    }

    impl TestRepo {
        fn new(tag: &str) -> Self {
            let n = REPO_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("liditor-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let r = Self { dir };
            r.git(&["init", "-q", "-b", "main"]);
            r.git(&["config", "user.name", "Smoke"]);
            r.git(&["config", "user.email", "smoke@example.com"]);
            r.git(&["config", "core.autocrlf", "false"]);
            r.git(&["config", "maintenance.auto", "false"]);
            r.git(&["config", "gc.auto", "0"]);
            r
        }

        fn git(&self, args: &[&str]) {
            let out = Command::new("git")
                .arg("-C")
                .arg(&self.dir)
                .args(args)
                .env("GIT_AUTHOR_NAME", "Smoke")
                .env("GIT_AUTHOR_EMAIL", "smoke@example.com")
                .env("GIT_COMMITTER_NAME", "Smoke")
                .env("GIT_COMMITTER_EMAIL", "smoke@example.com")
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
        }

        fn write_bytes(&self, name: &str, bytes: &[u8]) {
            std::fs::write(self.dir.join(name), bytes).unwrap();
        }

        fn commit_file(&self, name: &str, bytes: &[u8]) {
            self.write_bytes(name, bytes);
            self.git(&["add", "--", name]);
            self.git(&["commit", "-qm", "init"]);
        }

        fn index_bytes(&self, name: &str) -> Vec<u8> {
            let out = Command::new("git").arg("-C").arg(&self.dir).args(["show", &format!(":{name}")]).output().unwrap();
            assert!(out.status.success(), "git show :{name} failed");
            out.stdout
        }
    }

    impl Drop for TestRepo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn stage_matching(root: &Path, rel: &str, pred: impl Fn(char, &str) -> bool) {
        let hunks = file_hunks(root, Path::new(rel));
        assert!(!hunks.is_empty(), "expected at least one unstaged hunk in {rel}");
        for h in &hunks {
            let mut h = h.clone();
            for l in &mut h.lines {
                if matches!(l.tag, '+' | '-') && pred(l.tag, &l.text) {
                    l.selected = true;
                }
            }
            if let Some(patch) = partial_hunk_patch(&h) {
                apply_cached_patch(root, &patch).unwrap_or_else(|e| panic!("git apply failed: {e}\npatch:\n{patch}"));
            }
        }
    }

    #[test]
    fn partial_patch_keeps_eof_markers_for_emitted_lines_only() {
        // Select only the non-final added line (`new1`) while leaving `-old` unstaged: `old` must
        // gain a newline terminator because `new1` now follows it; unselected `new2` is omitted.
        let repo = TestRepo::new("eof-add-first");
        repo.commit_file("a.txt", b"old");
        repo.write_bytes("a.txt", b"new1\nnew2");
        let hunks = file_hunks(&repo.dir, Path::new("a.txt"));
        assert_eq!(hunks.len(), 1);
        let mut h = hunks[0].clone();
        for l in &mut h.lines {
            l.selected = l.tag == '+' && l.text == "new1";
        }
        let patch = partial_hunk_patch(&h).unwrap();
        assert!(!patch.contains("new2"), "unselected addition must be omitted: {patch}");
        apply_cached_patch(&repo.dir, &patch).expect("partial patch with EOF change applies cleanly");
        assert_eq!(repo.index_bytes("a.txt"), b"old\nnew1\n");

        // Select only the last added line `new2` (which has no final newline in worktree): the
        // staged blob must preserve the missing final newline via its `\` marker.
        let mut h2 = hunks[0].clone();
        for l in &mut h2.lines {
            l.selected = l.tag == '+' && l.text == "new2";
        }
        let patch2 = partial_hunk_patch(&h2).unwrap();
        assert!(patch2.contains("+new2\n\\ No newline at end of file\n"), "EOF marker missing on selected tail line:\n{patch2}");
        let repo2 = TestRepo::new("eof-add-last");
        repo2.commit_file("a.txt", b"old");
        repo2.write_bytes("a.txt", b"new1\nnew2");
        apply_cached_patch(&repo2.dir, &patch2).expect("partial patch selecting only EOF line applies");
        assert_eq!(repo2.index_bytes("a.txt"), b"old\nnew2");
    }

    #[test]
    fn partial_stage_preserves_missing_final_newline_combinations() {
        // (before, after, selection predicate tag+text, expected index bytes)
        let cases: Vec<(&[u8], &[u8], fn(char, &str) -> bool, &[u8])> = vec![
            (
                b"alpha\nbeta",
                b"ALPHA\nbeta",
                |tag, t| (tag == '-' && t == "alpha") || (tag == '+' && t == "ALPHA"),
                b"ALPHA\nbeta",
            ),
            (b"alpha\nbeta", b"alpha\nBETA", |_, t| t == "beta" || t == "BETA", b"alpha\nBETA"),
            (b"alpha\nbeta", b"alpha\nBETA", |tag, t| tag == '-' && t == "beta", b"alpha\n"),
            (b"alpha\nbeta", b"alpha\nbeta\n", |_, _| true, b"alpha\nbeta\n"),
            (b"alpha\nbeta\n", b"alpha\nbeta", |_, _| true, b"alpha\nbeta"),
            (b"alpha\nbeta", b"", |_, _| true, b""),
            // Keeping `-beta` while staging `+BETA` keeps beta as its own line and adds BETA below it.
            (b"alpha\nbeta", b"alpha\nBETA", |tag, t| tag == '+' && t == "BETA", b"alpha\nbeta\nBETA"),
        ];
        for (i, (before, after, pred, want)) in cases.into_iter().enumerate() {
            let repo = TestRepo::new(&format!("eof-{i}"));
            repo.commit_file("a.txt", before);
            repo.write_bytes("a.txt", after);
            stage_matching(&repo.dir, "a.txt", pred);
            assert_eq!(repo.index_bytes("a.txt"), want, "case {i} staged wrong bytes");
            // Staging partial hunks must never touch the worktree file itself.
            assert_eq!(std::fs::read(repo.dir.join("a.txt")).unwrap(), after, "worktree changed on case {i}");
        }
    }

    #[test]
    fn partial_and_hunk_stage_preserve_crlf_bytes() {
        // Per-line staging on CRLF keeps unselected context lines CRLF, with no LF mixing.
        let repo = TestRepo::new("crlf-lines");
        repo.commit_file("a.txt", b"alpha\r\nbeta\r\ngamma\r\n");
        repo.write_bytes("a.txt", b"ALPHA\r\nBETA\r\ngamma\r\n");
        stage_matching(&repo.dir, "a.txt", |_, t| t.trim_end_matches('\r') == "alpha" || t.trim_end_matches('\r') == "ALPHA");
        assert_eq!(repo.index_bytes("a.txt"), b"ALPHA\r\nbeta\r\ngamma\r\n");

        // Staging the rest keeps CRLF and produces an index identical to the worktree.
        stage_matching(&repo.dir, "a.txt", |tag, _| tag == '+' || tag == '-');
        assert_eq!(repo.index_bytes("a.txt"), b"ALPHA\r\nBETA\r\ngamma\r\n");

        // Whole-hunk staging also uses CRLF-preserving raw patch text.
        let repo2 = TestRepo::new("crlf-hunk");
        repo2.commit_file("a.txt", b"alpha\r\nbeta\r\n");
        repo2.write_bytes("a.txt", b"ALPHA\r\nbeta\r\n");
        let hunks = file_hunks(&repo2.dir, Path::new("a.txt"));
        assert_eq!(hunks.len(), 1);
        apply_cached_patch(&repo2.dir, &hunks[0].patch).expect("whole hunk patch should apply on CRLF");
        assert_eq!(repo2.index_bytes("a.txt"), b"ALPHA\r\nbeta\r\n");

        // Mixed EOL: staging only one line's edit must not normalize other lines' line endings.
        let repo3 = TestRepo::new("mixed-eol");
        repo3.commit_file("a.txt", b"alpha\nbeta\ngamma\n");
        repo3.write_bytes("a.txt", b"alpha\r\nBETA\r\ngamma\n");
        stage_matching(&repo3.dir, "a.txt", |_, t| t.trim_end_matches('\r') == "beta" || t.trim_end_matches('\r') == "BETA");
        assert_eq!(repo3.index_bytes("a.txt"), b"alpha\nBETA\r\ngamma\n");
    }

    #[test]
    fn git_events_from_previous_root_are_ignored_without_touching_inflight_flags() {
        let _io = crate::app::SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let repo_a = TestRepo::new("ev-root-a");
        let repo_b = TestRepo::new("ev-root-b");
        let mut app = crate::app::test_app(&repo_a.dir);
        app.git_status_inflight = true;
        app.git_blame_inflight = true;
        app.note = "unchanged".to_string();

        let stale = GitEvent::Status {
            root: repo_b.dir.clone(),
            status: GitStatus { is_repo: true, branch: Some("stale".into()), ..Default::default() },
            log: Vec::new(),
        };
        assert!(!app.apply_git_event(stale));
        assert!(!app.git.is_repo, "stale status from repo B must not be applied to repo A");
        assert!(app.git_status_inflight && app.git_blame_inflight, "in-flight flags for current root must not be cleared");
        assert_eq!(app.note, "unchanged");

        let fresh = GitEvent::Status {
            root: repo_a.dir.clone(),
            status: GitStatus { is_repo: true, branch: Some("main".into()), ..Default::default() },
            log: Vec::new(),
        };
        assert!(app.apply_git_event(fresh));
        assert!(app.git.is_repo && !app.git_status_inflight);
    }

    #[test]
    fn discard_event_reloads_tracked_encoding_and_closes_untracked_tabs() {
        let _io = crate::app::SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let repo = TestRepo::new("discard-apply");
        repo.commit_file("tracked.txt", b"alpha\r\nbeta\r\ngamma\r\n");
        repo.write_bytes("tracked.txt", b"alpha\r\nCHANGED WORKTREE\r\ngamma\r\n");
        repo.write_bytes("new.txt", b"untracked scratch\n");
        repo.write_bytes("other.txt", b"other\n");

        let mut app = crate::app::test_app(&repo.dir);
        app.open(&repo.dir.join("tracked.txt"));
        // Dirty the open tracked buffer and simulate clean unsaved-looking state divergence.
        { let e = &mut app.docs[0].edit; let n = e.text.len(); e.set_selection(0, n); }
        app.docs[0].edit.insert("buffer text not on disk");
        app.docs[0].dirty = true;
        app.open(&repo.dir.join("new.txt")); // untracked tab, active
        app.open(&repo.dir.join("other.txt"));
        assert!(app.docs.iter().any(|d| d.path.as_deref() == Some(repo.dir.join("new.txt").as_path())));

        // Perform the actual git discard, then deliver the matching worker event.
        let paths = vec![(PathBuf::from("tracked.txt"), false), (PathBuf::from("new.txt"), true)];
        discard_paths(&repo.dir, &paths).expect("discard_paths succeeds");
        assert!(!repo.dir.join("new.txt").exists(), "untracked file removed from disk");

        let handled = app.apply_git_event(GitEvent::Discard { root: repo.dir.clone(), paths, result: Ok(1) });
        assert!(handled);
        assert!(app.docs.iter().all(|d| d.path.as_deref() != Some(repo.dir.join("new.txt").as_path())), "untracked deleted file's tab must be closed");
        assert!(app.docs.iter().any(|d| d.path.as_deref() == Some(repo.dir.join("other.txt").as_path())));
        let tracked_idx = app.docs.iter().position(|d| d.path.as_deref() == Some(repo.dir.join("tracked.txt").as_path())).expect("tracked tab stays open");
        let d = &app.docs[tracked_idx];
        assert!(!d.dirty && d.edit.text == d.saved, "tracked buffer must be clean after discard, not just visually dirty=false with stale saved");
        assert_eq!(d.edit.text, "alpha\nbeta\ngamma\n", "tracked buffer content restored from CRLF disk via encoding reader");
        assert_eq!(std::fs::read(repo.dir.join("tracked.txt")).unwrap(), b"alpha\r\nbeta\r\ngamma\r\n", "disk CRLF bytes restored verbatim");
        assert_eq!(app.note, app.t("msg.discarded"));
    }

}



use crate::app::App;
use crate::git_worker::{GitEvent, GitRequest};

impl App {
    fn queue_git(&self, req: GitRequest) -> bool {
        self.git_worker.as_ref().is_some_and(|w| w.tx.send(req).is_ok())
    }

    /// Ask the next poll to re-read git status, blame and change marks immediately.
    pub(crate) fn force_git_refresh(&mut self) {
        self.git_at = -100.0;
        self.blame_key = None;
        self.blame_at = -10.0;
        self.git_marks_path = None;
        self.git_marks_at = -10.0;
    }

    /// Poll the background git worker: drain finished events, schedule throttled status/blame/
    /// marks requests, and return true when the view should repaint. No git commands run here.
    pub(crate) fn poll_git(&mut self, t: f64) -> bool {
        let mut changed = self.poll_git_events();
        // Status/log refresh: 2s in a repo, backing off to 10s when the folder is not one.
        let due = if self.git.is_repo {
            2.0
        } else if self.git_at > 0.0 {
            10.0
        } else {
            0.0
        };
        if t - self.git_at >= due && !self.git_status_inflight {
            self.git_at = t;
            if self.queue_git(GitRequest::Status { root: self.root.clone(), with_log: true }) {
                self.git_status_inflight = true;
            }
        }
        self.refresh_blame(t);
        changed |= self.refresh_git_marks(t);
        changed
    }

    fn poll_git_events(&mut self) -> bool {
        let mut events = Vec::new();
        if let Some(w) = &self.git_worker {
            while let Ok(ev) = w.rx.try_recv() {
                events.push(ev);
            }
        }
        let mut changed = false;
        for ev in events {
            changed |= self.apply_git_event(ev);
        }
        changed
    }

    fn apply_git_event(&mut self, ev: GitEvent) -> bool {
        let ev_root = match &ev {
            GitEvent::Status { root, .. } | GitEvent::Blame { root, .. } | GitEvent::Marks { root, .. }
            | GitEvent::Stage { root, .. } | GitEvent::StageAll { root, .. } | GitEvent::UnstageAll { root, .. }
            | GitEvent::Commit { root, .. } | GitEvent::Discard { root, .. } | GitEvent::Diff { root, .. }
            | GitEvent::DiffAll { root, .. } | GitEvent::CommitPatch { root, .. } | GitEvent::StageHunk { root, .. }
            | GitEvent::Branches { root, .. } | GitEvent::Switched { root, .. } => root.as_path(),
        };
        // Replies from a workspace we have already left must neither overwrite current Git state
        // nor clear in-flight flags that belong to requests queued for the current root.
        if ev_root != self.root.as_path() {
            return false;
        }
        match ev {
            GitEvent::Status { status, log, .. } => {
                self.git_status_inflight = false;
                let was_repo = self.git.is_repo;
                let mut changed = false;
                if status != self.git {
                    self.git = status;
                    changed = true;
                }
                if log != self.git_log {
                    self.git_log = log;
                    changed = true;
                }
                if !was_repo && self.git.is_repo {
                    // A fresh repository appeared: let blame/marks query right away.
                    self.blame_key = None;
                    self.blame_at = -10.0;
                    self.git_marks_path = None;
                    self.git_marks_at = -10.0;
                }
                changed
            }
            GitEvent::Blame { rel, line, text, .. } => {
                self.git_blame_inflight = false;
                let full = self.root.join(&rel);
                if self.blame_key.as_ref() == Some(&(full, line)) && self.blame != text {
                    self.blame = text;
                    return true;
                }
                false
            }
            GitEvent::Marks { rel, mut marks, .. } => {
                self.git_marks_inflight = false;
                let full = self.root.join(&rel);
                if self.git_marks_path.as_deref() == Some(full.as_path()) {
                    if marks.is_empty() && self.git.files.iter().any(|f| f.untracked && rel_posix(&f.path) == rel_posix(&rel)) {
                        let lines = self
                            .docs
                            .get(self.active)
                            .filter(|d| d.path.as_deref() == Some(full.as_path()))
                            .map(|d| d.edit.text.lines().count())
                            .or_else(|| std::fs::read_to_string(&full).ok().map(|t| t.lines().count()))
                            .unwrap_or(0);
                        marks = (0..lines.min(5000) as u32).map(|l| (l, 1)).collect();
                    }
                    if marks != self.git_marks {
                        self.git_marks = marks;
                        return true;
                    }
                }
                false
            }
            GitEvent::Stage { staged_section, result, .. } => {
                match result {
                    Ok(()) => {
                        self.note = self.t(if staged_section { "msg.unstaged_one" } else { "msg.staged_one" }).to_string();
                        self.force_git_refresh();
                    }
                    Err(e) => self.note = e,
                }
                true
            }
            GitEvent::StageAll { result, .. } => {
                match result {
                    Ok(()) => {
                        self.note = self.t("msg.staged_one").to_string();
                        self.force_git_refresh();
                    }
                    Err(e) => self.note = e,
                }
                true
            }
            GitEvent::UnstageAll { result, .. } => {
                match result {
                    Ok(()) => {
                        self.note = self.t("msg.unstaged_one").to_string();
                        self.force_git_refresh();
                    }
                    Err(e) => self.note = e,
                }
                true
            }
            GitEvent::Commit { message, result, .. } => {
                match result {
                    Ok(()) => {
                        self.git_commit.set_selection(0, self.git_commit.text.len());
                        self.git_commit.insert("");
                        self.git_amend = false;
                        let short: String = message.lines().next().unwrap_or("").chars().take(28).collect();
                        self.note = format!("{}: {short}", self.t("msg.committed"));
                        self.force_git_refresh();
                    }
                    Err(e) => self.note = format!("{}: {e}", self.t("msg.commit_failed")),
                }
                true
            }
            GitEvent::Discard { paths, result, .. } => {
                match result {
                    Ok(_) => {
                        let mut removed_tabs = Vec::new();
                        for (rel, untracked) in &paths {
                            let full = self.root.join(rel);
                            if *untracked {
                                // Untracked files were deleted from disk: close their open tabs
                                // instead of leaving dead buffers pointing at missing paths.
                                for (i, d) in self.docs.iter().enumerate() {
                                    if d.path.as_deref() == Some(full.as_path()) {
                                        removed_tabs.push(i);
                                    }
                                }
                            } else {
                                // Tracked files were restored by `git restore --worktree`: reload
                                // with encoding/EOL/BOM detection and update `saved` so `dirty`
                                // is truly clean, then sync the LSP buffer for that document.
                                let indices: Vec<usize> = self
                                    .docs
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, d)| d.path.as_deref() == Some(full.as_path()))
                                    .map(|(i, _)| i)
                                    .collect();
                                for idx in indices {
                                    self.reload_from_disk(idx);
                                    self.sync_doc_lsp(idx);
                                }
                            }
                            let _ = std::fs::remove_file(liditor_core::session::backup_path(&self.session_path(), &full.to_string_lossy()));
                        }
                        if !removed_tabs.is_empty() {
                            self.remove_doc_indices(&removed_tabs, false);
                            self.after_activate();
                        }
                        self.note = self.t("msg.discarded").to_string();
                        self.force_git_refresh();
                    }
                    Err(e) => self.note = e,
                }
                true
            }
            GitEvent::Diff { rel, staged, old, new, hunks, .. } => {
                if old == new {
                    if self.diff_open && self.diff_file.as_ref().is_some_and(|(p, s)| *s == staged && rel_posix(p) == rel_posix(&rel)) {
                        self.diff_open = false;
                        self.diff_file = None;
                        self.diff_hunks.clear();
                        self.diff_line_open = None;
                    }
                    self.note = self.t("diff.no_change").to_string();
                } else {
                    let label = self.t(if staged { "git.staged_label" } else { "git.worktree_label" });
                    self.diff_title = format!("{} — {} ({label})", self.t("git.diff_title"), rel.to_string_lossy());
                    self.diff.set_files(vec![rune_kit::diff::FileDiff::from_texts(rel.to_string_lossy().to_string(), &old, &new)]);
                    self.diff_file = Some((rel, staged));
                    self.diff_hunks = hunks;
                    self.diff_line_open = None;
                    self.diff_open = true;
                }
                true
            }
            GitEvent::DiffAll { list, .. } => {
                if list.is_empty() {
                    self.note = self.t("diff.no_change").to_string();
                } else {
                    let files: Vec<rune_kit::diff::FileDiff> = list
                        .into_iter()
                        .map(|(name, old, new)| rune_kit::diff::FileDiff::from_texts(name, &old, &new))
                        .collect();
                    self.diff_title = format!("{} ({})", self.t("git.diff_all_title"), files.len());
                    self.diff.set_files(files);
                    self.diff_file = None;
                    self.diff_hunks.clear();
                    self.diff_line_open = None;
                    self.diff_open = true;
                }
                true
            }
            GitEvent::CommitPatch { hash, subject, patch, .. } => {
                if patch.is_empty() {
                    self.note = self.t("msg.commit_read_failed").to_string();
                    return true;
                }
                let name = format!("{hash}.patch");
                if let Some(i) = self.docs.iter().position(|d| d.path.is_none() && d.name == name) {
                    self.activate(i);
                } else {
                    let mut doc = Doc::new(None, name, patch, Some("diff"), Eol::Lf, false, TextEncoding::Utf8, true);
                    doc.dirty = false;
                    doc.saved = doc.edit.text.clone();
                    self.docs.push(doc);
                    self.active = self.docs.len() - 1;
                    self.after_activate();
                }
                let short: String = subject.chars().take(28).collect();
                self.note = format!("{} {hash} {short}", self.t("msg.commit_opened"));
                true
            }
            GitEvent::StageHunk { rel, result, lines, .. } => {
                match result {
                    Ok(()) => {
                        self.note = self.t(if lines { "msg.lines_staged" } else { "msg.hunk_staged" }).to_string();
                        self.diff_line_open = None;
                        self.force_git_refresh();
                        if self.diff_open
                            && self
                                .diff_file
                                .as_ref()
                                .is_some_and(|(p, staged)| !*staged && rel_posix(p) == rel_posix(&rel))
                        {
                            self.queue_git(GitRequest::Diff { root: self.root.clone(), rel, staged: false });
                        }
                    }
                    Err(e) => self.note = format!("{}: {e}", self.t("msg.hunk_failed")),
                }
                true
            }
            GitEvent::Branches { list, .. } => {
                self.branches = Some(list);
                true
            }
            GitEvent::Switched { name, result, .. } => {
                self.branches = None;
                match result {
                    Ok(()) => {
                        self.note = format!("{}: {name}", self.t("msg.branched"));
                        self.force_git_refresh();
                    }
                    Err(e) => self.note = e,
                }
                true
            }
        }
    }

    /// Update the inline blame label when the caret line or active file moved (throttled).
    pub(crate) fn refresh_blame(&mut self, t: f64) {
        if !self.config.git_blame {
            self.blame = None;
            return;
        }
        if !self.git.is_repo {
            self.blame = None;
            return;
        }
        let Some(d) = self.docs.get(self.active) else {
            self.blame = None;
            return;
        };
        let Some(path) = d.path.clone() else {
            self.blame = None;
            return;
        };
        let line = liditor_core::text::byte_line_col(&d.edit.text, d.edit.focus.min(d.edit.text.len())).0;
        let key = (path.clone(), line);
        if self.blame_key.as_ref() == Some(&key) {
            return;
        }
        if t - self.blame_at < 0.3 || self.git_blame_inflight {
            return;
        }
        self.blame_at = t;
        self.blame_key = Some(key);
        let rel = rel_posix(&path.strip_prefix(&self.root).map(Path::to_path_buf).unwrap_or_else(|_| path.clone()));
        if self.queue_git(GitRequest::Blame { root: self.root.clone(), rel, line }) {
            self.git_blame_inflight = true;
        } else {
            self.blame = None;
        }
    }

    /// Stage or unstage `index`'s path on the worker thread.
    pub(crate) fn git_stage_index(&mut self, index: usize, staged_section: bool) {
        let Some(f) = self.git.files.get(index).cloned() else { return };
        self.queue_git(GitRequest::Stage { root: self.root.clone(), path: f.path, staged_section });
    }

    pub(crate) fn git_stage_everything(&mut self) {
        self.queue_git(GitRequest::StageAll { root: self.root.clone() });
    }

    pub(crate) fn git_unstage_everything(&mut self) {
        self.queue_git(GitRequest::UnstageAll { root: self.root.clone() });
    }

    /// Stage only the `index`-th unstaged hunk of the file currently shown in the diff view.
    pub(crate) fn git_stage_hunk(&mut self, index: usize) {
        let Some(hunk) = self.diff_hunks.get(index).cloned() else { return };
        let Some((rel, staged)) = self.diff_file.clone() else { return };
        if staged {
            return;
        }
        self.queue_git(GitRequest::StageHunk { root: self.root.clone(), rel, patch: hunk.patch, lines: false });
    }

    /// Stage only the lines whose `selected` flag is set in hunk `index` of the open diff.
    pub(crate) fn git_stage_hunk_lines(&mut self, index: usize) {
        let Some(hunk) = self.diff_hunks.get(index) else { return };
        let Some(patch) = partial_hunk_patch(hunk) else {
            self.note = self.t("diff.pick_none").to_string();
            return;
        };
        let Some((rel, staged)) = self.diff_file.clone() else { return };
        if staged {
            return;
        }
        self.queue_git(GitRequest::StageHunk { root: self.root.clone(), rel, patch, lines: true });
    }

    /// Toggle the `changed_idx`-th added/removed line of hunk `hunk_idx` for per-line staging.
    pub(crate) fn git_toggle_hunk_line(&mut self, hunk_idx: usize, changed_idx: usize) {
        let Some(hunk) = self.diff_hunks.get_mut(hunk_idx) else { return };
        let mut seen = 0usize;
        for line in hunk.lines.iter_mut() {
            if !matches!(line.tag, '+' | '-') {
                continue;
            }
            if seen == changed_idx {
                line.selected = !line.selected;
                return;
            }
            seen += 1;
        }
    }

    /// Ask the worker for local branches; the picker overlay opens when the event arrives.
    pub(crate) fn open_branches(&mut self) {
        if self.git.is_repo {
            self.queue_git(GitRequest::Branches { root: self.root.clone() });
        }
    }

    /// Switch to a local branch on the worker; the overlay closes immediately and the result is
    /// reported in the status bar.
    pub(crate) fn switch_branch(&mut self, name: &str) {
        if self.git.branch.as_deref() == Some(name) {
            self.branches = None;
            return;
        }
        let name = name.to_string();
        self.branches = None;
        self.queue_git(GitRequest::SwitchBranch { root: self.root.clone(), name });
    }

    /// Refresh gutter change marks for the active buffer's git diff against HEAD (throttled).
    /// Returns true when the set of marks changed so the view repaints.
    pub(crate) fn refresh_git_marks(&mut self, t: f64) -> bool {
        let before = self.git_marks.clone();
        if !self.config.git_gutter_marks {
            self.git_marks.clear();
            return !before.is_empty();
        }
        let Some(path) = self.docs.get(self.active).and_then(|d| d.path.clone()) else {
            self.git_marks.clear();
            self.git_marks_path = None;
            return !before.is_empty();
        };
        let same = self.git_marks_path.as_deref() == Some(path.as_path());
        if same && t - self.git_marks_at < 0.8 {
            return false;
        }
        if self.git_marks_inflight {
            return false;
        }
        self.git_marks_at = t;
        self.git_marks_path = Some(path.clone());
        if !self.git.is_repo {
            self.git_marks.clear();
            return !before.is_empty();
        }
        let Ok(rel) = path.strip_prefix(&self.root) else {
            self.git_marks.clear();
            return !before.is_empty();
        };
        if self.queue_git(GitRequest::Marks { root: self.root.clone(), rel: rel_posix(rel) }) {
            self.git_marks_inflight = true;
        }
        false
    }

    /// Open every uncommitted change (untracked, worktree and staged-only entries) as one
    /// multi-file diff view, like the combined changes tab in mature editors.
    pub(crate) fn open_all_git_diffs(&mut self) {
        if !self.git.is_repo {
            return;
        }
        let entries: Vec<(PathBuf, bool, bool)> = self
            .git
            .files
            .iter()
            .map(|f| (f.path.clone(), f.untracked, !f.untracked && !f.unstaged() && f.staged()))
            .collect();
        if entries.is_empty() {
            self.note = self.t("diff.no_change").to_string();
            return;
        }
        self.queue_git(GitRequest::DiffAll { root: self.root.clone(), entries });
    }

    /// Open a commit's header/stat/patch in a read-only scratch tab (reused for the same hash).
    pub(crate) fn open_commit_patch(&mut self, hash: &str, subject: &str) {
        let root = self.root.clone();
        let hash = hash.to_string();
        let subject = subject.to_string();
        self.queue_git(GitRequest::CommitPatch { root, hash, subject });
    }

    /// Ask for confirmation before discarding worktree changes for one file.
    pub(crate) fn git_ask_discard(&mut self, index: usize) {
        let Some(f) = self.git.files.get(index).cloned() else { return };
        if !f.unstaged() {
            return;
        }
        self.git_discard = Some(crate::app::GitDiscard { paths: vec![(f.path, f.untracked)] });
    }

    /// Ask for confirmation before discarding every worktree change (untracked files included).
    pub(crate) fn git_ask_discard_all(&mut self) {
        let paths: Vec<(PathBuf, bool)> = self.git.files.iter().filter(|f| f.unstaged()).map(|f| (f.path.clone(), f.untracked)).collect();
        if paths.is_empty() {
            return;
        }
        self.git_discard = Some(crate::app::GitDiscard { paths });
    }

    /// Confirmed discard: runs on the worker; the event reloads open buffers and drops backups.
    pub(crate) fn git_confirm_discard(&mut self) {
        let Some(req) = self.git_discard.take() else { return };
        self.queue_git(GitRequest::Discard { root: self.root.clone(), paths: req.paths });
    }

    /// Commit the staged changes with the message in `git_commit` (amend when toggled).
    pub(crate) fn git_commit_now(&mut self) -> bool {
        let msg = self.git_commit.text.trim().to_string();
        self.git_prompt = false;
        if msg.is_empty() {
            self.note = self.t("msg.commit_empty").to_string();
            return false;
        }
        let amend = self.git_amend;
        self.queue_git(GitRequest::Commit { root: self.root.clone(), message: msg, amend })
    }

    /// Open the diff view for a SCM row: staged rows compare HEAD → index, unstaged rows compare
    /// index → worktree. The diff texts are produced on the worker thread.
    pub(crate) fn open_git_diff(&mut self, index: usize, staged_section: bool) {
        let Some(f) = self.git.files.get(index).cloned() else { return };
        let staged = staged_section && f.staged();
        self.queue_git(GitRequest::Diff { root: self.root.clone(), rel: f.path, staged });
    }
}
