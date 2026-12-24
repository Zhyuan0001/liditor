//! Configuration: `config.toml` parsing and writing, environment overrides and the platform
//! data directories.
//!
//! The file format is deliberately small: top-level `key = value` pairs plus `[keys]` and `[lsp]`
//! tables. Unknown keys are ignored; a missing or broken file means defaults.
//!
//! 中文模块导读（配置模型与 TOML 无损读写）：
//! - 两大职责分离：① `Config::parse` 把 TOML 文本解析成内存强类型 `Config`（带大量合理默认值和兼容别名）；② 一组 `set_*` 纯函数在**原始文本**上做行级改写，保留用户手写的注释、其他键和表格布局。
//! - 为什么不直接上通用 TOML 反序列化器一把梭？因为用户改设置（如点一下按钮）后写回 `config.toml` 时，如果用 serde 重新序列化整个 struct，用户原来精心写的注释和排版会全部消失！
//! - 配置路径优先级：`LIDITOR_CONFIG` 环境变量 → 便携模式 `<exe同级>/data/config.toml` → `~/.config/liditor/config.toml`（若不存在再兼容读取 0.2.x 旧路径 `~/.config/editor-lite/`）。

use std::path::{Path, PathBuf};

/// The built-in looks. Old 0.2.x names are accepted when reading a config file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThemeChoice {
    Night,
    Day,
    Mirage,
    Gruvbox,
    Nord,
    Tokyo,
    Mocha,
    Latte,
    Solarized,
    OneLight,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 10] = [
        ThemeChoice::Night,
        ThemeChoice::Day,
        ThemeChoice::Mirage,
        ThemeChoice::Gruvbox,
        ThemeChoice::Nord,
        ThemeChoice::Tokyo,
        ThemeChoice::Mocha,
        ThemeChoice::Latte,
        ThemeChoice::Solarized,
        ThemeChoice::OneLight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ThemeChoice::Night => "night",
            ThemeChoice::Day => "day",
            ThemeChoice::Mirage => "mirage",
            ThemeChoice::Gruvbox => "gruvbox",
            ThemeChoice::Nord => "nord",
            ThemeChoice::Tokyo => "tokyo",
            ThemeChoice::Mocha => "mocha",
            ThemeChoice::Latte => "latte",
            ThemeChoice::Solarized => "solarized",
            ThemeChoice::OneLight => "onelight",
        }
    }

    pub fn parse(s: &str) -> ThemeChoice {
        match s.trim().to_ascii_lowercase().as_str() {
            "day" | "daylight" | "light" => ThemeChoice::Day,
            "mirage" => ThemeChoice::Mirage,
            "gruvbox" | "sepia" => ThemeChoice::Gruvbox,
            "nord" => ThemeChoice::Nord,
            "tokyo" | "tokyo-night" | "tokyonight" => ThemeChoice::Tokyo,
            "mocha" | "catppuccin" | "catppuccin-mocha" => ThemeChoice::Mocha,
            "latte" | "catppuccin-latte" => ThemeChoice::Latte,
            "solarized" | "solarized-light" => ThemeChoice::Solarized,
            "onelight" | "one-light" => ThemeChoice::OneLight,
            "night" | "nocturne" | "ink" | "dark" => ThemeChoice::Night,
            _ => ThemeChoice::Night,
        }
    }

    pub fn next(self) -> ThemeChoice {
        match self {
            ThemeChoice::Night => ThemeChoice::Day,
            ThemeChoice::Day => ThemeChoice::Mirage,
            ThemeChoice::Mirage => ThemeChoice::Gruvbox,
            ThemeChoice::Gruvbox => ThemeChoice::Nord,
            ThemeChoice::Nord => ThemeChoice::Tokyo,
            ThemeChoice::Tokyo => ThemeChoice::Mocha,
            ThemeChoice::Mocha => ThemeChoice::Latte,
            ThemeChoice::Latte => ThemeChoice::Solarized,
            ThemeChoice::Solarized => ThemeChoice::OneLight,
            ThemeChoice::OneLight => ThemeChoice::Night,
        }
    }

    pub fn dark(self) -> bool {
        matches!(
            self,
            ThemeChoice::Night
                | ThemeChoice::Mirage
                | ThemeChoice::Gruvbox
                | ThemeChoice::Nord
                | ThemeChoice::Tokyo
                | ThemeChoice::Mocha
        )
    }
}

/// Interface language. Chinese is the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorMode {
    Auto,
    Light,
    Dark,
}

impl ColorMode {
    pub const ALL: [ColorMode; 3] = [ColorMode::Auto, ColorMode::Light, ColorMode::Dark];

    pub fn name(self) -> &'static str {
        match self {
            ColorMode::Auto => "auto",
            ColorMode::Light => "light",
            ColorMode::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> ColorMode {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" | "day" => ColorMode::Light,
            "dark" | "night" => ColorMode::Dark,
            _ => ColorMode::Auto,
        }
    }
}

/// File tree ordering: by name (directories first) or newest modified first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TreeSort {
    #[default]
    Name,
    Modified,
}

impl TreeSort {
    pub fn name(self) -> &'static str {
        match self {
            TreeSort::Name => "name",
            TreeSort::Modified => "modified",
        }
    }

    pub fn parse(s: &str) -> TreeSort {
        match s.trim().to_ascii_lowercase().as_str() {
            "modified" | "mtime" | "time" => TreeSort::Modified,
            _ => TreeSort::Name,
        }
    }
}


/// How the minimap draws the buffer: coarse one-bar-per-line blocks, or a detailed syntax-coloured
/// outline of each line's code shape.
/// 小地图渲染方式：`Bars` 是每行一根粗横条的快速导航；`Code` 按语法 token 着色并复现代码行的缩进/片段轮廓。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MinimapMode {
    Bars,
    #[default]
    Code,
}

impl MinimapMode {
    pub fn name(self) -> &'static str {
        match self {
            MinimapMode::Bars => "bars",
            MinimapMode::Code => "code",
        }
    }

    pub fn parse(s: &str) -> MinimapMode {
        match s.trim().to_ascii_lowercase().as_str() {
            "bars" | "bar" | "blocks" | "simple" => MinimapMode::Bars,
            _ => MinimapMode::Code,
        }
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

/// Visual surface style. `Classic` is the square, flat, compact chrome; `Modern` adds rounded
/// corners, soft shadows, translucent frosted panels and ambient gradients.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StyleChoice {
    Classic,
    Modern,
}

impl StyleChoice {
    pub const ALL: [StyleChoice; 2] = [StyleChoice::Modern, StyleChoice::Classic];

    pub fn name(self) -> &'static str {
        match self {
            StyleChoice::Classic => "classic",
            StyleChoice::Modern => "modern",
        }
    }

    pub fn parse(s: &str) -> StyleChoice {
        match s.trim().to_ascii_lowercase().as_str() {
            "classic" | "square" | "simple" | "flat" => StyleChoice::Classic,
            _ => StyleChoice::Modern,
        }
    }
}

/// App background behind the glass panels: layered colour presets, a theme-only solid, or a
/// user image (wallpaper) read from `background_image`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackgroundStyle {
    Aurora,
    Sunset,
    Ocean,
    Solid,
    Image,
}

impl BackgroundStyle {
    pub const ALL: [BackgroundStyle; 5] = [BackgroundStyle::Aurora, BackgroundStyle::Sunset, BackgroundStyle::Ocean, BackgroundStyle::Solid, BackgroundStyle::Image];

    pub fn name(self) -> &'static str {
        match self {
            BackgroundStyle::Aurora => "aurora",
            BackgroundStyle::Sunset => "sunset",
            BackgroundStyle::Ocean => "ocean",
            BackgroundStyle::Solid => "solid",
            BackgroundStyle::Image => "image",
        }
    }

    pub fn parse(s: &str) -> BackgroundStyle {
        match s.trim().to_ascii_lowercase().as_str() {
            "sunset" | "dusk" | "warm" => BackgroundStyle::Sunset,
            "ocean" | "sea" | "blue" => BackgroundStyle::Ocean,
            "solid" | "none" | "plain" => BackgroundStyle::Solid,
            "image" | "picture" | "photo" | "wallpaper" => BackgroundStyle::Image,
            _ => BackgroundStyle::Aurora,
        }
    }
}

/// Default glass tuning values, shared by the config defaults and the settings reset button.
pub const GLASS_BLUR_DEFAULT: f32 = 28.0;
pub const GLASS_TINT_DEFAULT: f32 = 0.50;
pub const GLASS_HIGHLIGHT_DEFAULT: f32 = 0.65;
pub const GLASS_AMBIENT_DEFAULT: f32 = 1.0;
pub const BACKGROUND_DIM_DEFAULT: f32 = 0.18;
pub const GLASS_BLUR_RANGE: (f32, f32) = (4.0, 56.0);
pub const GLASS_TINT_RANGE: (f32, f32) = (0.22, 0.92);
pub const GLASS_HIGHLIGHT_RANGE: (f32, f32) = (0.0, 1.2);
pub const GLASS_AMBIENT_RANGE: (f32, f32) = (0.0, 1.5);
pub const BACKGROUND_DIM_RANGE: (f32, f32) = (0.0, 0.8);
/// Opacity of the sidebar / file-manager surface: higher keeps text crisp, lower is frostier.
pub const SIDEBAR_OPACITY_DEFAULT: f32 = 0.82;
pub const SIDEBAR_OPACITY_RANGE: (f32, f32) = (0.35, 1.0);

/// How a Markdown document is shown: source only, rendered preview only, live stacked editing
/// (source above, preview below in one column), or side-by-side split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkdownMode {
    Source,
    Split,
    Preview,
    Live,
}

impl MarkdownMode {
    /// Chip order in the settings panel: preview, source, live edit, split.
    pub const ALL: [MarkdownMode; 4] = [MarkdownMode::Preview, MarkdownMode::Source, MarkdownMode::Live, MarkdownMode::Split];

    pub fn name(self) -> &'static str {
        match self {
            MarkdownMode::Source => "source",
            MarkdownMode::Split => "split",
            MarkdownMode::Preview => "preview",
            MarkdownMode::Live => "live",
        }
    }

    pub fn parse(s: &str) -> MarkdownMode {
        match s.trim().to_ascii_lowercase().as_str() {
            "split" | "double" | "side" => MarkdownMode::Split,
            "preview" | "read" => MarkdownMode::Preview,
            "live" | "wysiwyg" | "edit" => MarkdownMode::Live,
            _ => MarkdownMode::Source,
        }
    }

    pub fn previews(self) -> bool {
        !matches!(self, MarkdownMode::Source)
    }
}

/// Overall interface density. `Auto` scales chrome, fonts and editor with the window width;
/// the explicit choices multiply the user zoom by a fixed factor (for very large/small screens).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiDensity {
    Auto,
    Compact,
    Comfortable,
    Large,
}

impl UiDensity {
    pub const ALL: [UiDensity; 4] = [UiDensity::Auto, UiDensity::Compact, UiDensity::Comfortable, UiDensity::Large];

    pub fn name(self) -> &'static str {
        match self {
            UiDensity::Auto => "auto",
            UiDensity::Compact => "compact",
            UiDensity::Comfortable => "comfortable",
            UiDensity::Large => "large",
        }
    }

    pub fn parse(s: &str) -> UiDensity {
        match s.trim().to_ascii_lowercase().as_str() {
            "compact" | "small" | "dense" => UiDensity::Compact,
            "comfortable" | "medium" | "cozy" => UiDensity::Comfortable,
            "large" | "big" | "relaxed" => UiDensity::Large,
            _ => UiDensity::Auto,
        }
    }
}

/// One `[lsp]` entry: the language or extension key and the command line to run.
#[derive(Clone, Debug, PartialEq, Eq)]
/// `[lsp]` 表中的一条自定义语言服务器配置：`key` 是语言名或扩展名（如 `rust` 或 `.py`），`program` 是可执行文件（特殊值 `"off"` 表示显式禁用该语言 LSP），`args` 是启动参数。
pub struct LspEntry {
    pub key: String,
    pub program: String,
    pub args: Vec<String>,
}

/// The built-in monospace picks, in cycle order. The UI crate maps each name to a font stack.
pub const MONO_NAMES: [&str; 9] = ["system", "dejavu", "liberation", "noto", "lmmono", "jetbrains", "fira", "cascadia", "sfmono"];

#[derive(Clone, Debug, PartialEq)]
/// 全局配置主结构体（对应 `config.toml` 的所有键）。绝大多数字段带默认值；改 UI 设置时通过 `set_top_level` / `set_key_override` / `set_lsp_entry` 单点写回 TOML 文件。
pub struct Config {
    /// Last selected built-in theme (legacy/fallback; the active look resolves from `color_mode`).
    pub theme: ThemeChoice,
    /// Follow the system appearance, or force light/dark.
    pub color_mode: ColorMode,
    /// Theme used in light mode.
    pub theme_light: ThemeChoice,
    /// Theme used in dark mode.
    pub theme_dark: ThemeChoice,
    /// Selected user theme id from `<config dir>/themes/*.toml`; overrides `theme` when set.
    pub custom_theme: Option<String>,
    pub style: StyleChoice,
    pub lang: Language,
    pub markdown_mode: MarkdownMode,
    pub git_blame: bool,
    pub git_gutter_marks: bool,
    /// Explicit path/name of the git executable; `None` auto-detects on PATH (preferring
    /// Git for Windows on Windows).
    pub git_program: Option<String>,
    pub lsp_enabled: bool,
    /// Expand built-in code snippets (prefix + Tab) in the editor.
    pub snippets: bool,
    /// Frosted-glass panels, ambient gradients and other modern surface effects.
    pub glass_effects: bool,
    /// Present frames in sync with the display refresh (on) or without waiting for vblank (off,
    /// uncapped frame rate; may tear). Read at startup.
    pub vsync: bool,
    /// On Windows 11, open a transparent DirectComposition window with the OS Desktop Acrylic
    /// backdrop behind the app so the frosted glass also blurs the desktop/windows behind it.
    /// Read at startup; unsupported systems fall back to the opaque in-app glass.
    pub window_backdrop: bool,
    /// Gaussian sigma (points) of the in-app liquid glass backdrop blur (panels and menus).
    pub glass_blur: f32,
    /// Opacity of glass panel fills: lower is clearer, higher is more tinted/frosted.
    pub glass_tint: f32,
    /// Specular highlight, rim light and inset depth strength on menus, dialogs and cards.
    pub glass_highlight: f32,
    /// Strength of the ambient background colour blobs (aurora / sunset / ocean).
    pub glass_ambient: f32,
    /// In-app background behind the glass panels.
    pub background: BackgroundStyle,
    /// Wallpaper path used when `background = "image"`.
    pub background_image: Option<String>,
    /// How much the background is dimmed toward the theme background (0 = vivid, 1 = hidden).
    pub background_dim: f32,
    /// Sidebar fill opacity: 1.0 is an opaque readable panel, lower shows more background frost.
    pub sidebar_opacity: f32,
    /// Custom accent colour as `#RRGGBB`; `None` keeps the theme's own accent.
    pub accent: Option<String>,
    /// Colored file-type badges in the explorer and tabs.
    pub file_icons: bool,
    /// Font antialiasing choice: `None`/`auto`, `gray`, `dilated`, `rgb`, `off`, `slug`.
    pub font_smoothing: Option<String>,
    /// Overall interface density (auto scales with window width).
    pub ui_density: UiDensity,
    /// Explorer (primary side bar) width in view points, kept across launches.
    pub sidebar_width: f32,
    /// Custom editor font families (comma separated), Latin/mono primary first.
    pub font_primary: Option<String>,
    /// Custom CJK / fallback editor font families (comma separated).
    pub font_fallback: Option<String>,
    pub font: usize,
    pub zoom: f32,
    pub wrap: bool,
    pub vim: bool,
    pub vim_system_clipboard: bool,
    pub tab_width: usize,
    pub auto_save: AutoSaveMode,
    pub auto_save_delay_ms: u32,
    pub trim_on_save: bool,
    /// Append a trailing newline on save when the buffer is non-empty and lacks one.
    pub insert_final_newline: bool,
    /// Run the external formatter for the buffer's language before writing it.
    pub format_on_save: bool,
    /// Show the code minimap at the right of the editor pane.
    pub show_minimap: bool,
    /// Minimap rendering style: coarse bars or syntax-coloured code shape.
    pub minimap_mode: MinimapMode,
    /// Explorer ordering (name or newest modified first) and optional file sizes.
    pub tree_sort: TreeSort,
    pub tree_details: bool,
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
            color_mode: ColorMode::Auto,
            theme_light: ThemeChoice::Day,
            theme_dark: ThemeChoice::Night,
            custom_theme: None,
            style: StyleChoice::Modern,
            lang: Language::Zh,
            markdown_mode: MarkdownMode::Source,
            git_blame: true,
            git_gutter_marks: true,
            git_program: None,
            lsp_enabled: true,
            snippets: true,
            // On by default everywhere: glass is gated per frame on the active renderer
            // (`glass_on`), so software/WARP machines fall back to flat surfaces automatically.
            glass_effects: true,
            vsync: true,
            window_backdrop: true,
            glass_blur: GLASS_BLUR_DEFAULT,
            glass_tint: GLASS_TINT_DEFAULT,
            glass_highlight: GLASS_HIGHLIGHT_DEFAULT,
            glass_ambient: GLASS_AMBIENT_DEFAULT,
            background: BackgroundStyle::Aurora,
            background_image: None,
            background_dim: BACKGROUND_DIM_DEFAULT,
            sidebar_opacity: SIDEBAR_OPACITY_DEFAULT,
            accent: None,
            file_icons: true,
            font_smoothing: None,
            ui_density: UiDensity::Auto,
            sidebar_width: 248.0,
            font_primary: None,
            font_fallback: None,
            font: 0,
            zoom: 1.0,
            wrap: false,
            vim: false,
            vim_system_clipboard: true,
            tab_width: 4,
            auto_save: AutoSaveMode::Off,
            auto_save_delay_ms: 1000,
            trim_on_save: false,
            insert_final_newline: false,
            format_on_save: false,
            show_minimap: true,
            minimap_mode: MinimapMode::Code,
            tree_sort: TreeSort::Name,
            tree_details: false,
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

/// Resolve the portable data directory: `LIDITOR_DATA` (or the legacy `EDITOR_DATA`) when set,
/// otherwise a `data` directory beside the executable when one exists. While this is `Some`,
/// config, themes, session, backups, history and `diag.log` all live inside it and nothing is
/// read from or written to the user profile.
/// 探测便携数据目录：优先看环境变量 `LIDITOR_DATA`（兼容旧 `EDITOR_DATA`），否则若可执行文件同级存在 `data/` 目录就用它——便携模式下所有配置/会话/主题/备份都收进 `data`，绝不污染系统用户目录。
pub fn portable_data_dir() -> Option<PathBuf> {
    if let Some(p) = env_any(&["LIDITOR_DATA", "EDITOR_DATA"]) {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    data_dir_beside(&exe)
}

/// `data` beside `exe` when that directory exists (portable archives ship one).
fn data_dir_beside(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?.join("data");
    dir.is_dir().then_some(dir)
}

/// 纯函数式的配置路径决策（把 `data` 目录和环境覆盖路径作为参数传入，方便单测不污染真实环境变量）。
fn config_path_for(data: Option<&Path>, override_path: Option<PathBuf>, home: &str) -> PathBuf {
    if let Some(p) = override_path {
        return p;
    }
    match data {
        Some(dir) => dir.join("config.toml"),
        None => Path::new(home).join(".config/liditor/config.toml"),
    }
}

fn state_file_for(data: Option<&Path>, override_path: Option<PathBuf>, home: &str) -> PathBuf {
    if let Some(p) = override_path {
        return p;
    }
    match data {
        Some(dir) => dir.join("state").join("session.json"),
        None => Path::new(home).join(".local/state/liditor/session.json"),
    }
}

/// Path of the config file: `LIDITOR_CONFIG` (or legacy `EDITOR_CONFIG`), else `<data>/config.toml`
/// in portable mode, else `~/.config/liditor/config.toml`.
pub fn config_path() -> PathBuf {
    config_path_for(
        portable_data_dir().as_deref(),
        env_any(&["LIDITOR_CONFIG", "EDITOR_CONFIG"]).map(PathBuf::from),
        &home_dir(),
    )
}

/// Where 0.2.x kept its config, read as a fallback when the Liditor file does not exist yet
/// (never consulted in portable mode).
pub fn legacy_config_path() -> PathBuf {
    PathBuf::from(home_dir()).join(".config/editor-lite/config.toml")
}

/// Path of the session file: `LIDITOR_STATE` / `EDITOR_STATE`, else `<data>/state/session.json`
/// in portable mode, else `~/.local/state/liditor/session.json`.
pub fn state_file() -> PathBuf {
    state_file_for(
        portable_data_dir().as_deref(),
        env_any(&["LIDITOR_STATE", "EDITOR_STATE"]).map(PathBuf::from),
        &home_dir(),
    )
}

/// Where 0.2.x kept its session, read as a fallback when the Liditor state directory is empty
/// (never consulted in portable mode).
pub fn legacy_state_file() -> PathBuf {
    PathBuf::from(home_dir()).join(".local/state/editor-lite/session.json")
}

/// Whether the legacy 0.2.x user-profile files may be read as fallbacks.
pub fn legacy_fallback_allowed() -> bool {
    portable_data_dir().is_none()
}

impl Config {
    /// Parse config text. Pure, so the format is unit-testable without touching the disk.
    /// 把 TOML 文本解析为 `Config`（纯函数，不碰磁盘）。
    /// 实现方式是轻量的行级状态机：跟踪当前 `[section]` 表头，`strip_comment` 去掉引号外的 `#` 注释，再按 `key = value` 分支匹配各字段并做类型/范围收敛（如透明度夹在合理区间）。
    /// 容错理念：解析配置绝不能因为某一行写错就 panic 或整体报废，单个未知/非法值回退默认值即可。
    pub fn parse(raw: &str) -> Config {
        let mut c = Config::default();
        let mut section = "";
        let mut saw_color_keys = false;
        let mut saw_theme = false;
        for line in raw.lines() {
            // 先剥离行尾注释（注意引号字符串里的 `#` 不算注释，见 `strip_comment` 状态机）。
            let line = strip_comment(line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim();
                continue;
            }
            let Some((k, v)) = split_key_value(line) else { continue };
            let key_str = unquote_toml_string(k);
            let key = key_str.as_str();
            let val_str = unquote_toml_string(v);
            let val = val_str.as_str();
            match (section, key) {
                ("", "theme") => {
                    c.theme = ThemeChoice::parse(val);
                    saw_theme = true;
                }
                ("", "color_mode") => {
                    c.color_mode = ColorMode::parse(val);
                    saw_color_keys = true;
                }
                ("", "theme_light") => {
                    c.theme_light = ThemeChoice::parse(val);
                    saw_color_keys = true;
                }
                ("", "theme_dark") => {
                    c.theme_dark = ThemeChoice::parse(val);
                    saw_color_keys = true;
                }
                ("", "custom_theme") => {
                    let v = val.trim();
                    c.custom_theme = (!v.is_empty() && !v.eq_ignore_ascii_case("default")).then(|| v.to_string());
                }
                ("", "style") => c.style = StyleChoice::parse(val),
                ("", "markdown_mode") => c.markdown_mode = MarkdownMode::parse(val),
                ("", "git_blame") => c.git_blame = parse_bool(val, true),
                ("", "git_gutter_marks") => c.git_gutter_marks = parse_bool(val, true),
                ("", "git_program") => {
                    let v = val.trim();
                    c.git_program = (!v.is_empty() && !v.eq_ignore_ascii_case("auto") && !v.eq_ignore_ascii_case("default"))
                        .then(|| v.to_string());
                }
                ("", "lsp_enabled") => c.lsp_enabled = parse_bool(val, true),
                ("", "snippets") => c.snippets = parse_bool(val, true),
                ("", "glass_effects") => c.glass_effects = parse_bool(val, true),
                ("", "vsync") => c.vsync = parse_bool(val, true),
                ("", "window_backdrop") => c.window_backdrop = parse_bool(val, true),
                ("", "glass_blur") => {
                    if let Some(v) = parse_f32(val) {
                        c.glass_blur = v.clamp(GLASS_BLUR_RANGE.0, GLASS_BLUR_RANGE.1);
                    }
                }
                ("", "glass_tint") => {
                    if let Some(v) = parse_f32(val) {
                        c.glass_tint = v.clamp(GLASS_TINT_RANGE.0, GLASS_TINT_RANGE.1);
                    }
                }
                ("", "glass_highlight") => {
                    if let Some(v) = parse_f32(val) {
                        c.glass_highlight = v.clamp(GLASS_HIGHLIGHT_RANGE.0, GLASS_HIGHLIGHT_RANGE.1);
                    }
                }
                ("", "glass_ambient") => {
                    if let Some(v) = parse_f32(val) {
                        c.glass_ambient = v.clamp(GLASS_AMBIENT_RANGE.0, GLASS_AMBIENT_RANGE.1);
                    }
                }
                ("", "background") => c.background = BackgroundStyle::parse(val),
                ("", "background_image") => {
                    let v = val.trim();
                    c.background_image = (!v.is_empty() && !v.eq_ignore_ascii_case("none") && !v.eq_ignore_ascii_case("default")).then(|| v.to_string());
                }
                ("", "background_dim") => {
                    if let Some(v) = parse_f32(val) {
                        c.background_dim = v.clamp(BACKGROUND_DIM_RANGE.0, BACKGROUND_DIM_RANGE.1);
                    }
                }
                ("", "sidebar_opacity") => {
                    if let Some(v) = parse_f32(val) {
                        c.sidebar_opacity = v.clamp(SIDEBAR_OPACITY_RANGE.0, SIDEBAR_OPACITY_RANGE.1);
                    }
                }
                ("", "accent") => {
                    c.accent = (!val.is_empty() && !val.eq_ignore_ascii_case("default")).then(|| val.to_string());
                }
                ("", "file_icons") => c.file_icons = parse_bool(val, true),
                ("", "ui_density") => c.ui_density = UiDensity::parse(val),
                ("", "sidebar_width") => c.sidebar_width = val.parse::<f32>().unwrap_or(248.0).clamp(160.0, 480.0),
                ("", "font_primary") => {
                    let v = val.trim();
                    c.font_primary = (!v.is_empty() && !v.eq_ignore_ascii_case("default")).then(|| v.to_string());
                }
                ("", "font_fallback") => {
                    let v = val.trim();
                    c.font_fallback = (!v.is_empty() && !v.eq_ignore_ascii_case("default")).then(|| v.to_string());
                }
                ("", "font_smoothing") => {
                    let v = val.trim().to_ascii_lowercase();
                    c.font_smoothing = (!v.is_empty() && v != "auto").then_some(v);
                }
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
                ("", "insert_final_newline") => c.insert_final_newline = parse_bool(val, false),
                ("", "format_on_save") => c.format_on_save = parse_bool(val, false),
                ("", "show_minimap") => c.show_minimap = parse_bool(val, true),
                ("", "minimap_mode") => c.minimap_mode = MinimapMode::parse(val),
                ("", "tree_sort") => c.tree_sort = TreeSort::parse(val),
                ("", "tree_details") => c.tree_details = parse_bool(val, false),
                ("", "indent_guides") => c.indent_guides = parse_bool(val, true),
                ("", "show_whitespace") => c.show_whitespace = parse_bool(val, false),
                ("keys", combo) => c.keys.push((combo.to_string(), val.to_string())),
                ("lsp", lang) => {
                    let mut parts = split_command_line(val).into_iter();
                    if let Some(prog) = parts.next() {
                        c.lsp.push(LspEntry {
                            key: lang.trim_start_matches('.').to_string(),
                            program: prog,
                            args: parts.collect(),
                        });
                    }
                }
                _ => {}
            }
        }
        // Tolerate duplicate combos / language keys from older writes: last entry in file wins.
        let mut seen_combos = std::collections::HashSet::new();
        c.keys.reverse();
        c.keys.retain(|(k, _)| seen_combos.insert(normalize_combo(k)));
        c.keys.reverse();
        let mut seen_lsp = std::collections::HashSet::new();
        c.lsp.reverse();
        c.lsp.retain(|e| seen_lsp.insert(e.key.trim_start_matches('.').to_ascii_lowercase()));
        c.lsp.reverse();

        // Old configs only had `theme`: keep that exact look (fixed light/dark mode) until the
        // user explicitly switches to follow-system in Settings.
        if saw_theme && !saw_color_keys {
            if c.theme.dark() {
                c.theme_dark = c.theme;
                c.color_mode = ColorMode::Dark;
            } else {
                c.theme_light = c.theme;
                c.color_mode = ColorMode::Light;
            }
        }
        c
    }

    /// Load the config file, falling back to the 0.2.x location when the new file is absent
    /// (not in portable mode, where the user profile is never consulted).
    /// 从磁盘加载配置：优先读 `config_path()`，读不到且非便携模式时回退旧版 0.2.x 路径；都读不到则用 `Config::default()` 全新默认配置启动。
    pub fn load() -> Config {
        let path = config_path();
        let raw = std::fs::read_to_string(&path).or_else(|e| {
            if legacy_fallback_allowed() {
                std::fs::read_to_string(legacy_config_path())
            } else {
                Err(e)
            }
        });
        match raw {
            Ok(raw) => Config::parse(&raw),
            Err(_) => Config::default(),
        }
    }

    /// The `[lsp]` entry for a language. `None` means "no entry, use built-in candidates";
    /// `Some(None)` means `off`; `Some(Some(cmd))` is the command line to run. The key may be
    /// the language name, one of its extensions, or an extension with a leading dot.
    /// 查询某语言的 `[lsp]` 自定义命令。返回 `Option<Option<...>>` 三层语义要分清：
    /// - 外层 `None`：配置里没写这条语言 → 用内置默认候选命令。
    /// - 外层 `Some` 且内层 `None`：用户写了 `key = "off"` → 显式关闭该语言 LSP。
    /// - `Some(Some((program, args)))`：用户指定了具体的启动程序与参数。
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
        write_config_text(&update_lang_line(&config_raw(), lang));
    }
}

fn config_raw() -> String {
    std::fs::read_to_string(config_path()).unwrap_or_default()
}

/// 内部落盘辅助：统一走原子写 `write_bytes_atomic`，失败只在 stderr 打印日志而不 panic。
fn write_config_text(text: &str) {
    let path = config_path();
    if let Err(e) = crate::encoding::write_bytes_atomic(&path, text.as_bytes()) {
        eprintln!("liditor: failed to write config {}: {e}", path.display());
    }
}

/// Return `raw` with the top-level `lang` line set to `lang`, preserving every other line.
pub fn update_lang_line(raw: &str, lang: Language) -> String {
    set_top_level(raw, "lang", lang.tag())
}

/// Sanity-check the simple TOML subset `Config::parse` understands: only comments, `[section]`
/// headers and `key = value` lines, with no duplicate key in the same table. Returns a human-readable
/// reason on the first problem. Used to keep shipped README / default-config examples copy-pasteable.
/// 校验 TOML 子集合法性（注释、`[表头]`、`key = value` 且同表内键不重复）。用于单元测试自动验证 README 里的示例 TOML 可以原样复制使用（这也是 Windows CRLF 测试的由来）。
pub fn validate_simple_toml(raw: &str) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    let mut section = String::new();
    for (idx, raw_line) in raw.lines().enumerate() {
        let n = idx + 1;
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            let Some(inner) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
                return Err(format!("line {n}: invalid table header `{line}`"));
            };
            let inner = inner.trim();
            if inner.is_empty() {
                return Err(format!("line {n}: empty table header"));
            }
            section = inner.to_string();
            continue;
        }
        let Some((k, _)) = split_key_value(line) else {
            return Err(format!("line {n}: expected `key = value`, got `{line}`"));
        };
        let key = unquote_toml_string(k);
        if key.is_empty() {
            return Err(format!("line {n}: empty key"));
        }
        if !seen.insert((section.clone(), key.to_string())) {
            return Err(format!("line {n}: duplicate key `{key}` in section `{section}`"));
        }
    }
    Ok(())
}

/// TOML 行注释剥离小状态机：跟踪当前是否处于 `"..."` 或 `'...'` 引号内（含 `\"` 转义判断），只有引号外的 `#` 才视为注释起点。
fn strip_comment(line: &str) -> &str {
    // A `#` starts a comment unless it is inside quotes (and, in basic strings, not escaped).
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        if let Some(q) = quote {
            // 只有双引号字符串里 `\` 才是转义符；单引号 literal string 里反斜杠是纯字面量，这是 TOML 规范细节。
            if q == '"' {
                if escaped {
                    escaped = false;
                    continue;
                }
                if c == '\\' {
                    escaped = true;
                    continue;
                }
            }
            if c == q {
                quote = None;
            }
        } else {
            match c {
                '"' | '\'' => quote = Some(c),
                '#' => return &line[..i],
                _ => {}
            }
        }
    }
    line
}

/// Find the `=` separating a TOML key from its value (ignoring `=` inside quoted keys/values).
/// 找到 key 与 value 之间的第一个 `=` 分隔符；若 `=` 出现在带引号的键或值内部（如 URL 参数）则忽略。
fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        if let Some(q) = quote {
            if q == '"' {
                if escaped {
                    escaped = false;
                    continue;
                }
                if c == '\\' {
                    escaped = true;
                    continue;
                }
            }
            if c == q {
                quote = None;
            }
        } else {
            match c {
                '"' | '\'' => quote = Some(c),
                '=' => return Some((&line[..i], &line[i + 1..])),
                _ => {}
            }
        }
    }
    None
}

fn read_hex_escape(it: &mut std::iter::Peekable<std::str::Chars<'_>>, digits: usize, slash: char, tag: char) -> String {
    let mut hex = String::with_capacity(digits);
    for _ in 0..digits {
        match it.peek() {
            Some(c) if c.is_ascii_hexdigit() => {
                hex.push(*c);
                it.next();
            }
            _ => {
                let mut out = String::new();
                out.push(slash);
                out.push(tag);
                out.push_str(&hex);
                return out;
            }
        }
    }
    match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
        Some(ch) => ch.to_string(),
        None => format!("{slash}{tag}{hex}"),
    }
}

/// Decode a TOML value/key string: `"..."` with standard escapes (lenient on unknown escapes so stray
/// Windows backslashes survive), `'...'` literal strings, or bare unquoted values. Exact inverse of
/// [`quote_toml_value`].
/// 把 TOML 字符串值解码回原始 Rust 字符串（`quote_toml_value` 的精确逆运算）。
/// 三种形式：单引号 `'...'` 原样返回；双引号 `"..."` 处理 `\n`/`\t`/`\uXXXX` 等转义；裸值（无引号）原样去空白。
/// Windows 友好特例：检测到手写的盘符路径如 `"C:\new_tools"`（冒号后单反斜杠而非双反斜杠）时，保留 `\n`/`\t` 为字面路径分隔符而不转成换行符/制表符——专治手写 Windows 路径踩坑！
fn unquote_toml_string(raw: &str) -> String {
    let t = raw.trim();
    if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') {
        return t[1..t.len() - 1].to_string();
    }
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        let inner = &t[1..t.len() - 1];
        // Hand-written Windows drive path like "C:\new_tools\name": a single backslash after `X:`
        // marks path separators, so keep `\n`/`\t`/`\U` literal rather than turning `\n` into a newline.
        // Strings produced by `quote_toml_value` double their backslashes (`"C:\\..."`) and use the
        // standard TOML escape path below, keeping quote/unquote an exact inverse.
        let b = inner.as_bytes();
        // Windows 盘符路径启发式：`X:\` 且第 4 个字符不是第二个反斜杠（排除标准转义写法 `X:\\`）时进入路径保护分支。
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && b.get(3) != Some(&b'\\') {
            let mut out = String::with_capacity(inner.len());
            let mut it = inner.chars().peekable();
            while let Some(c) = it.next() {
                if c == '\\' {
                    match it.peek() {
                        Some('\\') => { it.next(); out.push('\\'); }
                        Some('"') => { it.next(); out.push('"'); }
                        _ => out.push('\\'),
                    }
                } else {
                    out.push(c);
                }
            }
            return out;
        }
        let mut out = String::with_capacity(inner.len());
        let mut it = inner.chars().peekable();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next() {
                None => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('b') => out.push('\u{08}'),
                Some('f') => out.push('\u{0C}'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('u') => out.push_str(&read_hex_escape(&mut it, 4, '\\', 'u')),
                Some('U') => out.push_str(&read_hex_escape(&mut it, 8, '\\', 'U')),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
            }
        }
        return out;
    }
    t.to_string()
}

/// Split a shell-style command line (`[lsp]` value or `LIDITOR_LSP` override) into program and args.
///
/// - Whitespace outside quotes separates arguments.
/// - Double and single quotes group spaces and are removed from the token.
/// - Inside double quotes, `\"` yields `"` and other backslashes (e.g. `C:\tools`) stay literal.
/// - Outside quotes, a backslash escapes whitespace or quotes (`/opt/my\ tool/app`), otherwise stays literal.
/// - Unterminated quotes are accepted leniently so partially typed settings still parse.
/// 把一行类 shell 命令字符串拆成参数列表（用于 `[lsp]` 配置如 `clangd --background-index` 或带空格路径 `"C:\Program Files\...\server.exe"`）。
/// 规则：空白分词；单/双引号把空格包进一个 token 且去掉外层引号；双引号内 `\"` 还原为 `"` 但其他反斜杠保留（保护 `C:\tools`）；引号外 `\ ` 转义空格；未闭合引号宽容解析。
pub fn split_command_line(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_token {
                    out.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            '\'' => {
                in_token = true;
                for c2 in chars.by_ref() {
                    if c2 == '\'' {
                        break;
                    }
                    cur.push(c2);
                }
            }
            '"' => {
                in_token = true;
                while let Some(c2) = chars.next() {
                    if c2 == '"' {
                        break;
                    }
                    if c2 == '\\' && chars.peek() == Some(&'"') {
                        chars.next();
                        cur.push('"');
                        continue;
                    }
                    cur.push(c2);
                }
            }
            '\\' => {
                in_token = true;
                match chars.peek() {
                    Some(&n) if n.is_whitespace() || n == '"' || n == '\'' => {
                        cur.push(chars.next().unwrap());
                    }
                    _ => cur.push('\\'),
                }
            }
            other => {
                in_token = true;
                cur.push(other);
            }
        }
    }
    if in_token {
        out.push(cur);
    }
    out
}

/// Canonical form of a key combo matching `key_matches` semantics (`Ctrl+Shift+S`, case/spacing aliases).
/// 把快捷键组合串规范化成小写 `+` 连接的标准形式（如 `Ctrl + Shift + Escape` → `ctrl+shift+esc`），让 `[keys]` 去重比较不受大小写和空格影响。
pub fn normalize_combo(combo: &str) -> String {
    combo
        .split('+')
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .map(|p| match p.as_str() {
            "escape" => "esc".to_string(),
            "return" => "enter".to_string(),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn parse_bool(v: &str, default: bool) -> bool {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => true,
        "false" | "off" | "no" | "0" => false,
        _ => default,
    }
}

/// Parse a decimal config value, also accepting a trailing `%` (for 0..1 ratios).
fn parse_f32(raw: &str) -> Option<f32> {
    let v = raw.trim();
    if let Some(p) = v.strip_suffix('%') {
        p.trim().parse::<f32>().ok().map(|n| n / 100.0)
    } else {
        v.parse::<f32>().ok()
    }
}

/// Save a file's text with the session base directory derived from a session path.
pub fn sibling_backups_dir(session_file: &Path) -> PathBuf {
    session_file.parent().unwrap_or(Path::new(".")).join("backups")
}

/// Return `raw` with the top-level `key = "value"` line set, preserving comments, other keys
/// and every table (`[keys]`, `[lsp]`, …). A missing key is appended at the end of the
/// top-level section (or at the end of the file when there are no tables before it).
/// 改单个顶层配置键的核心纯函数：只替换或插入顶层那一行 `key = "value"`，**原样保留其他所有行、注释、空行和 `[table]` 表格**。
/// 边界细节：TOML 规范规定所有 `key = value` 若出现在第一个 `[table]` 之后就属于那个 table 了！所以新键若不存在，必须插在第一个 `[table]` 表头**之前**（顶部顶层区），而不是无脑追加到文件末尾——这是 0.6.1 专门修复并加测试锁住的点。
pub fn set_top_level(raw: &str, key: &str, value: &str) -> String {
    let rendered = format!("{key} = {}", quote_toml_value(value));
    let mut out = String::new();
    let mut section = String::new();
    let mut found = false;
    let mut inserted = false;
    for line in raw.lines() {
        let clean = strip_comment(line).trim();
        if clean.starts_with('[') && clean.ends_with(']') && clean.len() >= 2 {
            // 遇到第一个 `[table]` 表头且顶层还没写过目标键：立即把新键插在表头之前，确保它属于顶层而不是误入 `[table]`。
            if section.is_empty() && !found && !inserted {
                out.push_str(&rendered);
                out.push('\n');
                inserted = true;
            }
            section = clean[1..clean.len() - 1].trim().to_string();
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if section.is_empty() {
            if let Some((k, _)) = split_key_value(clean) {
                let k = unquote_toml_string(k);
                if k == key {
                    // 若顶层已存在同名键但出现重复行，只保留第一处替换结果，多余的旧行直接丢弃（去重）。
                    if !found {
                        out.push_str(&rendered);
                        out.push('\n');
                        found = true;
                    }
                    continue;
                }
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    if !found && !inserted {
        out.push_str(&rendered);
        out.push('\n');
    }
    out
}

/// Persist one top-level setting to the config file (creating it when needed).
pub fn save_value(key: &str, value: &str) {
    write_config_text(&set_top_level(&config_raw(), key, value));
}

/// Return `raw` with a `[keys]` entry added or replaced: any previous override for `action` is
/// dropped and `combo = "action"` is inserted right after the `[keys]` header (creating the
/// table when absent). Other tables and comments are preserved.
/// 设置或覆盖 `[keys]` 快捷键绑定：先扫一遍 `[keys]` 区，删掉「同一动作 `action` 的旧绑定」以及「同一快捷键组合（规范化后相等）的冲突绑定」，再把新 `combo = "action"` 插到 `[keys]` 表头正下方。
/// 为什么连 combo 相同的也要删？TOML 同一表内不允许重复键；而且旧快捷键若指向别的命令会抢占新绑定。
pub fn set_key_override(raw: &str, combo: &str, action: &str) -> String {
    let mut lines: Vec<String> = raw.lines().map(str::to_string).collect();
    // Drop existing overrides for this action AND for this combo so [keys] never holds duplicate keys
    // and an older binding on the same shortcut cannot shadow the new one.
    let want_combo = normalize_combo(combo);
    let mut section = String::new();
    let mut i = 0usize;
    let mut header_idx: Option<usize> = None;
    while i < lines.len() {
        let clean = strip_comment(&lines[i]).trim().to_string();
        if clean.starts_with('[') && clean.ends_with(']') && clean.len() >= 2 {
            section = clean[1..clean.len() - 1].trim().to_string();
            if section == "keys" && header_idx.is_none() {
                header_idx = Some(i);
            }
            i += 1;
            continue;
        }
        if section == "keys" {
            if let Some((k, v)) = split_key_value(&clean) {
                let k_str = unquote_toml_string(k);
                let v_str = unquote_toml_string(v);
                if v_str == action || (!want_combo.is_empty() && normalize_combo(&k_str) == want_combo) {
                    lines.remove(i);
                    continue;
                }
            }
        }
        i += 1;
    }
    let entry = format!("{} = {}", quote_toml_value(combo), quote_toml_value(action));
    match header_idx {
        Some(h) => lines.insert(h + 1, entry),
        None => {
            lines.push("[keys]".to_string());
            lines.push(entry);
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Remove any `[keys]` override for `action`.
/// 从 `[keys]` 中删除指向指定 `action` 的所有行（恢复默认快捷键），其余内容不动。
pub fn remove_key_override(raw: &str, action: &str) -> String {
    let mut out = String::new();
    let mut section = String::new();
    for line in raw.lines() {
        let clean = strip_comment(line).trim();
        if clean.starts_with('[') && clean.ends_with(']') && clean.len() >= 2 {
            section = clean[1..clean.len() - 1].trim().to_string();
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if section == "keys" {
            if let Some((_, v)) = split_key_value(clean) {
                if unquote_toml_string(v) == action {
                    continue;
                }
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Persist (or clear, when `combo` is `None`) a `[keys]` override for a command.
pub fn save_key_override(action: &str, combo: Option<&str>) {
    let raw = config_raw();
    let next = match combo {
        Some(c) => set_key_override(&raw, c, action),
        None => remove_key_override(&raw, action),
    };
    write_config_text(&next);
}

fn lsp_key_matches(a: &str, b: &str) -> bool {
    a.trim_start_matches('.').eq_ignore_ascii_case(b.trim_start_matches('.'))
}

fn lsp_key_render(key: &str) -> String {
    let simple = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if simple { key.to_string() } else { quote_toml_value(key) }
}

/// Render `v` as a valid TOML basic string using standard escapes so that
/// `unquote_toml_string(quote_toml_value(v)) == v` holds for every string (Windows paths, quotes,
/// backslashes, newlines and control characters alike), never swapping `"` for `'` or emitting bad TOML.
/// 把任意 Rust 字符串编码成合法 TOML 双引号基本字符串：转义 `"`、`\`、换行、制表符及所有 `< 0x20` 控制字符。
/// 不变量保证（有单测覆盖）：`unquote_toml_string(quote_toml_value(v)) == v` 对任意字符串恒成立（可逆往返）。
fn quote_toml_value(v: &str) -> String {
    let mut out = String::with_capacity(v.len() + 2);
    out.push('"');
    for c in v.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Return `raw` with the `[lsp]` entry for `key` set to `command`, or removed when `command`
/// is `None`. Other entries in `[lsp]`, every other table and all comments are preserved; the
/// `[lsp]` table is appended when absent. Matching ignores a leading dot and ASCII case, just
/// like [`Config::lsp_entry`].
/// 修改或删除 `[lsp]` 表中的一条语言服务器命令（如设置 Rust 语言服务器路径，或传 `None` 删除该条）。
/// 匹配键时忽略前导 `.` 和大小写（所以 `.rs` 与 `rs` 视为同一条）；更新后插在原 `[lsp]` 表最后一行非空行之后；若文件原本没有 `[lsp]` 表则在文件末尾新建一个。
pub fn set_lsp_entry(raw: &str, key: &str, command: Option<&str>) -> String {
    let key = key.trim().trim_start_matches('.');
    if key.is_empty() {
        return raw.to_string();
    }
    let rendered = command
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(|cmd| format!("{} = {}", lsp_key_render(&key.to_ascii_lowercase()), quote_toml_value(cmd)));
    let mut lines: Vec<String> = Vec::new();
    let mut in_lsp = false;
    let mut insert_at: Option<usize> = None;
    for line in raw.lines() {
        let clean = strip_comment(line).trim();
        let trimmed = line.trim();
        if clean.starts_with('[') && clean.ends_with(']') && clean.len() >= 2 {
            in_lsp = clean[1..clean.len() - 1].trim() == "lsp";
            lines.push(line.to_string());
            if in_lsp {
                insert_at = Some(lines.len());
            }
            continue;
        }
        if in_lsp {
            if let Some((k, _)) = split_key_value(clean) {
                let k = unquote_toml_string(k);
                if lsp_key_matches(&k, key) {
                    continue;
                }
            }
            lines.push(line.to_string());
            if !trimmed.is_empty() {
                insert_at = Some(lines.len());
            }
            continue;
        }
        lines.push(line.to_string());
    }
    if let Some(entry) = rendered {
        match insert_at {
            Some(at) => lines.insert(at, entry),
            None => {
                if !lines.is_empty() && !lines.last().unwrap().trim().is_empty() {
                    lines.push(String::new());
                }
                lines.push("[lsp]".to_string());
                lines.push(entry);
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Persist one `[lsp]` entry (or remove it when `command` is `None`) to `config.toml`.
pub fn save_lsp_entry(key: &str, command: Option<&str>) {
    write_config_text(&set_lsp_entry(&config_raw(), key, command));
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
    fn validate_simple_toml_catches_duplicates_per_table() {
        assert!(validate_simple_toml("a = 1\nb = 2\n[t]\na = 3\n# a = 4\n").is_ok());
        assert!(validate_simple_toml("a = 1\na = 2\n").unwrap_err().contains("duplicate key `a`"));
        assert!(validate_simple_toml("[t]\n\"a\" = 1\na = 2\n").is_err());
        assert!(validate_simple_toml("not a setting\n").is_err());
        assert!(validate_simple_toml("[broken\n").is_err());
    }

    #[test]
    fn readme_toml_blocks_have_unique_keys_and_parse() {
        // Windows checkout uses CRLF (core.autocrlf=true), so normalize line endings before
        // scanning ```toml fences (otherwise blocks == 0 and the >= 1 assertion fails on Windows).
        let readme_norm = include_str!("../../../README.md").replace("\r\n", "\n");
        let mut blocks = 0usize;
        let mut rest = readme_norm.as_str();
        while let Some(start) = rest.find("```toml\n") {
            let after = &rest[start + "```toml\n".len()..];
            let end = after.find("```").expect("closing fence for ```toml block");
            let block = &after[..end];
            validate_simple_toml(block).unwrap_or_else(|e| panic!("README ```toml block invalid: {e}\n{block}"));
            let cfg = Config::parse(block);
            if block.contains("git_blame") {
                assert!(cfg.git_blame, "documented git_blame = true should parse as true");
            }
            blocks += 1;
            rest = &after[end + 3..];
        }
        assert!(blocks >= 1, "README should contain at least one ```toml example");
    }

    #[test]
    fn parses_keys_tables_and_aliases() {
        let raw = r#"
# comment
theme = "sepia" # old warm theme
custom_theme = "aurora"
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
insert_final_newline = true
format_on_save = true
tree_sort = "modified"
tree_details = true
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
        assert_eq!(c.custom_theme.as_deref(), Some("aurora"));
        assert_eq!(c.lang, Language::En);
        assert_eq!(c.font, 3);
        assert_eq!(c.zoom, 2.0);
        assert!(c.wrap && c.vim && !c.vim_system_clipboard && c.trim_on_save && c.show_whitespace);
        assert!(c.insert_final_newline);
        assert!(c.format_on_save);
        assert_eq!(c.tree_sort, TreeSort::Modified);
        assert!(c.tree_details);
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
    fn color_mode_keys_and_legacy_theme() {
        let legacy = Config::parse("theme = \"gruvbox\"\n");
        assert_eq!(legacy.theme, ThemeChoice::Gruvbox);
        assert_eq!(legacy.color_mode, ColorMode::Dark);
        assert_eq!(legacy.theme_dark, ThemeChoice::Gruvbox);
        assert_eq!(legacy.theme_light, ThemeChoice::Day);
        let auto = Config::parse("theme = \"night\"\ncolor_mode = \"auto\"\ntheme_light = \"latte\"\ntheme_dark = \"tokyo\"\n");
        assert_eq!(auto.color_mode, ColorMode::Auto);
        assert_eq!(auto.theme_light, ThemeChoice::Latte);
        assert_eq!(auto.theme_dark, ThemeChoice::Tokyo);
        let light = Config::parse("color_mode = \"light\"\ntheme_light = \"solarized\"\n");
        assert_eq!(light.color_mode, ColorMode::Light);
        assert_eq!(light.theme_light, ThemeChoice::Solarized);
        assert_eq!(light.theme_dark, ThemeChoice::Night);
        let empty = Config::parse("# defaults\n");
        assert_eq!(empty.color_mode, ColorMode::Auto);
        assert_eq!(empty.theme_light, ThemeChoice::Day);
        assert_eq!(empty.theme_dark, ThemeChoice::Night);
        for m in ColorMode::ALL {
            assert_eq!(ColorMode::parse(m.name()), m);
        }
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
    fn top_level_updates_preserve_other_lines() {
        let raw = "theme = \"night\"\n# keep me\n[keys]\n\"Ctrl+X\" = \"save\"\n\n[lsp]\nc = \"clangd\"\n";
        let out = set_top_level(raw, "theme", "day");
        assert!(out.contains("theme = \"day\"\n# keep me\n"));
        assert!(out.contains("[keys]\n\"Ctrl+X\" = \"save\""));
        let added = set_top_level(raw, "auto_save", "onFocusChange");
        // Inserted before the first table so it stays top-level.
        assert!(added.find("auto_save = \"onFocusChange\"").unwrap() < added.find("[keys]").unwrap());
        // Parsing the result gives the new values back.
        let cfg = Config::parse(&added);
        assert_eq!(cfg.auto_save, AutoSaveMode::OnFocusChange);
        assert_eq!(cfg.theme, ThemeChoice::Night);
    }

    #[test]
    fn key_overrides_upsert_and_remove() {
        let raw = "lang = \"zh\"\n\n[lsp]\nrust = \"rust-analyzer\"\n";
        let a = set_key_override(raw, "Ctrl+Alt+S", "save as");
        assert!(a.contains("[keys]\n\"Ctrl+Alt+S\" = \"save as\"\n"));
        let b = set_key_override(&a, "Ctrl+Alt+W", "save as");
        assert!(!b.contains("Ctrl+Alt+S"));
        assert!(b.contains("\"Ctrl+Alt+W\" = \"save as\""));
        assert!(b.contains("rust = \"rust-analyzer\""));
        let cfg = Config::parse(&b);
        assert_eq!(cfg.keys, vec![("Ctrl+Alt+W".to_string(), "save as".to_string())]);
        let c = remove_key_override(&b, "save as");
        assert!(!c.contains("save as"));
        assert!(c.contains("rust = \"rust-analyzer\""));
    }

    #[test]
    fn lsp_table_entries_upsert_and_remove_preserving_rest() {
        let raw = "lang = \"zh\"\n# keep me\n\n[keys]\n\"Ctrl+X\" = \"save\"\n\n[lsp]\n# comment in lsp\npython = \"pyright-langserver --stdio\"\n";
        let a = set_lsp_entry(raw, "rust", Some("rust-analyzer"));
        assert!(a.contains("lang = \"zh\"\n# keep me\n"));
        assert!(a.contains("[keys]\n\"Ctrl+X\" = \"save\""));
        assert!(a.contains("# comment in lsp"));
        assert!(a.contains("rust = \"rust-analyzer\""));
        let cfg = Config::parse(&a);
        assert_eq!(cfg.lsp_entry("rust", "rs", &["rs"]), Some(Some(("rust-analyzer".into(), vec![]))));
        assert_eq!(cfg.lsp_entry("python", "py", &["py"]), Some(Some(("pyright-langserver".into(), vec!["--stdio".into()]))));
        // Replace an existing key (even with a leading dot / different case) in place.
        let b = set_lsp_entry(&a, ".Python", Some("pylsp"));
        assert!(!b.contains("pyright-langserver"));
        assert_eq!(b.matches("pylsp").count(), 1);
        assert!(b.contains("python = \"pylsp\""));
        // Disable with off, then remove.
        let c = set_lsp_entry(&b, "rust", Some("off"));
        assert_eq!(Config::parse(&c).lsp_entry("rust", "rs", &["rs"]), Some(None));
        let d = set_lsp_entry(&c, "rust", None);
        assert!(!d.contains("rust ="));
        assert!(d.contains("python = \"pylsp\""));
        // Appending to a file without a [lsp] table creates it.
        let e = set_lsp_entry("lang = \"en\"\n", "go", Some("gopls"));
        assert!(e.contains("[lsp]\ngo = \"gopls\"\n"));
        assert_eq!(Config::parse(&e).lsp_entry("go", "go", &["go"]), Some(Some(("gopls".into(), vec![]))));
        // Commands with backslashes / quotes survive a parse round-trip.
        let win = set_lsp_entry("", "c", Some(r"clangd --query-driver=C:\tools\clang\bin\*"));
        let parsed = Config::parse(&win);
        match parsed.lsp_entry("c", "c", &["c"]) {
            Some(Some((prog, args))) => {
                assert_eq!(prog, "clangd");
                assert_eq!(args, vec![r"--query-driver=C:\tools\clang\bin\*".to_string()]);
            }
            other => panic!("unexpected entry: {other:?}"),
        }
    }

    #[test]
    fn git_program_parses_and_clears() {
        assert_eq!(Config::parse("git_program = \"/usr/bin/git\"\n").git_program.as_deref(), Some("/usr/bin/git"));
        assert_eq!(Config::parse("git_program = \"auto\"\n").git_program, None);
        assert_eq!(Config::parse("git_program = \"\"\n").git_program, None);
        assert_eq!(Config::default().git_program, None);
    }

    #[test]
    fn string_values_may_contain_hashes() {
        let c = Config::parse("font = \"system\" # trailing\ntheme = \"mirage\"\n");
        assert_eq!(c.theme, ThemeChoice::Mirage);
        assert_eq!(c.font, 0);
    }

    #[test]
    fn glass_tuning_and_background_parse_and_clamp() {
        let d = Config::default();
        assert_eq!(d.glass_blur, GLASS_BLUR_DEFAULT);
        assert_eq!(d.background, BackgroundStyle::Aurora);
        assert_eq!(d.glass_tint, GLASS_TINT_DEFAULT);
        let c = Config::parse("glass_blur = 40\nglass_tint = 70%\nglass_highlight = 0.9\nglass_ambient = 1.3\nbackground = \"ocean\"\nbackground_dim = 0.4\nbackground_image = 'C:\\pics\\bg.png'\n");
        assert_eq!(c.glass_blur, 40.0);
        assert!((c.glass_tint - 0.70).abs() < 1e-6);
        assert_eq!(c.glass_highlight, 0.9);
        assert_eq!(c.glass_ambient, 1.3);
        assert_eq!(c.background, BackgroundStyle::Ocean);
        assert_eq!(c.background_dim, 0.4);
        assert_eq!(c.background_image.as_deref(), Some("C:\\pics\\bg.png"));
        let clamped = Config::parse("glass_blur = 999\nglass_tint = 0.01\nbackground_dim = 5\nglass_ambient = -2\nbackground = \"image\"\nbackground_image = default\n");
        assert_eq!(clamped.glass_blur, GLASS_BLUR_RANGE.1);
        assert_eq!(clamped.glass_tint, GLASS_TINT_RANGE.0);
        assert_eq!(clamped.background_dim, BACKGROUND_DIM_RANGE.1);
        assert_eq!(clamped.glass_ambient, GLASS_AMBIENT_RANGE.0);
        assert_eq!(clamped.background, BackgroundStyle::Image);
        assert_eq!(clamped.background_image, None);
        assert_eq!(BackgroundStyle::parse("solid"), BackgroundStyle::Solid);
        assert_eq!(BackgroundStyle::parse("wallpaper"), BackgroundStyle::Image);
        let side = Config::parse("sidebar_opacity = 70%\n");
        assert!((side.sidebar_opacity - 0.70).abs() < 1e-6);
        assert_eq!(Config::parse("sidebar_opacity = 2\n").sidebar_opacity, SIDEBAR_OPACITY_RANGE.1);
        assert_eq!(Config::parse("sidebar_opacity = 0.1\n").sidebar_opacity, SIDEBAR_OPACITY_RANGE.0);
        assert_eq!(d.sidebar_opacity, SIDEBAR_OPACITY_DEFAULT);
    }

    #[test]
    fn style_and_markdown_mode_round_trip() {
        let cfg = Config::parse("style = \"classic\"\nmarkdown_mode = \"live\"\ngit_blame = false\nlsp_enabled = false\n");
        assert_eq!(cfg.style, StyleChoice::Classic);
        assert_eq!(cfg.markdown_mode, MarkdownMode::Live);
        assert!(!cfg.git_blame);
        assert!(cfg.git_gutter_marks);
        assert!(!cfg.lsp_enabled);
        assert!(cfg.glass_effects);
        assert!(cfg.vsync);
        assert!(cfg.window_backdrop);
        let cfg2 = Config::parse("glass_effects = false\naccent = \"#BF5AF2\"\nfile_icons = false\nvsync = false\nwindow_backdrop = false\n");
        assert!(!cfg2.glass_effects);
        assert!(!cfg2.vsync);
        assert!(!cfg2.window_backdrop);
        assert_eq!(cfg2.accent.as_deref(), Some("#BF5AF2"));
        assert!(!cfg2.file_icons);
        assert_eq!(Config::parse("accent = default\n").accent, None);
        assert_eq!(Config::parse("minimap_mode = \"bars\"\n").minimap_mode, MinimapMode::Bars);
        assert_eq!(Config::parse("minimap_mode = \"code\"\n").minimap_mode, MinimapMode::Code);
        assert_eq!(Config::parse("minimap_mode = \"bogus\"\n").minimap_mode, MinimapMode::Code);
        assert_eq!(Config::default().minimap_mode, MinimapMode::Code);
        assert_eq!(MinimapMode::Bars.name(), "bars");
        assert_eq!(MinimapMode::parse("shape"), MinimapMode::Code);
        assert_eq!(Config::parse("font_smoothing = \"rgb\"\n").font_smoothing.as_deref(), Some("rgb"));
        assert_eq!(Config::parse("font_smoothing = auto\n").font_smoothing, None);
        assert_eq!(Config::parse("ui_density = \"large\"\n").ui_density, UiDensity::Large);
        assert_eq!(Config::default().ui_density, UiDensity::Auto);
        let cfgf = Config::parse("font_primary = \"JetBrains Mono, Fira Code\"\nfont_fallback = \"Noto Sans CJK SC\"\n");
        assert_eq!(cfgf.font_primary.as_deref(), Some("JetBrains Mono, Fira Code"));
        assert_eq!(cfgf.font_fallback.as_deref(), Some("Noto Sans CJK SC"));
        assert_eq!(Config::parse("font_primary = \"\"\n").font_primary, None);
        assert_eq!(StyleChoice::parse("square"), StyleChoice::Classic);
        assert_eq!(StyleChoice::parse("whatever"), StyleChoice::Modern);
        assert_eq!(MarkdownMode::parse("preview"), MarkdownMode::Preview);
        assert_eq!(MarkdownMode::parse("split"), MarkdownMode::Split);
        assert_eq!(MarkdownMode::parse("live"), MarkdownMode::Live);
        assert_eq!(MarkdownMode::parse(""), MarkdownMode::Source);
        assert_eq!(Config::default().style, StyleChoice::Modern);
        let out = set_top_level("lang = \"zh\"\n", "style", "classic");
        assert_eq!(Config::parse(&out).style, StyleChoice::Classic);
    }

    #[test]
    fn portable_data_dir_paths_and_overrides() {
        let home = "/home/tester";
        let data = Path::new("/opt/liditor/data");
        assert_eq!(config_path_for(None, None, home), PathBuf::from("/home/tester/.config/liditor/config.toml"));
        assert_eq!(config_path_for(Some(data), None, home), PathBuf::from("/opt/liditor/data/config.toml"));
        assert_eq!(
            config_path_for(Some(data), Some(PathBuf::from("/tmp/c.toml")), home),
            PathBuf::from("/tmp/c.toml")
        );
        assert_eq!(state_file_for(None, None, home), PathBuf::from("/home/tester/.local/state/liditor/session.json"));
        assert_eq!(state_file_for(Some(data), None, home), PathBuf::from("/opt/liditor/data/state/session.json"));
        assert_eq!(
            state_file_for(Some(data), Some(PathBuf::from("/tmp/s.json")), home),
            PathBuf::from("/tmp/s.json")
        );
        let root = std::env::temp_dir().join(format!("liditor-portable-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let exe = root.join("liditor.exe");
        assert_eq!(data_dir_beside(&exe), None);
        std::fs::create_dir_all(root.join("data")).unwrap();
        assert_eq!(data_dir_beside(&exe), Some(root.join("data")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn toml_string_round_trip_preserves_paths_quotes_and_controls() {
        let samples = [
            "",
            "plain",
            r"C:\Program Files\git\bin\git.exe",
            r#"C:\tools\"quoted" #1\a"#,
            r#"mix 'single' and "double" with \ backslash #hash"#,
            "line1\nline2\ttab\r\nend\u{8}\u{c}",
            "unicode 喵 😀 中文",
            "\u{01}\u{1f}\u{7f}",
            "'already single quoted'",
            "\"already double quoted\"",
        ];
        for v in samples {
            let q = quote_toml_value(v);
            assert_eq!(unquote_toml_string(&q), v, "quote/unquote failed for {v:?}: {q}");
            assert_eq!(validate_simple_toml(&format!("git_program = {q}\n")), Ok(()));
        }
        // `git_program` trims surrounding whitespace after unquoting and treats empty as auto (None),
        // so full-field round-trips hold for values that do not start or end with whitespace.
        for v in samples.into_iter().filter(|v| {
            !v.is_empty() && !v.chars().next().unwrap().is_whitespace() && !v.chars().last().unwrap().is_whitespace()
        }) {
            let q = quote_toml_value(v);
            let line = format!("git_program = {q} # trailing # comment\n");
            assert_eq!(Config::parse(&line).git_program.as_deref(), Some(v), "parse failed for {v:?}");
            let updated = set_top_level("lang = \"zh\"\n", "git_program", v);
            assert_eq!(Config::parse(&updated).git_program.as_deref(), Some(v), "set_top_level failed for {v:?}");
            assert_eq!(validate_simple_toml(&updated), Ok(()));
        }
        assert_eq!(Config::parse(&format!("git_program = {} # c\n", quote_toml_value("  /usr/bin/git  "))).git_program.as_deref(), Some("/usr/bin/git"));
        assert_eq!(unquote_toml_string(r"'C:\Users\name #1'"), r"C:\Users\name #1");
        assert_eq!(unquote_toml_string(r#""C:\Users\name""#), r"C:\Users\name");
        assert_eq!(unquote_toml_string(r#""C:\\Program Files\\app""#), r"C:\Program Files\app");
    }

    #[test]
    fn comments_equals_and_headers_respect_quotes() {
        let p = r"C:\#dir\bin\git.exe";
        let q = quote_toml_value(p);
        assert_eq!(strip_comment(&format!("x = {q} # outside")).trim(), format!("x = {q}"));
        let raw = r##"[lsp] # servers
python = "pyright-langserver --stdio" # keep me

[keys] # bindings
"ctrl+#" = "app.comment"
"ctrl+=" = "view.zoomIn"
"= # =" = "hash # action"
"##;
        let cfg = Config::parse(raw);
        assert_eq!(cfg.keys.len(), 3, "keys: {:?}", cfg.keys);
        assert!(cfg.keys.contains(&("ctrl+#".to_string(), "app.comment".to_string())));
        assert!(cfg.keys.contains(&("ctrl+=".to_string(), "view.zoomIn".to_string())));
        assert!(cfg.keys.contains(&("= # =".to_string(), "hash # action".to_string())));
        assert_eq!(validate_simple_toml(raw), Ok(()));

        let r2 = set_key_override(raw, "ctrl+#", "app.save");
        let c2 = Config::parse(&r2);
        assert_eq!(c2.keys.len(), 3);
        assert!(c2.keys.contains(&("ctrl+#".to_string(), "app.save".to_string())));
        assert_eq!(validate_simple_toml(&r2), Ok(()));

        let r3 = remove_key_override(&r2, "hash # action");
        assert_eq!(Config::parse(&r3).keys.len(), 2);
        assert!(r3.contains("[lsp] # servers") && r3.contains("# keep me"));

        let cmd = r#""/opt/My Tools/clangd" --compile-commands-dir="C:\my build""#;
        let l2 = set_lsp_entry(raw, "rust", Some(cmd));
        assert!(l2.contains("[lsp] # servers") && l2.contains("# keep me"));
        assert_eq!(validate_simple_toml(&l2), Ok(()));
        let lc = Config::parse(&l2);
        assert_eq!(
            lc.lsp_entry("rust", "rs", &["rs"]),
            Some(Some(("/opt/My Tools/clangd".to_string(), vec!["--compile-commands-dir=C:\\my build".to_string()])))
        );
        assert_eq!(
            lc.lsp_entry("python", "py", &["py"]),
            Some(Some(("pyright-langserver".to_string(), vec!["--stdio".to_string()])))
        );
    }

    #[test]
    fn split_command_line_handles_paths_quotes_and_escapes() {
        assert_eq!(
            split_command_line(r#""C:\Program Files\LLVM\bin\clangd.exe" --compile-commands-dir="C:\my build" --stdio"#),
            vec![
                r"C:\Program Files\LLVM\bin\clangd.exe".to_string(),
                r"--compile-commands-dir=C:\my build".to_string(),
                "--stdio".to_string()
            ]
        );
        assert_eq!(
            split_command_line(r#"python3 "/opt/a b/srv.py" --tag='hello world' --define=#1"#),
            vec!["python3", "/opt/a b/srv.py", "--tag=hello world", "--define=#1"]
        );
        assert_eq!(
            split_command_line(r#"/opt/my\ tool/bin/srv --name="a \"b\"" "#),
            vec!["/opt/my tool/bin/srv", r#"--name=a "b""#]
        );
        assert_eq!(
            split_command_line(r"clangd --query-driver=C:\tools\clang\bin\*"),
            vec!["clangd", r"--query-driver=C:\tools\clang\bin\*"]
        );
        assert_eq!(split_command_line(r#""""#), vec![""]);
        assert_eq!(split_command_line("   "), Vec::<String>::new());
        assert_eq!(split_command_line(r#""unterminated token"#), vec!["unterminated token"]);
    }

    #[test]
    fn key_overrides_clear_combo_and_action_conflicts_and_dedup_parse() {
        let raw = "[keys]\n\"Ctrl+S\" = \"save\"\n\"Ctrl+B\" = \"sidebar\"\n";
        let out = set_key_override(raw, "ctrl + s", "sidebar");
        let cfg = Config::parse(&out);
        assert_eq!(cfg.keys, vec![("ctrl + s".to_string(), "sidebar".to_string())]);
        assert_eq!(validate_simple_toml(&out), Ok(()));

        let dup = "[keys]\n\"Ctrl+P\" = \"one\"\n\"ctrl+p\" = \"two\"\n";
        assert_eq!(Config::parse(dup).keys, vec![("ctrl+p".to_string(), "two".to_string())]);
    }

    #[test]
    fn update_lang_line_stays_top_level_before_tables() {
        let raw = "[lsp]\npython = \"pyright\"\n";
        let out = update_lang_line(raw, Language::En);
        assert!(out.starts_with("lang = \"en\"\n[lsp]"), "{out}");
        let cfg = Config::parse(&out);
        assert_eq!(cfg.lang, Language::En);
        assert_eq!(cfg.lsp.len(), 1);
        assert_eq!(validate_simple_toml(&out), Ok(()));
        let dup = update_lang_line("lang = \"zh\"\nlang = \"en\"\n", Language::Zh);
        assert_eq!(dup.matches("lang =").count(), 1);
    }

    #[test]
    fn config_helpers_compose_and_round_trip_atomically_on_disk() {
        let dir = std::env::temp_dir().join(format!("liditor-cfg-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg_file = dir.join("nested").join("config.toml");

        // Chain the exact pure transformers used by save_value / save_key_override / save_lsp_entry / save_lang.
        let mut raw = String::from("# user header comment\n[lsp]\npython = \"pyright-langserver --stdio\"\n");
        raw = set_top_level(&raw, "theme", "day");
        raw = set_key_override(&raw, "Ctrl+S", "save");
        let cmd = r#""C:\Program Files\clangd\bin\clangd.exe" --compile-commands-dir="C:\my build" --query-driver=C:\sdk\g++"#;
        raw = set_lsp_entry(&raw, "rust", Some(cmd));
        raw = update_lang_line(&raw, Language::En);

        assert_eq!(validate_simple_toml(&raw), Ok(()), "composed config must stay valid TOML subset: {raw}");
        let lang_pos = raw.find("lang = \"en\"").expect("lang line present");
        let lsp_pos = raw.find("[lsp]").expect("[lsp] section present");
        assert!(lang_pos < lsp_pos, "top-level lang goes before [lsp]: {raw}");
        assert!(raw.contains("# user header comment") && raw.contains("python = \"pyright-langserver --stdio\""));

        // Write atomically to a nested path whose parent does not exist yet, then reload from disk.
        crate::encoding::write_bytes_atomic(&cfg_file, raw.as_bytes()).unwrap();
        let reloaded_raw = std::fs::read_to_string(&cfg_file).unwrap();
        assert_eq!(reloaded_raw, raw);
        let loaded = Config::parse(&reloaded_raw);
        assert_eq!(loaded.lang, Language::En);
        assert_eq!(loaded.theme, ThemeChoice::Day);
        assert!(loaded.keys.contains(&("Ctrl+S".to_string(), "save".to_string())));
        assert_eq!(
            loaded.lsp_entry("rust", "rs", &["rs"]),
            Some(Some((
                r"C:\Program Files\clangd\bin\clangd.exe".to_string(),
                vec!["--compile-commands-dir=C:\\my build".to_string(), r"--query-driver=C:\sdk\g++".to_string()]
            )))
        );

        let entries: Vec<_> = std::fs::read_dir(cfg_file.parent().unwrap()).unwrap().collect();
        assert_eq!(entries.len(), 1, "no leftover temp files: {entries:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
