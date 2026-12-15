//! Working-tree status read from the system `git` CLI (`status --porcelain=v2`), used by the
//! Source Control sidebar and the branch indicator in the status bar.

use std::path::{Path, PathBuf};
use std::process::Command;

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
    fn non_repository_yields_default() {
        let dir = std::env::temp_dir().join(format!("liditor-git-nonrepo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let st = read_status(&dir);
        assert!(!st.is_repo || st.files.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
