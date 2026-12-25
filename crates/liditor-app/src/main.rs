//!
//! 中文入口导读（程序从这里启动，5 分钟看懂整个项目的骨架）：
//! - Liditor 是**单进程多线程 + 事件驱动每帧回调**的 Rust 原生应用，GUI 由自研渲染框架 **Rune** 绘制（`TextEdit` 来自 Rune，`rune-kit` 提供 diff/kit 组件）。本 crate 是二进制 crate（没有 `lib.rs`），`main.rs` 顶部的 `mod` 声明就是整个应用的模块清单。
//! - `rune::AppSpec<App>` 把四个核心钩子交给框架：`init = app::init`（构建初始 `App` 状态）、`setup = app::setup`（窗口创建后初始化后台线程与 LSP）、`poll = app::poll`（每次事件循环唤醒时的「心跳」，驱动 LSP/Git/自动保存/文件监听等所有异步任务）、`on_key = keys::on_key`（全局快捷键分发），`view = views::view`（纯函数式地从 `&App` 状态画出整棵 UI 视图树）。
//! - 心智模型一句话：**所有交互都收敛成「修改 `App` 状态」→ 框架下一帧调用 `views::view(&app, ...)` 重绘界面**。理解这一点，整个代码库就不会迷路。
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
mod cli;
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
use std::io::Write as _;

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.iter().any(|a| a == "--version" || a == "-V") {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "liditor {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // Rune 的 tooling 构建（debug / `--features rune/tooling`）自己接管 `--help` 展示工具参数；
    // 只在没有 tooling 的正式构建里由应用打印自己的帮助。
    if !cfg!(debug_assertions) && raw_args.iter().any(|a| a == "--help" || a == "-h") {
        let mut out = std::io::stdout();
        let _ = writeln!(
            out,
            "liditor {}\n\nA native, lightweight code editor between a notepad and an IDE.\n\n\
             USAGE:\n    liditor [path[:line[:col]]] [--diag]\n    liditor - [--diag]\n    liditor --version | --help\n\n\
             ARGS:\n    path[:line[:col]]    Open a file (or folder as workspace), optionally jumping to a 1-based line/column\n    \
             -                    Read a document from standard input into an untitled buffer\n\n\
             OPTIONS:\n    --diag               Write performance diagnostics to the state directory\n    \
             -V, --version        Print version and exit\n    -h, --help           Show this help and exit",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }
    let diag_arg = std::env::args().any(|a| a == "--diag");
    diag::init(diag_arg);
    let _ = rune::set_app_icon_choice(rune::AppIcon::Image(include_bytes!("../../../assets/icon.png").to_vec()));
    // 组装 Rune 应用描述表 `AppSpec`：指定窗口标题 "Liditor"、默认尺寸 1320×880、初始状态构造函数 `app::init`、视图渲染函数 `views::view`，以及下面单独指定的 `setup`/`poll`/`on_key` 回调。
    // 注意 `main.rs` **不解析命令行文件路径参数**（只识别 `--diag` 打开性能诊断日志）；工作区根目录由 `app::init` 里读取环境变量 `LIDITOR_ROOT` 或当前工作目录决定。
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
    // 链式配置窗口外观与行为：垂直同步 `vsync` 来自配置、自绘标题栏高度 `TOP_H`（顶部品牌栏与菜单与窗口标题栏融为一体）、全尺寸内容区域与拖拽区域。
    let app = rune::App::new(spec)
        .vsync(cfg.vsync)
        .titlebar(rune::Titlebar::new(views::TOP_H))
        .chrome(rune::Chrome { full_size_content: true, traffic_lights: Some((15.0, 9.0)), drag_regions: true })
        // 无头 `--settle` 就绪谓词（供 tests/smoke.py 使用）：按真实墙钟等待 Markdown 预览文本同步
        // 且后台数学渲染队列清空（最多 20 秒兜底，超时照常输出结果绝不挂死 CI）；正常窗口运行忽略此项。
        .settle_ready(std::time::Duration::from_secs(20), |s: &App| {
            if !s.md_mode.previews() {
                return true;
            }
            let text_synced = s.docs.get(s.active).is_none_or(|d| d.edit.text == s.preview_text) && !s.preview_dirty;
            text_synced && rune_kit::math::pending_count() == 0
        })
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
