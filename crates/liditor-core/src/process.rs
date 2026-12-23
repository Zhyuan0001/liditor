//! Child-process helpers shared by every crate.
//!
//! 中文模块导读（跨 crate 共用的子进程小工具，核心就为了治好 Windows 上的一个经典 GUI 毛病）：
//! - Windows 下 Rust 编译出的窗口 GUI 程序（subsystem = windows）如果直接 `Command::new("git")` 起控制台子进程，系统会**闪出一个黑色 cmd 控制台窗口并抢走输入焦点**（尤其 LSP 或 Git 轮询频繁调用时非常恼人）。
//! - `hidden_command` 在 Windows 上给 `Command` 加上 `CREATE_NO_WINDOW (0x08000000)` 创建标志，让子进程在后台静默运行没有控制台窗口；在非 Windows 平台就是普通的 `Command::new`。全项目的 LSP、Git、外部格式化器、`fc-list`/`reg` 查询统一走它。
//! - `run_command_with_timeout` 解决外部命令行工具（如格式化器）的**两大经典进程通信灾难**：① 管道缓冲区只有几十 KB（Linux 通常 64KB），若父进程先一次性 `stdin.write_all` 再读 stdout，子进程 stdout 写满阻塞后不再读 stdin，两边互相等待造成**死锁冻屏**；② 子进程挂起或卡死时 `wait_with_output()` 没有超时上限，会把编辑器主线程无限期卡死。本模块用三条并发线程分别喂 stdin、读 stdout、读 stderr，主线程用 `try_wait` 轮询超时，超时就 `kill` 并立即返回，绝不冻住 UI。

use std::ffi::OsStr;
use std::io::{Read, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// `Command::new` that never opens a console window on Windows (`CREATE_NO_WINDOW`) so GUI
/// builds spawning git, formatters or language server shims do not flicker a console or steal
/// focus. A no-op elsewhere.
pub fn hidden_command(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Standard output, standard error and exit status captured from a child process.
#[derive(Debug)]
pub struct CapturedOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Why `run_command_with_timeout` failed before producing a complete process result.
#[derive(Debug)]
pub enum RunProcessError {
    /// Spawning the process or polling its exit status failed at the OS level.
    Io(std::io::Error),
    /// The process did not exit within the allowed budget and was killed.
    Timeout(Duration),
}

impl std::fmt::Display for RunProcessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunProcessError::Io(e) => write!(f, "process io error: {e}"),
            RunProcessError::Timeout(d) => write!(f, "process timed out after {}s", d.as_secs()),
        }
    }
}

impl std::error::Error for RunProcessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RunProcessError::Io(e) => Some(e),
            RunProcessError::Timeout(_) => None,
        }
    }
}

/// Spawn `cmd` with piped stdin/stdout/stderr, write `input` to stdin and capture both output
/// streams concurrently, killing the child if it outlives `timeout`.
///
/// 防死锁原理（答辩高频考点：操作系统管道缓冲区的双向通信）：
/// - OS 管道是固定容量的环形缓冲区（典型 64KB）。如果主线程先把全部输入写进 stdin 再读 stdout，当输入 >64KB 且子进程先产生 >64KB 输出时，子进程卡在写满 stdout 无法读 stdin、父进程卡在写满 stdin 无法读 stdout，形成经典 AB 死锁。
/// - 这里拆成三条独立 worker 线程：① writer 线程喂完 stdin 后关闭句柄（给子进程发 EOF）；② stdout reader 线程持续 `read_to_end` 排空输出管道；③ stderr reader 线程持续排空错误管道（防止 stderr 塞满 64KB 也会卡住子进程！）。
/// - 主线程只以 15ms 粒度 `try_wait` 轮询子进程是否退出并检查超时：一旦超时，`kill` + `wait` 收尸防僵尸进程，随后**只 drop 不 join** 读取线程句柄——万一格式化器派生的孙进程继承了管道且不肯退出，`read_to_end` 会阻塞在那些后台线程里，但**编辑器 UI 主线程永远立即恢复自由**。
/// - 正常退出的路径下 `join` 三个 worker 线程：子进程已退出，管道写端关闭，reader 读到 EOF 立即返回，收齐完整 stdout/stderr 字节（没有非 UTF-8 损失转换，由调用方决定怎么解码）。
pub fn run_command_with_timeout(mut cmd: Command, input: &[u8], timeout: Duration) -> Result<CapturedOutput, RunProcessError> {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(RunProcessError::Io)?;
    let mut child_stdin = child.stdin.take();
    let mut child_stdout = child.stdout.take();
    let mut child_stderr = child.stderr.take();
    let input_owned = input.to_vec();

    let writer = thread::spawn(move || {
        if let Some(mut w) = child_stdin.take() {
            // 对端提前退出（如参数错误直接报错退出）会导致 BrokenPipe，属正常情况，忽略写错误即可，真正的退出码与 stderr 仍由主流程收集。
            let _ = w.write_all(&input_owned);
        }
    });
    let out_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = child_stdout.take() {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });
    let err_reader = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = child_stderr.take() {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    });

    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = out_reader.join().unwrap_or_default();
                let stderr = err_reader.join().unwrap_or_default();
                let _ = writer.join();
                return Ok(CapturedOutput { status, stdout, stderr });
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    drop((out_reader, err_reader, writer));
                    return Err(RunProcessError::Timeout(timeout));
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                drop((out_reader, err_reader, writer));
                return Err(RunProcessError::Io(e));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// 跨平台「自举子进程」测试桩：测试二进制本身就是跨平台可执行程序（不依赖 Unix `sh` 或 Windows `cmd`）。
    /// 正常跑测试套件时环境变量 `LIDITOR_W4_HELPER` 不存在，本测试立即返回；被本模块测试以带环境变量的子进程方式启动时，进入对应工作模式并直接 `exit`。
    #[test]
    fn process_child_helper() {
        let Ok(mode) = std::env::var("LIDITOR_W4_HELPER") else { return };
        match mode.as_str() {
            "write_before_read" => {
                // 先往 stdout 猛写 300KB（远超 64KB 管道缓冲）再读 stdin——旧式「先写完 stdin 再读 stdout」实现 100% 死锁在这里。
                let chunk = vec![b'x'; 300 * 1024];
                {
                    let mut out = std::io::stdout().lock();
                    let _ = out.write_all(&chunk);
                    let _ = out.flush();
                }
                let mut input = Vec::new();
                let _ = std::io::stdin().lock().read_to_end(&mut input);
                {
                    let mut err = std::io::stderr().lock();
                    let _ = write!(err, "read={}", input.len());
                    let _ = err.flush();
                }
                std::process::exit(0);
            }
            "sleep" => {
                thread::sleep(Duration::from_secs(30));
                std::process::exit(0);
            }
            "fail" => {
                {
                    let mut err = std::io::stderr().lock();
                    let _ = err.write_all(b"error: unexpected token\nsecond line detail\n");
                    let _ = err.flush();
                }
                std::process::exit(3);
            }
            _ => std::process::exit(2),
        }
    }

    fn helper_command(mode: &str) -> Command {
        let exe = std::env::current_exe().expect("current test executable");
        let mut cmd = hidden_command(exe);
        // 不加 --exact：用子串过滤名确保命中辅助测试；不用 --nocapture 让测试桩的输出与 harness 输出互不干扰（断言按特征内容检查）。
        cmd.arg("process_child_helper").arg("--test-threads=1").env("LIDITOR_W4_HELPER", mode);
        cmd
    }

    #[test]
    fn large_stdout_before_stdin_eof_does_not_deadlock() {
        let payload = vec![b'a'; 200 * 1024];
        let out = run_command_with_timeout(helper_command("write_before_read"), &payload, Duration::from_secs(10))
            .expect("bidirectional 200KB/300KB pipe exchange must complete without deadlock");
        assert!(out.status.success(), "helper should exit 0");
        let x_count = out.stdout.iter().filter(|&&b| b == b'x').count();
        assert_eq!(x_count, 300 * 1024, "should receive all 300KB of child stdout");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("read=204800"), "child must have read all 200KB of stdin, stderr was: {stderr}");
    }

    #[test]
    fn hung_process_is_killed_at_timeout_and_returns_promptly() {
        let start = Instant::now();
        let err = run_command_with_timeout(helper_command("sleep"), b"", Duration::from_millis(200))
            .expect_err("sleeping child must time out");
        let elapsed = start.elapsed();
        match err {
            RunProcessError::Timeout(d) => assert_eq!(d, Duration::from_millis(200)),
            other => panic!("expected Timeout error, got {other:?}"),
        }
        assert!(elapsed < Duration::from_secs(5), "timeout should return promptly instead of waiting 30s sleep, took {elapsed:?}");
    }

    #[test]
    fn non_zero_exit_preserves_exit_code_and_full_stderr() {
        let out = run_command_with_timeout(helper_command("fail"), b"fn broken( {", Duration::from_secs(5))
            .expect("process ran to completion");
        assert!(!out.status.success());
        assert_eq!(out.status.code(), Some(3));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("error: unexpected token"), "stderr line 1 preserved: {stderr}");
        assert!(stderr.contains("second line detail"), "stderr full lines captured (not truncated to line 1): {stderr}");
    }
}
