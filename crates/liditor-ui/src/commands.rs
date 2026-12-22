//! The command table: every inputable action has a stable id (also its i18n key), a group for
//! the command palette and the default shortcut hints shown in menus and help.
//!
//! Key dispatch in `liditor-app` reads the same ids, `[keys]` in `config.toml` overrides them,
//! and the palette lists them in this order.
//!
//! 中文模块导读（应用全部可执行命令的「注册表」：`COMMANDS` 静态数组）：
//! - 每个命令只有三个字段：`id`（稳定的英文命令 ID，同时也是默认的 i18n 键名和 `run_command` 的匹配分支名！如 `"save"`、`"format document"`、`"toggle comment"`）、`keys`（默认快捷键列表，第一条 `keys[0]` 作为主快捷键显示在菜单和面板右侧）、`group`（分组名，如 `"file"`、`"edit"`、`"lsp"`，用于命令面板分组标题）。
//! - 设计巧思：**`id` 本身就是 i18n key**——`i18n::ENTRIES` 里专门为每个命令 `id` 存了中文名和英文名。所以查翻译时直接 `tr(lang, cmd.id)` 就能拿到「保存 / Save」，不需要再维护一套 `command.save` 映射键，少一层间接出错率大降。

/// A command every part of the interface can refer to by id.
#[derive(Clone, Copy, Debug)]
/// 一条命令的静态描述：命令 ID（同时充当 i18n 键与分发键）、默认快捷键数组、命令所属分组名。
pub struct CommandDef {
    /// Stable id, also the key in the i18n table (`liditor_ui::i18n::tr`).
    pub id: &'static str,
    /// Default shortcuts in display form, e.g. `"Ctrl+Shift+P"`.
    pub keys: &'static [&'static str],
    /// Palette grouping: `"file"`, `"edit"`, `"selection"`, `"search"`, `"view"`, `"go"`,
    /// `"language"`, `"help"`.
    pub group: &'static str,
}

macro_rules! cmd {
    ($id:literal, $group:literal) => {
        CommandDef { id: $id, keys: &[], group: $group }
    };
    ($id:literal, $group:literal, $($key:literal),+) => {
        CommandDef { id: $id, keys: &[$($key),+], group: $group }
    };
}

/// All commands in palette order.
pub const COMMANDS: &[CommandDef] = &[
    // File
    cmd!("new file", "file", "Ctrl+N"),
    cmd!("open file", "file", "Ctrl+O"),
    cmd!("open folder", "file", "Ctrl+Shift+O"),
    cmd!("open config file", "file"),
    cmd!("save", "file", "Ctrl+S"),
    cmd!("save as", "file", "Ctrl+Shift+S"),
    cmd!("save all", "file"),
    cmd!("reload from disk", "file", "Ctrl+Shift+R"),
    cmd!("close tab", "file", "Ctrl+W"),
    cmd!("reopen closed tab", "file", "Ctrl+Shift+T"),
    cmd!("close all tabs", "file"),
    cmd!("close other tabs", "file"),
    cmd!("close saved tabs", "file"),
    cmd!("close tabs to the right", "file"),
    cmd!("commit changes", "file"),
    cmd!("reopen with encoding", "file"),
    cmd!("save with encoding", "file"),
    cmd!("compare with saved", "file"),
    cmd!("local history", "file"),
    // Edit
    cmd!("undo", "edit", "Ctrl+Z"),
    cmd!("redo", "edit", "Ctrl+Y", "Ctrl+Shift+Z"),
    cmd!("toggle comment", "edit", "Ctrl+/"),
    cmd!("trim trailing whitespace", "edit"),
    cmd!("duplicate line", "edit", "Shift+Alt+Down"),
    cmd!("delete line", "edit", "Ctrl+Shift+K"),
    cmd!("select line", "edit", "Ctrl+L"),
    cmd!("expand selection", "edit", "Shift+Alt+Right"),
    cmd!("shrink selection", "edit", "Shift+Alt+Left"),
    cmd!("move line up", "edit", "Alt+Up"),
    cmd!("move line down", "edit", "Alt+Down"),
    cmd!("select next occurrence", "edit", "Ctrl+D"),
    cmd!("select all occurrences", "edit", "Ctrl+Shift+L"),
    cmd!("add cursor above", "edit", "Ctrl+Alt+Up"),
    cmd!("add cursor below", "edit", "Ctrl+Alt+Down"),
    cmd!("undo last cursor", "edit", "Ctrl+U"),
    cmd!("edit keybindings", "edit"),
    // Search
    cmd!("find in file", "search", "Ctrl+F"),
    cmd!("replace in file", "search", "Ctrl+H"),
    cmd!("search project", "search", "Ctrl+Shift+F"),
    cmd!("replace in files", "search", "Ctrl+Shift+H"),
    cmd!("command palette", "search", "Ctrl+Shift+P", "F1"),
    cmd!("go to line", "search", "Ctrl+G"),
    cmd!("go to matching bracket", "go"),
    cmd!("go to symbol", "search", "Ctrl+R"),
    cmd!("workspace symbol", "search", "Ctrl+Alt+T"),
    // Go / language
    cmd!("go to definition", "go", "F12"),
    cmd!("go to declaration", "go"),
    cmd!("go to type definition", "go"),
    cmd!("go to implementation", "go", "Ctrl+F12"),
    cmd!("go to references", "go", "Shift+F12"),
    cmd!("peek definition", "go", "Alt+F12"),
    cmd!("hover info", "language", "Ctrl+K"),
    cmd!("completion", "language", "Ctrl+Space"),
    cmd!("signature help", "language", "Ctrl+Shift+Space"),
    cmd!("rename symbol", "language", "F2"),
    cmd!("format document", "language", "Shift+Alt+F"),
    cmd!("format selection", "language"),
    cmd!("code actions", "language", "Ctrl+."),
    cmd!("next diagnostic", "language", "F8"),
    cmd!("previous diagnostic", "language", "Shift+F8"),
    cmd!("problems panel", "view", "Ctrl+Shift+M"),
    cmd!("outline panel", "view"),
    cmd!("server info", "language"),
    cmd!("restart language server", "language"),
    // View
    cmd!("toggle theme", "view", "Ctrl+T"),
    cmd!("toggle word wrap", "view", "Alt+Z"),
    cmd!("zoom in", "view", "Ctrl+="),
    cmd!("zoom out", "view", "Ctrl+-"),
    cmd!("reset zoom", "view", "Ctrl+0"),
    cmd!("cycle mono font", "view", "Ctrl+Alt+F"),
    cmd!("cycle antialiasing", "view", "Ctrl+Alt+A"),
    cmd!("toggle vim mode", "view", "Ctrl+Alt+V"),
    cmd!("toggle split", "view", "Ctrl+\\"),
    cmd!("split editor right", "view"),
    cmd!("split editor down", "view"),
    cmd!("close split", "view"),
    cmd!("toggle preview", "view", "Ctrl+E"),
    cmd!("markdown source", "view"),
    cmd!("markdown preview", "view"),
    cmd!("markdown live edit", "view"),
    cmd!("markdown split", "view"),
    cmd!("toggle surface style", "view"),
    cmd!("toggle sidebar", "view", "Ctrl+B"),
    cmd!("pin tab", "view"),
    cmd!("move tab left", "view", "Ctrl+Shift+PageUp"),
    cmd!("move tab right", "view", "Ctrl+Shift+PageDown"),
    cmd!("filter files", "view"),
    cmd!("toggle fold", "view"),
    cmd!("fold", "view"),
    cmd!("unfold", "view"),
    cmd!("fold all", "view"),
    cmd!("unfold all", "view"),
    cmd!("toggle line endings", "view"),
    cmd!("toggle bom", "view"),
    cmd!("toggle autosave", "view"),
    cmd!("show settings", "view", "Ctrl+,"),
    cmd!("search settings", "view"),
    cmd!("source control", "view"),
    // Help
    cmd!("keyboard shortcuts", "help"),
    cmd!("about", "help"),
];

/// Look up a command definition by id.
/// 按命令 ID 精确查找它的元数据（快捷键与分组），查不到返回 `None`。
pub fn command(id: &str) -> Option<&'static CommandDef> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// The first default shortcut of a command, for menu hints.
/// 返回该命令的主快捷键字符串（`keys` 数组的第一个，如 `"Ctrl+S"`），供菜单项右侧展示快捷键提示；没有默认快捷键返回空字符串。
pub fn primary_key(id: &str) -> &'static str {
    command(id).and_then(|c| c.keys.first().copied()).unwrap_or("")
}

/// The group label key in the i18n table (`group.<group>`).
pub fn group_i18n_key(group: &str) -> String {
    format!("group.{group}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_groups_known() {
        let mut seen = std::collections::HashSet::new();
        for c in COMMANDS {
            assert!(seen.insert(c.id), "duplicate command id {}", c.id);
            assert!(!c.group.is_empty());
        }
        assert_eq!(primary_key("save"), "Ctrl+S");
        assert_eq!(primary_key("no such command"), "");
        assert!(command("toggle theme").is_some());
    }
}
