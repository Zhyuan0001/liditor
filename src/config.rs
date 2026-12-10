//! `config.toml`, fonts and smoothing, the four looks and the command table

use super::*;

/// 手动档位的循环顺序（`Ctrl+Alt+A`，`aa = 0` 是「跟随系统」）：灰度、CoreText 膨胀、RGB 子像素、关、Slug。
pub(crate) const SMOOTH_PICKS: [(FontSmoothing, &str); 5] = [
    (FontSmoothing::WindfoilChromium, "gray"),
    (FontSmoothing::Windfoil, "dilated"),
    (FontSmoothing::WindfoilRgb, "rgb"),
    (FontSmoothing::Off, "off"),
    (FontSmoothing::Slug, "slug"),
];

pub(crate) const AA_COUNT: usize = SMOOTH_PICKS.len() + 1;

/// 读一次系统偏好就缓存：X11 看 `Xft.rgba` / `Xft.hintstyle`，macOS 交给 CoreText 那档，
/// Windows 用 ClearType（系统/Chromium 那条路径）。读不到就退回灰度。
pub(crate) fn system_smoothing() -> (FontSmoothing, &'static str) {
    static ONCE: std::sync::OnceLock<(FontSmoothing, &'static str)> = std::sync::OnceLock::new();
    *ONCE.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            return (FontSmoothing::On, "system on");
        }
        #[cfg(target_os = "windows")]
        {
            return (FontSmoothing::ClearType, "system cleartype");
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if let Ok(out) = std::process::Command::new("xrdb").arg("-query").output() {
                let res = String::from_utf8_lossy(&out.stdout);
                let mut rgba = None;
                let mut hint = None;
                for line in res.lines() {
                    if let Some(v) = line.strip_prefix("Xft.rgba:") {
                        rgba = Some(v.trim().to_string());
                    }
                    if let Some(v) = line.strip_prefix("Xft.hintstyle:") {
                        hint = Some(v.trim().to_string());
                    }
                }
                if matches!(rgba.as_deref(), Some("rgb" | "bgr" | "vrgb" | "vbgr")) {
                    return (FontSmoothing::WindfoilRgb, "system rgb");
                }
                if matches!(hint.as_deref(), Some("hintslight")) {
                    return (FontSmoothing::Hinted, "system hinted");
                }
            }
        }
        (FontSmoothing::WindfoilChromium, "system gray")
    })
}

/// `Ctrl+Shift+P` 的命令表：名字 + 快捷键提示。
pub(crate) const COMMANDS: [(&str, &str); 27] = [
    ("toggle theme", "ctrl+t"),
    ("toggle word wrap", "alt+z"),
    ("zoom in", "ctrl+="),
    ("zoom out", "ctrl+-"),
    ("reset zoom", "ctrl+0"),
    ("cycle mono font", "ctrl+alt+f"),
    ("cycle antialiasing", "ctrl+alt+a"),
    ("find in file", "ctrl+f"),
    ("replace in file", "ctrl+h"),
    ("search project", "ctrl+shift+f"),
    ("problems panel", "ctrl+shift+m"),
    ("reload from disk", "ctrl+shift+r"),
    ("save", "ctrl+s"),
    ("close tab", "ctrl+w"),
    ("toggle vim mode", "ctrl+alt+v"),
    ("go to line", "ctrl+g"),
    ("save as", "ctrl+shift+s"),
    ("go to definition", "f12"),
    ("hover info", "ctrl+k"),
    ("completion", "ctrl+space"),
    ("toggle split", "ctrl+\\"),
    ("server info", ""),
    ("move line up", "alt+up"),
    ("move line down", "alt+down"),
    ("duplicate line", "shift+alt+down"),
    ("select next occurrence", "ctrl+d"),
    ("toggle line endings", "eol chip"),
];

/// Display names for the command palette; the English names stay the executable ids.
pub(crate) fn command_zh(name: &str) -> &'static str {
    match name {
        "toggle theme" => "切换主题",
        "toggle word wrap" => "切换自动换行",
        "zoom in" => "放大",
        "zoom out" => "缩小",
        "reset zoom" => "重置缩放",
        "cycle mono font" => "切换等宽字体",
        "cycle antialiasing" => "切换字体平滑",
        "find in file" => "在文件中查找",
        "replace in file" => "在文件中替换",
        "search project" => "项目搜索",
        "problems panel" => "问题面板",
        "reload from disk" => "从磁盘重载",
        "save" => "保存",
        "close tab" => "关闭标签页",
        "toggle vim mode" => "切换 Vim 模式",
        "go to line" => "转到行",
        "save as" => "另存为",
        "go to definition" => "转到定义",
        "hover info" => "悬停提示",
        "completion" => "代码补全",
        "toggle split" => "切换分屏",
        "server info" => "语言服务状态",
        "move line up" => "上移行",
        "move line down" => "下移行",
        "duplicate line" => "复制当前行",
        "select next occurrence" => "选择下一个匹配",
        "toggle line endings" => "切换换行符",
        _ => "命令",
    }
}

/// Sans stack we hand back whenever a mono pick is applied (the picker swaps both slots,
/// so the sans slot must keep saying what it already said).
pub(crate) const SANS: &str = "Ubuntu, \"Noto Sans\", \"DejaVu Sans\", \"Liberation Sans\", sans-serif";

/// Monospace picks, in cycle order: label + CSS family list. Every entry names a family that is
/// installed on a stock Ubuntu/Debian box, and every list ends in `monospace`, so a machine
/// missing one degrades to the next instead of to whatever default the stack would pick.
pub(crate) const MONO_PICKS: [(&str, &str); 5] = [
    ("system", "ui-monospace, \"DejaVu Sans Mono\", monospace"),
    ("dejavu", "\"DejaVu Sans Mono\", monospace"),
    ("liberation", "\"Liberation Mono\", monospace"),
    ("noto", "\"Noto Sans Mono\", monospace"),
    ("lmmono", "\"Latin Modern Mono\", monospace"),
];

/// The editor's four looks. Each pairs a Kit (component palette + syntax colours) with the plain
/// token theme our own rows, tabs and status bar paint with, so nothing drifts apart.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Look {
    Nocturne,
    Daylight,
    Sepia,
    Ink,
}

impl Look {
    pub(crate) fn next(self) -> Look {
        match self {
            Look::Nocturne => Look::Daylight,
            Look::Daylight => Look::Sepia,
            Look::Sepia => Look::Ink,
            Look::Ink => Look::Nocturne,
        }
    }

    pub(crate) fn dark(self) -> bool {
        matches!(self, Look::Nocturne | Look::Ink)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Look::Nocturne => "nocturne",
            Look::Daylight => "daylight",
            Look::Sepia => "sepia",
            Look::Ink => "ink",
        }
    }

    pub(crate) fn kit(self) -> Kit {
        match self {
            Look::Nocturne => Kit::neutral(true),
            Look::Daylight => Kit::neutral(false),
            Look::Sepia => Kit::from_palette(PaletteSeed {
                bg: oklch(0.945, 0.018, 85.0),
                fg: oklch(0.28, 0.02, 60.0),
                accent: oklch(0.55, 0.12, 45.0),
            }),
            Look::Ink => Kit::from_palette(PaletteSeed {
                bg: oklch(0.135, 0.008, 265.0),
                fg: oklch(0.94, 0.006, 265.0),
                accent: oklch(0.74, 0.13, 85.0),
            }),
        }
    }

    pub(crate) fn tokens(self) -> tok::Theme {
        let mut t = tok::theme(self.dark());
        match self {
            Look::Nocturne | Look::Daylight => t,
            Look::Sepia => {
                t.bg = oklch(0.945, 0.018, 85.0);
                t.card = oklch(0.975, 0.012, 85.0);
                t.text = oklch(0.28, 0.02, 60.0);
                t.text_secondary = oklch(0.5, 0.02, 62.0);
                t.separator = oklcha(0.28, 0.02, 60.0, 0.14);
                t.control_off = oklcha(0.28, 0.02, 60.0, 0.1);
                t
            }
            Look::Ink => {
                t.bg = oklch(0.135, 0.008, 265.0);
                t.card = oklch(0.175, 0.008, 265.0);
                t.text = oklch(0.94, 0.006, 265.0);
                t.text_secondary = oklch(0.66, 0.008, 265.0);
                t.separator = oklcha(1.0, 0.0, 0.0, 0.06);
                t.control_off = oklcha(1.0, 0.0, 0.0, 0.09);
                t
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct Config {
    pub(crate) look: Look,
    pub(crate) zh: bool,
    pub(crate) zoom: f32,
    pub(crate) mono: usize,
    pub(crate) wrap: bool,
    pub(crate) vim: bool,
    pub(crate) vim_system_clipboard: bool,
    pub(crate) tab_width: usize,
    pub(crate) keys: Vec<(String, String)>,
    /// `[lsp]` section: extension -> command line, externalized from the binary.
    pub(crate) lsp: Vec<(String, String, Vec<String>)>,
}

impl Default for Config {
    fn default() -> Self {
        Config { look: Look::Nocturne, zh: false, zoom: 1.0, mono: 0, wrap: false, vim: false, vim_system_clipboard: true, tab_width: 4, keys: Vec::new(), lsp: Vec::new() }
    }
}

/// The user's home directory. Windows sets `USERPROFILE` and not `HOME`; without the
/// fallback config.toml, the session and the Hot Exit backups would all resolve to
/// relative paths, and land in whatever folder the editor happened to be started from.
pub(crate) fn home_dir() -> String {
    std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default()
}

impl Config {
    pub(crate) fn path() -> PathBuf {
        if let Ok(p) = std::env::var("EDITOR_CONFIG") {
            return PathBuf::from(p);
        }
        PathBuf::from(home_dir()).join(".config/editor-lite/config.toml")
    }

    /// A deliberately small TOML reader: top-level `key = value` plus a `[lsp]` table whose
    /// values are command lines. It avoids a TOML dependency for five settings.
    pub(crate) fn load(_root: &Path) -> Config {
        let mut c = Config::default();
        let Ok(raw) = std::fs::read_to_string(Self::path()) else { return c };
        let mut section = "";
        for line in raw.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() { continue; }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let key = k.trim().trim_matches('"').trim_matches('\'');
            let val = v.trim().trim_matches('"').trim_matches('\'');
            match (section, key) {
                ("", "theme") => c.look = match val {
                    "daylight" => Look::Daylight,
                    "sepia" => Look::Sepia,
                    "ink" => Look::Ink,
                    _ => Look::Nocturne,
                },
                ("", "font") => {
                    c.mono = MONO_PICKS.iter().position(|(n, _)| *n == val).unwrap_or(0);
                }
                ("", "lang") => c.zh = val.eq_ignore_ascii_case("zh") || val == "中文",
                ("", "zoom") => c.zoom = val.parse::<f32>().unwrap_or(1.0).clamp(0.7, 2.0),
                ("", "wrap") => c.wrap = val == "true",
                ("", "vim") => c.vim = val == "true",
                ("", "vim_system_clipboard") => c.vim_system_clipboard = val != "false",
                ("", "tab_width") => c.tab_width = val.parse::<usize>().unwrap_or(4).clamp(1, 12),
                ("keys", combo) => c.keys.push((combo.to_string(), val.to_string())),
                ("lsp", ext) => {
                    let mut parts = val.split_whitespace();
                    if let Some(prog) = parts.next() {
                        c.lsp.push((ext.trim_start_matches('.').to_string(), prog.to_string(), parts.map(str::to_string).collect()));
                    }
                }
                _ => {}
            }
        }
        c
    }

    /// Persist just the interface language, leaving any user-written config lines untouched.
    pub(crate) fn save_lang(zh: bool) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let raw = std::fs::read_to_string(&path).unwrap_or_default();
        let mut out = String::new();
        let mut found = false;
        for line in raw.lines() {
            let key = line.split('=').next().unwrap_or("").trim().trim_matches('"');
            if key == "lang" {
                out.push_str(if zh { "lang = \"zh\"\n" } else { "lang = \"en\"\n" });
                found = true;
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        if !found {
            out.push_str(if zh { "lang = \"zh\"\n" } else { "lang = \"en\"\n" });
        }
        let _ = std::fs::write(path, out);
    }

    /// The `[lsp]` entry for a language. `None` means "no entry, use the built-in candidates";
    /// `Some(None)` means the user wrote `off`; `Some(Some(cmd))` is the command line to run.
    /// The key may be the language name, one of its extensions, or an extension with a dot, so
    /// a `[lsp]` table written for 0.2.x keeps working.
    pub(crate) fn lsp_entry(&self, lang: &str, ext: &str) -> Option<Option<(String, Vec<String>)>> {
        let hit = self.lsp.iter().find(|(k, _, _)| {
            let k = k.trim_start_matches('.');
            k.eq_ignore_ascii_case(lang) || k.eq_ignore_ascii_case(ext)
                || lsp::exts_of(lang).iter().any(|e| k.eq_ignore_ascii_case(e))
        })?;
        if hit.1.eq_ignore_ascii_case("off") {
            return Some(None);
        }
        Some(Some((hit.1.clone(), hit.2.clone())))
    }
}
