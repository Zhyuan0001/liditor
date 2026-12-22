//! Background worker for every git CLI call so the UI thread never blocks on `git.exe`
//! (on Windows a single git invocation costs 80–300 ms, which used to stall the event loop).
//!
//! 中文模块导读（Git 后台工作线程：把「会阻塞的子进程调用」从 UI 主线程彻底剥离）：
//! - 为什么需要它？每次 `git status`、`git diff`、`git log`、`git blame` 都要启动外部 `git.exe` 子进程，冷启动或大盘仓库可能要几十到几百毫秒。如果放在主线程里同步跑，界面每隔几秒就会卡一下。
//! - 架构模式（非常标准的生产者-消费者 + 消息泵）：主线程持有 `GitWorker { tx: Sender<GitRequest>, rx: Receiver<GitEvent> }`；`spawn()` 启动名为 `"liditor-git"` 的专用后台线程，循环阻塞 `rx.recv()` 从请求队列领任务、在后台调 `git.rs` 的纯函数执行命令，再把结果包装成 `GitEvent` 从另一条 channel 发回主线程，由 `App::poll_git` 每帧收取更新 UI。
//! - 关键细节：所有请求和事件结构体里都带上 `root: PathBuf`（工作区根目录）——这样用户切换文件夹后，后台迟到的旧工作区结果回来时能一眼认出并丢弃（见 `git.rs` 的 `apply_git_event` 首行守卫）！

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use crate::git::{
    DiffHunk, GitBranch, GitLogEntry, GitStatus, apply_cached_patch, blame_line, commit, commit_patch, diff_line_marks, diff_versions,
    discard_paths, file_hunks, list_branches, log_entries, read_status, stage_all, stage_paths, switch_branch,
    unstage_all, unstage_paths, worktree_text,
};

#[derive(Debug)]
/// 主线程发给 Git 后台线程的任务枚举：查状态 `Status`、行级 blame、行修改标记 `Marks`、暂存/取消暂存/提交/放弃更改 `Discard`、单文件或全部 Diff、暂存某个 hunk（或选定行）、分支列表与切换分支。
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
/// Git 后台线程回传给主线程的结果事件枚举：注意除了计算结果外，**每个变体都原样携带发起时的 `root`（和部分上下文如 `rel`、`message`、`staged_section`）**，主线程据此校验时效并更新对应 UI（如提交成功清空提交框、放弃更改后重载已打开的标签）。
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
/// 创建双向 mpsc 通道（`tx/rx` 传请求，`etx/erx` 传事件），启动 `liditor-git` 命名线程并把持有权移交给闭包，返回主线程持有的两端句柄。后台线程退出条件：主线程 drop 掉请求发送端（应用关闭）导致 `rx.recv()` 返回 `Err`，或向主线程发送事件失败。
pub(crate) fn spawn() -> GitWorker {
    let (tx, rx) = channel::<GitRequest>();
    let (etx, erx) = channel::<GitEvent>();
    let _ = std::thread::Builder::new().name("liditor-git".into()).spawn(move || worker(rx, etx));
    GitWorker { tx, rx: erx }
}

/// 后台工作循环：顺序处理队列里的每一个 `GitRequest` 并映射为对应的 `GitEvent`。
/// 顺序队列的好处：**同一类操作天然串行不会互相踩踏**（比如连续暂存再提交不会并发冲突）；而且只用一个后台线程，不用为每个 git 命令建线程。
/// 注意 `Stage` 请求里 `staged_section` 的含义：若点击的是「已暂存区」的文件则执行 `unstage_paths`（取消暂存），点击「未暂存区」则执行 `stage_paths`（暂存）——一个入口同时服务两个列表。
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
