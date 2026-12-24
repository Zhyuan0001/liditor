//! Line icons (16 px grid, `currentColor`) drawn through Rune's SVG icon path.
//!
//! 中文模块导读（应用自定义矢量 SVG 图标集：侧栏开关、设置齿轮、左右/上下分栏、毛玻璃水滴等 Rune 内置图标库里没有的图标）：
//! - 每个图标是一个 `pub static ... : Icon`，`view: 16.0` 表示在 16×16 坐标画布里绘制，`body` 存 SVG path/rect 元素字符串并统一用 `stroke="currentColor"`（继承调用处的 `.color(...)` 颜色，因此同一图标在浅色/深色/激活态下自动变色，不用准备两份图片！）。

use rune::Icon;

/// Toggle the primary side bar (panel-left).
pub static SIDEBAR: Icon = Icon {
    name: "liditor-sidebar",
    view: 16.0,
    body: r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5" stroke="currentColor"/><path d="M5.5 2.5V13.5" stroke="currentColor"/>"#,
};

/// Settings gear.
pub static SETTINGS: Icon = Icon {
    name: "liditor-settings",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="2.2" stroke="currentColor"/><path d="M13.3 9.6a5.4 5.4 0 0 0 0-3.2l1.1-.7-1.2-2.1-1.3.5a5.2 5.2 0 0 0-2.6-1.5L9 1.2H7l-.3 1.4a5.2 5.2 0 0 0-2.6 1.5l-1.3-.5-1.2 2.1 1.1.7a5.4 5.4 0 0 0 0 3.2l-1.1.7 1.2 2.1 1.3-.5a5.2 5.2 0 0 0 2.6 1.5l.3 1.4h2l.3-1.4a5.2 5.2 0 0 0 2.6-1.5l1.3.5 1.2-2.1-1.1-.7Z" stroke="currentColor" stroke-linejoin="round"/>"#,
};

/// Split the editor to the right.
pub static SPLIT_RIGHT: Icon = Icon {
    name: "liditor-split-right",
    view: 16.0,
    body: r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5" stroke="currentColor"/><path d="M9.5 2.5V13.5" stroke="currentColor"/>"#,
};

/// Split the editor downward.
pub static SPLIT_DOWN: Icon = Icon {
    name: "liditor-split-down",
    view: 16.0,
    body: r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5" stroke="currentColor"/><path d="M1.5 8H14.5" stroke="currentColor"/>"#,
};

/// New file (page with plus).
pub static NEW_FILE: Icon = Icon {
    name: "liditor-new-file",
    view: 16.0,
    body: r#"<path d="M3.5 1.5H9L12 4.5V7.5M3.5 1.5V14.5H8M9 1.5V4.5H12" stroke="currentColor" stroke-linejoin="round"/><path d="M12 9.5V14.5M9.5 12H14.5" stroke="currentColor" stroke-linecap="round"/>"#,
};

/// New folder (folder with plus).
pub static NEW_FOLDER: Icon = Icon {
    name: "liditor-new-folder",
    view: 16.0,
    body: r#"<path d="M1.5 3.5H6L7.5 5H13V8M1.5 3.5V13.5H8M12 9.5V14.5M9.5 12H14.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Rename (pencil).
pub static RENAME: Icon = Icon {
    name: "liditor-rename",
    view: 16.0,
    body: r#"<path d="M2.5 13.5L3.2 10.6L10.4 3.4A1.2 1.2 0 0 1 12.1 3.4L12.6 3.9A1.2 1.2 0 0 1 12.6 5.6L5.4 12.8L2.5 13.5Z" stroke="currentColor" stroke-linejoin="round"/><path d="M9.6 4.2L11.8 6.4" stroke="currentColor"/>"#,
};

/// Delete (trash can).
pub static TRASH: Icon = Icon {
    name: "liditor-trash",
    view: 16.0,
    body: r#"<path d="M2.5 4.5H13.5M6 4.5V3H10V4.5M4 4.5L4.6 13.5H11.4L12 4.5M6.5 7V11M9.5 7V11" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Filter (funnel).
pub static FILTER: Icon = Icon {
    name: "liditor-filter",
    view: 16.0,
    body: r#"<path d="M2 3.5H14L9.5 8.5V12.5L6.5 11V8.5L2 3.5Z" stroke="currentColor" stroke-linejoin="round"/>"#,
};

/// Collapse all (double chevron).
pub static COLLAPSE: Icon = Icon {
    name: "liditor-collapse",
    view: 16.0,
    body: r#"<path d="M4.5 5L8 2.5L11.5 5M4.5 11L8 13.5L11.5 11" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Close split (x in a pane).
pub static CLOSE: Icon = Icon {
    name: "liditor-close",
    view: 16.0,
    body: r#"<path d="M4.25 11.75L11.75 4.25M11.75 11.75L4.25 4.25" stroke="currentColor" stroke-linecap="round"/>"#,
};

/// Outline (bulleted lines).
pub static OUTLINE: Icon = Icon {
    name: "liditor-outline",
    view: 16.0,
    body: r#"<path d="M5.5 4H13.5M5.5 8H13.5M5.5 12H10.5" stroke="currentColor" stroke-linecap="round"/><circle cx="2.6" cy="4" r="0.9" fill="currentColor"/><circle cx="2.6" cy="8" r="0.9" fill="currentColor"/><circle cx="2.6" cy="12" r="0.9" fill="currentColor"/>"#,
};

/// Source control (git branch).
pub static BRANCH: Icon = Icon {
    name: "liditor-branch",
    view: 16.0,
    body: r#"<circle cx="4.5" cy="3.5" r="1.6" stroke="currentColor"/><circle cx="4.5" cy="12.5" r="1.6" stroke="currentColor"/><circle cx="11.5" cy="5.5" r="1.6" stroke="currentColor"/><path d="M4.5 5.1V10.9M11.5 7.1C11.5 9.4 9.8 10.4 7.4 10.8" stroke="currentColor" stroke-linecap="round"/>"#,
};

/// Collapse sidebar (panel with a left-pointing chevron).
pub static SIDE_COLLAPSE: Icon = Icon {
    name: "liditor-side-collapse",
    view: 16.0,
    body: r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5" stroke="currentColor"/><path d="M6 2.5V13.5M11.5 5.8L9.3 8L11.5 10.2" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Reveal / folder-open in the explorer.
pub static REVEAL: Icon = Icon {
    name: "liditor-reveal",
    view: 16.0,
    body: r#"<path d="M1.5 4H6L7.5 5.5H13.5V8M1.5 4V12.5H7M9.5 10.2L11.5 12.2L9.5 14.2M11.5 12.2H14.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// All-settings overview (stacked layers).
pub static LAYERS: Icon = Icon {
    name: "liditor-layers",
    view: 16.0,
    body: r#"<path d="M8 2.2 2.3 5.2 8 8.2l5.7-3L8 2.2Z" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.3 8.1 8 11.1l5.7-3M2.3 10.9 8 13.9l5.7-3" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Appearance category (palette with colour wells).
pub static PALETTE: Icon = Icon {
    name: "liditor-palette",
    view: 16.0,
    body: r#"<path d="M8 2.1a5.9 5.9 0 1 0 0 11.8c.9 0 1.5-.6 1.5-1.4 0-.4-.2-.8-.4-1.1-.2-.3-.3-.6-.3-.9 0-.8.6-1.4 1.4-1.4h1.3c1.5 0 2.5-1 2.5-2.5C14 4 11.3 2.1 8 2.1Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><circle cx="5.1" cy="7.4" r=".75" fill="currentColor"/><circle cx="7.1" cy="4.9" r=".75" fill="currentColor"/><circle cx="10.2" cy="5.2" r=".75" fill="currentColor"/>"#,
};

/// Editor category (three sliders).
pub static SLIDERS: Icon = Icon {
    name: "liditor-sliders",
    view: 16.0,
    body: r#"<path d="M2.4 4.4h3.2M8.4 4.4h5.2M2.4 8h6.2M11.8 8h1.8M2.4 11.6h1.8M7 11.6h6.6" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><circle cx="7" cy="4.4" r="1.55" stroke="currentColor" stroke-width="1.4"/><circle cx="10.4" cy="8" r="1.55" stroke="currentColor" stroke-width="1.4"/><circle cx="5.6" cy="11.6" r="1.55" stroke="currentColor" stroke-width="1.4"/>"#,
};

/// Markdown category (page with M down-arrow).
pub static MARKDOWN: Icon = Icon {
    name: "liditor-markdown",
    view: 16.0,
    body: r#"<rect x="1.9" y="2.5" width="12.2" height="11" rx="2.2" stroke="currentColor" stroke-width="1.4"/><path d="M4.2 10.3V5.8l1.7 2 1.7-2v4.5M10 5.8v4.5M8.8 9l1.2 1.2L11.2 9" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Keys category (keyboard).
pub static KEYBOARD: Icon = Icon {
    name: "liditor-keyboard",
    view: 16.0,
    body: r#"<rect x="1.7" y="4" width="12.6" height="8" rx="2" stroke="currentColor" stroke-width="1.4"/><circle cx="4.4" cy="6.6" r=".65" fill="currentColor"/><circle cx="6.8" cy="6.6" r=".65" fill="currentColor"/><circle cx="9.2" cy="6.6" r=".65" fill="currentColor"/><circle cx="11.6" cy="6.6" r=".65" fill="currentColor"/><path d="M4.4 9.4h7.2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

/// Info badge (About).
pub static INFO: Icon = Icon {
    name: "liditor-info",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6.2" stroke="currentColor" stroke-width="1.4"/><path d="M8 7.2v4.1" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><circle cx="8" cy="4.8" r=".95" fill="currentColor"/>"#,
};

/// Developer / person.
pub static USER: Icon = Icon {
    name: "liditor-user",
    view: 16.0,
    body: r#"<circle cx="8" cy="5.2" r="2.6" stroke="currentColor" stroke-width="1.4"/><path d="M2.8 13.7c.5-2.7 2.6-4.2 5.2-4.2s4.7 1.5 5.2 4.2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

/// Project repository (code brackets).
pub static REPO: Icon = Icon {
    name: "liditor-repo",
    view: 16.0,
    body: r#"<path d="M5.6 5.2 2.8 8l2.8 2.8M10.4 5.2 13.2 8l-2.8 2.8M9.1 3.5 6.9 12.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Licence (shield with check).
pub static LICENSE: Icon = Icon {
    name: "liditor-license",
    view: 16.0,
    body: r#"<path d="M8 1.9 13 3.6v4.2c0 3.1-2.1 5.3-5 6.4-2.9-1.1-5-3.3-5-6.4V3.6L8 1.9Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="m5.6 8 1.7 1.7 3.1-3.2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Built with (processor).
pub static CPU: Icon = Icon {
    name: "liditor-cpu",
    view: 16.0,
    body: r#"<rect x="4.5" y="4.5" width="7" height="7" rx="1.5" stroke="currentColor" stroke-width="1.4"/><path d="M6.5 2.2v2.3M9.5 2.2v2.3M6.5 11.5v2.3M9.5 11.5v2.3M2.2 6.5h2.3M2.2 9.5h2.3M11.5 6.5h2.3M11.5 9.5h2.3" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#,
};

/// Version tag.
pub static TAG: Icon = Icon {
    name: "liditor-tag",
    view: 16.0,
    body: r#"<path d="M2.4 8.7V3.3c0-.5.4-.9.9-.9h5.4l5 5-5.9 5.9-5.4-4.6Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><circle cx="5.5" cy="5.5" r="1" fill="currentColor"/>"#,
};

/// Open file (page with arrow).
pub static OPEN_FILE: Icon = Icon {
    name: "liditor-open-file",
    view: 16.0,
    body: r#"<path d="M3.1 2.4h5.9l3.5 3.5v7.7H3.1V2.4Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="M9 2.4V5.9h3.5M5.2 9.5h4.2M8 7.6l1.9 1.9L8 11.4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Quick-open / go to file (page with magnifier).
pub static GOTO_FILE: Icon = Icon {
    name: "liditor-goto-file",
    view: 16.0,
    body: r#"<path d="M3.1 2.4h5.9l3.5 3.5v2.3M9 2.4V5.9h3.5M3.1 2.4v11.2h4.1" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><circle cx="11" cy="10.4" r="2.3" stroke="currentColor" stroke-width="1.4"/><path d="m12.8 12.2 1.5 1.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

/// Go to line (arrow into numbered lines).
pub static GOTO_LINE: Icon = Icon {
    name: "liditor-goto-line",
    view: 16.0,
    body: r#"<path d="M2.6 3.6h10.8M2.6 8h4.2M2.6 12.4h10.8M8 8h5.4M11.1 5.9 13.4 8l-2.3 2.1" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Command palette (prompt in a rounded panel).
pub static COMMAND: Icon = Icon {
    name: "liditor-command",
    view: 16.0,
    body: r#"<rect x="2" y="2.8" width="12" height="10.4" rx="2.2" stroke="currentColor" stroke-width="1.4"/><path d="m5 6.4 2 1.8-2 1.8M8.6 10.1h2.8" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
