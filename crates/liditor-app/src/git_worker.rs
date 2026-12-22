//! Background worker for every git CLI call so the UI thread never blocks on `git.exe`
//! (on Windows a single git invocation costs 80–300 ms, which used to stall the event loop).

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use crate::git::{
    DiffHunk, GitBranch, GitLogEntry, GitStatus, apply_cached_patch, blame_line, commit, commit_patch, diff_line_marks, diff_versions,
    discard_paths, file_hunks, list_branches, log_entries, read_status, stage_all, stage_paths, switch_branch,
    unstage_all, unstage_paths, worktree_text,
};

#[derive(Debug)]
pub(crate) enum GitRequest {
    Status { root: PathBuf, with_log: bool },
    Blame { root: PathBuf, rel: PathBuf, line: u32 },
    Marks { root: PathBuf, rel: PathBuf },
    Stage { root: PathBuf, path: PathBuf, staged_section: bool },
    StageAll { root: PathBuf },
    UnstageAll { root: PathBuf },
    Commit { root: PathBuf, message: String, amend: bool },
    Discard { root: PathBuf, paths: Vec<(PathBuf, bool)> },
    Diff { root: PathBuf, rel: PathBuf, staged: bool },
    DiffAll { root: PathBuf, entries: Vec<(PathBuf, bool, bool)> },
    CommitPatch { root: PathBuf, hash: String, subject: String },
    StageHunk { root: PathBuf, rel: PathBuf, patch: String, lines: bool },
    Branches { root: PathBuf },
    SwitchBranch { root: PathBuf, name: String },
}

/// Every event carries the workspace root it came from so stale replies from a previous root
/// never touch the new workspace's state or clear its in-flight flags.
#[derive(Debug)]
pub(crate) enum GitEvent {
    Status { root: PathBuf, status: GitStatus, log: Vec<GitLogEntry> },
    Blame { root: PathBuf, rel: PathBuf, line: u32, text: Option<String> },
    Marks { root: PathBuf, rel: PathBuf, marks: Vec<(u32, u8)> },
    Stage { root: PathBuf, staged_section: bool, result: Result<(), String> },
    StageAll { root: PathBuf, result: Result<(), String> },
    UnstageAll { root: PathBuf, result: Result<(), String> },
    Commit { root: PathBuf, message: String, result: Result<(), String> },
    Discard { root: PathBuf, paths: Vec<(PathBuf, bool)>, result: Result<usize, String> },
    Diff { root: PathBuf, rel: PathBuf, staged: bool, old: String, new: String, hunks: Vec<DiffHunk> },
    DiffAll { root: PathBuf, list: Vec<(String, String, String)> },
    CommitPatch { root: PathBuf, hash: String, subject: String, patch: String },
    StageHunk { root: PathBuf, rel: PathBuf, result: Result<(), String>, lines: bool },
    Branches { root: PathBuf, list: Vec<GitBranch> },
    Switched { root: PathBuf, name: String, result: Result<(), String> },
}

pub(crate) struct GitWorker {
    pub tx: Sender<GitRequest>,
    pub rx: Receiver<GitEvent>,
}

/// Spawn the single git worker thread. It exits once the request sender is dropped.
pub(crate) fn spawn() -> GitWorker {
    let (tx, rx) = channel::<GitRequest>();
    let (etx, erx) = channel::<GitEvent>();
    let _ = std::thread::Builder::new().name("liditor-git".into()).spawn(move || worker(rx, etx));
    GitWorker { tx, rx: erx }
}

fn worker(rx: Receiver<GitRequest>, tx: Sender<GitEvent>) {
    while let Ok(req) = rx.recv() {
        let ev = match req {
            GitRequest::Status { root, with_log } => {
                let status = read_status(&root);
                let log = if with_log && status.is_repo { log_entries(&root, 60) } else { Vec::new() };
                GitEvent::Status { root, status, log }
            }
            GitRequest::Blame { root, rel, line } => {
                let text = blame_line(&root, &rel, line);
                GitEvent::Blame { root, rel, line, text }
            }
            GitRequest::Marks { root, rel } => GitEvent::Marks { marks: diff_line_marks(&root, &rel), root, rel },
            GitRequest::Stage { root, path, staged_section } => {
                let result = if staged_section {
                    unstage_paths(&root, std::slice::from_ref(&path))
                } else {
                    stage_paths(&root, std::slice::from_ref(&path))
                };
                GitEvent::Stage { root, staged_section, result }
            }
            GitRequest::StageAll { root } => {
                let result = stage_all(&root);
                GitEvent::StageAll { root, result }
            }
            GitRequest::UnstageAll { root } => {
                let result = unstage_all(&root);
                GitEvent::UnstageAll { root, result }
            }
            GitRequest::Commit { root, message, amend } => {
                let result = commit(&root, &message, amend);
                GitEvent::Commit { root, message, result }
            }
            GitRequest::Discard { root, paths } => {
                let result = discard_paths(&root, &paths);
                GitEvent::Discard { root, paths, result }
            }
            GitRequest::Diff { root, rel, staged } => {
                let (old, new) = diff_versions(&root, &rel, staged);
                let hunks = if staged { Vec::new() } else { file_hunks(&root, &rel) };
                GitEvent::Diff { root, rel, staged, old, new, hunks }
            }
            GitRequest::DiffAll { root, entries } => {
                let mut out = Vec::new();
                for (rel, untracked, staged_only) in entries {
                    let (old, new) = if untracked {
                        (String::new(), worktree_text(&root, &rel))
                    } else if staged_only {
                        diff_versions(&root, &rel, true)
                    } else {
                        diff_versions(&root, &rel, false)
                    };
                    if old != new {
                        out.push((rel.to_string_lossy().to_string(), old, new));
                    }
                }
                GitEvent::DiffAll { root, list: out }
            }
            GitRequest::CommitPatch { root, hash, subject } => {
                let patch = commit_patch(&root, &hash);
                GitEvent::CommitPatch { root, hash, subject, patch }
            }
            GitRequest::StageHunk { root, rel, patch, lines } => {
                let result = apply_cached_patch(&root, &patch);
                GitEvent::StageHunk { root, rel, result, lines }
            }
            GitRequest::Branches { root } => {
                let list = list_branches(&root);
                GitEvent::Branches { root, list }
            }
            GitRequest::SwitchBranch { root, name } => {
                let result = switch_branch(&root, &name);
                GitEvent::Switched { root, name, result }
            }
        };
        if tx.send(ev).is_err() {
            return;
        }
    }
}
