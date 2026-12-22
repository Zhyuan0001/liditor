//! User theme files (`<config>/themes/*.toml`) and VS Code colour-theme import.
//!
//! A theme file is deliberately small:
//!
//! ```toml
//! name = "Aurora"
//! dark = true
//!
//! [colors]
//! bg = "#1B1F2A"
//! text = "#D8DEE9"
//!
//! [syntax]
//! keyword = "#81A1C1"
//! ```
//!
//! Missing `[colors]`/`[syntax]` entries fall back to the built-in night/day palette in
//! `liditor-ui`; only the keys present here override it. VS Code `*-color-theme.json` files
//! are mapped on a best-effort basis and written back as one of these TOML files.
//!
//! 中文模块导读（自定义主题文件与 VS Code 主题导入）：
//! - 用户主题存放在 `<配置目录>/themes/*.toml`，包含 `[colors]`（14 个界面颜色角色）和 `[syntax]`（9 个语法高亮角色），未写的键回退到内置日/夜调色板。
//! - `import_vscode_theme` 支持把 VS Code 的 `*-color-theme.json` 映射成 Liditor 主题：把 workbench `colors` 键映射到界面角色，把 `tokenColors` 的 TextMate scope 映射到语法角色。
//! - 注意 `theme_file.rs` 顶部原有的 `toml` 代码块只是格式示例（带 `toml` 标记所以不会被当 Rust doctest 执行）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Colour roles a theme file may override.
pub const COLOR_KEYS: [&str; 14] = [
    "bg",
    "surface",
    "raised",
    "tab_bar",
    "border",
    "text",
    "muted",
    "accent",
    "selection",
    "line_highlight",
    "error",
    "warning",
    "info",
    "success",
];

/// Syntax roles a theme file may override.
pub const SYNTAX_KEYS: [&str; 9] = ["keyword", "control", "string", "number", "comment", "function", "type_", "variable", "constant"];

#[derive(Clone, Debug, PartialEq)]
/// 一份已解析的自定义主题：`id` 是稳定选择标识（由文件名清洗而来），`colors`/`syntax` 用有序 `BTreeMap` 存键值方便稳定输出。
pub struct CustomTheme {
    /// File stem, used as the stable selection id (`custom_theme = "aurora"`).
    pub id: String,
    /// Display name shown in settings and the status bar.
    pub name: String,
    pub dark: bool,
    pub colors: BTreeMap<String, String>,
    pub syntax: BTreeMap<String, String>,
}

impl CustomTheme {
    pub fn color(&self, key: &str) -> Option<&str> {
        self.colors.get(key).map(String::as_str)
    }

    pub fn syntax_color(&self, key: &str) -> Option<&str> {
        self.syntax.get(key).map(String::as_str)
    }

    /// 把当前主题覆盖项序列化回 TOML 文本：只输出非空覆盖项，键顺序固定按 `COLOR_KEYS`/`SYNTAX_KEYS` 常量数组排列，方便用户阅读和版本对比。
    pub fn to_toml(&self) -> String {
        let mut out = String::new();
        out.push_str("# Liditor custom theme. Edit and save; Settings picks it up on save.\n");
        out.push_str(&format!("name = \"{}\"\n", escape(&self.name)));
        out.push_str(&format!("dark = {}\n", self.dark));
        out.push_str("\n[colors]\n");
        for key in COLOR_KEYS {
            if let Some(v) = self.colors.get(key) {
                out.push_str(&format!("{key} = \"{v}\"\n"));
            }
        }
        out.push_str("\n[syntax]\n");
        for key in SYNTAX_KEYS {
            if let Some(v) = self.syntax.get(key) {
                out.push_str(&format!("{key} = \"{v}\"\n"));
            }
        }
        out
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' | '\'' => {
                if quote == Some(c) {
                    quote = None;
                } else if quote.is_none() {
                    quote = Some(c);
                }
            }
            '#' if quote.is_none() => return &line[..i],
            _ => {}
        }
    }
    line
}

fn parse_bool(v: &str, default: bool) -> bool {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => true,
        "false" | "off" | "no" | "0" => false,
        _ => default,
    }
}

fn valid_hex(v: &str) -> bool {
    let b = v.strip_prefix('#').unwrap_or(v).as_bytes();
    (b.len() == 6 || b.len() == 8) && b.iter().all(|c| c.is_ascii_hexdigit())
}

/// Parse one theme file. `id_hint` is the file stem; it wins when `name` is missing.
/// 解析单个主题 TOML：只接受合法的 6 位或 8 位十六进制颜色值；若整个文件一个有效颜色都没写（`colors.is_empty()`）返回 `None` 视为无效主题，避免加载出空壳主题。
pub fn parse_custom_theme(raw: &str, id_hint: &str) -> Option<CustomTheme> {
    let mut name = String::new();
    let mut dark = true;
    let mut colors = BTreeMap::new();
    let mut syntax = BTreeMap::new();
    let mut section = "";
    for line in raw.lines() {
        let line = strip_comment(line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let key = k.trim().trim_matches('"').trim_matches('\'');
        let val = v.trim().trim_matches('"').trim_matches('\'');
        match section {
            "" if key == "name" => name = val.to_string(),
            "" if key == "dark" => dark = parse_bool(val, true),
            "colors" if valid_hex(val) => {
                colors.insert(key.to_string(), val.to_string());
            }
            "syntax" if valid_hex(val) => {
                syntax.insert(key.to_string(), val.to_string());
            }
            _ => {}
        }
    }
    if colors.is_empty() {
        return None;
    }
    if name.trim().is_empty() {
        name = id_hint.to_string();
    }
    Some(CustomTheme { id: sanitize_id(id_hint), name, dark, colors, syntax })
}

/// Stable, file-name-friendly id.
/// 把任意字符串清洗成文件安全的主题 ID：转小写，非字母数字/`-`/`_` 统一折叠为单个 `-`，首尾去 `-`。
pub fn sanitize_id(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "custom".to_string() } else { out }
}

/// `<config dir>/themes` (a sibling of `config.toml`).
pub fn themes_dir() -> PathBuf {
    crate::config::config_path()
        .parent()
        .map(|p| p.join("themes"))
        .unwrap_or_else(|| PathBuf::from("themes"))
}

/// Load every valid `*.toml` theme in the user theme directory.
pub fn load_custom_themes() -> Vec<CustomTheme> {
    load_custom_themes_in(&themes_dir())
}

pub fn load_custom_themes_in(dir: &Path) -> Vec<CustomTheme> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut themes = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        if let Some(theme) = parse_custom_theme(&raw, stem) {
            themes.push(theme);
        }
    }
    themes.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    themes
}

/// A night-flavoured starter theme for the "New theme" button.
pub fn template_theme(name: &str, id: &str) -> CustomTheme {
    let mut colors = BTreeMap::new();
    for (k, v) in [
        ("bg", "#1E1E1E"),
        ("surface", "#252526"),
        ("raised", "#2D2D30"),
        ("tab_bar", "#252526"),
        ("border", "#3E3E42"),
        ("text", "#D4D4D4"),
        ("muted", "#9D9D9D"),
        ("accent", "#0A84FF"),
        ("selection", "#264F78"),
        ("line_highlight", "#2A2D2E"),
        ("error", "#F44747"),
        ("warning", "#CCA700"),
        ("info", "#4FC1FF"),
        ("success", "#89D185"),
    ] {
        colors.insert(k.to_string(), v.to_string());
    }
    let mut syntax = BTreeMap::new();
    for (k, v) in [
        ("keyword", "#569CD6"),
        ("control", "#C586C0"),
        ("string", "#CE9178"),
        ("number", "#B5CEA8"),
        ("comment", "#6A9955"),
        ("function", "#DCDCAA"),
        ("type_", "#4EC9B0"),
        ("variable", "#9CDCFE"),
        ("constant", "#4FC1FF"),
    ] {
        syntax.insert(k.to_string(), v.to_string());
    }
    CustomTheme { id: sanitize_id(id), name: name.to_string(), dark: true, colors, syntax }
}

fn unique_path(dir: &Path, id: &str) -> PathBuf {
    let base = sanitize_id(id);
    let mut path = dir.join(format!("{base}.toml"));
    let mut n = 2usize;
    while path.exists() {
        path = dir.join(format!("{base}-{n}.toml"));
        n += 1;
    }
    path
}

/// Write `theme` as a new file in `dir` without overwriting an existing theme.
pub fn save_theme_file_in(dir: &Path, theme: &CustomTheme) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = unique_path(dir, &theme.id);
    std::fs::write(&path, theme.to_toml())?;
    Ok(path)
}

pub fn save_theme_file(theme: &CustomTheme) -> std::io::Result<PathBuf> {
    save_theme_file_in(&themes_dir(), theme)
}

/// Create `custom-N.toml` with commented starter colours; returns the new path.
pub fn create_theme_template_in(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = unique_path(dir, "custom");
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("custom");
    std::fs::write(&path, template_theme(name, stem).to_toml())?;
    Ok(path)
}

pub fn create_theme_template(name: &str) -> std::io::Result<PathBuf> {
    create_theme_template_in(&themes_dir(), name)
}

fn hex_rgb(v: &str) -> Option<(u8, u8, u8)> {
    let h = v.strip_prefix('#')?;
    if h.len() != 6 && h.len() != 8 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r, g, b))
}

/// 按 sRGB → 线性光转换后计算相对亮度（WCAG 亮度公式加权：R 0.2126、G 0.7152、B 0.0722），亮度 > 0.45 判定为浅色背景，用于自动推断导入主题是深色还是浅色。
fn is_light(v: &str) -> bool {
    let Some((r, g, b)) = hex_rgb(v) else { return false };
    let lin = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b) > 0.45
}

/// Import a VS Code colour theme (`*-color-theme.json`) into a Liditor theme.
///
/// `colors.editor.background`/`foreground` drive the base, surface/accent roles use the usual
/// VS Code workbench keys, and `tokenColors` scopes fill the syntax roles. Missing roles are
/// omitted so the UI falls back to the dark/light base palette.
/// 导入 VS Code JSON 主题主函数（返回 `Result` 而非 panic，JSON 格式不对时给出可读错误字符串）。
/// 流程：解析 JSON → 取 `colors.editor.background`/`foreground` 作为底色文字色 → 结合 `type` 字段或背景亮度判定深浅色 → 按候选键优先级映射 workbench 颜色（如 `sideBar.background` 映射为 `surface`）→ 遍历 `tokenColors` 用 `syntax_role` 归类 TextMate scope。
pub fn import_vscode_theme(json: &str, id_hint: &str) -> Result<CustomTheme, String> {
    let value: Value = serde_json::from_str(json).map_err(|e| format!("invalid JSON: {e}"))?;
    let obj = value.as_object().ok_or("theme JSON is not an object")?;
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(id_hint)
        .to_string();
    let given_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
    let vc = obj.get("colors").and_then(Value::as_object);
    let get = |key: &str| -> Option<&str> {
        vc.and_then(|m| m.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| valid_hex(s))
    };
    let bg = get("editor.background").unwrap_or("#1E1E1E");
    let text = get("editor.foreground").unwrap_or("#D4D4D4");
    // 深浅色判定优先级：显式 `type` 字段（light/dark）优先，其次 `hc` 高对比变体特判，未标明时用背景色相对亮度自动推算。
    let dark = match given_type.to_ascii_lowercase().as_str() {
        "light" => false,
        "dark" | "hc" | "hc-light" | "hc-black" => given_type.eq_ignore_ascii_case("dark") || given_type.eq_ignore_ascii_case("hc-black"),
        _ => !is_light(bg),
    };
    let fallback = |key: &str| -> &'static str { if dark { night_default(key) } else { day_default(key) } };
    let mut colors = BTreeMap::new();
    colors.insert("bg".into(), bg.to_string());
    colors.insert("text".into(), text.to_string());
    let surface = get("sideBar.background")
        .or_else(|| get("editorGroupHeader.tabsBackground"))
        .or_else(|| get("editorWidget.background"))
        .unwrap_or(fallback("surface"));
    colors.insert("surface".into(), surface.to_string());
    colors.insert(
        "tab_bar".into(),
        get("editorGroupHeader.tabsBackground").or_else(|| get("tab.activeBackground")).unwrap_or(surface).to_string(),
    );
    colors.insert("raised".into(), get("editorWidget.background").unwrap_or(surface).to_string());
    colors.insert(
        "border".into(),
        get("panel.border")
            .or_else(|| get("editorGroup.border"))
            .or_else(|| get("sideBar.border"))
            .unwrap_or(fallback("border"))
            .to_string(),
    );
    colors.insert(
        "muted".into(),
        get("descriptionForeground")
            .or_else(|| get("editorLineNumber.foreground"))
            .or_else(|| get("sideBar.foreground"))
            .unwrap_or(fallback("muted"))
            .to_string(),
    );
    colors.insert(
        "accent".into(),
        get("focusBorder")
            .or_else(|| get("button.background"))
            .or_else(|| get("activityBarBadge.background"))
            .or_else(|| get("textLink.foreground"))
            .unwrap_or(fallback("accent"))
            .to_string(),
    );
    colors.insert(
        "selection".into(),
        get("editor.selectionBackground")
            .or_else(|| get("editor.inactiveSelectionBackground"))
            .unwrap_or(fallback("selection"))
            .to_string(),
    );
    colors.insert(
        "line_highlight".into(),
        get("editor.lineHighlightBackground").or_else(|| get("editorWidget.background")).unwrap_or(surface).to_string(),
    );
    colors.insert("error".into(), get("errorForeground").or_else(|| get("editorError.foreground")).unwrap_or(fallback("error")).to_string());
    colors.insert(
        "warning".into(),
        get("editorWarning.foreground").or_else(|| get("list.warningForeground")).unwrap_or(fallback("warning")).to_string(),
    );
    colors.insert("info".into(), get("editorInfo.foreground").unwrap_or(fallback("info")).to_string());
    colors.insert(
        "success".into(),
        get("terminal.ansiGreen").or_else(|| get("testing.iconPassed")).unwrap_or(fallback("success")).to_string(),
    );

    let mut syntax = BTreeMap::new();
    // 遍历 VS Code `tokenColors` 数组：每条可能有字符串或数组形式的多个 `scope`，用 `or_insert_with` 保证**先出现的规则优先**（与 VS Code 规则靠前的优先级语义一致）。
    if let Some(tokens) = obj.get("tokenColors").and_then(Value::as_array) {
        for token in tokens {
            let Some(settings) = token.get("settings").and_then(Value::as_object) else { continue };
            let Some(fg) = settings.get("foreground").and_then(Value::as_str).filter(|s| valid_hex(s)) else { continue };
            let scopes: Vec<String> = match token.get("scope") {
                Some(Value::String(s)) => s.split(',').map(|x| x.trim().to_lowercase()).collect(),
                Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(|x| x.trim().to_lowercase()).collect(),
                _ => Vec::new(),
            };
            for scope in scopes {
                let role = syntax_role(&scope);
                if let Some(role) = role {
                    syntax.entry(role.to_string()).or_insert_with(|| fg.to_string());
                }
            }
        }
    }
    for key in SYNTAX_KEYS {
        syntax.entry(key.to_string()).or_insert_with(|| fallback(key).to_string());
    }
    Ok(CustomTheme { id: sanitize_id(&name), name, dark, colors, syntax })
}

fn syntax_role(scope: &str) -> Option<&'static str> {
    if scope.contains("comment") {
        Some("comment")
    } else if scope.contains("string") {
        Some("string")
    } else if scope.contains("numeric") || scope.contains("number") {
        Some("number")
    } else if scope.starts_with("constant") {
        Some("constant")
    } else if scope.contains("keyword") || scope.contains("storage.control") {
        Some("keyword")
    } else if scope.contains("control") || scope.contains("operator") {
        Some("control")
    } else if scope.contains("function") {
        Some("function")
    } else if scope.contains("class") || scope.contains("struct") || scope.contains("interface") || scope.contains("type") {
        Some("type_")
    } else if scope.contains("variable") {
        Some("variable")
    } else {
        None
    }
}

fn night_default(key: &str) -> &'static str {
    match key {
        "surface" => "#252526",
        "border" => "#3E3E42",
        "muted" => "#9D9D9D",
        "accent" => "#0A84FF",
        "selection" => "#264F78",
        "error" => "#F44747",
        "warning" => "#CCA700",
        "info" => "#4FC1FF",
        "success" => "#89D185",
        "keyword" => "#569CD6",
        "control" => "#C586C0",
        "string" => "#CE9178",
        "number" => "#B5CEA8",
        "comment" => "#6A9955",
        "function" => "#DCDCAA",
        "type_" => "#4EC9B0",
        "variable" => "#9CDCFE",
        "constant" => "#4FC1FF",
        _ => "#1E1E1E",
    }
}

fn day_default(key: &str) -> &'static str {
    match key {
        "surface" => "#F3F3F3",
        "border" => "#D4D4D4",
        "muted" => "#6A6A6A",
        "accent" => "#005FB8",
        "selection" => "#ADD6FF",
        "error" => "#E51400",
        "warning" => "#BF8803",
        "info" => "#1A85FF",
        "success" => "#388A34",
        "keyword" => "#0000FF",
        "control" => "#AF00DB",
        "string" => "#A31515",
        "number" => "#098658",
        "comment" => "#008000",
        "function" => "#795E26",
        "type_" => "#267F99",
        "variable" => "#001080",
        "constant" => "#0070C1",
        _ => "#FFFFFF",
    }
}

/// Read a VS Code theme file and save it as a new Liditor TOML theme; returns the new path.
pub fn import_vscode_theme_file(path: &Path) -> Result<PathBuf, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("cannot read theme: {e}"))?;
    let hint = path.file_stem().and_then(|s| s.to_str()).unwrap_or("imported-theme");
    let theme = import_vscode_theme(&raw, hint)?;
    save_theme_file(&theme).map_err(|e| format!("cannot write theme: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_round_trips_custom_theme() {
        let raw = r##"
# comment
name = "Aurora"
dark = "true"
[colors]
bg = "#1B1F2A"
text = "#D8DEE9"
accent = "not-a-colour"
[syntax]
keyword = "#81A1C1"
"##;
        let theme = parse_custom_theme(raw, "aurora-file").unwrap();
        assert_eq!(theme.id, "aurora-file");
        assert_eq!(theme.name, "Aurora");
        assert!(theme.dark);
        assert_eq!(theme.color("bg"), Some("#1B1F2A"));
        assert_eq!(theme.color("accent"), None);
        assert_eq!(theme.syntax_color("keyword"), Some("#81A1C1"));
        let again = parse_custom_theme(&theme.to_toml(), "aurora-file").unwrap();
        assert_eq!(theme, again);
        assert!(parse_custom_theme("name = \"empty\"", "x").is_none());
    }

    #[test]
    fn loads_theme_files_from_a_directory() {
        let dir = std::env::temp_dir().join(format!("liditor-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aurora.toml"), "name = \"Aurora\"\n[colors]\nbg = \"#101010\"\n").unwrap();
        std::fs::write(dir.join("broken.toml"), "nothing useful\n").unwrap();
        std::fs::write(dir.join("README.md"), "not a theme\n").unwrap();
        let themes = load_custom_themes_in(&dir);
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0].id, "aurora");
        let path = save_theme_file_in(&dir, &template_theme("Template", "custom")).unwrap();
        assert_eq!(path.file_name().unwrap(), "custom.toml");
        let again = save_theme_file_in(&dir, &template_theme("Template 2", "custom")).unwrap();
        assert_eq!(again.file_name().unwrap(), "custom-2.toml");
        assert_eq!(load_custom_themes_in(&dir).len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn imports_a_vscode_colour_theme() {
        let json = r##"{
            "name": "Fancy Night",
            "type": "dark",
            "colors": {
                "editor.background": "#101418",
                "editor.foreground": "#C8D3F5",
                "sideBar.background": "#141A22",
                "editorGroupHeader.tabsBackground": "#0C1014",
                "focusBorder": "#82AAFF",
                "editor.selectionBackground": "#2E4A6A",
                "errorForeground": "#FF5370",
                "editor.lineHighlightBackground": "#161C25"
            },
            "tokenColors": [
                {"scope": ["keyword", "storage"], "settings": {"foreground": "#C099FF"}},
                {"scope": "string", "settings": {"foreground": "#C3E88D"}},
                {"scope": ["entity.name.function", "support.function"], "settings": {"foreground": "#82AAFF"}},
                {"scope": "comment", "settings": {"foreground": "#52607A"}}
            ]
        }"##;
        let theme = import_vscode_theme(json, "fancy-night-color-theme").unwrap();
        assert_eq!(theme.name, "Fancy Night");
        assert!(theme.dark);
        assert_eq!(theme.color("bg"), Some("#101418"));
        assert_eq!(theme.color("surface"), Some("#141A22"));
        assert_eq!(theme.color("accent"), Some("#82AAFF"));
        assert_eq!(theme.syntax_color("keyword"), Some("#C099FF"));
        assert_eq!(theme.syntax_color("string"), Some("#C3E88D"));
        assert_eq!(theme.syntax_color("function"), Some("#82AAFF"));
        assert_eq!(theme.syntax_color("comment"), Some("#52607A"));
        // Missing roles fall back to the night palette so every theme is complete.
        assert_eq!(theme.syntax_color("number"), Some("#B5CEA8"));
        assert!(theme.id.contains("fancy-night"));
        assert!(import_vscode_theme("{not json", "x").is_err());
    }

    #[test]
    fn detects_light_vscode_themes_and_sanitizes_ids() {
        let json = r##"{"name": "Paper Light", "colors": {"editor.background": "#FAFAFA", "editor.foreground": "#333333"}}"##;
        let theme = import_vscode_theme(json, "whatever").unwrap();
        assert!(!theme.dark);
        assert_eq!(theme.id, "paper-light");
        assert_eq!(sanitize_id("  My Theme!  "), "my-theme");
        assert_eq!(sanitize_id("***"), "custom");
    }
}
