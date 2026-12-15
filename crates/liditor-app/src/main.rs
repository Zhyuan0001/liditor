#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

//! Liditor — a native lightweight code editor between a notepad and an IDE, drawn by Rune.
//!
//! The crate is split by domain:
//! - `app` — application state, buffers, startup, polling and watching
//! - `commands` — the command dispatcher shared by keys, menus and the palette
//! - `files` — workspace scanning, file pickers, file-tree operations and prompts
//! - `git` — working-tree status from the `git` CLI for the Source Control sidebar
//! - `editor_ops` — line/selection/multi-cursor/comment/fold commands over the active buffer
//! - `search_ops` — find/replace, project search, quick open and the command palette
//! - `lsp_ops` — language-server lifecycle, requests, responses and navigation history
//! - `session_ops` — session persistence, Hot Exit backups, reload and conflict handling
//! - `vim_ops` — the Vim subset state machine and its Ex command line
//! - `keys` — key matching and dispatch
//! - `menu` — menu definitions and their actions
//! - `views` — the root layout, shell, sidebar, overlays and editor surfaces

mod app;
mod brand;
mod commands;
mod editor_ops;
mod fallback;
mod files;
mod git;
mod icon_rgba;
mod keys;
mod lsp_ops;
mod menu;
mod search_ops;
mod session_ops;
mod vim_ops;
mod views;

use app::App;

fn main() {
    let _ = rune::set_app_icon_choice(rune::AppIcon::Image(include_bytes!("../../../assets/icon.png").to_vec()));
    rune::run(rune::AppSpec::<App> {
        scenes: &[],
        setup: Some(app::setup),
        poll: Some(app::poll),
        on_key: Some(keys::on_key),
        ..rune::AppSpec::new("Liditor", (1180.0, 900.0), app::init, views::view)
    });
}
