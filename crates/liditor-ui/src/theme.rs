//! The four Liditor themes: semantic colours, Rune component kit and syntax palette.
//!
//! Colour values follow the Liditor v0.3 theme spec (VS Code Dark+/Light+ structure with
//! Zed One Dark / Ayu Mirage / Gruvbox accents). One [`Palette`] feeds both our own rows
//! and the `Kit` / `SyntaxTheme` handed to Rune components, so chrome and code never drift apart.
//!
//! 中文模块导读（主题色板与界面材质定义：内置多套现成配色、用户自定义强调色/自定义主题文件叠加、Classic 与 Modern 两种材质风格、界面密度缩放系数）：
//! - `Palette` 是全应用统一的颜色字典：界面底色 `bg`、卡片面 `surface`、文字 `text`/`muted`、强调色 `accent`、诊断色 `error`/`warning`/`info`/`success`，以及 9 个代码语法高亮色（`keyword`/`string`/`number`/`comment`/`function`/`type_` 等）。视图层改主题时完全不用改结构，换一套 `Palette` 全部界面和代码高亮自动换色。
//! - 颜色运算注意大量使用了 `oklcha`（OKLCH 感知均匀色彩空间）与 `.alpha(...)`：OKLCH 调透明度或亮度时人眼观感更自然均匀，不会像 RGB 线性混合那样发灰偏色。

use liditor_core::config::{ColorMode, Language, MarkdownMode, StyleChoice, ThemeChoice, UiDensity};
use liditor_core::theme_file::CustomTheme;
use rune::color::hex;
use rune::{Color, oklcha, tok};
use rune_kit::syntax::{Syntax, SyntaxTheme};
use rune_kit::{Kit, PaletteSeed, PaletteFocus};

use crate::i18n::tr;

fn c(hex_code: &str) -> Color {
    hex(hex_code).unwrap_or(Color::WHITE)
}

/// Semantic colour set for one theme.
#[derive(Clone, Copy, Debug)]
/// 一套完整主题的全部颜色令牌（Tokens）：分三组——① 界面框架色（背景、表面、标签栏、边框、文字、强调色、选区、当前行高亮）；② 语义状态色（错误/警告/信息/成功）；③ 语法高亮色（关键字、控制流、字符串、数字、注释、函数、类型、变量、常量）。
pub struct Palette {
    pub dark: bool,
    pub bg: Color,
    pub surface: Color,
    pub raised: Color,
    pub tab_bar: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub selection: Color,
    pub line_highlight: Color,
    pub error: Color,
    pub warning: Color,
    pub info: Color,
    pub success: Color,
    // Syntax roles
    pub keyword: Color,
    pub control: Color,
    pub string: Color,
    pub number: Color,
    pub comment: Color,
    pub function: Color,
    pub type_: Color,
    pub variable: Color,
    pub constant: Color,
}

impl Palette {
    /// Accent at low opacity, for selection washes and active row backgrounds.
    pub fn accent_soft(&self, alpha: f32) -> Color {
        self.accent.alpha(alpha)
    }
}

/// Shape, elevation and translucency tokens for the two visual styles.
#[derive(Clone, Copy, Debug, PartialEq)]
/// 界面「材质风格」描述：Classic 经典风圆角较小（4px）且无背景模糊（`glass: false`），Modern 现代风圆角更大更圆润（14px）且默认支持背景模糊毛玻璃（`glass: true`）。
pub struct Surface {
    pub modern: bool,
    /// Large container radius (panels, overlays, menus).
    pub radius: f32,
    /// Medium control radius (buttons, inputs, tabs).
    pub radius_sm: f32,
    /// Small chip / badge radius.
    pub radius_xs: f32,
    pub glass: bool,
    pub blur: f32,
    pub shadow: bool,
}

pub fn surface(style: StyleChoice) -> Surface {
    match style {
        StyleChoice::Classic => Surface { modern: false, radius: 4.0, radius_sm: 3.0, radius_xs: 2.0, glass: false, blur: 0.0, shadow: false },
        StyleChoice::Modern => Surface { modern: true, radius: 14.0, radius_sm: 9.0, radius_xs: 6.0, glass: true, blur: 22.0, shadow: true },
    }
}

/// Fill for a translucent glass surface in the modern style, opaque in classic.
pub fn panel_fill(_p: &Palette, style: StyleChoice, base: Color, alpha: f32) -> Color {
    if style == StyleChoice::Modern { base.alpha(alpha) } else { base }
}

/// Modal/overlay scrim: darker in dark themes, light and airy in light themes.
/// 模态背景压暗遮罩色：深色主题用 48% 黑色，浅色主题用 22% 黑色——深色下重一点更能突出弹窗，浅色下轻一点避免发闷。`scrim_soft` 是更柔和的半透明遮罩（用于输入型弹窗）。
pub fn scrim(p: &Palette) -> Color {
    oklcha(0.0, 0.0, 0.0, if p.dark { 0.48 } else { 0.22 })
}

/// Lighter scrim for floating popups that should keep the editor visible behind the glass card.
pub fn scrim_soft(p: &Palette) -> Color {
    oklcha(0.0, 0.0, 0.0, if p.dark { 0.30 } else { 0.13 })
}

/// Drop shadow colour for cards, menus and floating panels.
pub fn shadow(p: &Palette) -> Color {
    oklcha(0.0, 0.0, 0.0, if p.dark { 0.42 } else { 0.16 })
}

pub fn palette(choice: ThemeChoice) -> Palette {
    match choice {
        ThemeChoice::Night => Palette {
            dark: true,
            bg: c("#1E1E1E"),
            surface: c("#252526"),
            raised: c("#2D2D30"),
            tab_bar: c("#252526"),
            border: c("#3E3E42"),
            text: c("#D4D4D4"),
            muted: c("#9D9D9D"),
            accent: c("#0A84FF"),
            selection: c("#264F78"),
            line_highlight: c("#2A2D2E"),
            error: c("#F44747"),
            warning: c("#CCA700"),
            info: c("#4FC1FF"),
            success: c("#89D185"),
            keyword: c("#569CD6"),
            control: c("#C586C0"),
            string: c("#CE9178"),
            number: c("#B5CEA8"),
            comment: c("#6A9955"),
            function: c("#DCDCAA"),
            type_: c("#4EC9B0"),
            variable: c("#9CDCFE"),
            constant: c("#4FC1FF"),
        },
        ThemeChoice::Day => Palette {
            dark: false,
            bg: c("#FFFFFF"),
            surface: c("#F3F3F3"),
            raised: c("#E8E8E8"),
            tab_bar: c("#F3F3F3"),
            border: c("#D4D4D4"),
            text: c("#1F1F1F"),
            muted: c("#6A6A6A"),
            accent: c("#005FB8"),
            selection: c("#ADD6FF"),
            line_highlight: c("#F5F5F5"),
            error: c("#E51400"),
            warning: c("#BF8803"),
            info: c("#1A85FF"),
            success: c("#388A34"),
            keyword: c("#0000FF"),
            control: c("#AF00DB"),
            string: c("#A31515"),
            number: c("#098658"),
            comment: c("#008000"),
            function: c("#795E26"),
            type_: c("#267F99"),
            variable: c("#001080"),
            constant: c("#0070C1"),
        },
        ThemeChoice::Mirage => Palette {
            dark: true,
            bg: c("#242835"),
            surface: c("#1F2430"),
            raised: c("#464A52"),
            tab_bar: c("#353944"),
            border: c("#53565D"),
            text: c("#CCCAC2"),
            muted: c("#9A9A98"),
            accent: c("#72CFFE"),
            selection: c("#72CFFE").alpha(0.22),
            line_highlight: c("#2B3040"),
            error: c("#F18779"),
            warning: c("#FECF72"),
            info: c("#72CFFE"),
            success: c("#D5FE80"),
            keyword: c("#FFAD65"),
            control: c("#FFAD65"),
            string: c("#D4FE7F"),
            number: c("#DFBFFF"),
            comment: c("#5C6773"),
            function: c("#FFD173"),
            type_: c("#73CFFF"),
            variable: c("#CCCAC2"),
            constant: c("#DFBFFF"),
        },
        ThemeChoice::Gruvbox => Palette {
            dark: true,
            bg: c("#282828"),
            surface: c("#32302F"),
            raised: c("#4C4642"),
            tab_bar: c("#3A3735"),
            border: c("#5B534D"),
            text: c("#EBDBB2"),
            muted: c("#C5B597"),
            accent: c("#83A598"),
            selection: c("#83A598").alpha(0.24),
            line_highlight: c("#32302F"),
            error: c("#FB4A35"),
            warning: c("#F9BD2F"),
            info: c("#83A598"),
            success: c("#B7BB26"),
            keyword: c("#FB4833"),
            control: c("#FB4833"),
            string: c("#B8BB25"),
            number: c("#D3869B"),
            comment: c("#A89984"),
            function: c("#B8BB25"),
            type_: c("#FABD2E"),
            variable: c("#83A598"),
            constant: c("#FABD2E"),
        },
        ThemeChoice::Nord => Palette {
            dark: true,
            bg: c("#2E3440"),
            surface: c("#3B4252"),
            raised: c("#434C5E"),
            tab_bar: c("#3B4252"),
            border: c("#4C566A"),
            text: c("#ECEFF4"),
            muted: c("#A6B1C2"),
            accent: c("#88C0D0"),
            selection: c("#88C0D0").alpha(0.24),
            line_highlight: c("#3B4252"),
            error: c("#BF616A"),
            warning: c("#EBCB8B"),
            info: c("#81A1C1"),
            success: c("#A3BE8C"),
            keyword: c("#81A1C1"),
            control: c("#B48EAD"),
            string: c("#A3BE8C"),
            number: c("#B48EAD"),
            comment: c("#7B88A1"),
            function: c("#88C0D0"),
            type_: c("#8FBCBB"),
            variable: c("#D8DEE9"),
            constant: c("#81A1C1"),
        },
        ThemeChoice::Tokyo => Palette {
            dark: true,
            bg: c("#1A1B26"),
            surface: c("#24283B"),
            raised: c("#2F3549"),
            tab_bar: c("#1F2335"),
            border: c("#3B4261"),
            text: c("#C0CAF5"),
            muted: c("#9AA5CE"),
            accent: c("#7AA2F7"),
            selection: c("#7AA2F7").alpha(0.24),
            line_highlight: c("#292E42"),
            error: c("#F7768E"),
            warning: c("#E0AF68"),
            info: c("#7DCFFF"),
            success: c("#9ECE6A"),
            keyword: c("#BB9AF7"),
            control: c("#BB9AF7"),
            string: c("#9ECE6A"),
            number: c("#FF9E64"),
            comment: c("#565F89"),
            function: c("#7AA2F7"),
            type_: c("#2AC3DE"),
            variable: c("#C0CAF5"),
            constant: c("#FF9E64"),
        },
        ThemeChoice::Mocha => Palette {
            dark: true,
            bg: c("#1E1E2E"),
            surface: c("#181825"),
            raised: c("#313244"),
            tab_bar: c("#181825"),
            border: c("#45475A"),
            text: c("#CDD6F4"),
            muted: c("#A6ADC8"),
            accent: c("#89B4FA"),
            selection: c("#89B4FA").alpha(0.24),
            line_highlight: c("#313244"),
            error: c("#F38BA8"),
            warning: c("#F9E2AF"),
            info: c("#89DCEB"),
            success: c("#A6E3A1"),
            keyword: c("#CBA6F7"),
            control: c("#F5C2E7"),
            string: c("#A6E3A1"),
            number: c("#FAB387"),
            comment: c("#6C7086"),
            function: c("#89B4FA"),
            type_: c("#F9E2AF"),
            variable: c("#CDD6F4"),
            constant: c("#FAB387"),
        },
        ThemeChoice::Latte => Palette {
            dark: false,
            bg: c("#EFF1F5"),
            surface: c("#E6E9EF"),
            raised: c("#DCE0E8"),
            tab_bar: c("#E6E9EF"),
            border: c("#BCC0CC"),
            text: c("#4C4F69"),
            muted: c("#6C6F85"),
            accent: c("#1E66F5"),
            selection: c("#1E66F5").alpha(0.20),
            line_highlight: c("#E6E9EF"),
            error: c("#D20F39"),
            warning: c("#DF8E1D"),
            info: c("#209FB5"),
            success: c("#40A02B"),
            keyword: c("#8839EF"),
            control: c("#EA76CB"),
            string: c("#40A02B"),
            number: c("#FE640B"),
            comment: c("#6C6F85"),
            function: c("#1E66F5"),
            type_: c("#DF8E1D"),
            variable: c("#4C4F69"),
            constant: c("#FE640B"),
        },
        ThemeChoice::Solarized => Palette {
            dark: false,
            bg: c("#FDF6E3"),
            surface: c("#EEE8D5"),
            raised: c("#DDD6C1"),
            tab_bar: c("#EEE8D5"),
            border: c("#D3CBB7"),
            text: c("#586E75"),
            muted: c("#657B83"),
            accent: c("#268BD2"),
            selection: c("#268BD2").alpha(0.22),
            line_highlight: c("#EEE8D5"),
            error: c("#DC322F"),
            warning: c("#B58900"),
            info: c("#2AA198"),
            success: c("#859900"),
            keyword: c("#859900"),
            control: c("#6C71C4"),
            string: c("#2AA198"),
            number: c("#D33682"),
            comment: c("#93A1A1"),
            function: c("#268BD2"),
            type_: c("#B58900"),
            variable: c("#268BD2"),
            constant: c("#CB4B16"),
        },
        ThemeChoice::OneLight => Palette {
            dark: false,
            bg: c("#FAFAFA"),
            surface: c("#F0F0F0"),
            raised: c("#E5E5E5"),
            tab_bar: c("#F0F0F0"),
            border: c("#D0D0D0"),
            text: c("#383A42"),
            muted: c("#696C77"),
            accent: c("#4078F2"),
            selection: c("#4078F2").alpha(0.18),
            line_highlight: c("#F0F0F0"),
            error: c("#E45649"),
            warning: c("#C18401"),
            info: c("#0184BC"),
            success: c("#50A14F"),
            keyword: c("#A626A4"),
            control: c("#A626A4"),
            string: c("#50A14F"),
            number: c("#986801"),
            comment: c("#A0A1A7"),
            function: c("#4078F2"),
            type_: c("#C18401"),
            variable: c("#E45649"),
            constant: c("#986801"),
        },
    }
}

fn choice_index(choice: ThemeChoice) -> usize {
    ThemeChoice::ALL.iter().position(|t| *t == choice).unwrap_or(0)
}

const N_THEMES: usize = ThemeChoice::ALL.len();

// Deriving a Kit and its syntax palette runs contrast searches; cache them per UI thread so a
// repaint (every keystroke, every hover) never pays for the derivation again.
thread_local! {
    static KITS: std::cell::RefCell<Vec<Option<Kit>>> = const { std::cell::RefCell::new(Vec::new()) };
    static SYNTAX: std::cell::RefCell<Vec<Option<SyntaxTheme>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The component kit derived from a theme's background, text and accent.
/// 把 Liditor 的 `Palette` 映射成 Rune 自带组件库（`rune_kit`）所需的 `Kit` 调色板（按钮/输入框/滚动条/卡片/弹窗基础配色），让原生组件与自定义视图共享同一套主题色。
pub fn kit_from_palette(p: &Palette) -> Kit {
    Kit::from_palette_focus(PaletteSeed { bg: p.bg, fg: p.text, accent: p.accent }, PaletteFocus::Accent)
}

/// The component kit derived from a theme's background, text and accent.
pub fn kit(choice: ThemeChoice) -> Kit {
    KITS.with(|cache| {
        let mut slots = cache.borrow_mut();
        if slots.len() < N_THEMES {
            slots.resize(N_THEMES, None);
        }
        let slot = &mut slots[choice_index(choice)];
        if slot.is_none() {
            *slot = Some(kit_from_palette(&palette(choice)));
        }
        slot.as_ref().unwrap().clone()
    })
}

/// Our own chrome tokens (top bar, tabs, sidebar, status bar, overlays). Starts from Rune's
/// neutral theme so every derivable alpha stays sane, then applies the theme's colours.
pub fn tokens_from_palette(p: &Palette) -> tok::Theme {
    let mut t = tok::theme(p.dark);
    t.bg = p.bg;
    t.card = p.surface;
    t.card_border = p.border;
    t.text = p.text;
    t.text_secondary = p.muted;
    t.separator = p.border;
    t.control_track = p.text.alpha(0.10);
    t.control_off = p.text.alpha(0.10);
    t.indicator = p.accent;
    t.knob = p.text;
    t.hover = p.text.alpha(0.06);
    t.press = p.text.alpha(0.12);
    t.shadow = p.bg.alpha(0.5);
    t.shadow_soft = p.bg.alpha(0.3);
    t.edge = p.border;
    t.knob_shadow = p.bg.alpha(0.35);
    t
}

/// Our own chrome tokens (top bar, tabs, sidebar, status bar, overlays).
pub fn tokens(choice: ThemeChoice) -> tok::Theme {
    tokens_from_palette(&palette(choice))
}

/// Syntax colours for `CodeEditor`, mapped from the theme's syntax roles.
/// 把色板里的语法高亮颜色转换成语法高亮器（`rune_kit::syntax` / tree-sitter 捕获名映射）使用的 `SyntaxTheme` 表。
pub fn syntax_theme(choice: ThemeChoice) -> SyntaxTheme {
    SYNTAX.with(|cache| {
        let mut slots = cache.borrow_mut();
        if slots.len() < N_THEMES {
            slots.resize(N_THEMES, None);
        }
        let slot = &mut slots[choice_index(choice)];
        if slot.is_none() {
            let p = palette(choice);
            let k = kit(choice);
            *slot = Some(syntax_from_palette(&p, &k));
        }
        slot.as_ref().unwrap().clone()
    })
}

/// Syntax colours derived from a palette and its kit, mapped from the theme's syntax roles.
pub fn syntax_from_palette(p: &Palette, k: &Kit) -> SyntaxTheme {
    SyntaxTheme::from_kit(k)
        .with(Syntax::Keyword, p.keyword)
        .with(Syntax::String, p.string)
        .with(Syntax::Number, p.number)
        .with(Syntax::Comment, p.comment)
        .with(Syntax::Type, p.type_)
        .with(Syntax::Function, p.function)
        .with(Syntax::Variable, p.variable)
        .with(Syntax::Property, p.control)
        .with(Syntax::Attribute, p.constant)
        .with(Syntax::Heading, p.accent)
        .with(Syntax::Link, p.accent)
        .with(Syntax::Operator, p.muted)
        .with(Syntax::Punctuation, p.muted)
        .with(Syntax::Regex, p.string)
        .with(Syntax::Inserted, p.success)
        .with(Syntax::Deleted, p.error)
        .with(Syntax::Parameter, p.variable)
        .with_weight(Syntax::Heading, 700.0)
}

/// Accent swatches offered in Settings (label key, hex).
pub const ACCENTS: [(&str, &str); 7] = [
    ("blue", "#0A84FF"),
    ("purple", "#BF5AF2"),
    ("pink", "#FF375F"),
    ("orange", "#FF9F0A"),
    ("green", "#30D158"),
    ("teal", "#64D2FF"),
    ("graphite", "#8E8E93"),
];

/// Theme palette with an optional custom accent colour override.
/// 在选中的内置主题基础上叠加用户在配置里指定的自定义强调色 `accent`（形如 `"#3B82F6"` 的 hex 字符串）：只替换 `accent` 主色，并自动派生出半透明版本的主题选区色（深色主题 28% 不透明度，浅色主题 16%），避免只改按钮色却留下原主题选区色的割裂感。
pub fn palette_with_accent(choice: ThemeChoice, accent: Option<&str>) -> Palette {
    let mut p = palette(choice);
    if let Some(c) = accent.and_then(|value| hex(value.trim())) {
        p.accent = c;
        if p.dark {
            p.selection = c.alpha(0.28);
        }
    }
    p
}

/// Palette for a user theme file: missing roles fall back to the built-in night/day palette,
/// then the optional accent override applies exactly like for built-in themes.
/// 从用户自定义主题文件（`themes/*.json` 或 `.toml`）构造 `Palette`：先以 `t.dark` 决定用 Night 暗色或 Day 亮色打底（保证没写字段有合理默认），再用两个宏 `apply!` / `apply_syntax!` 把主题文件里写了的键值覆盖上去——自定义主题只需写想改的几个颜色即可，缺省色自动继承经典底版。
pub fn palette_from_custom(t: &CustomTheme, accent: Option<&str>) -> Palette {
    let mut p = palette(if t.dark { ThemeChoice::Night } else { ThemeChoice::Day });
    p.dark = t.dark;
    let col = |key: &str| t.color(key).and_then(|v| hex(v.trim()));
    macro_rules! apply {
        ($($field:ident => $key:literal),* $(,)?) => {
            $(if let Some(c) = col($key) { p.$field = c; })*
        };
    }
    apply!(
        bg => "bg",
        surface => "surface",
        raised => "raised",
        tab_bar => "tab_bar",
        border => "border",
        text => "text",
        muted => "muted",
        accent => "accent",
        selection => "selection",
        line_highlight => "line_highlight",
        error => "error",
        warning => "warning",
        info => "info",
        success => "success",
    );
    let syn = |key: &str| t.syntax_color(key).and_then(|v| hex(v.trim()));
    macro_rules! apply_syntax {
        ($($field:ident => $key:literal),* $(,)?) => {
            $(if let Some(c) = syn($key) { p.$field = c; })*
        };
    }
    apply_syntax!(
        keyword => "keyword",
        control => "control",
        string => "string",
        number => "number",
        comment => "comment",
        function => "function",
        type_ => "type_",
        variable => "variable",
        constant => "constant",
    );
    if let Some(c) = accent.and_then(|value| hex(value.trim())) {
        p.accent = c;
        if p.dark {
            p.selection = c.alpha(0.28);
        }
    }
    p
}

/// Overall scale factor for interface density. `Auto` grows with the window width so a 1180pt+
/// window gets ~16% larger fonts, rows and controls than the 600pt compact baseline.
/// 界面密度（Compact 紧凑 / Comfortable 舒适 / Large 宽松 / Auto 自动）对应的整体缩放倍率：紧凑 1.0、舒适 1.16、宽松 1.32；`Auto` 模式根据窗口逻辑宽度自动在 1.0（<760px 小窗）到 1.32（≥1900px 宽屏）之间分档调整——屏幕越大按钮和行距自动放大一点，保持视觉密度舒适。
pub fn density_scale(density: UiDensity, window_w: f32) -> f32 {
    match density {
        UiDensity::Compact => 1.0,
        UiDensity::Comfortable => 1.16,
        UiDensity::Large => 1.32,
        UiDensity::Auto => {
            if !window_w.is_finite() || window_w < 760.0 {
                1.0
            } else if window_w < 1100.0 {
                1.08
            } else if window_w < 1500.0 {
                1.16
            } else if window_w < 1900.0 {
                1.24
            } else {
                1.32
            }
        }
    }
}

/// Localized density name.
pub fn density_label(lang: Language, density: UiDensity) -> &'static str {
    let key = match density {
        UiDensity::Auto => "density.auto",
        UiDensity::Compact => "density.compact",
        UiDensity::Comfortable => "density.comfortable",
        UiDensity::Large => "density.large",
    };
    tr(lang, key)
}

/// Localized color-mode name (follow system / light / dark).
pub fn color_mode_label(lang: Language, mode: ColorMode) -> &'static str {
    let key = match mode {
        ColorMode::Auto => "mode.auto",
        ColorMode::Light => "mode.light",
        ColorMode::Dark => "mode.dark",
    };
    tr(lang, key)
}

/// Localized surface style name.
pub fn style_label(lang: Language, style: StyleChoice) -> &'static str {
    let key = match style {
        StyleChoice::Modern => "style.modern",
        StyleChoice::Classic => "style.classic",
    };
    tr(lang, key)
}

/// Localized name of a Markdown view mode.
pub fn md_mode_label(lang: Language, mode: MarkdownMode) -> &'static str {
    let key = match mode {
        MarkdownMode::Source => "md.mode_source",
        MarkdownMode::Split => "md.mode_split",
        MarkdownMode::Preview => "md.mode_preview",
        MarkdownMode::Live => "md.mode_live",
    };
    tr(lang, key)
}

/// Localized theme name for settings chips and the status bar.
pub fn theme_label(lang: Language, choice: ThemeChoice) -> &'static str {
    let key = match choice {
        ThemeChoice::Night => "theme.night",
        ThemeChoice::Day => "theme.day",
        ThemeChoice::Mirage => "theme.mirage",
        ThemeChoice::Gruvbox => "theme.gruvbox",
        ThemeChoice::Nord => "theme.nord",
        ThemeChoice::Tokyo => "theme.tokyo",
        ThemeChoice::Mocha => "theme.mocha",
        ThemeChoice::Latte => "theme.latte",
        ThemeChoice::Solarized => "theme.solarized",
        ThemeChoice::OneLight => "theme.onelight",
    };
    tr(lang, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_follow_their_appearance() {
        assert!(palette(ThemeChoice::Night).dark);
        assert!(!palette(ThemeChoice::Day).dark);
        assert!(palette(ThemeChoice::Mirage).dark);
        assert!(palette(ThemeChoice::Gruvbox).dark);
        assert!(palette(ThemeChoice::Nord).dark);
        assert!(palette(ThemeChoice::Tokyo).dark);
        assert!(palette(ThemeChoice::Mocha).dark);
        assert!(!palette(ThemeChoice::Latte).dark);
        assert!(!palette(ThemeChoice::Solarized).dark);
        assert!(!palette(ThemeChoice::OneLight).dark);
        assert_eq!(ThemeChoice::ALL.len(), 10);
        assert_eq!(ThemeChoice::ALL.iter().filter(|t| t.dark()).count(), 6);
        assert_eq!(ThemeChoice::ALL.iter().filter(|t| !t.dark()).count(), 4);
        // Distinct editor backgrounds per theme.
        let bgs: Vec<String> = ThemeChoice::ALL.iter().map(|t| palette(*t).bg.hex()).collect();
        for (i, a) in bgs.iter().enumerate() {
            for b in bgs.iter().skip(i + 1) {
                assert_ne!(a, b);
            }
        }
        // Every theme has a distinct localized label in both languages.
        for lang in [Language::Zh, Language::En] {
            let labels: Vec<&str> = ThemeChoice::ALL.iter().map(|t| theme_label(lang, *t)).collect();
            for (i, a) in labels.iter().enumerate() {
                for b in labels.iter().skip(i + 1) {
                    assert_ne!(a, b, "{lang:?} duplicate theme label");
                }
            }
        }
        // Text is readable against the editor background (WCAG-ish contrast over 4.5 for body).
        for t in ThemeChoice::ALL {
            let p = palette(t);
            let l1 = p.bg.luminance();
            let l2 = p.text.luminance();
            let ratio = (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05);
            assert!(ratio >= 4.5, "{t:?} body contrast {ratio}");
        }
    }

    #[test]
    fn syntax_roles_use_theme_colours() {
        for t in ThemeChoice::ALL {
            let p = palette(t);
            let st = syntax_theme(t);
            assert_eq!(st.color(Syntax::Keyword), p.keyword);
            assert_eq!(st.color(Syntax::String), p.string);
            assert_eq!(st.color(Syntax::Number), p.number);
            assert_eq!(st.color(Syntax::Comment), p.comment);
            assert_eq!(st.color(Syntax::Type), p.type_);
            assert_eq!(st.color(Syntax::Function), p.function);
            assert_eq!(st.color(Syntax::Variable), p.variable);
            assert_eq!(st.color(Syntax::Property), p.control);
            assert_eq!(st.color(Syntax::Attribute), p.constant);
            assert_eq!(st.color(Syntax::Heading), p.accent);
            assert_eq!(st.color(Syntax::Link), p.accent);
            assert_eq!(st.color(Syntax::Operator), p.muted);
            assert_eq!(st.color(Syntax::Punctuation), p.muted);
            assert_eq!(st.color(Syntax::Regex), p.string);
            assert_eq!(st.color(Syntax::Inserted), p.success);
            assert_eq!(st.color(Syntax::Deleted), p.error);
            assert_eq!(st.color(Syntax::Parameter), p.variable);
            assert_eq!(st.weight(Syntax::Heading), Some(700.0));
            assert_eq!(st.weight(Syntax::Keyword), None);
        }
    }

    #[test]
    fn labels_exist_in_both_languages() {
        assert_eq!(theme_label(Language::Zh, ThemeChoice::Night), "极夜");
        assert_eq!(theme_label(Language::En, ThemeChoice::Gruvbox), "Gruvbox");
    }

    #[test]
    fn custom_accent_overrides_palette() {
        let base = palette(ThemeChoice::Night);
        let custom = palette_with_accent(ThemeChoice::Night, Some("#FF375F"));
        assert_ne!(base.accent.hex(), custom.accent.hex());
        assert_eq!(palette_with_accent(ThemeChoice::Night, None).accent.hex(), base.accent.hex());
        assert_eq!(palette_with_accent(ThemeChoice::Night, Some("not-a-colour")).accent.hex(), base.accent.hex());
    }

    #[test]
    fn custom_theme_overrides_palette_and_tokens() {
        let mut colors = std::collections::BTreeMap::new();
        colors.insert("bg".to_string(), "#123456".to_string());
        colors.insert("text".to_string(), "#F0F0F0".to_string());
        colors.insert("accent".to_string(), "#FF00AA".to_string());
        let mut syntax = std::collections::BTreeMap::new();
        syntax.insert("keyword".to_string(), "#112233".to_string());
        syntax.insert("comment".to_string(), "#445566".to_string());
        syntax.insert("type_".to_string(), "#778899".to_string());
        syntax.insert("constant".to_string(), "#AABBCC".to_string());
        let theme = CustomTheme { id: "aurora".into(), name: "Aurora".into(), dark: true, colors, syntax };
        let p = palette_from_custom(&theme, None);
        assert!(p.bg.hex().starts_with("#123456"));
        assert!(p.text.hex().starts_with("#f0f0f0"));
        assert!(p.accent.hex().starts_with("#ff00aa"));
        assert_eq!(p.surface.hex(), palette(ThemeChoice::Night).surface.hex());
        // `[syntax]` roles from the theme file override the base palette too.
        assert!(p.keyword.hex().starts_with("#112233"));
        assert!(p.comment.hex().starts_with("#445566"));
        assert!(p.type_.hex().starts_with("#778899"));
        assert!(p.constant.hex().starts_with("#aabbcc"));
        assert_eq!(p.string.hex(), palette(ThemeChoice::Night).string.hex());
        let st = syntax_from_palette(&p, &kit_from_palette(&p));
        assert_eq!(st.color(Syntax::Keyword), p.keyword);
        assert_eq!(st.color(Syntax::Comment), p.comment);
        assert_eq!(st.color(Syntax::Type), p.type_);
        assert_eq!(st.color(Syntax::Attribute), p.constant);
        let tok = tokens_from_palette(&p);
        assert!(tok.bg.hex().starts_with("#123456"));
        assert!(palette_from_custom(&theme, Some("#00FF00")).accent.hex().starts_with("#00ff00"));
    }

    #[test]
    fn density_grows_with_window_and_presets() {
        assert_eq!(density_scale(UiDensity::Auto, 600.0), 1.0);
        assert!(density_scale(UiDensity::Auto, 1200.0) > 1.1);
        assert!(density_scale(UiDensity::Auto, 2000.0) >= 1.3);
        assert_eq!(density_scale(UiDensity::Compact, 2000.0), 1.0);
        assert_eq!(density_scale(UiDensity::Large, 600.0), 1.32);
    }
}