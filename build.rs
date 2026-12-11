//! Puts the icon inside the Windows executable, so Explorer, the Start menu and the file
//! properties dialog show it before the program ever runs. Nothing else needs a build script:
//! on every other platform the icons are drawn from `assets/icon.png` at run time.
//!
//! This used to be deliberately absent (the 0.2.0 notes say "no build.rs"), which is exactly why
//! the 0.2.4 portable zip had an `.exe` with a blank icon.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.rc");
    embed_icon();
}

#[cfg(windows)]
fn embed_icon() {
    // `1 ICON "icon.ico"` — the lowest icon id is what Explorer picks.
    embed_resource::compile("assets/icon.rc", embed_resource::NONE);
}

#[cfg(not(windows))]
fn embed_icon() {}
