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
mod diag;
mod editor_ops;
mod fallback;
mod files;
mod git;
mod git_worker;
mod icon_rgba;
mod keys;
mod lsp_ops;
mod menu;
mod search_ops;
mod session_ops;
mod snippets;
mod vim_ops;
mod views;

use app::App;

fn main() {
    let diag_arg = std::env::args().any(|a| a == "--diag");
    diag::init(diag_arg);
    let _ = rune::set_app_icon_choice(rune::AppIcon::Image(include_bytes!("../../../assets/icon.png").to_vec()));
    let spec = rune::AppSpec::<App> {
        scenes: &[],
        setup: Some(app::setup),
        poll: Some(app::poll),
        on_key: Some(keys::on_key),
        ..rune::AppSpec::new("Liditor", (1320.0, 880.0), app::init, views::view)
    };
    // Draw the titlebar inside the view on every platform: one 32pt band with the brand and
    // menus (drag region) and Rune-drawn caption buttons / macOS traffic lights over the ends.
    let cfg = liditor_core::config::Config::load();
    let app = rune::App::new(spec)
        .vsync(cfg.vsync)
        .titlebar(rune::Titlebar::new(views::TOP_H))
        .chrome(rune::Chrome { full_size_content: true, traffic_lights: Some((15.0, 9.0)), drag_regions: true })
        .on_field_menu(|s: &mut App, req, _tx| {
            s.field_menu = Some(req);
        });
    // Windows 11: a transparent DirectComposition window with the OS Desktop Acrylic backdrop lets
    // frosted panels blur the desktop and other windows behind Liditor. Unsupported systems fall
    // back to the opaque in-app glass automatically (cx.window_backdrop() stays None).
    #[cfg(target_os = "windows")]
    let backdrop_off = std::env::var("LIDITOR_WINDOW_BACKDROP")
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "0" | "false"));
    // The window is created transparent whenever modern glass is on so the Acrylic backdrop can
    // be switched on/off live from Settings; without a backdrop the view paints its own opaque
    // root, so nothing changes visually.
    #[cfg(target_os = "windows")]
    let app = if cfg.style == liditor_core::config::StyleChoice::Modern && cfg.glass_effects {
        let backdrop = if cfg.window_backdrop && !backdrop_off { rune::WindowBackdrop::Acrylic } else { rune::WindowBackdrop::None };
        if diag::enabled() {
            diag::log(format!("window transparent=true backdrop={backdrop:?}"));
        }
        app.window_options(rune::WindowOptions { transparent: true, ..Default::default() }).window_backdrop(backdrop)
    } else {
        app
    };
    app.run();
}
