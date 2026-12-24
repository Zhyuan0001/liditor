//! Overlay panels: find/replace bar, command palette, project search, prompts, lists,
//! help, settings and the problems panel. Split by feature; re-exported under `overlays::*`.
//!
//! 中文模块导读（所有弹出式浮层视图的汇总子模块目录）：
//! - 把弹层按职责拆成 5 个小模块方便维护：`palette`（Ctrl+P 快速打开与 Ctrl+Shift+P 命令面板）、`find`（Ctrl+F/Ctrl+H 编辑器顶部查找替换条）、`search`（跨文件全局搜索与替换预览）、`modals`（重命名、位置列表、Peek 预览、Diff、分支、本地历史、问题面板、帮助、快捷键绑定、提交确认等中小型弹窗）、`settings`（全屏设置中心）。
//! - 由上层 `views/mod.rs` 的 `floating_layer()` 和 `view()` 统一按优先级挑选并叠放在主界面之上。

mod find;
mod modals;
mod palette;
mod search;
mod settings;

pub(crate) use find::find_bar;
pub(crate) use modals::{
    about_view, branches_view, code_actions_view, diff_view, encoding_view, ex_view, floating_layer, fs_prompt_view,
    git_commit_view, git_discard_view, goto_view, help_panel, history_view, keymap_view, locations_view,
    peek_view, problems_panel, rename_prompt_view, save_as_view,
};
pub(crate) use palette::palette_view;
pub(crate) use search::{replace_preview_view, search_view};
pub(crate) use settings::settings_panel;
