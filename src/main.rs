//! A lightweight editor: tabs, a file sidebar, syntax highlighting, save, quick open, find and a
//! Markdown preview. Sits between a notepad and an IDE: one window, no project model, and an LSP
//! channel that only takes diagnostics in.
//!
//! `EDITOR_ROOT=path cargo run -p editor-lite` opens the window at that directory (the current
//! directory by default); `-- --snap shot.png` renders it headless.
//!
//! The body is split under `src/parts/` so it can be pushed as plain text; `build.rs`
//! concatenates the parts into `OUT_DIR/main.rs` before compilation.

#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

include!(concat!(env!("OUT_DIR"), "/main.rs"));

