//! Child-process helpers shared by every crate.
//!
//! 中文模块导读（跨 crate 共用的子进程小工具，核心就为了治好 Windows 上的一个经典 GUI 毛病）：
//! - Windows 下 Rust 编译出的窗口 GUI 程序（subsystem = windows）如果直接 `Command::new("git")` 起控制台子进程，系统会**闪出一个黑色 cmd 控制台窗口并抢走输入焦点**（尤其 LSP 或 Git 轮询频繁调用时非常恼人）。
//! - `hidden_command` 在 Windows 上给 `Command` 加上 `CREATE_NO_WINDOW (0x08000000)` 创建标志，让子进程在后台静默运行没有控制台窗口；在非 Windows 平台就是普通的 `Command::new`。全项目的 LSP、Git、外部格式化器、`fc-list`/`reg` 查询统一走它。

use std::ffi::OsStr;
use std::process::Command;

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
