//! The six top menus and their rows. Each row names a command id from `liditor_ui::commands`,
//! so menus, the command palette and keyboard shortcuts stay in sync.
//!
//! 中文模块导读（顶部六个下拉菜单：文件 / 编辑 / 选择 / 视图 / 转到 / 帮助）：
//! - 纯数据声明：菜单项不是散落的 UI 回调闭包，而是声明式的 `Row` 列表（`Row::Action { label, command }` 或分隔线 `Row::Sep`）。每个 `Action` 只写「显示文案的 i18n 键」和「命令 ID」，右侧快捷键提示由 UI 层去 `commands::command(command)` 自动查——所以菜单项天然支持快捷键展示和命令面板统一执行。
//! - 国际化：菜单本身不存中文字符串，只存 i18n key（如 `"menu.file.save"`），渲染时经 `App::t` 按当前语言查表翻译成中文或英文。

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Menu {
    File,
    Edit,
    Selection,
    View,
    Go,
    Help,
}

impl Menu {
    pub(crate) const ALL: [Menu; 6] = [Menu::File, Menu::Edit, Menu::Selection, Menu::View, Menu::Go, Menu::Help];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Menu::File => "file",
            Menu::Edit => "edit",
            Menu::Selection => "selection",
            Menu::View => "view",
            Menu::Go => "go",
            Menu::Help => "help",
        }
    }

    /// The i18n key of the menu button label.
    pub(crate) fn label_key(self) -> &'static str {
        match self {
            Menu::File => "menu.file",
            Menu::Edit => "menu.edit",
            Menu::Selection => "menu.selection",
            Menu::View => "menu.view",
            Menu::Go => "menu.go",
            Menu::Help => "menu.help",
        }
    }
}

/// One row in a dropdown menu.
#[derive(Clone, Copy)]
/// 菜单下拉列表里的一行：要么是可点击的命令项 `Action`（含文案 key 与命令 ID），要么是分组细横线 `Sep`。
pub(crate) enum Row {
    /// A command row: the i18n key of the label (may be overridden by [`dynamic_label`]) and the
    /// command id whose default shortcut is shown on the right.
    Action { label: &'static str, command: &'static str },
    /// A hairline between groups.
    Sep,
}

const fn a(label: &'static str, command: &'static str) -> Row {
    Row::Action { label, command }
}

/// Rows of a menu in display order.
pub(crate) fn rows(menu: Menu) -> &'static [Row] {
    match menu {
        Menu::File => FILE_ROWS,
        Menu::Edit => EDIT_ROWS,
        Menu::Selection => SELECTION_ROWS,
        Menu::View => VIEW_ROWS,
        Menu::Go => GO_ROWS,
        Menu::Help => HELP_ROWS,
    }
}

const FILE_ROWS: &[Row] = &[
    a("menu.file.new", "new file"),
    a("menu.file.open_file", "open file"),
    a("menu.file.open_folder", "open folder"),
    Row::Sep,
    a("menu.file.save", "save"),
    a("menu.file.save_as", "save as"),
    a("menu.file.reload", "reload from disk"),
    Row::Sep,
    a("menu.file.close_tab", "close tab"),
    a("menu.file.close_all", "close all tabs"),
    Row::Sep,
    a("menu.file.autosave", "toggle autosave"),
    Row::Sep,
    a("commit changes", "commit changes"),
];

const EDIT_ROWS: &[Row] = &[
    a("menu.edit.undo", "undo"),
    a("menu.edit.redo", "redo"),
    Row::Sep,
    a("menu.edit.find", "find in file"),
    a("menu.edit.replace", "replace in file"),
    a("menu.edit.project_search", "search project"),
    Row::Sep,
    a("menu.edit.palette", "command palette"),
    a("menu.edit.goto", "go to line"),
    Row::Sep,
    a("menu.edit.comment", "toggle comment"),
    a("menu.edit.trim", "trim trailing whitespace"),
    a("menu.edit.duplicate", "duplicate line"),
    a("menu.edit.delete_line", "delete line"),
    a("menu.edit.move_up", "move line up"),
    a("menu.edit.move_down", "move line down"),
];

const SELECTION_ROWS: &[Row] = &[
    a("menu.selection.select_all", "select all occurrences"),
    a("menu.selection.add_cursor_above", "add cursor above"),
    a("menu.selection.add_cursor_below", "add cursor below"),
    Row::Sep,
    a("select line", "select line"),
    a("delete line", "delete line"),
    a("duplicate line", "duplicate line"),
    a("undo last cursor", "undo last cursor"),
];

const VIEW_ROWS: &[Row] = &[
    a("preview", "toggle preview"),
    a("menu.view.theme", "toggle theme"),
    Row::Sep,
    a("menu.view.zoom_in", "zoom in"),
    a("menu.view.zoom_out", "zoom out"),
    a("menu.view.zoom_reset", "reset zoom"),
    Row::Sep,
    a("wrap", "toggle word wrap"),
    a("vim", "toggle vim mode"),
    a("split", "toggle split"),
    a("menu.view.split_right", "split editor right"),
    a("menu.view.split_down", "split editor down"),
    a("sidebar", "toggle sidebar"),
    a("menu.view.outline_on", "outline panel"),
    a("menu.view.problems_off", "problems panel"),
    Row::Sep,
    a("menu.view.settings", "show settings"),
    a("menu.view.scm", "source control"),
];

const GO_ROWS: &[Row] = &[
    a("menu.go.line", "go to line"),
    a("go to matching bracket", "go to matching bracket"),
    a("menu.go.symbol", "go to symbol"),
    a("menu.go.workspace_symbol", "workspace symbol"),
    Row::Sep,
    a("menu.go.definition", "go to definition"),
    a("menu.go.declaration", "go to declaration"),
    a("menu.go.type_definition", "go to type definition"),
    a("menu.go.implementation", "go to implementation"),
    a("menu.go.references", "go to references"),
    a("menu.edit.peek", "peek definition"),
    Row::Sep,
    a("menu.edit.hover", "hover info"),
    a("menu.edit.complete", "completion"),
    a("menu.edit.signature", "signature help"),
    Row::Sep,
    a("menu.edit.rename", "rename symbol"),
    a("menu.edit.format", "format document"),
    a("menu.edit.code_actions", "code actions"),
    Row::Sep,
    a("next diagnostic", "next diagnostic"),
    a("previous diagnostic", "previous diagnostic"),
];

const HELP_ROWS: &[Row] = &[
    a("menu.help.shortcuts", "keyboard shortcuts"),
    a("menu.help.about", "about"),
];

/// Dynamic menu labels that reflect a toggle's current state. Returns a label key.
/// 动态菜单文案：菜单项名称不是死的——比如开了自动换行时菜单显示「关闭自动换行」，关了则显示「开启自动换行」；预览、Vim、分栏、侧栏、问题面板和自动保存模式也都在这里根据 `App` 当前状态实时切换对应的 i18n 键。
pub(crate) fn dynamic_label(s: &crate::app::App, label: &'static str) -> &'static str {
    match label {
        "preview" => {
            if s.md_mode.previews() {
                "menu.view.preview_off"
            } else {
                "menu.view.preview_on"
            }
        }
        "wrap" => {
            if s.wrap {
                "menu.view.wrap_off"
            } else {
                "menu.view.wrap_on"
            }
        }
        "vim" => {
            if s.vim {
                "menu.view.vim_off"
            } else {
                "menu.view.vim_on"
            }
        }
        "split" => {
            if s.split.is_some() {
                "menu.view.split_off"
            } else {
                "menu.view.split_on"
            }
        }
        "sidebar" => {
            if s.sidebar_open {
                "menu.view.sidebar_off"
            } else {
                "menu.view.sidebar_on"
            }
        }
        "menu.view.problems_off" => {
            if s.problems_open {
                "menu.view.problems_off"
            } else {
                "menu.view.problems_on"
            }
        }
        "menu.view.outline_on" => {
            if s.sidebar_tab == crate::views::sidebar::SidebarTab::Outline && s.sidebar_open {
                "menu.view.outline_off"
            } else {
                "menu.view.outline_on"
            }
        }
        "menu.file.autosave" => match s.config.auto_save {
            liditor_core::config::AutoSaveMode::Off => "settings.autosave.off",
            liditor_core::config::AutoSaveMode::AfterDelay => "settings.autosave.afterDelay",
            liditor_core::config::AutoSaveMode::OnFocusChange => "settings.autosave.onFocusChange",
        },
        other => other,
    }
}
