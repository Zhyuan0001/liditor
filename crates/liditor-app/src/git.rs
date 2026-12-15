//! Working-tree status read from the system `git` CLI (`status --porcelain=v2`), used by the
//! Source Control sidebar and the branch indicator in the status bar.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
    let out = Command::new("git")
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

fn stderr_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("git error")
        .trim()
        .to_string()
}

fn run_git(root: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    Command::new("git").arg("-C").arg(root).args(args).output().map_err(|e| e.to_string())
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
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args(["commit", "-q", "-F", "-"]);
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
    let out = Command::new("git").arg("-C").arg(root).args(["show", spec]).output().ok()?;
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

/// Short inline blame for a 0-based line: `author · summary`. `None` when the file is not
/// tracked or git has no blame for that line.
pub(crate) fn blame_line(root: &Path, rel: &Path, line0: u32) -> Option<String> {
    let range = format!("{},{}", line0 + 1, line0 + 1);
    let out = Command::new("git")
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
        for (k, v) in [("user.name", "Smoke"), ("user.email", "smoke@example.com")] {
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
}

use crate::app::App;

impl App {
    /// Ask the next poll to re-read git status and blame immediately.
    pub(crate) fn force_git_refresh(&mut self) {
        self.git_at = -100.0;
        self.blame_key = None;
    }

    /// Update the inline blame label when the caret line or active file moved (throttled).
    pub(crate) fn refresh_blame(&mut self, t: f64) {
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
        if t - self.blame_at < 0.3 {
            return;
        }
        self.blame_at = t;
        self.blame_key = Some(key);
        if !self.git.is_repo {
            self.blame = None;
            return;
        }
        let rel = path.strip_prefix(&self.root).map(Path::to_path_buf).unwrap_or_else(|_| path.clone());
        self.blame = blame_line(&self.root, &rel, line);
    }

    /// Stage or unstage `index`'s path depending on which section the button belongs to.
    pub(crate) fn git_stage_index(&mut self, index: usize, staged_section: bool) {
        let Some(f) = self.git.files.get(index).cloned() else { return };
        let res = if staged_section {
            unstage_paths(&self.root, std::slice::from_ref(&f.path))
        } else {
            stage_paths(&self.root, std::slice::from_ref(&f.path))
        };
        match res {
            Ok(()) => {
                self.note = self.t(if staged_section { "msg.unstaged_one" } else { "msg.staged_one" }).to_string();
                self.force_git_refresh();
            }
            Err(e) => self.note = e,
        }
    }

    pub(crate) fn git_stage_everything(&mut self) {
        match stage_all(&self.root) {
            Ok(()) => {
                self.note = self.t("msg.staged_one").to_string();
                self.force_git_refresh();
            }
            Err(e) => self.note = e,
        }
    }

    pub(crate) fn git_unstage_everything(&mut self) {
        match unstage_all(&self.root) {
            Ok(()) => {
                self.note = self.t("msg.unstaged_one").to_string();
                self.force_git_refresh();
            }
            Err(e) => self.note = e,
        }
    }

    /// Commit the staged changes with the message in `git_commit` (amend when toggled).
    pub(crate) fn git_commit_now(&mut self) -> bool {
        let msg = self.git_commit.text.trim().to_string();
        self.git_prompt = false;
        if msg.is_empty() {
            self.note = self.t("msg.commit_empty").to_string();
            return false;
        }
        match commit(&self.root, &msg, self.git_amend) {
            Ok(()) => {
                self.git_commit.set_selection(0, self.git_commit.text.len());
                self.git_commit.insert("");
                self.git_amend = false;
                let short: String = msg.lines().next().unwrap_or("").chars().take(28).collect();
                self.note = format!("{}: {short}", self.t("msg.committed"));
                self.force_git_refresh();
                true
            }
            Err(e) => {
                self.note = format!("{}: {e}", self.t("msg.commit_failed"));
                false
            }
        }
    }

    /// Open the diff view for a SCM row: staged rows compare HEAD → index, unstaged rows compare
    /// index → worktree.
    pub(crate) fn open_git_diff(&mut self, index: usize, staged_section: bool) {
        let Some(f) = self.git.files.get(index).cloned() else { return };
        let staged = staged_section && f.staged();
        let (old, new) = diff_versions(&self.root, &f.path, staged);
        if old == new {
            self.note = self.t("diff.no_change").to_string();
            return;
        }
        let label = self.t(if staged { "git.staged_label" } else { "git.worktree_label" });
        self.diff_title = format!("{} — {} ({label})", self.t("git.diff_title"), f.path.to_string_lossy());
        self.diff.set_files(vec![rune_kit::diff::FileDiff::from_texts(f.path.to_string_lossy().to_string(), &old, &new)]);
        self.diff_open = true;
    }
}
