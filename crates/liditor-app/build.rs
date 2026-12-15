//! Embeds the Liditor icon in the Windows executable so Explorer, the taskbar and the file
//! properties dialog show it before the program runs. On other platforms the icons are drawn
//! from `assets/icon.png` at run time and this build script does nothing.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    println!("cargo:rerun-if-changed=../../assets/icon.rc");
    embed_icon();
}

#[cfg(windows)]
fn embed_icon() {
    // `1 ICON "icon.ico"` in assets/icon.rc; the lowest icon id is what Explorer picks.
    embed_resource::compile("../../assets/icon.rc", embed_resource::NONE);
}

#[cfg(not(windows))]
fn embed_icon() {}
