//! Child-process helpers shared by every crate.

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
