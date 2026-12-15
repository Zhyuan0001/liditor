//! Configuration: `config.toml` parsing and writing, environment overrides and the platform
//! data directories.
//!
//! The file format is deliberately small: top-level `key = value` pairs plus `[keys]` and `[lsp]`
//! tables. Unknown keys are ignored; a missing or broken file means defaults.

use std::path::{Path, PathBuf};

/// The four built-in looks. Old 0.2.x names are accepted when reading a config file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThemeChoice {
    Night,
    Day,
    Mirage,
    Gruvbox,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 4] = [ThemeChoice::Night, ThemeChoice::Day, ThemeChoice::Mirage, ThemeChoice::Gruvbox];

    pub fn name(self) -> &'static str {
        match self {
            ThemeChoice::Night => "night",
            ThemeChoice::Day => "day",
            ThemeChoice::Mirage => "mirage",
            ThemeChoice::Gruvbox => "gruvbox",
        }
    }

    pub fn parse(s: &str) -> ThemeChoice {
        match s.trim().to_ascii_lowercase().as_str() {
            "day" | "daylight" | "light" => ThemeChoice::Day,
            "mirage" => ThemeChoice::Mirage,
            "gruvbox" | "sepia" => ThemeChoice::Gruvbox,
            "night" | "nocturne" | "ink" | "dark" => ThemeChoice::Night,
            _ => ThemeChoice::Night,
        }
    }

    pub fn next(self) -> ThemeChoice {
        match self {
            ThemeChoice::Night => ThemeChoice::Day,
            ThemeChoice::Day => ThemeChoice::Mirage,
            ThemeChoice::Mirage => ThemeChoice::Gruvbox,
            ThemeChoice::Gruvbox => ThemeChoice::Night,
        }
    }

    pub fn dark(self) -> bool {
        !matches!(self, ThemeChoice::Day)
    }
}

/// Interface language. Chinese is the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Zh,
    En,
}

impl Language {
    pub fn is_zh(self) -> bool {
        matches!(self, Language::Zh)
    }

    /// BCP 47 tag, also used for the session file.
    pub fn tag(self) -> &'static str {
        match self {
            Language::Zh => "zh",
            Language::En => "en",
        }
    }

    pub fn parse(s: &str) -> Language {
        let v = s.trim().to_ascii_lowercase();
        if v == "en" || v.starts_with("en-") || v == "english" {
            Language::En
        } else {
            Language::Zh
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoSaveMode {
    Off,
    AfterDelay,
    OnFocusChange,
}

impl AutoSaveMode {
    pub fn parse(s: &str) -> AutoSaveMode {
        let key: String = s.chars().filter(|c| !matches!(c, '_' | '-' | ' ')).map(|c| c.to_ascii_lowercase()).collect();
        match key.as_str() {
            "afterdelay" | "delay" => AutoSaveMode::AfterDelay,
            "onfocuschange" | "focuschange" => AutoSaveMode::OnFocusChange,
            _ => AutoSaveMode::Off,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AutoSaveMode::Off => "off",
            AutoSaveMode::AfterDelay => "afterDelay",
            AutoSaveMode::OnFocusChange => "onFocusChange",
        }
    }
}

/// One `[lsp]` entry: the language or extension key and the command line to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LspEntry {
    pub key: String,
    pub program: String,
    pub args: Vec<String>,
}

/// The built-in monospace picks, in cycle order. The UI crate maps each name to a font stack.
pub const MONO_NAMES: [&str; 5] = ["system", "dejavu", "liberation", "noto", "lmmono"];

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub theme: ThemeChoice,
    pub lang: Language,
    pub font: usize,
    pub zoom: f32,
    pub wrap: bool,
    pub vim: bool,
    pub vim_system_clipboard: bool,
    pub tab_width: usize,
    pub auto_save: AutoSaveMode,
    pub auto_save_delay_ms: u32,
    pub trim_on_save: bool,
    pub indent_guides: bool,
    pub show_whitespace: bool,
    /// `[keys]` shortcut overrides: `(combo, command id)`.
    pub keys: Vec<(String, String)>,
    /// `[lsp]` per-language server commands.
    pub lsp: Vec<LspEntry>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            theme: ThemeChoice::Night,
            lang: Language::Zh,
            font: 0,
            zoom: 1.0,
            wrap: false,
            vim: false,
            vim_system_clipboard: true,
            tab_width: 4,
            auto_save: AutoSaveMode::Off,
            auto_save_delay_ms: 1000,
            trim_on_save: false,
            indent_guides: true,
            show_whitespace: false,
            keys: Vec::new(),
            lsp: Vec::new(),
        }
    }
}

/// The user's home directory. Windows sets `USERPROFILE` and not `HOME`; the fallback keeps
/// config, session and backups from landing in whatever folder the editor was started from.
pub fn home_dir() -> String {
    std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default()
}

/// First non-empty environment variable among `names`.
pub fn env_any(names: &[&str]) -> Option<String> {
    for name in names {
        if let Ok(v) = std::env::var(name) {
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

/// Path of the user config file. `LIDITOR_CONFIG` (or the legacy `EDITOR_CONFIG`) overrides it.
pub fn config_path() -> PathBuf {
    if let Some(p) = env_any(&["LIDITOR_CONFIG", "EDITOR_CONFIG"]) {
        return PathBuf::from(p);
    }
    PathBuf::from(home_dir()).join(".config/liditor/config.toml")
}

/// Where 0.2.x kept its config, read as a fallback when the Liditor file does not exist yet.
pub fn legacy_config_path() -> PathBuf {
    PathBuf::from(home_dir()).join(".config/editor-lite/config.toml")
}

/// Path of the session file. `LIDITOR_STATE` / `EDITOR_STATE` point directly at the JSON file.
pub fn state_file() -> PathBuf {
    if let Some(p) = env_any(&["LIDITOR_STATE", "EDITOR_STATE"]) {
        return PathBuf::from(p);
    }
    PathBuf::from(home_dir()).join(".local/state/liditor/session.json")
}

/// Where 0.2.x kept its session, read as a fallback when the Liditor state directory is empty.
pub fn legacy_state_file() -> PathBuf {
    PathBuf::from(home_dir()).join(".local/state/editor-lite/session.json")
}

impl Config {
    /// Parse config text. Pure, so the format is unit-testable without touching the disk.
    pub fn parse(raw: &str) -> Config {
        let mut c = Config::default();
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
            match (section, key) {
                ("", "theme") => c.theme = ThemeChoice::parse(val),
                ("", "font") => {
                    c.font = MONO_NAMES.iter().position(|n| n.eq_ignore_ascii_case(val)).unwrap_or_else(|| val.parse().unwrap_or(0)).min(MONO_NAMES.len() - 1);
                }
                ("", "lang") => c.lang = Language::parse(val),
                ("", "zoom") => c.zoom = val.parse::<f32>().unwrap_or(1.0).clamp(0.7, 2.0),
                ("", "wrap") => c.wrap = parse_bool(val, false),
                ("", "vim") => c.vim = parse_bool(val, false),
                ("", "vim_system_clipboard") => c.vim_system_clipboard = parse_bool(val, true),
                ("", "tab_width") => c.tab_width = val.parse::<usize>().unwrap_or(4).clamp(1, 12),
                ("", "auto_save") => c.auto_save = AutoSaveMode::parse(val),
                ("", "auto_save_delay_ms") => c.auto_save_delay_ms = val.parse::<u32>().unwrap_or(1000).clamp(100, 60_000),
                ("", "trim_on_save") => c.trim_on_save = parse_bool(val, false),
                ("", "indent_guides") => c.indent_guides = parse_bool(val, true),
                ("", "show_whitespace") => c.show_whitespace = parse_bool(val, false),
                ("keys", combo) => c.keys.push((combo.to_string(), val.to_string())),
                ("lsp", lang) => {
                    let mut parts = val.split_whitespace();
                    if let Some(prog) = parts.next() {
                        c.lsp.push(LspEntry {
                            key: lang.trim_start_matches('.').to_string(),
                            program: prog.to_string(),
                            args: parts.map(str::to_string).collect(),
                        });
                    }
                }
                _ => {}
            }
        }
        c
    }

    /// Load the config file, falling back to the 0.2.x location when the new file is absent.
    pub fn load() -> Config {
        let path = config_path();
        let raw = std::fs::read_to_string(&path).or_else(|_| std::fs::read_to_string(legacy_config_path()));
        match raw {
            Ok(raw) => Config::parse(&raw),
            Err(_) => Config::default(),
        }
    }

    /// The `[lsp]` entry for a language. `None` means "no entry, use built-in candidates";
    /// `Some(None)` means `off`; `Some(Some(cmd))` is the command line to run. The key may be
    /// the language name, one of its extensions, or an extension with a leading dot.
    pub fn lsp_entry(&self, lang: &str, ext: &str, lang_exts: &[&str]) -> Option<Option<(String, Vec<String>)>> {
        let hit = self.lsp.iter().find(|e| {
            let k = e.key.trim_start_matches('.');
            k.eq_ignore_ascii_case(lang)
                || k.eq_ignore_ascii_case(ext)
                || lang_exts.iter().any(|x| k.eq_ignore_ascii_case(x))
        })?;
        if hit.program.eq_ignore_ascii_case("off") {
            return Some(None);
        }
        Some(Some((hit.program.clone(), hit.args.clone())))
    }

    /// Persist just the interface language, leaving any user-written lines untouched.
    pub fn save_lang(lang: Language) {
        let path = config_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let raw = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::write(&path, update_lang_line(&raw, lang));
    }
}

/// Return `raw` with the top-level `lang` line set to `lang`, preserving every other line.
pub fn update_lang_line(raw: &str, lang: Language) -> String {
    let desired = format!("lang = \"{}\"\n", lang.tag());
    let mut out = String::new();
    let mut found = false;
    for line in raw.lines() {
        let key = line.split('=').next().unwrap_or("").trim().trim_matches('"');
        if key == "lang" {
            out.push_str(&desired);
            found = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !found {
        out.push_str(&desired);
    }
    out
}

fn strip_comment(line: &str) -> &str {
    // A `#` starts a comment unless it is inside quotes.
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

/// Save a file's text with the session base directory derived from a session path.
pub fn sibling_backups_dir(session_file: &Path) -> PathBuf {
    session_file.parent().unwrap_or(Path::new(".")).join("backups")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_chinese_night() {
        let c = Config::default();
        assert_eq!(c.lang, Language::Zh);
        assert_eq!(c.theme, ThemeChoice::Night);
        assert_eq!(c.auto_save, AutoSaveMode::Off);
        assert_eq!(c.tab_width, 4);
    }

    #[test]
    fn parses_keys_tables_and_aliases() {
        let raw = r#"
# comment
theme = "sepia" # old warm theme
lang = "en"
font = "noto"
zoom = 9.0
wrap = true
vim = true
vim_system_clipboard = false
tab_width = 2
auto_save = "afterDelay"
auto_save_delay_ms = 800
trim_on_save = true
show_whitespace = yes

[keys]
"Ctrl+Alt+S" = "save as"

[lsp]
python = "pyright-langserver --stdio"
c = "clangd --compile-commands-dir=build"
lua = "off"
"#;
        let c = Config::parse(raw);
        assert_eq!(c.theme, ThemeChoice::Gruvbox);
        assert_eq!(c.lang, Language::En);
        assert_eq!(c.font, 3);
        assert_eq!(c.zoom, 2.0);
        assert!(c.wrap && c.vim && !c.vim_system_clipboard && c.trim_on_save && c.show_whitespace);
        assert_eq!(c.tab_width, 2);
        assert_eq!(c.auto_save, AutoSaveMode::AfterDelay);
        assert_eq!(c.auto_save_delay_ms, 800);
        assert_eq!(c.keys, vec![("Ctrl+Alt+S".to_string(), "save as".to_string())]);
        assert_eq!(c.lsp_entry("python", "py", &["py", "pyi"]), Some(Some(("pyright-langserver".into(), vec!["--stdio".into()]))));
        assert_eq!(c.lsp_entry("c", "h", &["c", "h"]), Some(Some(("clangd".into(), vec!["--compile-commands-dir=build".into()]))));
        assert_eq!(c.lsp_entry("lua", "lua", &["lua"]), Some(None));
        assert_eq!(c.lsp_entry("rust", "rs", &["rs"]), None);
        assert_eq!(c.lsp_entry("cpp", "hpp", &["cpp", "cc", "hpp"]), None);
    }

    #[test]
    fn old_theme_names_map_to_new_ones() {
        assert_eq!(ThemeChoice::parse("nocturne"), ThemeChoice::Night);
        assert_eq!(ThemeChoice::parse("daylight"), ThemeChoice::Day);
        assert_eq!(ThemeChoice::parse("ink"), ThemeChoice::Night);
        for t in ThemeChoice::ALL {
            assert_eq!(ThemeChoice::parse(t.name()), t);
        }
        assert_eq!(ThemeChoice::Night.next(), ThemeChoice::Day);
    }

    #[test]
    fn update_lang_line_preserves_other_lines() {
        let raw = "theme = \"night\"\nvim = true\n";
        let out = update_lang_line(raw, Language::En);
        assert_eq!(out, "theme = \"night\"\nvim = true\nlang = \"en\"\n");
        let again = update_lang_line(&out, Language::Zh);
        assert_eq!(again, "theme = \"night\"\nvim = true\nlang = \"zh\"\n");
    }

    #[test]
    fn string_values_may_contain_hashes() {
        let c = Config::parse("font = \"system\" # trailing\ntheme = \"mirage\"\n");
        assert_eq!(c.theme, ThemeChoice::Mirage);
        assert_eq!(c.font, 0);
    }
}
