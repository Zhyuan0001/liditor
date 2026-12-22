//! Liditor's interface layer: the i18n table, the command catalogue, the four themes and the
//! reusable Rune widgets shared by panels.
//!
//! 中文导读（界面基础库 `liditor-ui`：存放跨模块共享的「主题配色」「命令定义表」「中英双语文案表」「通用小控件」和「SVG 图标」，不含具体业务逻辑）：
//! - 为什么单独拆成这个 crate？让 `liditor-app` 里各个视图模块引用同一份命令表、主题色板与 i18n 翻译，避免散落的魔法字符串；同时 `#![forbid(unsafe_code)]` 强制全 crate 零不安全代码。
//! - 四个文件各管一件事：`theme`（颜色板 `Palette` 与界面材质 `Surface`）、`commands`（`COMMANDS` 命令元数据总表）、`i18n`（`tr` 查表函数与词条表 `ENTRIES`）、`widgets` + `icons`（共享按钮构件与矢量图标）。

#![forbid(unsafe_code)]

pub mod commands;
pub mod i18n;
pub mod icons;
pub mod theme;
pub mod widgets;

pub use commands::{COMMANDS, CommandDef, command, primary_key};
pub use i18n::tr;
pub use theme::{Palette, kit, palette, syntax_theme, theme_label, tokens};
