//! Settings window: a two-pane preferences dialog (search + category navigation on the left,
//! VS Code / Winc style rows — title and description on the left, compact switch / segmented
//! control on the right — on the right).
//!
//! 中文模块导读（设置中心面板 `settings_panel`：分类浏览/全局搜索所有偏好项，所有修改即时生效并无损写回 `config.toml`）：
//! - 这个文件有 2000+ 行但**结构非常规整，完全不用逐行背**：`settings_panel` 开头定义了 4 个可复用的「行构件」闭包（`switch` 开关小滑块图形、`row_label` 标题+副标题说明、`row_toggle` 布尔开关行、`row_choice` 多选项切换行），后面按 `SettingsCat` 分类依次排列：外观 Appearance（主题/配色/毛玻璃/背景壁纸/界面密度）、编辑器 Editor（字号/tab 宽度/自动换行/自动保存/format on save）、文件与树 Files、键位 Keys、LSP、Markdown、关于 About。
//! - 交互与持久化闭环（讲解设置系统看这里）：每个开关/按钮回调里改 `self.config.xxx` 内存字段（立刻重绘生效！）后调 `self.persist("key", value)` 写盘；`persist` 内部用 `liditor_core::config::save_value` **只替换 TOML 里对应键的那一行文本，绝不动其他行和用户手写的注释**——所以在设置面板里点点鼠标，打开 `config.toml` 能看到配置干干净净地实时更新且注释完好。
//! - 文件末尾的 `apply_*` 系列六个滑块回调函数（`apply_glass_blur` / `tint` / `highlight` / `ambient` 以及 `apply_sidebar_opacity` / `apply_background_dim`）是**实时调参预览 + 防抖动写盘**的好例子：拖动滑块时每帧改 `config` 字段立即看到毛玻璃模糊度变化，同时把数值按精度四舍五入、夹在合法范围 `RANGE` 内，只有变化量超过 `1e-3` 才调 `persist` 写配置文件，避免滑块每 0.01 像素移动就狂写几十次硬盘。

use liditor_core::config::{ColorMode, Language, ThemeChoice};
use liditor_ui::i18n::tr;
use liditor_ui::icons;
use liditor_ui::theme;
use rune::tok::{self, type_};
use rune::{El, ScrollSpec, Tx, col, el, row, text, text_input};

use crate::app::App;

/// 设置中心主视图：左侧分类导航列表（带搜索框 `settings_search` 输入文字可跨分类搜索设置项名称关键词 `hit` 闭包），右侧滚动显示匹配分类的设置行。
/// 开头定义的四个辅助闭包：`switch` 纯手绘 Modern 胶囊开关（圆角轨道 + 14px 圆形滑钮，`on` 时靠 `justify_end` 靠右，`off` 靠左，`a11y_hidden` 把纯装饰图形从屏幕阅读器里隐藏）；`row_label` 生成「主标题 + 灰色小字说明」左列；`row_toggle` 整行可点击切换布尔值；`row_choice` 用于多枚举值循环切换（如主题、语言、密度、Markdown 预览模式）。
pub(crate) fn settings_panel(s: &App, t: &tok::Theme, view_w: f32, view_h: f32) -> El {
    use liditor_core::config::{BackgroundStyle, MarkdownMode, StyleChoice};
    use crate::app::SettingsCat;

    let p = s.palette_colors();
    let sf = s.surface_style();
    let q = s.settings_search.text.trim().to_lowercase();
    let searching = !q.is_empty();
    // 设置项搜索过滤逻辑：搜索框有字时，只要该项的中/英文名称 key 或 i18n key 本身包含搜索子串（转小写不区分大小写）就显示该项；没搜索词时按左侧选中的分类过滤（`SettingsCat::All` 显示全部）。
    let hit = |cat: SettingsCat, keys: &[&'static str]| -> bool {
        if searching {
            keys.iter().any(|k| tr(s.lang, k).to_lowercase().contains(&q) || k.to_lowercase().contains(&q))
        } else {
            s.settings_cat == SettingsCat::All || s.settings_cat == cat
        }
    };
    let on_off = |on: bool| s.t(if on { "settings.on" } else { "settings.off" }).to_string();

    // ---------------------------------------------------------------- visual primitives

    // Compact pill switch (track + knob), never a full-width bar.
    let switch = |on: bool| -> El {
        let mut track = row()
            .w(36.0)
            .h(20.0)
            .radius(10.0)
            .items_center()
            .fill(if on { p.accent } else { p.text.alpha(if p.dark { 0.20 } else { 0.16 }) })
            .border(1.0, if on { p.accent } else { p.text.alpha(0.10) })
            .motion(rune::Spring::NONE)
            .a11y_hidden();
        track = if on { track.justify_end().pr(3.0) } else { track.justify_start().pl(3.0) };
        track.child(el().size(14.0, 14.0).radius(7.0).fill(if on { p.bg } else { t.text_secondary }))
    };

    let row_label = |title: String, desc: String| -> El {
        let mut left = col().grow(1.0).shrink().min_w(0.0).gap(2.0)
            .child(text(&title).font(type_::LABEL).color(t.text));
        if !desc.is_empty() {
            left = left.child(text(desc).font(type_::SECTION).color(t.text_secondary.alpha(0.85)).wrap());
        }
        left
    };

    // A boolean setting row: clicking anywhere on the row toggles it; accessible label keeps the
    // "Title: 开/关" form used by assistive tech and the headless tree.
    let row_toggle = |key: &str, title: String, desc: String, state: String, on: bool, f: &'static dyn Fn(&mut App)| -> El {
        row()
            .key(key)
            .role("button")
            .label(format!("{title}: {state}"))
            .w_full()
            .min_h(40.0)
            .items_center()
            .gap(14.0)
            .pl(12.0)
            .pr(12.0)
            .pt(6.0)
            .pb(6.0)
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(p.text.alpha(0.0))
            .hover_fill(p.text.alpha(0.045))
            .motion(rune::Spring::NONE)
            .child(row_label(title, desc))
            .child(switch(on))
            .on_press(move |s: &mut App| f(s))
    };

    // A setting row with a trailing control (segmented control, stepper, button…).
    let row_with = |title: String, desc: String, control: El| -> El {
        row()
            .w_full()
            .min_h(40.0)
            .items_center()
            .gap(14.0)
            .pl(12.0)
            .pr(12.0)
            .pt(6.0)
            .pb(6.0)
            .child(row_label(title, desc))
            .child(control)
    };

    // A setting block: title/description on top, wide content (grids, inputs, lists) underneath.
    let block = |title: String, desc: String, content: El| -> El {
        col()
            .w_full()
            .gap(7.0)
            .pl(12.0)
            .pr(12.0)
            .pt(8.0)
            .pb(10.0)
            .child(row_label(title, desc))
            .child(content)
    };

    // Compact segmented control: a recessed track with one accent pill for the active option.
    let segmented = |items: Vec<(String, String, bool, Box<dyn Fn(&mut App)>)>| -> El {
        let mut track = row()
            .items_center()
            .gap(2.0)
            .padding(2.0)
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if sf.modern { p.bg.alpha(if p.dark { 0.35 } else { 0.55 }) } else { t.bg })
            .border(1.0, p.text.alpha(0.08));
        for (key, label, active, f) in items {
            let mut b = el()
                .key(key)
                .role("button")
                .label(&label)
                .h(24.0)
                .px(10.0)
                .center()
                .radius(if sf.modern { sf.radius_xs } else { 3.0 })
                .fill(if active { p.accent } else { p.accent.alpha(0.0) })
                .hover_fill(if active { p.accent } else { p.text.alpha(0.08) })
                .motion(rune::Spring::NONE)
                .child(text(&label).font(type_::SECTION).color(if active { p.bg } else { t.text_secondary }))
                .on_press(move |s: &mut App| f(s));
            if sf.modern {
                b = b.continuous_corners();
            }
            track = track.child(b);
        }
        track
    };

    // Small ghost button used for "open…" / "reset" style actions.
    let ghost_button = |key: &str, label: String, f: &'static dyn Fn(&mut App)| -> El {
        let mut b = el()
            .key(key)
            .role("button")
            .label(&label)
            .h(26.0)
            .px(10.0)
            .center()
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if sf.modern { p.text.alpha(0.06) } else { t.control_off })
            .hover_fill(if sf.modern { p.text.alpha(0.12) } else { t.hover })
            .motion(rune::Spring::NONE)
            .child(text(&label).font(type_::SECTION).color(t.text))
            .on_press(move |s: &mut App| f(s));
        if sf.modern {
            b = b.continuous_corners();
        }
        b
    };

    // A section: header (title + optional description) followed by hairline-separated rows.
    let sec_counter = std::cell::Cell::new(0usize);
    let section = |title: String, desc: String, rows: Vec<El>| -> Option<El> {
        if rows.is_empty() {
            return None;
        }
        let si = sec_counter.get();
        sec_counter.set(si + 1);
        let mut head = col().w_full().gap(2.0).pl(12.0).pr(12.0).pt(12.0).pb(5.0)
            .child(text(&title).font(type_::BODY).color(t.text));
        if !desc.is_empty() {
            head = head.child(text(desc).font(type_::SECTION).color(t.text_secondary.alpha(0.8)));
        }
        let mut list = col().w_full().gap(0.0);
        let n = rows.len();
        for (i, r) in rows.into_iter().enumerate() {
            list = list.child(col().key(format!("settings-row-{si}-{i}")).w_full().child(r));
            if i + 1 < n {
                list = list.child(
                    row().key(format!("settings-sep-{si}-{i}")).w_full().h(1.0).pl(12.0).pr(12.0)
                        .child(el().w_full().h(1.0).fill(p.text.alpha(0.055))),
                );
            }
        }
        Some(col().key(format!("settings-sec-{si}")).w_full().gap(0.0).child(head).child(list))
    };

    // Selectable option card (style / Markdown layout) with a radio dot; never a full-width bar.
    let choice = |key: String, title: String, desc: String, active: bool, on_press: Box<dyn Fn(&mut App)>| -> El {
        let dot = el()
            .size(16.0, 16.0)
            .radius(8.0)
            .center()
            .fill(if active { p.accent } else { p.accent.alpha(0.0) })
            .border(1.5, if active { p.accent } else { p.text.alpha(0.30) })
            .child(if active { el().size(6.0, 6.0).radius(3.0).fill(p.bg) } else { el().size(0.0, 0.0) });
        let mut c = col()
            .key(key)
            .role("button")
            .label(&title)
            .grow(1.0)
            .gap(4.0)
            .padding(10.0)
            .radius(if sf.modern { sf.radius_sm } else { 4.0 })
            .fill(if active {
                p.accent.alpha(if p.dark { 0.12 } else { 0.08 })
            } else if sf.modern {
                p.text.alpha(0.03)
            } else {
                t.control_off
            })
            .border(if active { 1.5 } else { 1.0 }, if active { p.accent } else { p.text.alpha(0.08) })
            .hover_fill(if active { p.accent.alpha(if p.dark { 0.16 } else { 0.11 }) } else { p.text.alpha(0.06) })
            .motion(rune::Spring::NONE)
            .child(
                row().w_full().items_center().gap(8.0)
                    .child(text(&title).font(type_::LABEL).color(if active { p.accent } else { t.text }).grow(1.0))
                    .child(dot),
            )
            .child(text(desc).font(type_::SECTION).color(t.text_secondary))
            .on_press(move |s: &mut App| on_press(s));
        if sf.modern {
            c = c.continuous_corners();
        }
        c
    };

    let mut sections: Vec<El> = Vec::new();
    let mut theme_actions = false;

    // ------------------------------------------------------------ appearance

    let custom_theme_hit = searching
        && s.custom_themes
            .iter()
            .any(|ct| ct.name.to_lowercase().contains(&q) || ct.id.to_lowercase().contains(&q));
    let show_theme = custom_theme_hit
        || hit(
            SettingsCat::Appearance,
            &[
                "settings.theme", "theme", "主题", "极夜", "白昼", "幻境", "暖棕", "北境", "东京夜", "摩卡", "拿铁", "日光", "素白",
                "night", "day", "mirage", "gruvbox", "nord", "tokyo", "mocha", "latte", "solarized", "onelight", "catppuccin",
                "自定义主题", "custom", "导入", "import", "新建主题", "颜色模式", "跟随系统", "浅色", "深色", "color_mode", "auto", "light", "dark",
            ],
        );
    let show_style = hit(SettingsCat::Appearance, &["settings.style", "style", "风格", "圆角", "现代", "方正", "classic", "modern", "rounded"]);
    let show_glass = hit(SettingsCat::Appearance, &["settings.glass", "glass", "磨砂", "玻璃", "特效", "性能", "模糊", "blur", "performance"]);
    let show_glass_tuning = hit(
        SettingsCat::Appearance,
        &[
            "settings.glass_tuning", "glass_tuning", "settings.glass_blur", "glass_blur", "settings.glass_tint", "glass_tint",
            "settings.glass_highlight", "glass_highlight", "settings.glass_ambient", "glass_ambient", "模糊", "着色", "高光", "液态",
            "liquid", "highlight", "tint", "blur", "强度", "玻璃", "磨砂", "特效",
            "settings.glass_reset", "glass_reset", "恢复", "reset", "默认",
            "settings.sidebar_opacity", "sidebar_opacity", "侧栏", "sidebar", "对比度", "不透明度", "透明度",
        ],
    );
    let show_background = hit(
        SettingsCat::Appearance,
        &[
            "settings.background", "background", "背景", "壁纸", "wallpaper", "极光", "日落", "海洋", "纯色", "图片", "image",
            "aurora", "sunset", "ocean", "solid", "settings.background_image", "background_image", "背景图片", "压暗", "background_dim",
            "玻璃", "磨砂", "个性化",
        ],
    );
    let show_vsync = hit(SettingsCat::Appearance, &["settings.vsync", "vsync", "垂直同步", "帧率", "fps", "刷新率", "120", "60", "frame rate"]);
    let show_backdrop = hit(SettingsCat::Appearance, &["settings.window_backdrop", "window_backdrop", "亚克力", "acrylic", "mica", "透明", "窗口背景", "backdrop", "磨砂", "玻璃"]);
    let show_accent = hit(SettingsCat::Appearance, &["settings.accent", "accent", "强调色", "配色", "颜色", "color"]);
    let show_file_icons = hit(SettingsCat::Appearance, &["settings.file_icons", "图标", "icon", "icons", "文件图标"]);
    let show_lang = hit(SettingsCat::Appearance, &["settings.language", "language", "语言", "中文", "english"]);
    let show_font = hit(SettingsCat::Appearance, &["settings.font", "font", "字体", "system", "dejavu", "liberation", "noto", "lmmono", "font_primary", "font_fallback", "本机字体", "字体列表", "mono"]);
    let show_zoom = hit(SettingsCat::Appearance, &["settings.zoom", "zoom", "缩放", "settings.ui_density", "density", "密度", "尺寸", "大小", "scale"]);
    let show_aa = hit(SettingsCat::Appearance, &["settings.font_smoothing", "smoothing", "平滑", "抗锯齿", "antialias", "aa"]);

    // -- Section: 外观与主题 (interface language, surface style, zoom, density, smoothing, icons)
    let mut ui_rows: Vec<El> = Vec::new();
    if show_lang {
        ui_rows.push(row_with(
            s.t("settings.language").to_string(),
            String::new(),
            segmented(vec![
                ("set-lang-en".to_string(), "English".to_string(), s.lang == Language::En, Box::new(|s: &mut App| s.set_language(Language::En))),
                ("set-lang-zh".to_string(), "中文".to_string(), s.lang == Language::Zh, Box::new(|s: &mut App| s.set_language(Language::Zh))),
            ]),
        ));
    }
    if show_style {
        let mut style_row = row().w_full().gap(6.0);
        for style in StyleChoice::ALL {
            let active = s.style == style;
            let title = theme::style_label(s.lang, style).to_string();
            let desc = tr(s.lang, match style {
                StyleChoice::Modern => "style.modern_desc",
                StyleChoice::Classic => "style.classic_desc",
            })
            .to_string();
            style_row = style_row.child(choice(
                format!("set-style-{}", style.name()),
                title,
                desc,
                active,
                Box::new(move |s: &mut App| s.set_surface_style(style)),
            ));
        }
        ui_rows.push(block(s.t("settings.style").to_string(), String::new(), style_row));
    }
    if show_zoom {
        let stepper_btn = |key: &str, label: &str, f: &'static dyn Fn(&mut App)| -> El {
            el()
                .key(key)
                .role("button")
                .label(label)
                .size(28.0, 26.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.06) } else { t.control_off })
                .hover_fill(if sf.modern { p.text.alpha(0.12) } else { t.hover })
                .motion(rune::Spring::NONE)
                .child(text(label).font(type_::SECTION).color(t.text))
                .on_press(move |s: &mut App| f(s))
        };
        let zoom_ctl = row().items_center().gap(4.0)
            .child(stepper_btn("set-zoom-out", "−", &|s: &mut App| {
                s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0);
                s.persist("zoom", &format!("{:.2}", s.zoom));
            }))
            .child(el().w(46.0).h(24.0).center().child(text(format!("{:.0}%", s.zoom * 100.0)).font(type_::SECTION).color(t.text)))
            .child(stepper_btn("set-zoom-in", "+", &|s: &mut App| {
                s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0);
                s.persist("zoom", &format!("{:.2}", s.zoom));
            }))
            .child(ghost_button("set-zoom-reset", s.t("common.reset").to_string(), &|s: &mut App| {
                s.zoom = 1.0;
                s.persist("zoom", "1.00");
            }));
        ui_rows.push(row_with(s.t("settings.zoom").to_string(), String::new(), zoom_ctl));
        let mut dens_items: Vec<(String, String, bool, Box<dyn Fn(&mut App)>)> = Vec::new();
        for d in liditor_core::config::UiDensity::ALL {
            dens_items.push((
                format!("set-density-{}", d.name()),
                theme::density_label(s.lang, d).to_string(),
                s.config.ui_density == d,
                Box::new(move |s: &mut App| s.set_ui_density(d)),
            ));
        }
        ui_rows.push(row_with(
            s.t("settings.ui_density").to_string(),
            s.t("settings.density_hint").to_string(),
            segmented(dens_items),
        ));
    }
    if show_aa {
        let label = s.current_smoothing().1.to_string();
        ui_rows.push(row_with(
            s.t("settings.font_smoothing").to_string(),
            String::new(),
            ghost_button("set-aa", label, &|s: &mut App| s.cycle_aa()),
        ));
    }
    if show_file_icons {
        ui_rows.push(row_toggle(
            "set-file-icons",
            s.t("settings.file_icons").to_string(),
            s.t("settings.file_icons_desc").to_string(),
            on_off(s.config.file_icons),
            s.config.file_icons,
            &|s: &mut App| {
                s.config.file_icons = !s.config.file_icons;
                s.persist("file_icons", if s.config.file_icons { "true" } else { "false" });
            },
        ));
    }
    if let Some(sec) = section(s.t("settings.appearance").to_string(), String::new(), ui_rows) {
        sections.push(sec);
    }

    // -- Section: 主题与颜色 (color mode, theme cards, accent)
    let mut theme_rows: Vec<El> = Vec::new();
    if show_theme {
        theme_actions = true;
        let mut mode_items: Vec<(String, String, bool, Box<dyn Fn(&mut App)>)> = Vec::new();
        for mode in ColorMode::ALL {
            mode_items.push((
                format!("set-mode-{}", mode.name()),
                theme::color_mode_label(s.lang, mode).to_string(),
                s.color_mode == mode,
                Box::new(move |s: &mut App| s.set_color_mode(mode)),
            ));
        }
        theme_rows.push(row_with(
            s.t("settings.color_mode").to_string(),
            s.t("settings.color_mode_hint").to_string(),
            segmented(mode_items),
        ));
        // Theme cards: user theme files first (if any), then the ten built-ins.
        let bar = |w: f32, color: rune::Color| el().w(w).h(3.0).radius(1.5).fill(color);
        let theme_card = |key: String, label: String, thp: theme::Palette, active: bool, tag: String, on_press: Box<dyn Fn(&mut App)>| -> El {
            let preview = col()
                .w_full()
                .h(34.0)
                .gap(3.0)
                .padding(6.0)
                .radius(if sf.modern { 5.0 } else { 2.0 })
                .fill(thp.bg)
                .border(1.0, thp.border)
                .child(
                    row().w_full().items_center().gap(3.0)
                        .child(bar(18.0, thp.keyword))
                        .child(bar(28.0, thp.function))
                        .child(bar(12.0, thp.string))
                        .child(el().grow(1.0))
                        .child(el().size(6.0, 6.0).radius(3.0).fill(thp.accent)),
                )
                .child(
                    row().w_full().items_center().gap(3.0)
                        .child(bar(10.0, thp.comment))
                        .child(bar(24.0, thp.string))
                        .child(bar(16.0, thp.keyword)),
                );
            let mut card_el = col()
                .key(key)
                .role("button")
                .label(&label)
                .grow(1.0)
                .gap(5.0)
                .padding(6.0)
                .radius(if sf.modern { sf.radius_xs + 2.0 } else { 4.0 })
                .fill(if active {
                    p.accent.alpha(if p.dark { 0.14 } else { 0.09 })
                } else if sf.modern {
                    p.text.alpha(0.035)
                } else {
                    t.control_off
                })
                .border(if active { 1.5 } else { 1.0 }, if active { p.accent } else { p.text.alpha(0.08) })
                .hover_fill(if active { p.accent.alpha(if p.dark { 0.18 } else { 0.12 }) } else { p.text.alpha(0.07) })
                .motion(rune::Spring::NONE)
                .child(preview)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(6.0)
                        .child(text(&label).font(type_::SECTION).color(if active { p.accent } else { t.text }).grow(1.0))
                        .child(text(tag).font(type_::SECTION).color(t.text_secondary.alpha(0.7)))
                        .child(
                            el().size(12.0, 12.0).radius(6.0)
                                .fill(if active { p.accent } else { p.accent.alpha(0.0) })
                                .border(1.0, if active { p.accent } else { p.text.alpha(0.25) }),
                        ),
                )
                .on_press(move |s: &mut App| on_press(s));
            if sf.modern {
                card_el = card_el.continuous_corners();
            }
            card_el
        };
        let th_match = |th: ThemeChoice| {
            let zh = theme::theme_label(Language::Zh, th).to_lowercase();
            let en = theme::theme_label(Language::En, th).to_lowercase();
            zh.contains(&q) || en.contains(&q) || th.name().contains(&q)
        };
        let custom_match = |ct: &liditor_core::theme_file::CustomTheme| {
            ct.name.to_lowercase().contains(&q) || ct.id.to_lowercase().contains(&q)
        };
        let theme_filter = searching
            && (ThemeChoice::ALL.iter().any(|th| th_match(*th)) || s.custom_themes.iter().any(custom_match));
        let custom_list: Vec<&liditor_core::theme_file::CustomTheme> =
            s.custom_themes.iter().filter(|ct| !theme_filter || custom_match(ct)).collect();
        let builtin_list: Vec<ThemeChoice> = ThemeChoice::ALL.into_iter().filter(|th| !theme_filter || th_match(*th)).collect();
        let mut grid = col().w_full().gap(6.0);
        if !custom_list.is_empty() {
            grid = grid.child(
                text(format!("{} ({})", s.t("settings.custom_themes"), custom_list.len()))
                    .font(type_::SECTION)
                    .color(t.text_secondary),
            );
            for chunk in custom_list.chunks(2) {
                let mut r = row().w_full().gap(6.0);
                for ct in chunk.iter().copied() {
                    let tp = theme::palette_from_custom(ct, s.config.accent.as_deref());
                    let label = ct.name.clone();
                    let tag = s.t(if ct.dark { "theme.dark_tag" } else { "theme.light_tag" }).to_string();
                    let active = s.custom_theme.as_deref() == Some(ct.id.as_str());
                    let id = ct.id.clone();
                    r = r.child(theme_card(
                        format!("set-custom-theme-{}", ct.id),
                        label,
                        tp,
                        active,
                        tag,
                        Box::new(move |s: &mut App| s.set_custom_theme(&id)),
                    ));
                }
                if chunk.len() == 1 {
                    r = r.child(el().grow(1.0));
                }
                grid = grid.child(r);
            }
            if !builtin_list.is_empty() {
                grid = grid.child(text(s.t("settings.builtin_themes")).font(type_::SECTION).color(t.text_secondary));
            }
        }
        for chunk in builtin_list.chunks(2) {
            let mut r = row().w_full().gap(6.0);
            for &th in chunk {
                let active = s.custom_theme.is_none() && s.active_theme() == th;
                let thp = theme::palette(th);
                let label = theme::theme_label(s.lang, th).to_string();
                let tag = s.t(if thp.dark { "theme.dark_tag" } else { "theme.light_tag" }).to_string();
                r = r.child(theme_card(
                    format!("set-theme-{}", th.name()),
                    label,
                    thp,
                    active,
                    tag,
                    Box::new(move |s: &mut App| s.set_theme(th)),
                ));
            }
            if chunk.len() == 1 {
                r = r.child(el().grow(1.0));
            }
            grid = grid.child(r);
        }
        theme_rows.push(block(s.t("settings.theme").to_string(), String::new(), grid));
    }
    if show_accent {
        let active_default = s.config.accent.is_none();
        let mut acc = row().w_full().items_center().gap(5.0);
        acc = acc.child(
            el()
                .key("set-accent-default")
                .role("button")
                .label(s.t("accent.default"))
                .h(24.0)
                .px(9.0)
                .radius(12.0)
                .center()
                .fill(if active_default { p.accent } else { p.text.alpha(0.06) })
                .border(1.0, if active_default { p.accent } else { p.text.alpha(0.10) })
                .motion(rune::Spring::NONE)
                .child(text(s.t("accent.default")).font(type_::SECTION).color(if active_default { p.bg } else { t.text_secondary }))
                .on_press(|s: &mut App| s.set_accent(None)),
        );
        for (name, hexv) in theme::ACCENTS {
            let active = s.config.accent.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(hexv));
            let color = rune::color::hex(hexv).unwrap_or(p.accent);
            let label = s.t(match name {
                "blue" => "accent.blue",
                "purple" => "accent.purple",
                "pink" => "accent.pink",
                "orange" => "accent.orange",
                "green" => "accent.green",
                "teal" => "accent.teal",
                _ => "accent.graphite",
            });
            acc = acc.child(
                el()
                    .key(format!("set-accent-{name}"))
                    .role("button")
                    .label(label)
                    .size(22.0, 22.0)
                    .radius(if sf.modern { 11.0 } else { 3.0 })
                    .fill(color)
                    .border(if active { 2.0 } else { 1.0 }, if active { t.text } else { p.bg.alpha(0.55) })
                    .on_press(move |s: &mut App| s.set_accent(Some(hexv))),
            );
        }
        theme_rows.push(row_with(s.t("settings.accent").to_string(), String::new(), acc));
    }
    if let Some(sec) = section(s.t("settings.theme_colors").to_string(), String::new(), theme_rows) {
        sections.push(sec);
    }

    // -- Section: 玻璃与性能 (glass, OS acrylic backdrop, vsync)
    let mut glass_rows: Vec<El> = Vec::new();
    if show_glass {
        let on = s.config.glass_effects;
        let auto_off = on && s.style == StyleChoice::Modern && !s.glass_forced && (s.glass_degraded || s.renderer_cpu.get());
        let state = if auto_off {
            format!("{} ({})", s.t("settings.on"), s.t("settings.glass_auto"))
        } else {
            on_off(on)
        };
        let desc = if auto_off {
            s.t("settings.glass_degraded").to_string()
        } else if s.os_glass.get() {
            s.t("settings.window_backdrop_on").to_string()
        } else {
            s.t("settings.glass_desc").to_string()
        };
        glass_rows.push(row_toggle(
            "set-glass",
            s.t("settings.glass").to_string(),
            desc,
            state,
            on,
            &|s: &mut App| s.toggle_glass_effects(),
        ));
    }
    if show_backdrop {
        let wb_on = s.config.window_backdrop;
        let wb_title = s.t("settings.window_backdrop").to_string();
        glass_rows.push(
            row()
                .key("set-window-backdrop")
                .role("button")
                .label(format!("{wb_title}: {}", on_off(wb_on)))
                .w_full()
                .min_h(40.0)
                .items_center()
                .gap(14.0)
                .pl(12.0)
                .pr(12.0)
                .pt(6.0)
                .pb(6.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .fill(p.text.alpha(0.0))
                .hover_fill(p.text.alpha(0.045))
                .motion(rune::Spring::NONE)
                .child(row_label(wb_title, s.t("settings.window_backdrop_desc").to_string()))
                .child(switch(wb_on))
                .on_press_tx(|s: &mut App, tx: &mut Tx| {
                    s.config.window_backdrop = !s.config.window_backdrop;
                    s.persist("window_backdrop", if s.config.window_backdrop { "true" } else { "false" });
                    let live = s.config.window_backdrop && s.config.glass_effects && s.style == StyleChoice::Modern;
                    tx.set_window_backdrop(if live { rune::WindowBackdrop::Acrylic } else { rune::WindowBackdrop::None });
                    s.note = format!(
                        "{}: {}",
                        s.t("settings.window_backdrop"),
                        s.t(if s.config.window_backdrop { "settings.on" } else { "settings.off" })
                    );
                }),
        );
    }
    let glass_live = sf.modern && s.glass_on();
    if glass_live && show_glass_tuning {
        let blur = s.config.glass_blur;
        glass_rows.push(glass_slider_row(
            "set-glass-blur",
            s.t("settings.glass_blur").to_string(),
            s.t("settings.glass_blur_desc").to_string(),
            blur,
            liditor_core::config::GLASS_BLUR_RANGE.0,
            liditor_core::config::GLASS_BLUR_RANGE.1,
            format!("{blur:.0} pt"),
            &p,
            t,
            sf,
            apply_glass_blur,
        ));
        let tint = s.config.glass_tint;
        glass_rows.push(glass_slider_row(
            "set-glass-tint",
            s.t("settings.glass_tint").to_string(),
            s.t("settings.glass_tint_desc").to_string(),
            tint,
            liditor_core::config::GLASS_TINT_RANGE.0,
            liditor_core::config::GLASS_TINT_RANGE.1,
            format!("{:.0}%", tint * 100.0),
            &p,
            t,
            sf,
            apply_glass_tint,
        ));
        let hl = s.config.glass_highlight;
        glass_rows.push(glass_slider_row(
            "set-glass-highlight",
            s.t("settings.glass_highlight").to_string(),
            s.t("settings.glass_highlight_desc").to_string(),
            hl,
            liditor_core::config::GLASS_HIGHLIGHT_RANGE.0,
            liditor_core::config::GLASS_HIGHLIGHT_RANGE.1,
            format!("{:.0}%", hl * 100.0),
            &p,
            t,
            sf,
            apply_glass_highlight,
        ));
        let side = s.config.sidebar_opacity;
        glass_rows.push(glass_slider_row(
            "set-sidebar-opacity",
            s.t("settings.sidebar_opacity").to_string(),
            s.t("settings.sidebar_opacity_desc").to_string(),
            side,
            liditor_core::config::SIDEBAR_OPACITY_RANGE.0,
            liditor_core::config::SIDEBAR_OPACITY_RANGE.1,
            format!("{:.0}%", side * 100.0),
            &p,
            t,
            sf,
            apply_sidebar_opacity,
        ));
    }
    if sf.modern && show_background {
        let hexc = |h: &str| rune::color::hex(h).unwrap_or(p.accent);
        let presets_def: [(BackgroundStyle, &str, &'static str, rune::Color, rune::Color, rune::Color); 5] = [
            (BackgroundStyle::Aurora, "set-bg-aurora", "settings.bg_aurora", p.accent, p.control, p.success),
            (BackgroundStyle::Sunset, "set-bg-sunset", "settings.bg_sunset", hexc("#FF7A45"), hexc("#FF3D81"), hexc("#8B5CF6")),
            (BackgroundStyle::Ocean, "set-bg-ocean", "settings.bg_ocean", hexc("#22D3EE"), hexc("#2563EB"), hexc("#14B8A6")),
            (BackgroundStyle::Solid, "set-bg-solid", "settings.bg_solid", p.bg, p.bg, p.bg),
            (BackgroundStyle::Image, "set-bg-image", "settings.bg_image", hexc("#6366F1"), hexc("#EC4899"), hexc("#F59E0B")),
        ];
        let mut presets = row().w_full().gap(6.0);
        for (style, key, label_key, c1, c2, c3) in presets_def {
            let active = s.config.background == style;
            let sw_radius = if sf.modern { sf.radius_xs } else { 2.0 };
            let swatch = if style == BackgroundStyle::Solid {
                el().w_full().h(30.0).radius(sw_radius).fill(p.bg).border(1.0, p.text.alpha(0.18))
            } else if style == BackgroundStyle::Image {
                el().w_full().h(30.0).radius(sw_radius)
                    .linear_gradient(0.85, [(0.0, c1), (0.5, c2), (1.0, c3)])
                    .border(1.0, p.text.alpha(0.10))
            } else {
                el().w_full().h(30.0).radius(sw_radius)
                    .linear_gradient(0.85, [(0.0, c1), (0.5, c2), (1.0, c3)])
                    .border(1.0, p.text.alpha(0.10))
            };
            let mut card = col()
                .key(key)
                .role("button")
                .label(s.t(label_key))
                .grow(1.0)
                .gap(5.0)
                .padding(5.0)
                .radius(if sf.modern { sf.radius_xs + 2.0 } else { 4.0 })
                .fill(if active { p.accent.alpha(if p.dark { 0.14 } else { 0.09 }) } else if sf.modern { p.text.alpha(0.035) } else { t.control_off })
                .border(if active { 1.5 } else { 1.0 }, if active { p.accent } else { p.text.alpha(0.08) })
                .hover_fill(if active { p.accent.alpha(if p.dark { 0.18 } else { 0.12 }) } else { p.text.alpha(0.07) })
                .motion(rune::Spring::NONE)
                .child(swatch)
                .child(text(s.t(label_key)).font(type_::SECTION).color(if active { p.accent } else { t.text_secondary }))
                .on_press(move |s: &mut App| {
                    s.config.background = style;
                    s.persist("background", style.name());
                });
            if sf.modern {
                card = card.continuous_corners();
            }
            presets = presets.child(card);
        }
        let bg_desc = if s.config.background == BackgroundStyle::Image && s.bg_image.is_none() {
            format!("{} {}", s.t("settings.background_desc"), s.t("settings.background_image_hint"))
        } else {
            s.t("settings.background_desc").to_string()
        };
        glass_rows.push(block(s.t("settings.background").to_string(), bg_desc, presets));
        let img_input = text_input(&s.bg_image_input, type_::MONO_CAPTION)
            .key("set-background-image")
            .single_line()
            .w_full()
            .h(28.0)
            .px(9.0)
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if sf.modern { p.bg.alpha(if p.dark { 0.45 } else { 0.60 }) } else { t.bg })
            .border(1.0, p.text.alpha(if sf.modern { 0.12 } else { 0.18 }))
            .focus_border(p.accent)
            .color(t.text)
            .placeholder(s.t("settings.background_image_ph"), t.text_secondary)
            .on_edit(|s: &mut App| &mut s.bg_image_input)
            .on_input_change(|s: &mut App, _tx: &mut Tx| {
                let v = s.bg_image_input.text.trim().to_string();
                s.config.background_image = (!v.is_empty()).then(|| v.clone());
                s.persist("background_image", &v);
                if !v.is_empty() && s.config.background != BackgroundStyle::Image {
                    s.config.background = BackgroundStyle::Image;
                    s.persist("background", "image");
                }
                s.reload_background_image();
            });
        glass_rows.push(block(
            s.t("settings.background_image").to_string(),
            s.t("settings.background_image_desc").to_string(),
            img_input,
        ));
        let dim = s.config.background_dim;
        glass_rows.push(glass_slider_row(
            "set-bg-dim",
            s.t("settings.background_dim").to_string(),
            s.t("settings.background_dim_desc").to_string(),
            dim,
            liditor_core::config::BACKGROUND_DIM_RANGE.0,
            liditor_core::config::BACKGROUND_DIM_RANGE.1,
            format!("{:.0}%", dim * 100.0),
            &p,
            t,
            sf,
            apply_background_dim,
        ));
        let amb = s.config.glass_ambient;
        glass_rows.push(glass_slider_row(
            "set-glass-ambient",
            s.t("settings.glass_ambient").to_string(),
            s.t("settings.glass_ambient_desc").to_string(),
            amb,
            liditor_core::config::GLASS_AMBIENT_RANGE.0,
            liditor_core::config::GLASS_AMBIENT_RANGE.1,
            format!("{:.0}%", amb * 100.0),
            &p,
            t,
            sf,
            apply_glass_ambient,
        ));
    }
    if sf.modern && (show_glass_tuning || show_background) {
        let reset_label = s.t("settings.glass_reset").to_string();
        glass_rows.push(row_with(
            s.t("settings.glass_reset").to_string(),
            String::new(),
            ghost_button("set-glass-reset", reset_label, &|s: &mut App| {
                s.reset_glass_defaults();
                s.note = s.t("settings.glass_reset_done").to_string();
            }),
        ));
    }
    if show_vsync {
        glass_rows.push(row_toggle(
            "set-vsync",
            s.t("settings.vsync").to_string(),
            s.t("settings.vsync_desc").to_string(),
            on_off(s.config.vsync),
            s.config.vsync,
            &|s: &mut App| {
                s.config.vsync = !s.config.vsync;
                s.persist("vsync", if s.config.vsync { "true" } else { "false" });
                s.note = format!(
                    "{}: {} — {}",
                    s.t("settings.vsync"),
                    s.t(if s.config.vsync { "settings.on" } else { "settings.off" }),
                    s.t("settings.restart_hint")
                );
            },
        ));
    }
    if let Some(sec) = section(s.t("settings.glass_section").to_string(), String::new(), glass_rows) {
        sections.push(sec);
    }

    // -- Section: 字体 (presets, primary/fallback inputs, local fonts)
    if show_font {
        let mut font_rows: Vec<El> = Vec::new();
        let mut preset_grid = col().w_full().gap(4.0);
        let names: Vec<usize> = (0..liditor_core::config::MONO_NAMES.len()).collect();
        for chunk in names.chunks(3) {
            let mut row_fonts = row().w_full().gap(4.0);
            for &i in chunk {
                let label = liditor_core::config::MONO_NAMES[i];
                let active = s.mono == i;
                let mut b = el()
                    .key(format!("set-font-{label}"))
                    .role("button")
                    .label(label)
                    .h(26.0)
                    .grow(1.0)
                    .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                    .center()
                    .fill(if active { p.accent.alpha(if p.dark { 0.16 } else { 0.11 }) } else { p.text.alpha(0.04) })
                    .border(1.0, if active { p.accent } else { p.text.alpha(0.07) })
                    .hover_fill(if active { p.accent.alpha(if p.dark { 0.22 } else { 0.15 }) } else { p.text.alpha(0.08) })
                    .motion(rune::Spring::NONE)
                    .child(text(label).font(type_::SECTION).color(if active { p.accent } else { t.text_secondary }))
                    .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                        s.set_font_preset(i, tx);
                        s.persist("font", label);
                    });
                if sf.modern {
                    b = b.continuous_corners();
                }
                row_fonts = row_fonts.child(b);
            }
            for _ in chunk.len()..3 {
                row_fonts = row_fonts.child(el().grow(1.0));
            }
            preset_grid = preset_grid.child(row_fonts);
        }
        font_rows.push(block(s.t("settings.font").to_string(), String::new(), preset_grid));
        font_rows.push(block(
            s.t("settings.font_primary").to_string(),
            String::new(),
            text_input(&s.font_primary_input, type_::MONO_CAPTION)
                .key("font-primary-input")
                .single_line()
                .w_full()
                .h(28.0)
                .color(t.text)
                .placeholder(s.t("settings.font_primary_ph"), t.text_secondary)
                .on_edit(|s: &mut App| &mut s.font_primary_input)
                .on_input_change(|s: &mut App, tx: &mut Tx| {
                    let v = s.font_primary_input.text.trim().to_string();
                    s.config.font_primary = (!v.is_empty()).then(|| v.clone());
                    s.persist("font_primary", &v);
                    s.apply_editor_fonts(tx);
                }),
        ));
        font_rows.push(block(
            s.t("settings.font_fallback").to_string(),
            String::new(),
            text_input(&s.font_fallback_input, type_::MONO_CAPTION)
                .key("font-fallback-input")
                .single_line()
                .w_full()
                .h(28.0)
                .color(t.text)
                .placeholder(s.t("settings.font_fallback_ph"), t.text_secondary)
                .on_edit(|s: &mut App| &mut s.font_fallback_input)
                .on_input_change(|s: &mut App, tx: &mut Tx| {
                    let v = s.font_fallback_input.text.trim().to_string();
                    s.config.font_fallback = (!v.is_empty()).then(|| v.clone());
                    s.persist("font_fallback", &v);
                    s.apply_editor_fonts(tx);
                }),
        ));
        if !s.local_fonts.is_empty() {
            let mut fonts_list = col().w_full().gap(2.0);
            for (fi, font) in s.local_fonts.iter().take(120).enumerate() {
                let name = font.clone();
                let name_b = font.clone();
                fonts_list = fonts_list.child(
                    row()
                        .key(format!("font-local-{fi}"))
                        .w_full()
                        .h(24.0)
                        .items_center()
                        .gap(4.0)
                        .child(text(font).font(type_::SECTION).color(t.text).grow(1.0))
                        .child(
                            el()
                                .key(format!("font-local-primary-{fi}"))
                                .role("button")
                                .label(s.t("settings.font_use_primary"))
                                .h(20.0)
                                .padding(6.0)
                                .radius(4.0)
                                .center()
                                .fill(p.text.alpha(0.06))
                                .child(text(s.t("settings.font_use_primary")).font(type_::SECTION).color(t.text_secondary))
                                .on_press_tx(move |s: &mut App, tx: &mut Tx| s.set_font_primary(&name, tx)),
                        )
                        .child(
                            el()
                                .key(format!("font-local-fallback-{fi}"))
                                .role("button")
                                .label(s.t("settings.font_use_fallback"))
                                .h(20.0)
                                .padding(6.0)
                                .radius(4.0)
                                .center()
                                .fill(p.text.alpha(0.06))
                                .child(text(s.t("settings.font_use_fallback")).font(type_::SECTION).color(t.text_secondary))
                                .on_press_tx(move |s: &mut App, tx: &mut Tx| s.set_font_fallback(&name_b, tx)),
                        ),
                );
            }
            let toggle_label = s.t(if s.fonts_expanded { "settings.local_fonts_hide" } else { "settings.local_fonts_show" });
            let mut fonts_content = col().w_full().gap(6.0);
            if s.fonts_expanded {
                fonts_content = fonts_content.child(col().w_full().h(112.0).scroll(ScrollSpec { stick_bottom: false }).child(fonts_list));
            }
            fonts_content = fonts_content.child(
                row().w_full().justify_start().gap(6.0)
                    .child(
                        el()
                            .key("font-local-toggle")
                            .role("button")
                            .label(toggle_label)
                            .h(26.0)
                            .px(10.0)
                            .center()
                            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                            .fill(if sf.modern { p.text.alpha(0.06) } else { t.control_off })
                            .hover_fill(if sf.modern { p.text.alpha(0.12) } else { t.hover })
                            .motion(rune::Spring::NONE)
                            .child(text(toggle_label).font(type_::SECTION).color(t.text))
                            .on_press(|s: &mut App| s.fonts_expanded = !s.fonts_expanded),
                    )
                    .child(
                        el()
                            .key("font-clear-custom")
                            .role("button")
                            .label(s.t("settings.font_clear"))
                            .h(26.0)
                            .px(10.0)
                            .center()
                            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                            .fill(if sf.modern { p.text.alpha(0.06) } else { t.control_off })
                            .hover_fill(if sf.modern { p.text.alpha(0.12) } else { t.hover })
                            .motion(rune::Spring::NONE)
                            .child(text(s.t("settings.font_clear")).font(type_::SECTION).color(t.text_secondary))
                            .on_press_tx(|s: &mut App, tx: &mut Tx| s.set_font_preset(s.mono, tx)),
                    ),
            );
            font_rows.push(block(
                format!("{} ({})", s.t("settings.local_fonts"), s.local_fonts.len()),
                String::new(),
                fonts_content,
            ));
        }
        if let Some(sec) = section(s.t("settings.font").to_string(), String::new(), font_rows) {
            sections.push(sec);
        }
    }

    // ------------------------------------------------------------ editor

    let show_tree = hit(
        SettingsCat::Editor,
        &[
            "settings.tree_sort", "sort", "排序", "settings.tree_details", "details", "详情", "文件树", "大小", "size",
        ],
    );
    let show_behavior = hit(SettingsCat::Editor, &["settings.editor", "settings.behavior", "behavior", "行为", "vim", "wrap", "editor", "settings.snippets", "snippets", "片段"]);
    let show_tab = hit(SettingsCat::Editor, &["settings.tab_width", "tab", "制表符"]);
    let show_save = hit(
        SettingsCat::Editor,
        &[
            "settings.autosave", "autosave", "自动保存", "settings.trim_on_save", "trim", "修剪",
            "settings.insert_final_newline", "newline", "末尾", "settings.format_on_save", "format", "格式化", "格式",
        ],
    );
    let show_view = hit(
        SettingsCat::Editor,
        &[
            "settings.show_minimap", "minimap", "小地图", "地图", "settings.minimap_mode", "minimap_mode", "小地图样式", "代码轮廓", "粗横条", "bars", "code shape", "settings.indent_guides", "guides", "参考线",
            "settings.show_whitespace", "whitespace", "空白",
        ],
    );
    // 编辑与行为
    let mut edit_rows: Vec<El> = Vec::new();
    if show_behavior {
        edit_rows.push(row_toggle(
            "set-wrap",
            s.t("settings.word_wrap").to_string(),
            s.t("settings.word_wrap_desc").to_string(),
            on_off(s.wrap),
            s.wrap,
            &|s: &mut App| {
                s.wrap = !s.wrap;
                s.persist("wrap", if s.wrap { "true" } else { "false" });
            },
        ));
        edit_rows.push(row_toggle(
            "set-vim",
            s.t("settings.vim_mode").to_string(),
            s.t("settings.vim_desc").to_string(),
            on_off(s.vim),
            s.vim,
            &|s: &mut App| {
                s.vim = !s.vim;
                s.vim_mode = if s.vim { crate::vim_ops::VimMode::Normal } else { crate::vim_ops::VimMode::Insert };
                s.persist("vim", if s.vim { "true" } else { "false" });
            },
        ));
        edit_rows.push(row_toggle(
            "set-snippets",
            s.t("settings.snippets").to_string(),
            s.t("settings.snippets_desc").to_string(),
            on_off(s.config.snippets),
            s.config.snippets,
            &|s: &mut App| {
                s.config.snippets = !s.config.snippets;
                s.persist("snippets", if s.config.snippets { "true" } else { "false" });
            },
        ));
    }
    if show_tab {
        let step_btn = |key: &'static str, label: &'static str, delta: isize| -> El {
            el()
                .key(key)
                .role("button")
                .label(label)
                .size(28.0, 26.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.06) } else { t.control_off })
                .hover_fill(if sf.modern { p.text.alpha(0.12) } else { t.hover })
                .motion(rune::Spring::NONE)
                .child(text(label).font(type_::SECTION).color(t.text))
                .on_press(move |s: &mut App| {
                    let next = (s.config.tab_width as isize + delta).clamp(1, 8) as usize;
                    if next != s.config.tab_width {
                        s.config.tab_width = next;
                        s.persist("tab_width", &next.to_string());
                    }
                })
        };
        let tab_value = format!("{}", s.config.tab_width);
        let tab_ctl = row().items_center().gap(4.0)
            .child(step_btn("set-tab-dec", "−", -1))
            .child(
                el()
                    .key("set-tab-value")
                    .label(&tab_value)
                    .w(40.0)
                    .h(26.0)
                    .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                    .center()
                    .fill(p.text.alpha(0.04))
                    .child(text(&tab_value).font(type_::SECTION).color(t.text)),
            )
            .child(step_btn("set-tab-inc", "+", 1));
        edit_rows.push(row_with(
            s.t("settings.tab_width").to_string(),
            s.t("settings.tab_width_desc").to_string(),
            tab_ctl,
        ));
    }
    if let Some(sec) = section(s.t("settings.editor").to_string(), String::new(), edit_rows) {
        sections.push(sec);
    }
    // 保存
    let mut save_rows: Vec<El> = Vec::new();
    if show_save {
        let autosave_state = s.t(match s.config.auto_save {
            liditor_core::config::AutoSaveMode::Off => "settings.autosave.off",
            liditor_core::config::AutoSaveMode::AfterDelay => "settings.autosave.afterDelay",
            liditor_core::config::AutoSaveMode::OnFocusChange => "settings.autosave.onFocusChange",
        })
        .to_string();
        save_rows.push(row_toggle(
            "set-autosave",
            s.t("settings.autosave").to_string(),
            s.t("settings.autosave_desc").to_string(),
            autosave_state,
            s.config.auto_save != liditor_core::config::AutoSaveMode::Off,
            &|s: &mut App| {
                s.config.auto_save = match s.config.auto_save {
                    liditor_core::config::AutoSaveMode::Off => liditor_core::config::AutoSaveMode::AfterDelay,
                    liditor_core::config::AutoSaveMode::AfterDelay => liditor_core::config::AutoSaveMode::OnFocusChange,
                    liditor_core::config::AutoSaveMode::OnFocusChange => liditor_core::config::AutoSaveMode::Off,
                };
                s.persist("auto_save", s.config.auto_save.name());
            },
        ));
        save_rows.push(row_toggle(
            "set-format-save",
            s.t("settings.format_on_save").to_string(),
            s.t("settings.format_on_save_desc").to_string(),
            on_off(s.config.format_on_save),
            s.config.format_on_save,
            &|s: &mut App| {
                s.config.format_on_save = !s.config.format_on_save;
                s.persist("format_on_save", if s.config.format_on_save { "true" } else { "false" });
            },
        ));
        save_rows.push(row_toggle(
            "set-trim",
            s.t("settings.trim_on_save").to_string(),
            s.t("settings.trim_desc").to_string(),
            on_off(s.config.trim_on_save),
            s.config.trim_on_save,
            &|s: &mut App| {
                s.config.trim_on_save = !s.config.trim_on_save;
                s.persist("trim_on_save", if s.config.trim_on_save { "true" } else { "false" });
            },
        ));
        save_rows.push(row_toggle(
            "set-final-newline",
            s.t("settings.insert_final_newline").to_string(),
            s.t("settings.final_newline_desc").to_string(),
            on_off(s.config.insert_final_newline),
            s.config.insert_final_newline,
            &|s: &mut App| {
                s.config.insert_final_newline = !s.config.insert_final_newline;
                s.persist("insert_final_newline", if s.config.insert_final_newline { "true" } else { "false" });
            },
        ));
    }
    if let Some(sec) = section(s.t("settings.save_section").to_string(), String::new(), save_rows) {
        sections.push(sec);
    }
    // 显示
    let mut view_rows: Vec<El> = Vec::new();
    if show_view {
        view_rows.push(row_toggle(
            "set-guides",
            s.t("settings.indent_guides").to_string(),
            s.t("settings.guides_desc").to_string(),
            on_off(s.config.indent_guides),
            s.config.indent_guides,
            &|s: &mut App| {
                s.config.indent_guides = !s.config.indent_guides;
                s.persist("indent_guides", if s.config.indent_guides { "true" } else { "false" });
            },
        ));
        view_rows.push(row_toggle(
            "set-whitespace",
            s.t("settings.show_whitespace").to_string(),
            s.t("settings.whitespace_desc").to_string(),
            on_off(s.config.show_whitespace),
            s.config.show_whitespace,
            &|s: &mut App| {
                s.config.show_whitespace = !s.config.show_whitespace;
                s.persist("show_whitespace", if s.config.show_whitespace { "true" } else { "false" });
            },
        ));
        view_rows.push(row_toggle(
            "set-minimap",
            s.t("settings.show_minimap").to_string(),
            s.t("settings.minimap_desc").to_string(),
            on_off(s.config.show_minimap),
            s.config.show_minimap,
            &|s: &mut App| {
                s.config.show_minimap = !s.config.show_minimap;
                s.minimap_hover = None;
                s.persist("show_minimap", if s.config.show_minimap { "true" } else { "false" });
            },
        ));
        view_rows.push(row_with(
            s.t("settings.minimap_mode").to_string(),
            s.t("settings.minimap_style_desc").to_string(),
            segmented(vec![
                (
                    "set-minimap-bars".to_string(),
                    s.t("settings.minimap_bars").to_string(),
                    s.config.minimap_mode == liditor_core::config::MinimapMode::Bars,
                    Box::new(|s: &mut App| {
                        s.config.minimap_mode = liditor_core::config::MinimapMode::Bars;
                        s.persist("minimap_mode", "bars");
                    }),
                ),
                (
                    "set-minimap-code".to_string(),
                    s.t("settings.minimap_code").to_string(),
                    s.config.minimap_mode == liditor_core::config::MinimapMode::Code,
                    Box::new(|s: &mut App| {
                        s.config.minimap_mode = liditor_core::config::MinimapMode::Code;
                        s.persist("minimap_mode", "code");
                    }),
                ),
            ]),
        ));
    }
    if let Some(sec) = section(s.t("settings.display_section").to_string(), String::new(), view_rows) {
        sections.push(sec);
    }
    // 文件树
    let mut tree_rows: Vec<El> = Vec::new();
    if show_tree {
        let sort_state = s
            .t(match s.config.tree_sort {
                liditor_core::config::TreeSort::Name => "settings.tree_sort.name",
                liditor_core::config::TreeSort::Modified => "settings.tree_sort.modified",
            })
            .to_string();
        tree_rows.push(row_toggle(
            "set-tree-sort",
            s.t("settings.tree_sort").to_string(),
            s.t("settings.tree_sort_desc").to_string(),
            sort_state,
            s.config.tree_sort == liditor_core::config::TreeSort::Modified,
            &|s: &mut App| {
                s.config.tree_sort = match s.config.tree_sort {
                    liditor_core::config::TreeSort::Name => liditor_core::config::TreeSort::Modified,
                    liditor_core::config::TreeSort::Modified => liditor_core::config::TreeSort::Name,
                };
                s.persist("tree_sort", s.config.tree_sort.name());
            },
        ));
        tree_rows.push(row_toggle(
            "set-tree-details",
            s.t("settings.tree_details").to_string(),
            s.t("settings.tree_details_desc").to_string(),
            on_off(s.config.tree_details),
            s.config.tree_details,
            &|s: &mut App| {
                s.config.tree_details = !s.config.tree_details;
                s.persist("tree_details", if s.config.tree_details { "true" } else { "false" });
            },
        ));
    }
    if let Some(sec) = section(s.t("settings.tree_section").to_string(), String::new(), tree_rows) {
        sections.push(sec);
    }

    // ------------------------------------------------------------ markdown

    if hit(
        SettingsCat::Markdown,
        &["settings.markdown", "markdown", "md", "预览", "preview", "双栏", "上下", "split", "live", "stack", "预览编辑", "mermaid", "latex", "公式", "图表"],
    ) {
        let mut rows: Vec<El> = Vec::new();
        let modes = MarkdownMode::ALL;
        let mut grid = col().w_full().gap(6.0);
        for chunk in modes.chunks(2) {
            let mut r = row().w_full().gap(6.0);
            for &mode in chunk {
                let title = theme::md_mode_label(s.lang, mode).to_string();
                let desc = tr(s.lang, match mode {
                    MarkdownMode::Preview => "md.mode_preview_desc",
                    MarkdownMode::Source => "md.mode_source_desc",
                    MarkdownMode::Live => "md.mode_live_desc",
                    MarkdownMode::Split => "md.mode_split_desc",
                })
                .to_string();
                r = r.child(choice(
                    format!("set-md-{}", mode.name()),
                    title,
                    desc,
                    s.md_mode == mode,
                    Box::new(move |s: &mut App| s.set_md_mode(mode)),
                ));
            }
            if chunk.len() == 1 {
                r = r.child(el().grow(1.0));
            }
            grid = grid.child(r);
        }
        rows.push(block(s.t("settings.md_hint").to_string(), String::new(), grid));
        if let Some(sec) = section(s.t("settings.markdown").to_string(), String::new(), rows) {
            sections.push(sec);
        }
    }

    // ------------------------------------------------------------ git & lsp

    let show_git = hit(
        SettingsCat::Git,
        &[
            "settings.git_section", "git", "blame", "gutter", "变更条", "仓库", "分支", "git_blame",
            "git_gutter_marks", "git_program", "git.exe", "源代码管理", "source control",
        ],
    );
    let show_lsp = hit(
        SettingsCat::Git,
        &[
            "settings.lsp", "lsp", "语言服务器", "语言服务", "服务器", "language server", "clangd",
            "pyright", "rust-analyzer", "typescript", "gopls", "pylsp", "solargraph", "taplo", "python",
            "rust", "ruby", "lua", "matlab", "shell", "compile_commands", "off", "自定义", "内置",
            "lsp_enabled", "[lsp]",
        ],
    );

    let action_btn = |key: String, label: String, f: Box<dyn Fn(&mut App)>| -> El {
        let mut b = el()
            .key(key)
            .role("button")
            .label(&label)
            .h(24.0)
            .px(8.0)
            .center()
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if sf.modern { p.text.alpha(0.06) } else { t.control_off })
            .hover_fill(if sf.modern { p.text.alpha(0.12) } else { t.hover })
            .motion(rune::Spring::NONE)
            .child(text(&label).font(type_::SECTION).color(t.text))
            .on_press(move |s: &mut App| f(s));
        if sf.modern {
            b = b.continuous_corners();
        }
        b
    };
    let open_config_btn = |key: &'static str, label: String| -> El {
        let mut b = el()
            .key(key)
            .role("button")
            .label(&label)
            .h(24.0)
            .px(8.0)
            .center()
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if sf.modern { p.text.alpha(0.06) } else { t.control_off })
            .hover_fill(if sf.modern { p.text.alpha(0.12) } else { t.hover })
            .motion(rune::Spring::NONE)
            .child(text(&label).font(type_::SECTION).color(t.text))
            .on_press_tx(|s: &mut App, tx: &mut Tx| {
                s.settings_open = false;
                s.run_command("open config file", tx);
            });
        if sf.modern {
            b = b.continuous_corners();
        }
        b
    };

    if show_git {
        let open_label = s.t("settings.lsp_open_config").to_string();
        let status_desc = if s.git.is_repo {
            let branch = s.git.branch.clone().unwrap_or_else(|| "HEAD".to_string());
            let staged = s.git.files.iter().filter(|f| f.staged()).count();
            let unstaged = s.git.files.iter().filter(|f| f.unstaged()).count();
            format!(
                "{} {} · {} {} · {} {}",
                s.t("settings.git_branch"),
                branch,
                s.t("settings.git_staged"),
                staged,
                s.t("settings.git_unstaged"),
                unstaged
            )
        } else {
            s.t("settings.git_not_repo").to_string()
        };
        let status_ctl = row()
            .items_center()
            .gap(6.0)
            .child(action_btn(
                "set-git-refresh".to_string(),
                s.t("settings.git_refresh").to_string(),
                Box::new(|s: &mut App| {
                    s.force_git_refresh();
                    s.note = s.t("settings.git_refreshed").to_string();
                }),
            ))
            .child(open_config_btn("git-open-config", open_label.clone()));
        let program_input = text_input(&s.git_program_input, type_::MONO_CAPTION)
            .key("git-program-input")
            .single_line()
            .w_full()
            .h(28.0)
            .px(8.0)
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if sf.modern { p.bg.alpha(if p.dark { 0.45 } else { 0.60 }) } else { t.bg })
            .border(1.0, p.text.alpha(if sf.modern { 0.12 } else { 0.18 }))
            .focus_border(p.accent)
            .color(t.text)
            .placeholder(s.t("settings.git_program_ph"), t.text_secondary)
            .on_edit(|s: &mut App| &mut s.git_program_input)
            .on_input_change(|s: &mut App, _tx: &mut Tx| {
                let v = s.git_program_input.text.trim().to_string();
                s.config.git_program = (!v.is_empty()
                    && !v.eq_ignore_ascii_case("auto")
                    && !v.eq_ignore_ascii_case("default"))
                .then(|| v.clone());
                s.persist("git_program", &v);
                crate::git::set_git_program(s.config.git_program.as_deref());
                s.force_git_refresh();
            });
        let git_rows = vec![
            row_with(s.t("settings.git_status").to_string(), status_desc, status_ctl),
            row_toggle(
                "set-git-blame",
                s.t("settings.git_blame").to_string(),
                s.t("settings.git_blame_desc").to_string(),
                on_off(s.config.git_blame),
                s.config.git_blame,
                &|s: &mut App| {
                    s.config.git_blame = !s.config.git_blame;
                    s.persist("git_blame", if s.config.git_blame { "true" } else { "false" });
                    s.blame_key = None;
                },
            ),
            row_toggle(
                "set-git-marks",
                s.t("settings.git_marks").to_string(),
                s.t("settings.git_marks_desc").to_string(),
                on_off(s.config.git_gutter_marks),
                s.config.git_gutter_marks,
                &|s: &mut App| {
                    s.config.git_gutter_marks = !s.config.git_gutter_marks;
                    s.persist("git_gutter_marks", if s.config.git_gutter_marks { "true" } else { "false" });
                },
            ),
            block(s.t("settings.git_program").to_string(), s.t("settings.git_program_desc").to_string(), program_input),
            block(
                s.t("settings.git_howto_title").to_string(),
                String::new(),
                text(s.t("settings.git_howto")).font(type_::SECTION).color(t.text_secondary.alpha(0.9)),
            ),
        ];
        if let Some(sec) = section(s.t("settings.git_section").to_string(), s.t("settings.git_desc").to_string(), git_rows) {
            sections.push(sec);
        }
    }

    if show_lsp {
        let running = format!("{}: {}", s.t("settings.lsp_running"), s.lsp.len());
        let lang_label = |name: &str| -> String {
            match name {
                "shellscript" => {
                    if s.is_zh() { "Shell 脚本".to_string() } else { "Shell Script".to_string() }
                }
                "c" => "C".into(),
                "cpp" => "C++".into(),
                "python" => "Python".into(),
                "rust" => "Rust".into(),
                "javascript" => "JavaScript".into(),
                "typescript" => "TypeScript".into(),
                "go" => "Go".into(),
                "lua" => "Lua".into(),
                "ruby" => "Ruby".into(),
                "matlab" => "MATLAB".into(),
                "json" => "JSON".into(),
                "yaml" => "YAML".into(),
                "toml" => "TOML".into(),
                other => other.to_string(),
            }
        };
        let join_cmd = |prog: &str, args: &[String]| -> String {
            if args.is_empty() { prog.to_string() } else { format!("{prog} {}", args.join(" ")) }
        };
        let mut lsp_rows: Vec<El> = Vec::new();
        lsp_rows.push(row_toggle(
            "set-lsp",
            s.t("settings.lsp_enabled").to_string(),
            format!("{} · {}", s.t("settings.lsp_enabled_desc"), running),
            on_off(s.config.lsp_enabled),
            s.config.lsp_enabled,
            &|s: &mut App| {
                s.config.lsp_enabled = !s.config.lsp_enabled;
                s.persist("lsp_enabled", if s.config.lsp_enabled { "true" } else { "false" });
                if s.config.lsp_enabled {
                    s.lsp_tried.clear();
                }
            },
        ));
        if liditor_core::config::env_any(&["LIDITOR_LSP", "EDITOR_LSP"]).is_some() {
            lsp_rows.push(block(
                s.t("settings.lsp_env_title").to_string(),
                s.t("settings.lsp_env_notice").to_string(),
                el().size(0.0, 0.0),
            ));
        }

        // Built-in language servers and their live status.
        let mut lang_list = col().w_full().gap(0.0);
        for l in liditor_lsp::lang::LANGS.iter() {
            let name = l.name;
            let exts = l.exts;
            let ext0 = exts.first().copied().unwrap_or("");
            let entry = s.config.lsp_entry(name, ext0, exts);
            let disabled = matches!(entry, Some(None));
            let (cmd_text, is_custom) = match &entry {
                Some(Some((prog, args))) => (join_cmd(prog, args), true),
                Some(None) => (String::new(), false),
                None => {
                    let cmds: Vec<String> = l
                        .servers
                        .iter()
                        .map(|(p, a)| {
                            let args: Vec<String> = a.iter().map(|s| s.to_string()).collect();
                            join_cmd(p, &args)
                        })
                        .collect();
                    (cmds.join(" / "), false)
                }
            };
            let installed = match &entry {
                Some(Some((prog, _))) => liditor_lsp::lang::resolve(prog).is_some(),
                Some(None) => false,
                None => l.servers.iter().any(|(p, _)| liditor_lsp::lang::resolve(p).is_some()),
            };
            let running_name = s
                .lsp
                .iter()
                .find(|c| c.lang == name || (matches!(name, "c" | "cpp") && matches!(c.lang.as_str(), "c" | "cpp")))
                .map(|c| c.name.clone());
            let state_text = if disabled {
                s.t("settings.lsp_state_off").to_string()
            } else if let Some(server) = &running_name {
                format!("{}: {server}", s.t("settings.lsp_running_one"))
            } else if installed {
                s.t("settings.lsp_state_idle").to_string()
            } else {
                s.t("settings.lsp_state_missing").to_string()
            };
            let desc = if disabled {
                state_text
            } else {
                format!(
                    "{}: {} · {}",
                    if is_custom { s.t("settings.lsp_custom_prefix") } else { s.t("settings.lsp_default") },
                    cmd_text,
                    state_text
                )
            };
            let title = format!(
                "{}  {}",
                lang_label(name),
                exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ")
            );
            let lang_on = !disabled;
            let state = on_off(lang_on);
            let label = format!("{title}: {state}");
            let row_el = row()
                .key(format!("lsp-lang-{name}"))
                .role("button")
                .label(label)
                .w_full()
                .min_h(36.0)
                .items_center()
                .gap(14.0)
                .pl(12.0)
                .pr(12.0)
                .pt(4.0)
                .pb(4.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .fill(p.text.alpha(0.0))
                .hover_fill(p.text.alpha(0.045))
                .motion(rune::Spring::NONE)
                .child(row_label(title, desc))
                .child(switch(lang_on))
                .on_press(move |s: &mut App| {
                    let cur = s.config.lsp_entry(name, ext0, exts);
                    let existing_key = s
                        .config
                        .lsp
                        .iter()
                        .find(|e| {
                            let k = e.key.trim_start_matches('.');
                            k.eq_ignore_ascii_case(name) || exts.iter().any(|x| k.eq_ignore_ascii_case(x))
                        })
                        .map(|e| e.key.clone());
                    let key = existing_key.unwrap_or_else(|| name.to_string());
                    match cur {
                        Some(None) => s.set_lsp_override(&key, None),
                        _ => s.set_lsp_override(&key, Some("off")),
                    }
                    s.note = s.t("settings.lsp_saved").to_string();
                });
            lang_list = lang_list.child(row_el);
        }
        lsp_rows.push(block(
            s.t("settings.lsp_builtin").to_string(),
            s.t("settings.lsp_builtin_desc").to_string(),
            lang_list,
        ));

        // Custom `[lsp]` entries: list, edit/delete, add form.
        let entries = s.config.lsp.clone();
        let mut entry_list = col().w_full().gap(2.0);
        if entries.is_empty() {
            entry_list = entry_list.child(
                text(s.t("settings.lsp_empty")).key("lsp-empty")
                    .font(type_::SECTION)
                    .color(t.text_secondary.alpha(0.8)),
            );
        } else {
            for (i, e) in entries.iter().enumerate() {
                let cmd = if e.args.is_empty() {
                    e.program.clone()
                } else {
                    format!("{} {}", e.program, e.args.join(" "))
                };
                let status = if e.program.eq_ignore_ascii_case("off") {
                    s.t("settings.lsp_state_off").to_string()
                } else if liditor_lsp::lang::resolve(&e.program).is_some() {
                    s.t("settings.lsp_state_idle").to_string()
                } else {
                    s.t("settings.lsp_state_missing").to_string()
                };
                let desc = format!("{cmd} · {status}");
                let key_edit = e.key.clone();
                let cmd_edit = e.program.clone();
                let args_edit = e.args.join(" ");
                let key_del = e.key.clone();
                let edit_label = s.t("settings.lsp_edit").to_string();
                let del_label = s.t("settings.lsp_remove").to_string();
                let edit_btn = action_btn(
                    format!("lsp-edit-{i}"),
                    edit_label,
                    Box::new(move |s: &mut App| {
                        App::set_input_text(&mut s.lsp_key_input, &key_edit);
                        let full = if args_edit.is_empty() {
                            cmd_edit.clone()
                        } else {
                            format!("{cmd_edit} {args_edit}")
                        };
                        App::set_input_text(&mut s.lsp_cmd_input, &full);
                        s.lsp_form_error.clear();
                    }),
                );
                let del_btn = action_btn(
                    format!("lsp-remove-{i}"),
                    del_label,
                    Box::new(move |s: &mut App| {
                        s.set_lsp_override(&key_del, None);
                        s.note = s.t("settings.lsp_saved").to_string();
                    }),
                );
                let row_el = row()
                    .key(format!("lsp-entry-{i}"))
                    .w_full()
                    .min_h(34.0)
                    .items_center()
                    .gap(6.0)
                    .pl(12.0)
                    .pr(12.0)
                    .pt(3.0)
                    .pb(3.0)
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(1.0)
                            .child(text(&e.key).font(type_::MONO_CAPTION).color(t.text))
                            .child(text(desc).font(type_::SECTION).color(t.text_secondary.alpha(0.9))),
                    )
                    .child(edit_btn)
                    .child(del_btn);
                entry_list = entry_list.child(row_el);
            }
        }
        let entry_list = entry_list.key("lsp-entries");
        let key_input = text_input(&s.lsp_key_input, type_::MONO_CAPTION)
            .key("lsp-key-input")
            .single_line()
            .w(170.0)
            .h(28.0)
            .px(8.0)
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if sf.modern { p.bg.alpha(if p.dark { 0.45 } else { 0.60 }) } else { t.bg })
            .border(1.0, p.text.alpha(if sf.modern { 0.12 } else { 0.18 }))
            .focus_border(p.accent)
            .color(t.text)
            .placeholder(s.t("settings.lsp_key_ph"), t.text_secondary)
            .on_edit(|s: &mut App| &mut s.lsp_key_input)
            .on_input_change(|s: &mut App, _tx: &mut Tx| s.lsp_form_error.clear());
        let cmd_input = text_input(&s.lsp_cmd_input, type_::MONO_CAPTION)
            .key("lsp-cmd-input")
            .single_line()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h(28.0)
            .px(8.0)
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if sf.modern { p.bg.alpha(if p.dark { 0.45 } else { 0.60 }) } else { t.bg })
            .border(1.0, p.text.alpha(if sf.modern { 0.12 } else { 0.18 }))
            .focus_border(p.accent)
            .color(t.text)
            .placeholder(s.t("settings.lsp_cmd_ph"), t.text_secondary)
            .on_edit(|s: &mut App| &mut s.lsp_cmd_input)
            .on_input_change(|s: &mut App, _tx: &mut Tx| s.lsp_form_error.clear());
        let mut add_btn = el()
            .key("lsp-add")
            .role("button")
            .label(s.t("settings.lsp_add"))
            .h(28.0)
            .px(10.0)
            .center()
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(p.accent)
            .hover_fill(p.accent.alpha(0.88))
            .motion(rune::Spring::NONE)
            .child(text(s.t("settings.lsp_add")).font(type_::SECTION).color(p.bg))
            .on_press(|s: &mut App| {
                let key = s.lsp_key_input.text.trim().trim_start_matches('.').to_string();
                let cmd = s.lsp_cmd_input.text.trim().to_string();
                if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                    s.lsp_form_error = s.t("settings.lsp_err_key").to_string();
                    return;
                }
                if cmd.is_empty() {
                    s.lsp_form_error = s.t("settings.lsp_err_cmd").to_string();
                    return;
                }
                s.set_lsp_override(&key, Some(&cmd));
                App::set_input_text(&mut s.lsp_key_input, "");
                App::set_input_text(&mut s.lsp_cmd_input, "");
                s.lsp_form_error.clear();
                s.note = s.t("settings.lsp_saved").to_string();
            });
        if sf.modern {
            add_btn = add_btn.continuous_corners();
        }
        let form = row()
            .key("lsp-form")
            .w_full()
            .items_center()
            .gap(6.0)
            .child(key_input)
            .child(cmd_input)
            .child(add_btn);
        let mut custom_body = col().w_full().gap(6.0).child(entry_list).child(form);
        if !s.lsp_form_error.is_empty() {
            custom_body = custom_body
                .child(text(s.lsp_form_error.clone()).key("lsp-form-error").font(type_::SECTION).color(p.error));
        }
        let custom_body = custom_body.child(
            row()
                .key("lsp-actions")
                .w_full()
                .items_center()
                .gap(6.0)
                .child(action_btn(
                    "lsp-retry".to_string(),
                    s.t("settings.lsp_retry").to_string(),
                    Box::new(|s: &mut App| {
                        s.lsp_tried.clear();
                        s.note = s.t("settings.lsp_retried").to_string();
                    }),
                ))
                .child(open_config_btn("lsp-open-config", s.t("settings.lsp_open_config").to_string())),
        );
        lsp_rows.push(block(
            s.t("settings.lsp_custom").to_string(),
            s.t("settings.lsp_custom_desc").to_string(),
            custom_body,
        ));
        lsp_rows.push(block(
            s.t("settings.lsp_howto_title").to_string(),
            String::new(),
            text(s.t("settings.lsp_howto")).font(type_::SECTION).color(t.text_secondary.alpha(0.9)),
        ));
        if let Some(sec) = section(s.t("settings.lsp").to_string(), s.t("settings.lsp_desc").to_string(), lsp_rows) {
            sections.push(sec);
        }
    }

    // ------------------------------------------------------------ keys

    if hit(SettingsCat::Keys, &["settings.keys", "key", "键位", "快捷键", "keybinding", "help", "帮助", "settings.keyboard", "settings.keymap"]) {
        let rows = vec![
            row_with(
                s.t("settings.keymap").to_string(),
                String::new(),
                ghost_button("set-keymap", s.t("settings.open_tool").to_string(), &|s: &mut App| s.key_map_open = true),
            ),
            row_with(
                s.t("settings.keyboard").to_string(),
                String::new(),
                ghost_button("set-help", s.t("settings.open_tool").to_string(), &|s: &mut App| s.help_open = true),
            ),
        ];
        if let Some(sec) = section(s.t("settings.keys").to_string(), s.t("settings.keymap_desc").to_string(), rows) {
            sections.push(sec);
        }
    }

    // ------------------------------------------------------------ modules overview

    if hit(
        SettingsCat::All,
        &["settings.modules", "模块", "module", "modules", "总览", "overview", "功能开关"],
    ) {
        let rows = vec![
            row_toggle(
                "mod-git-blame",
                s.t("settings.git_blame").to_string(),
                String::new(),
                on_off(s.config.git_blame),
                s.config.git_blame,
                &|s: &mut App| {
                    s.config.git_blame = !s.config.git_blame;
                    s.persist("git_blame", if s.config.git_blame { "true" } else { "false" });
                    s.blame_key = None;
                },
            ),
            row_toggle(
                "mod-git-marks",
                s.t("settings.git_marks").to_string(),
                String::new(),
                on_off(s.config.git_gutter_marks),
                s.config.git_gutter_marks,
                &|s: &mut App| {
                    s.config.git_gutter_marks = !s.config.git_gutter_marks;
                    s.persist("git_gutter_marks", if s.config.git_gutter_marks { "true" } else { "false" });
                },
            ),
            row_toggle(
                "mod-lsp",
                s.t("settings.lsp_enabled").to_string(),
                String::new(),
                on_off(s.config.lsp_enabled),
                s.config.lsp_enabled,
                &|s: &mut App| {
                    s.config.lsp_enabled = !s.config.lsp_enabled;
                    s.persist("lsp_enabled", if s.config.lsp_enabled { "true" } else { "false" });
                    if s.config.lsp_enabled {
                        s.lsp_tried.clear();
                    }
                },
            ),
            row_toggle(
                "mod-file-icons",
                s.t("settings.file_icons").to_string(),
                String::new(),
                on_off(s.config.file_icons),
                s.config.file_icons,
                &|s: &mut App| {
                    s.config.file_icons = !s.config.file_icons;
                    s.persist("file_icons", if s.config.file_icons { "true" } else { "false" });
                },
            ),
            row_toggle(
                "mod-glass",
                s.t("settings.glass").to_string(),
                s.t("settings.modules_hint").to_string(),
                on_off(s.config.glass_effects),
                s.config.glass_effects,
                &|s: &mut App| s.toggle_glass_effects(),
            ),
        ];
        if let Some(sec) = section(s.t("settings.modules").to_string(), s.t("settings.modules_desc").to_string(), rows) {
            sections.push(sec);
        }
    }

    if searching && sections.is_empty() {
        sections.push(
            col().key("settings-no-match").w_full().padding(16.0).child(
                text(s.t("settings.no_match")).font(type_::LABEL).color(t.text_secondary),
            ),
        );
    }
    let mut body = col().w_full().gap(4.0).padding(2.0);
    for sec in sections {
        body = body.child(sec);
    }

    // ---------------------------------------------------------------- chrome

    let search = text_input(&s.settings_search, type_::MONO_CAPTION)
        .key("settings-search")
        .single_line()
        .w_full()
        .h(30.0)
        .px(9.0)
        .radius(if sf.modern { sf.radius_xs } else { 4.0 })
        .fill(if sf.modern { p.bg.alpha(if p.dark { 0.45 } else { 0.60 }) } else { t.bg })
        .border(1.0, p.text.alpha(if sf.modern { 0.12 } else { 0.18 }))
        .focus_border(p.accent)
        .color(t.text)
        .placeholder(s.t("settings.search_placeholder"), t.text_secondary)
        .on_edit(|s: &mut App| &mut s.settings_search);

    let modal_w = (view_w - 48.0).clamp(560.0, 920.0).min((view_w - 16.0).max(300.0));
    let modal_h = (view_h - 44.0).clamp(380.0, 720.0).min((view_h - 16.0).max(240.0));
    let modal_x = ((view_w - modal_w) * 0.5).max(0.0);
    let modal_y = ((view_h - modal_h) * 0.5).max(0.0);
    let nav_w = if modal_w < 640.0 { 136.0 } else { 184.0 };
    let glass = sf.modern && s.glass_on();
    let panel_radius = if sf.modern { sf.radius + 4.0 } else { 8.0 };
    let mut panel = col()
        .key("settings")
        .absolute(modal_x, modal_y)
        .w(modal_w)
        .h(modal_h)
        .radius(panel_radius);
    panel = crate::views::glass_card(
        panel,
        s,
        &p,
        panel_radius,
        p.surface,
        0.66,
        1.7,
        if glass { 34.0 } else { 20.0 },
        if glass { 72.0 } else { 40.0 },
        t.card,
        t.card_border,
    )
    .instant_changes();

    // ---- left navigation column
    let mut nav = col().w(nav_w).h_full().shrink().padding(14.0).gap(3.0);
    nav = if sf.modern {
        nav.fill(p.bg.alpha(if glass { s.glass_fill_alpha(0.26) } else { 0.35 }))
    } else {
        nav.fill(t.bg)
    };
    nav = nav.child(
        row().w_full().items_center().gap(9.0).padding(4.0).pb(8.0)
            .child(crate::views::brand_mark(30.0, s))
            .child(text(s.t("settings.title")).font(type_::TITLE).color(t.text)),
    );
    nav = nav.child(search).child(el().w_full().h(6.0));
    for cat in SettingsCat::ALL {
        let active = s.settings_cat == cat && !searching;
        let label = s.t(cat.label_key());
        let icon = match cat {
            SettingsCat::All => &icons::LAYERS,
            SettingsCat::Appearance => &icons::PALETTE,
            SettingsCat::Editor => &icons::SLIDERS,
            SettingsCat::Markdown => &icons::MARKDOWN,
            SettingsCat::Git => &icons::BRANCH,
            SettingsCat::Keys => &icons::KEYBOARD,
        };
        let mut item = row()
            .key(format!("set-cat-{}", cat.id()))
            .role("button")
            .label(label)
            .w_full()
            .h(30.0)
            .items_center()
            .gap(8.0)
            .pl(6.0)
            .pr(8.0)
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if active { p.accent.alpha(if p.dark { 0.20 } else { 0.13 }) } else { p.accent.alpha(0.0) })
            .hover_fill(if active { p.accent.alpha(if p.dark { 0.26 } else { 0.17 }) } else { p.text.alpha(0.07) })
            .motion(rune::Spring::NONE)
            .child(el().w(2.5).h(14.0).radius(1.0).fill(if active { p.accent } else { p.accent.alpha(0.0) }))
            .child(el().w(17.0).h(17.0).center().child(rune::icon(icon, 15.0).color(if active { p.accent } else { t.text_secondary })))
            .child(text(label).font(type_::SECTION).color(if active { p.accent } else { t.text }).grow(1.0))
            .on_press(move |s: &mut App| {
                s.settings_cat = cat;
                if !s.settings_search.text.is_empty() {
                    s.settings_search.set_selection(0, s.settings_search.text.len());
                    s.settings_search.insert("");
                }
            });
        if sf.modern {
            item = item.continuous_corners();
        }
        nav = nav.child(item);
    }
    nav = nav
        .child(el().w_full().grow(1.0))
        .child(
            row()
                .key("settings-about")
                .role("button")
                .label(s.t("about.title").to_string())
                .w_full()
                .h(30.0)
                .items_center()
                .gap(8.0)
                .pl(6.0)
                .pr(8.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .fill(p.text.alpha(0.0))
                .hover_fill(p.text.alpha(0.07))
                .motion(rune::Spring::NONE)
                .child(el().w(17.0).h(17.0).center().child(rune::icon(&icons::INFO, 15.0).color(t.text_secondary)))
                .child(text(s.t("about.title").to_string()).font(type_::SECTION).color(t.text).grow(1.0))
                .child(text(format!("v{}", env!("CARGO_PKG_VERSION"))).font(type_::MONO_CAPTION).color(t.text_secondary.alpha(0.65)))
                .on_press(|s: &mut App| {
                    s.settings_open = false;
                    s.about_open = true;
                }),
        )
        .child(
            col().w_full().gap(2.0).padding(6.0)
                .child(text("config.toml").font(type_::MONO_CAPTION).color(t.text_secondary.alpha(0.7)))
                .child(text(s.t("settings.persist_hint")).font(type_::SECTION).color(t.text_secondary.alpha(0.7))),
        );

    // ---- right content column
    let section_title = s.t(s.settings_cat.label_key());
    let mut header = row()
        .w_full()
        .items_center()
        .gap(6.0)
        .child(text(if searching { s.t("settings.title") } else { section_title }).font(type_::TITLE).color(t.text).grow(1.0));
    if theme_actions {
        header = header
            .child(ghost_button("theme-new", s.t("settings.theme_new").to_string(), &|s: &mut App| {
                let name = if s.is_zh() { "我的主题" } else { "My Theme" };
                s.create_theme_file(name);
            }))
            .child(
                el()
                    .key("theme-import")
                    .role("button")
                    .label(s.t("settings.theme_import"))
                    .h(26.0)
                    .px(10.0)
                    .center()
                    .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                    .fill(if sf.modern { p.text.alpha(0.06) } else { t.control_off })
                    .hover_fill(if sf.modern { p.text.alpha(0.12) } else { t.hover })
                    .motion(rune::Spring::NONE)
                    .child(text(s.t("settings.theme_import")).font(type_::SECTION).color(t.text))
                    .on_press_tx(|s: &mut App, tx: &mut Tx| {
                        crate::files::pick_theme_import(s, tx);
                    }),
            );
    }
    header = header.child(
        el()
            .key("settings-close")
            .role("button")
            .label(s.t("common.close"))
            .size(26.0, 26.0)
            .radius(if sf.modern { 13.0 } else { 5.0 })
            .center()
            .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
            .hover_fill(if sf.modern { p.text.alpha(0.14) } else { t.card })
            .motion(rune::Spring::NONE)
            .child(rune::icon(&rune_kit::glyphs::CLOSE, 13.0).color(t.text_secondary))
            .help(format!("{} (Esc)", s.t("common.close")))
            .on_press(|s: &mut App| s.settings_open = false),
    );
    let content = col()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .padding(16.0)
        .gap(8.0)
        .child(header)
        .child(
            col()
                .key("settings-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(col().w_full().gap(4.0).pt(2.0).pb(12.0).pr(6.0).child(body)),
        );

    panel
        .child(row().w_full().h_full().items_stretch().child(nav).child(el().w(1.0).h_full().fill(p.text.alpha(if sf.modern { 0.08 } else { 0.15 }))).child(content.grow(1.0)))
}

/// A labelled glass tuning row: title/description on the left, a draggable slider track and the
/// current formatted value on the right. Dragging updates the config live as you move.
#[allow(clippy::too_many_arguments)]
fn glass_slider_row(
    key: &str,
    title: String,
    desc: String,
    value: f32,
    min: f32,
    max: f32,
    shown: String,
    p: &liditor_ui::theme::Palette,
    t: &tok::Theme,
    sf: liditor_ui::theme::Surface,
    apply: fn(&mut App, f32),
) -> El {
    const TRACK_W: f32 = 150.0;
    let span = (max - min).max(1e-4);
    let frac = ((value - min) / span).clamp(0.0, 1.0);
    let mut track = el()
        .key(key)
        .role("slider")
        .label(format!("{title}: {shown}"))
        .w(TRACK_W)
        .h(22.0)
        .child(el().pin(Some(0.0), Some(9.0), Some(0.0), None).h(4.0).radius(2.0).fill(p.text.alpha(0.14)))
        .child(el().pin(Some(0.0), Some(9.0), None, None).w((frac * TRACK_W).max(0.0)).h(4.0).radius(2.0).fill(p.accent))
        .child(
            el()
                .pin(Some((frac * TRACK_W - 7.0).clamp(0.0, TRACK_W - 14.0)), Some(4.0), None, None)
                .size(14.0, 14.0)
                .radius(7.0)
                .fill(p.accent)
                .border(2.0, p.surface),
        )
        .on_drag(move |s: &mut App, d: &mut rune::Drag, _tx: &mut Tx| {
            let denom = TRACK_W * s.view_scale.get().max(0.01);
            match d.phase {
                rune::Phase::Down => d.data = value,
                rune::Phase::Move => {
                    let v = (d.data + d.dx / denom * span).clamp(min, max);
                    apply(s, v);
                }
                rune::Phase::Up => {}
            }
        });
    if sf.modern {
        track = track.continuous_corners();
    }
    let ctl = row().items_center().gap(10.0)
        .child(track)
        .child(el().w(48.0).justify_end().child(text(shown).font(type_::SECTION).color(t.text_secondary)));
    row()
        .w_full()
        .min_h(40.0)
        .items_center()
        .gap(14.0)
        .pl(12.0)
        .pr(12.0)
        .pt(6.0)
        .pb(6.0)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(text(&title).font(type_::LABEL).color(t.text))
                .child(text(desc).font(type_::SECTION).color(t.text_secondary.alpha(0.85)).wrap()),
        )
        .child(ctl)
}

/// 毛玻璃模糊半径滑块回调：把值四舍五入并夹在 `GLASS_BLUR_RANGE` 合法区间内，若与当前值差超过 1e-3 则更新 `config.glass_blur`（界面下一帧立即变模糊度）并调用 `persist` 保注释写回 `config.toml`。
fn apply_glass_blur(s: &mut App, v: f32) {
    let v = v.round().clamp(liditor_core::config::GLASS_BLUR_RANGE.0, liditor_core::config::GLASS_BLUR_RANGE.1);
    if (s.config.glass_blur - v).abs() > 1e-3 {
        s.config.glass_blur = v;
        s.persist("glass_blur", &format!("{v:.1}"));
    }
}

fn apply_glass_tint(s: &mut App, v: f32) {
    let v = (v * 100.0).round() / 100.0;
    let v = v.clamp(liditor_core::config::GLASS_TINT_RANGE.0, liditor_core::config::GLASS_TINT_RANGE.1);
    if (s.config.glass_tint - v).abs() > 1e-3 {
        s.config.glass_tint = v;
        s.persist("glass_tint", &format!("{v:.2}"));
    }
}

fn apply_glass_highlight(s: &mut App, v: f32) {
    let v = (v * 100.0).round() / 100.0;
    let v = v.clamp(liditor_core::config::GLASS_HIGHLIGHT_RANGE.0, liditor_core::config::GLASS_HIGHLIGHT_RANGE.1);
    if (s.config.glass_highlight - v).abs() > 1e-3 {
        s.config.glass_highlight = v;
        s.persist("glass_highlight", &format!("{v:.2}"));
    }
}

fn apply_glass_ambient(s: &mut App, v: f32) {
    let v = (v * 100.0).round() / 100.0;
    let v = v.clamp(liditor_core::config::GLASS_AMBIENT_RANGE.0, liditor_core::config::GLASS_AMBIENT_RANGE.1);
    if (s.config.glass_ambient - v).abs() > 1e-3 {
        s.config.glass_ambient = v;
        s.persist("glass_ambient", &format!("{v:.2}"));
    }
}

fn apply_sidebar_opacity(s: &mut App, v: f32) {
    let v = (v * 100.0).round() / 100.0;
    let v = v.clamp(liditor_core::config::SIDEBAR_OPACITY_RANGE.0, liditor_core::config::SIDEBAR_OPACITY_RANGE.1);
    if (s.config.sidebar_opacity - v).abs() > 1e-3 {
        s.config.sidebar_opacity = v;
        s.persist("sidebar_opacity", &format!("{v:.2}"));
    }
}

fn apply_background_dim(s: &mut App, v: f32) {
    let v = (v * 100.0).round() / 100.0;
    let v = v.clamp(liditor_core::config::BACKGROUND_DIM_RANGE.0, liditor_core::config::BACKGROUND_DIM_RANGE.1);
    if (s.config.background_dim - v).abs() > 1e-3 {
        s.config.background_dim = v;
        s.persist("background_dim", &format!("{v:.2}"));
    }
}
