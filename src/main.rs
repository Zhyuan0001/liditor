#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

//! editor-lite — a native editor between a notepad and an IDE, drawn by Rune.
//!
//! One crate, one binary. The code lives in topic modules; each starts with
//! `use super::*;` and this file imports them all, so every module sees every
//! other the way the single file used to.
//!
//! `app` — Application state, buffers, start-up and the buffer operations the other modules drive
//! `config` — `config.toml`, fonts and smoothing, the four looks and the command table
//! `fs` — The project file tree, file pickers and the new/rename/delete prompts
//! `keys` — Key dispatch (`on_key`)
//! `lsp` — The Language Server Protocol client, the diagnostics panel, hover and completion
//! `menu` — The menu bar, its action callbacks, Settings, the welcome and help panels
//! `search` — Command palette, in-file find/replace and project search
//! `session` — Session restore, Hot Exit backups, reload and conflict handling
//! `ui` — Window layout and the editor-area widgets: tabs, sidebar, status chips, preview
//! `vim` — The Vim subset: modes, operators, motions, text objects and the `:` command line

mod app;
mod config;
mod fs;
mod keys;
mod lsp;
mod menu;
mod search;
mod session;
mod ui;
mod vim;

// The imports every module shares. They are read through each module's `use super::*;`, so
// rustc cannot see a use in this file alone.
#[allow(unused_imports)]
use std::collections::{HashMap, HashSet};
#[allow(unused_imports)]
use std::path::{Path, PathBuf};

#[allow(unused_imports)]
use regex::Regex;
#[allow(unused_imports)]
use rune::tok::{self, type_};
#[allow(unused_imports)]
use rune::{
    AppSpec, Cx, El, FileDialogOptions, FontSmoothing, Key, KeyEvent, ScrollSpec, Span, TextEdit, Tx, Waker, col, el, oklch,
    oklcha, row,
    text, text_input,
};
use rune_kit::{CodeEditor, Kit, Markdown, PaletteSeed};

use app::*;
use config::*;
use fs::*;
use keys::*;
use lsp::*;
use menu::*;
use search::*;
use session::*;
use ui::*;
use vim::*;

fn main() {
    // The window, the taskbar and the Dock take this image; Windows also carries the icon inside
    // the .exe (build.rs embeds assets/icon.ico), so Explorer shows it before launch.
    let _ = rune::set_app_icon_choice(rune::AppIcon::Image(include_bytes!("../assets/icon.png").to_vec()));
    rune::run(AppSpec::<App> {
        scenes: &[],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("editor-lite", (1180.0, 900.0), init, view)
    });
}
