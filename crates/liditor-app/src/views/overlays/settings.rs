//! Settings drawer: appearance, editor, Markdown, Git/LSP and keybindings.

use liditor_core::config::{ColorMode, Language, ThemeChoice};
use liditor_ui::i18n::tr;
use liditor_ui::theme;
use liditor_ui::widgets;
use rune::tok::{self, type_};
use rune::{El, ScrollSpec, Tx, col, el, row, text, text_input};

use crate::app::App;

pub(crate) fn settings_panel(s: &App, t: &tok::Theme, view_w: f32, view_h: f32) -> El {
    use liditor_core::config::{MarkdownMode, StyleChoice};
    use crate::app::SettingsCat;

    let p = s.palette_colors();
    let sf = s.surface_style();
    let osg = s.os_glass.get();
    let glass_panel = sf.modern && s.glass_on();
    let q = s.settings_search.text.trim().to_lowercase();
    let searching = !q.is_empty();
    let hit = |cat: SettingsCat, keys: &[&'static str]| -> bool {
        if searching {
            keys.iter().any(|k| tr(s.lang, k).to_lowercase().contains(&q) || k.to_lowercase().contains(&q))
        } else {
            s.settings_cat == SettingsCat::All || s.settings_cat == cat
        }
    };

    let toggle = |key: &str, label: String, on: bool, p: &theme::Palette, sf: &theme::Surface, f: &'static dyn Fn(&mut App)| -> El {
        let mut e = el()
            .key(key)
            .role("button")
            .label(&label)
            .h(26.0)
            .grow(1.0)
            .radius(if sf.modern { sf.radius_xs } else { 5.0 })
            .center()
            .fill(if on { p.accent } else if sf.modern { p.text.alpha(0.07) } else { p.text.alpha(0.10) })
            .border(1.0, if on { p.accent } else if sf.modern { p.text.alpha(0.06) } else { p.accent.alpha(0.0) })
            .child(text(&label).font(type_::SECTION).color(if on { p.bg } else { p.muted }))
            .on_press(move |s: &mut App| f(s));
        if sf.modern {
            e = e.continuous_corners();
        }
        e
    };
    let card = |title: &str, desc: &str, children: Vec<El>| -> El {
        let mut c = col()
            .w_full()
            .gap(5.0)
            .padding(9.0)
            .radius(if sf.modern { sf.radius_sm } else { 4.0 })
            .fill(if sf.modern { p.surface.alpha(if glass_panel { 0.30 } else { 0.42 }) } else { t.bg })
            .border(1.0, if sf.modern { p.text.alpha(0.07) } else { t.card_border });
        if sf.modern {
            c = c.continuous_corners();
        }
        let mut body = col().w_full().gap(6.0);
        for child in children {
            body = body.child(child);
        }
        let mut c = c.child(text(title).font(type_::SECTION).color(p.accent));
        if !desc.is_empty() {
            c = c.child(text(desc).font(type_::SECTION).color(t.text_secondary.alpha(0.82)));
        }
        c.child(body)
    };
    let choice = |key: String, title: String, desc: String, active: bool, on_press: Box<dyn Fn(&mut App)>| -> El {
        let mut c = col()
            .key(key)
            .role("button")
            .label(&title)
            .grow(1.0)
            .gap(3.0)
            .padding(9.0)
            .radius(if sf.modern { sf.radius_sm } else { 3.0 })
            .fill(if active {
                p.accent.alpha(if p.dark { 0.24 } else { 0.15 })
            } else if sf.modern {
                p.text.alpha(0.05)
            } else {
                t.control_off
            })
            .border(1.0, if active { p.accent } else if sf.modern { p.text.alpha(0.08) } else { t.card_border })
            .hover_fill(if sf.modern { p.text.alpha(0.09) } else { t.hover })
            .child(text(title).font(type_::SECTION).color(if active { p.accent } else { t.text }))
            .child(text(desc).font(type_::SECTION).color(t.text_secondary))
            .on_press(move |s: &mut App| on_press(s));
        if sf.modern {
            c = c.continuous_corners();
        }
        c
    };
    let mut body = col().w_full().gap(8.0).padding(2.0);
    let mut shown_any = false;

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
    let show_vsync = hit(SettingsCat::Appearance, &["settings.vsync", "vsync", "垂直同步", "帧率", "fps", "刷新率", "120", "60", "frame rate"]);
    let show_backdrop = hit(SettingsCat::Appearance, &["settings.window_backdrop", "window_backdrop", "亚克力", "acrylic", "mica", "透明", "窗口背景", "backdrop"]);
    let show_accent = hit(SettingsCat::Appearance, &["settings.accent", "accent", "强调色", "配色", "颜色", "color"]);
    let show_file_icons = hit(SettingsCat::Appearance, &["settings.file_icons", "图标", "icon", "icons", "文件图标"]);
    let show_lang = hit(SettingsCat::Appearance, &["settings.language", "language", "语言", "中文", "english"]);
    let show_font = hit(SettingsCat::Appearance, &["settings.font", "font", "字体", "system", "dejavu", "liberation", "noto", "lmmono", "font_primary", "font_fallback", "本机字体", "字体列表", "mono"]);
    let show_zoom = hit(SettingsCat::Appearance, &["settings.zoom", "zoom", "缩放", "settings.ui_density", "density", "密度", "尺寸", "大小", "scale"]);
    let show_aa = hit(SettingsCat::Appearance, &["settings.font_smoothing", "smoothing", "平滑", "抗锯齿", "antialias", "aa"]);
    if show_theme || show_style || show_glass || show_vsync || show_backdrop || show_accent || show_file_icons || show_lang || show_font || show_zoom || show_aa {
        shown_any = true;
        let mut parts: Vec<El> = Vec::new();

        if show_lang {
        // Language
        parts.push(text(s.t("settings.language")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            row()
                .w_full()
                .gap(4.0)
                .child(widgets::segment::<App>("set-lang-en", "English", s.lang == Language::En, &p, |s: &mut App| s.set_language(Language::En)))
                .child(widgets::segment::<App>("set-lang-zh", "中文", s.lang == Language::Zh, &p, |s: &mut App| s.set_language(Language::Zh))),
        );

        }
        if show_style {
        // Surface style cards (before the theme grid so both stay above the fold at 600×420)
        parts.push(text(s.t("settings.style")).font(type_::SECTION).color(t.text).padding(2.0));
        let mut style_row = row().w_full().gap(4.0);
        for style in StyleChoice::ALL {
            let active = s.style == style;
            let title = theme::style_label(s.lang, style).to_string();
            let desc = tr(s.lang, match style {
                StyleChoice::Modern => "style.modern_desc",
                StyleChoice::Classic => "style.classic_desc",
            }).to_string();
            style_row = style_row.child(choice(
                format!("set-style-{}", style.name()),
                title,
                desc,
                active,
                Box::new(move |s: &mut App| s.set_surface_style(style)),
            ));
        }
        parts.push(style_row);

        }
        if show_theme {
        // Theme cards: user theme files first (if any), then the ten built-ins.
        let bar = |w: f32, color: rune::Color| el().w(w).h(2.5).radius(1.0).fill(color);
        let theme_card = |key: String, label: String, thp: theme::Palette, active: bool, tag: String, on_press: Box<dyn Fn(&mut App)>| -> El {
            let preview = row()
                .w_full()
                .h(22.0)
                .items_center()
                .gap(2.0)
                .padding(4.0)
                .radius(if sf.modern { 4.0 } else { 2.0 })
                .fill(thp.bg)
                .border(1.0, thp.border)
                .child(bar(10.0, thp.keyword))
                .child(bar(14.0, thp.string))
                .child(bar(8.0, thp.function))
                .child(el().grow(1.0))
                .child(el().size(5.0, 5.0).radius(2.5).fill(thp.accent));
            let mut card_el = col()
                .key(key)
                .role("button")
                .label(&label)
                .grow(1.0)
                .gap(4.0)
                .padding(5.0)
                .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                .fill(if active { p.accent.alpha(if p.dark { 0.22 } else { 0.14 }) } else if sf.modern { p.text.alpha(0.04) } else { t.control_off })
                .border(1.0, if active { p.accent } else { p.text.alpha(0.08) })
                .hover_fill(if sf.modern { p.text.alpha(0.08) } else { t.hover })
                .child(preview)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(text(&label).font(type_::SECTION).color(if active { p.accent } else { t.text }))
                        .child(text(tag).font(type_::SECTION).color(t.text_secondary.alpha(0.7))),
                )
                .on_press(move |s: &mut App| on_press(s));
            if sf.modern {
                card_el = card_el.continuous_corners();
            }
            card_el
        };
        let theme_btn = |key: &'static str, label: String| -> El {
            el()
                .key(key)
                .role("button")
                .label(&label)
                .h(20.0)
                .padding(6.0)
                .radius(if sf.modern { sf.radius_xs } else { 3.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                .child(text(&label).font(type_::SECTION).color(t.text_secondary))
        };
        let new_label = s.t("settings.theme_new").to_string();
        let import_label = s.t("settings.theme_import").to_string();
        parts.push(
            row()
                .w_full()
                .items_center()
                .gap(4.0)
                .child(text(s.t("settings.theme")).font(type_::SECTION).color(t.text).grow(1.0))
                .child(theme_btn("theme-new", new_label).on_press(|s: &mut App| {
                    let name = if s.is_zh() { "我的主题" } else { "My Theme" };
                    s.create_theme_file(name);
                }))
                .child(theme_btn("theme-import", import_label).on_press_tx(|s: &mut App, tx: &mut Tx| {
                    crate::files::pick_theme_import(s, tx);
                })),
        );
        parts.push(text(s.t("settings.color_mode")).font(type_::SECTION).color(t.text).padding(2.0));
        let mut mode_row = row().w_full().gap(3.0);
        for mode in ColorMode::ALL {
            let active = s.color_mode == mode;
            let label = theme::color_mode_label(s.lang, mode);
            mode_row = mode_row.child(widgets::segment::<App>(
                &format!("set-mode-{}", mode.name()),
                label,
                active,
                &p,
                move |s: &mut App| s.set_color_mode(mode),
            ));
        }
        parts.push(mode_row);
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
        if !custom_list.is_empty() {
            parts.push(
                text(format!("{} ({})", s.t("settings.custom_themes"), custom_list.len()))
                    .font(type_::SECTION)
                    .color(t.text_secondary)
                    .padding(2.0),
            );
            for chunk in custom_list.chunks(2) {
                let mut r = row().w_full().gap(4.0);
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
                parts.push(r);
            }
            if !builtin_list.is_empty() {
                parts.push(text(s.t("settings.builtin_themes")).font(type_::SECTION).color(t.text_secondary).padding(2.0));
            }
        }
        for chunk in builtin_list.chunks(2) {
            let mut r = row().w_full().gap(4.0);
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
            parts.push(r);
        }

        }
        if show_glass {
            let on = s.config.glass_effects;
            let auto_off = on && s.style == StyleChoice::Modern && !s.glass_forced && (s.glass_degraded || s.renderer_cpu.get());
            let label = if auto_off {
                format!("{}: {} ({})", s.t("settings.glass"), s.t("settings.on"), s.t("settings.glass_auto"))
            } else {
                format!("{}: {}", s.t("settings.glass"), s.t(if on { "settings.on" } else { "settings.off" }))
            };
            parts.push(toggle("set-glass", label, on, &p, &sf, &|s: &mut App| s.toggle_glass_effects()));
            if auto_off {
                parts.push(text(s.t("settings.glass_degraded")).font(type_::SECTION).color(p.warning));
            }
            if s.os_glass.get() {
                parts.push(text(s.t("settings.window_backdrop_on")).font(type_::SECTION).color(p.success));
            }
        }
        if show_backdrop {
            let label = format!("{}: {}", s.t("settings.window_backdrop"), s.t(if s.config.window_backdrop { "settings.on" } else { "settings.off" }));
            parts.push(toggle("set-window-backdrop", label, s.config.window_backdrop, &p, &sf, &|s: &mut App| {
                s.config.window_backdrop = !s.config.window_backdrop;
                s.persist("window_backdrop", if s.config.window_backdrop { "true" } else { "false" });
                s.note = format!("{}: {} — {}", s.t("settings.window_backdrop"), s.t(if s.config.window_backdrop { "settings.on" } else { "settings.off" }), s.t("settings.restart_hint"));
            }));
            parts.push(text(s.t("settings.window_backdrop_desc")).font(type_::SECTION).color(t.text_secondary.alpha(0.82)));
        }
        if show_vsync {
            let label = format!("{}: {}", s.t("settings.vsync"), s.t(if s.config.vsync { "settings.on" } else { "settings.off" }));
            parts.push(toggle("set-vsync", label, s.config.vsync, &p, &sf, &|s: &mut App| {
                s.config.vsync = !s.config.vsync;
                s.persist("vsync", if s.config.vsync { "true" } else { "false" });
                s.note = format!("{}: {} — {}", s.t("settings.vsync"), s.t(if s.config.vsync { "settings.on" } else { "settings.off" }), s.t("settings.restart_hint"));
            }));
            parts.push(text(s.t("settings.vsync_desc")).font(type_::SECTION).color(t.text_secondary.alpha(0.82)));
        }
        if show_accent {
            parts.push(text(s.t("settings.accent")).font(type_::SECTION).color(t.text).padding(2.0));
            let mut acc = row().w_full().gap(4.0).items_center();
            let active_default = s.config.accent.is_none();
            acc = acc.child(
                el()
                    .key("set-accent-default")
                    .role("button")
                    .label(s.t("accent.default"))
                    .h(22.0)
                    .padding(6.0)
                    .radius(if sf.modern { sf.radius_xs } else { 3.0 })
                    .center()
                    .fill(if active_default { p.accent } else if sf.modern { p.text.alpha(0.07) } else { t.control_off })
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
            parts.push(acc);
        }
        if show_file_icons {
            let label = format!("{}: {}", s.t("settings.file_icons"), s.t(if s.config.file_icons { "settings.on" } else { "settings.off" }));
            parts.push(toggle("set-file-icons", label, s.config.file_icons, &p, &sf, &|s: &mut App| {
                s.config.file_icons = !s.config.file_icons;
                s.persist("file_icons", if s.config.file_icons { "true" } else { "false" });
            }));
        }
        if show_font {
        // Font
        parts.push(text(s.t("settings.font")).font(type_::SECTION).color(t.text).padding(2.0));
        let names: Vec<usize> = (0..liditor_core::config::MONO_NAMES.len()).collect();
        for chunk in names.chunks(3) {
            let mut row_fonts = row().w_full().gap(4.0);
            for &i in chunk {
                let label = liditor_core::config::MONO_NAMES[i];
                let active = s.mono == i;
                row_fonts = row_fonts.child(
                    el()
                        .key(format!("set-font-{label}"))
                        .role("button")
                        .label(label)
                        .h(24.0)
                        .grow(1.0)
                        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                        .center()
                        .fill(if active { p.accent } else if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                        .border(1.0, if active { p.accent } else { p.accent.alpha(0.0) })
                        .child(text(label).font(type_::SECTION).color(if active { p.bg } else { t.text_secondary }))
                        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                            s.set_font_preset(i, tx);
                            s.persist("font", label);
                        }),
                );
            }
            parts.push(row_fonts);
        }
        // Custom font list: primary (Latin/monospace first) + CJK fallback, VS Code style.
        parts.push(text(s.t("settings.font_primary")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            text_input(&s.font_primary_input, type_::MONO_CAPTION)
                .key("font-primary-input")
                .single_line()
                .w_full()
                .h(26.0)
                .color(t.text)
                .placeholder(s.t("settings.font_primary_ph"), t.text_secondary)
                .on_edit(|s: &mut App| &mut s.font_primary_input)
                .on_input_change(|s: &mut App, tx: &mut Tx| {
                    let v = s.font_primary_input.text.trim().to_string();
                    s.config.font_primary = (!v.is_empty()).then(|| v.clone());
                    s.persist("font_primary", &v);
                    s.apply_editor_fonts(tx);
                }),
        );
        parts.push(text(s.t("settings.font_fallback")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            text_input(&s.font_fallback_input, type_::MONO_CAPTION)
                .key("font-fallback-input")
                .single_line()
                .w_full()
                .h(26.0)
                .color(t.text)
                .placeholder(s.t("settings.font_fallback_ph"), t.text_secondary)
                .on_edit(|s: &mut App| &mut s.font_fallback_input)
                .on_input_change(|s: &mut App, tx: &mut Tx| {
                    let v = s.font_fallback_input.text.trim().to_string();
                    s.config.font_fallback = (!v.is_empty()).then(|| v.clone());
                    s.persist("font_fallback", &v);
                    s.apply_editor_fonts(tx);
                }),
        );
        if !s.local_fonts.is_empty() {
            parts.push(text(format!("{} ({})", s.t("settings.local_fonts"), s.local_fonts.len())).font(type_::SECTION).color(t.text).padding(2.0));
            let mut fonts_list = col().w_full().gap(2.0);
            for (fi, font) in s.local_fonts.iter().take(120).enumerate() {
                let name = font.clone();
                let name_b = font.clone();
                fonts_list = fonts_list.child(
                    row()
                        .key(format!("font-local-{fi}"))
                        .w_full()
                        .h(22.0)
                        .items_center()
                        .gap(4.0)
                        .child(text(font).font(type_::SECTION).color(t.text).grow(1.0))
                        .child(
                            el()
                                .key(format!("font-local-primary-{fi}"))
                                .role("button")
                                .label(s.t("settings.font_use_primary"))
                                .h(18.0)
                                .padding(5.0)
                                .radius(3.0)
                                .center()
                                .fill(t.control_off)
                                .child(text(s.t("settings.font_use_primary")).font(type_::SECTION).color(t.text_secondary))
                                .on_press_tx(move |s: &mut App, tx: &mut Tx| s.set_font_primary(&name, tx)),
                        )
                        .child(
                            el()
                                .key(format!("font-local-fallback-{fi}"))
                                .role("button")
                                .label(s.t("settings.font_use_fallback"))
                                .h(18.0)
                                .padding(5.0)
                                .radius(3.0)
                                .center()
                                .fill(t.control_off)
                                .child(text(s.t("settings.font_use_fallback")).font(type_::SECTION).color(t.text_secondary))
                                .on_press_tx(move |s: &mut App, tx: &mut Tx| s.set_font_fallback(&name_b, tx)),
                        ),
                );
            }
            parts.push(col().w_full().h(112.0).scroll(ScrollSpec { stick_bottom: false }).child(fonts_list));
            parts.push(
                el()
                    .key("font-clear-custom")
                    .role("button")
                    .label(s.t("settings.font_clear"))
                    .w_full()
                    .h(24.0)
                    .radius(if sf.modern { sf.radius_xs } else { 4.0 })
                    .center()
                    .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                    .child(text(s.t("settings.font_clear")).font(type_::SECTION).color(t.text_secondary))
                    .on_press_tx(|s: &mut App, tx: &mut Tx| s.set_font_preset(s.mono, tx)),
            );
        }

        }
        if show_zoom {
        // Zoom
        parts.push(text(s.t("settings.zoom")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            row()
                .w_full()
                .gap(4.0)
                .items_center()
                .child(
                    el()
                        .key("set-zoom-out")
                        .role("button")
                        .label("-")
                        .size(30.0, 24.0)
                        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                        .center()
                        .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                        .child(text("−").color(t.text))
                        .on_press(|s: &mut App| {
                            s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0);
                            s.persist("zoom", &format!("{:.2}", s.zoom));
                        }),
                )
                .child(text(format!("{:.0}%", s.zoom * 100.0)).font(type_::SECTION).color(t.text).grow(1.0).center())
                .child(
                    el()
                        .key("set-zoom-in")
                        .role("button")
                        .label("+")
                        .size(30.0, 24.0)
                        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                        .center()
                        .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                        .child(text("+").color(t.text))
                        .on_press(|s: &mut App| {
                            s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0);
                            s.persist("zoom", &format!("{:.2}", s.zoom));
                        }),
                )
                .child(
                    el()
                        .key("set-zoom-reset")
                        .role("button")
                        .label(s.t("common.reset"))
                        .h(24.0)
                        .padding(8.0)
                        .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                        .center()
                        .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                        .child(text(s.t("common.reset")).font(type_::SECTION).color(t.text_secondary))
                        .on_press(|s: &mut App| {
                            s.zoom = 1.0;
                            s.persist("zoom", "1.00");
                        }),
                ),
        );

        // Interface density (auto follows window width / system scale)
        parts.push(text(s.t("settings.ui_density")).font(type_::SECTION).color(t.text).padding(2.0));
        let mut dens = row().w_full().gap(3.0);
        for d in liditor_core::config::UiDensity::ALL {
            let active = s.config.ui_density == d;
            let label = theme::density_label(s.lang, d);
            dens = dens.child(
                el()
                    .key(format!("set-density-{}", d.name()))
                    .role("button")
                    .label(label)
                    .h(24.0)
                    .grow(1.0)
                    .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                    .center()
                    .fill(if active { p.accent } else if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                    .child(text(label).font(type_::SECTION).color(if active { p.bg } else { t.text_secondary }))
                    .on_press(move |s: &mut App| s.set_ui_density(d)),
            );
        }
        parts.push(dens);
        parts.push(text(s.t("settings.density_hint")).font(type_::SECTION).color(t.text_secondary));
        }
        if show_aa {
        // Font smoothing
        parts.push(text(s.t("settings.font_smoothing")).font(type_::SECTION).color(t.text).padding(2.0));
        parts.push(
            el()
                .key("set-aa")
                .role("button")
                .label(s.current_smoothing().1)
                .w_full()
                .h(26.0)
                .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                .child(text(s.current_smoothing().1).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.cycle_aa()),
        );
        }
        parts.push(text(s.t("settings.appearance_desc")).font(type_::SECTION).color(t.text_secondary.alpha(0.75)));
        body = body.child(card(s.t("settings.appearance"), "", parts));
    }

    // ------------------------------------------------------------ editor
    if hit(
        SettingsCat::Editor,
        &[
            "settings.editor", "settings.behavior", "behavior", "行为", "settings.autosave", "autosave", "自动保存",
            "settings.trim_on_save", "trim", "修剪", "settings.insert_final_newline", "newline", "末尾",
            "settings.format_on_save", "format", "格式化", "格式",
            "settings.tree_sort", "sort", "排序", "settings.tree_details", "details", "详情", "文件树", "大小", "size",
            "settings.show_minimap", "minimap", "小地图", "地图",
            "settings.indent_guides", "guides", "参考线", "settings.show_whitespace",
            "whitespace", "空白", "vim", "wrap", "换行", "settings.tab_width", "tab", "制表符", "editor",
        ],
    ) {
        shown_any = true;
        let wrap_label = format!("{}: {}", s.t("settings.behavior"), s.t(if s.wrap { "settings.on" } else { "settings.off" }));
        let vim_label = format!("Vim: {}", s.t(if s.vim { "settings.on" } else { "settings.off" }));
        let autosave_label = format!(
            "{}: {}",
            s.t("settings.autosave"),
            s.t(match s.config.auto_save {
                liditor_core::config::AutoSaveMode::Off => "settings.autosave.off",
                liditor_core::config::AutoSaveMode::AfterDelay => "settings.autosave.afterDelay",
                liditor_core::config::AutoSaveMode::OnFocusChange => "settings.autosave.onFocusChange",
            })
        );
        let trim_label = format!("{}: {}", s.t("settings.trim_on_save"), s.t(if s.config.trim_on_save { "settings.on" } else { "settings.off" }));
        let nl_label = format!("{}: {}", s.t("settings.insert_final_newline"), s.t(if s.config.insert_final_newline { "settings.on" } else { "settings.off" }));
        let format_label = format!("{}: {}", s.t("settings.format_on_save"), s.t(if s.config.format_on_save { "settings.on" } else { "settings.off" }));
        let sort_label = format!(
            "{}: {}",
            s.t("settings.tree_sort"),
            s.t(match s.config.tree_sort {
                liditor_core::config::TreeSort::Name => "settings.tree_sort.name",
                liditor_core::config::TreeSort::Modified => "settings.tree_sort.modified",
            })
        );
        let details_label = format!("{}: {}", s.t("settings.tree_details"), s.t(if s.config.tree_details { "settings.on" } else { "settings.off" }));
        let minimap_label = format!("{}: {}", s.t("settings.show_minimap"), s.t(if s.config.show_minimap { "settings.on" } else { "settings.off" }));
        let guides_label = format!("{}: {}", s.t("settings.indent_guides"), s.t(if s.config.indent_guides { "settings.on" } else { "settings.off" }));
        let ws_label = format!("{}: {}", s.t("settings.show_whitespace"), s.t(if s.config.show_whitespace { "settings.on" } else { "settings.off" }));
        let step_btn = |key: &'static str, label: &'static str, delta: isize| -> El {
            el()
                .key(key)
                .role("button")
                .label(label)
                .size(30.0, 24.0)
                .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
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
        let tab_row = row()
            .w_full()
            .gap(4.0)
            .items_center()
            .child(step_btn("set-tab-dec", "−", -1))
            .child(
                el()
                    .key("set-tab-value")
                    .label(&tab_value)
                    .grow(1.0)
                    .h(24.0)
                    .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                    .center()
                    .fill(if sf.modern { p.text.alpha(0.04) } else { t.bg })
                    .child(text(&tab_value).font(type_::SECTION).color(t.text)),
            )
            .child(step_btn("set-tab-inc", "+", 1));
        let parts = vec![
            row()
                .w_full()
                .gap(4.0)
                .child(toggle("set-wrap", wrap_label, s.wrap, &p, &sf, &|s: &mut App| {
                    s.wrap = !s.wrap;
                    s.persist("wrap", if s.wrap { "true" } else { "false" });
                }))
                .child(toggle("set-vim", vim_label, s.vim, &p, &sf, &|s: &mut App| {
                    s.vim = !s.vim;
                    s.vim_mode = if s.vim { crate::vim_ops::VimMode::Normal } else { crate::vim_ops::VimMode::Insert };
                    s.persist("vim", if s.vim { "true" } else { "false" });
                })),
            row()
                .w_full()
                .gap(4.0)
                .child(toggle("set-tree-sort", sort_label, s.config.tree_sort == liditor_core::config::TreeSort::Modified, &p, &sf, &|s: &mut App| {
                    s.config.tree_sort = match s.config.tree_sort {
                        liditor_core::config::TreeSort::Name => liditor_core::config::TreeSort::Modified,
                        liditor_core::config::TreeSort::Modified => liditor_core::config::TreeSort::Name,
                    };
                    s.persist("tree_sort", s.config.tree_sort.name());
                }))
                .child(toggle("set-tree-details", details_label, s.config.tree_details, &p, &sf, &|s: &mut App| {
                    s.config.tree_details = !s.config.tree_details;
                    s.persist("tree_details", if s.config.tree_details { "true" } else { "false" });
                })),
            text(format!("{}  (1–8)", s.t("settings.tab_width"))).font(type_::SECTION).color(t.text).padding(2.0),
            tab_row,
            row()
                .w_full()
                .gap(4.0)
                .child(toggle("set-autosave", autosave_label, s.config.auto_save != liditor_core::config::AutoSaveMode::Off, &p, &sf, &|s: &mut App| {
                    s.config.auto_save = match s.config.auto_save {
                        liditor_core::config::AutoSaveMode::Off => liditor_core::config::AutoSaveMode::AfterDelay,
                        liditor_core::config::AutoSaveMode::AfterDelay => liditor_core::config::AutoSaveMode::OnFocusChange,
                        liditor_core::config::AutoSaveMode::OnFocusChange => liditor_core::config::AutoSaveMode::Off,
                    };
                    s.persist("auto_save", s.config.auto_save.name());
                }))
                .child(toggle("set-format-save", format_label, s.config.format_on_save, &p, &sf, &|s: &mut App| {
                    s.config.format_on_save = !s.config.format_on_save;
                    s.persist("format_on_save", if s.config.format_on_save { "true" } else { "false" });
                })),
            row()
                .w_full()
                .gap(4.0)
                .child(toggle("set-trim", trim_label, s.config.trim_on_save, &p, &sf, &|s: &mut App| {
                    s.config.trim_on_save = !s.config.trim_on_save;
                    s.persist("trim_on_save", if s.config.trim_on_save { "true" } else { "false" });
                }))
                .child(toggle("set-final-newline", nl_label, s.config.insert_final_newline, &p, &sf, &|s: &mut App| {
                    s.config.insert_final_newline = !s.config.insert_final_newline;
                    s.persist("insert_final_newline", if s.config.insert_final_newline { "true" } else { "false" });
                })),
            row()
                .w_full()
                .gap(4.0)
                .child(toggle("set-guides", guides_label, s.config.indent_guides, &p, &sf, &|s: &mut App| {
                    s.config.indent_guides = !s.config.indent_guides;
                    s.persist("indent_guides", if s.config.indent_guides { "true" } else { "false" });
                }))
                .child(toggle("set-whitespace", ws_label, s.config.show_whitespace, &p, &sf, &|s: &mut App| {
                    s.config.show_whitespace = !s.config.show_whitespace;
                    s.persist("show_whitespace", if s.config.show_whitespace { "true" } else { "false" });
                })),
            toggle("set-minimap", minimap_label, s.config.show_minimap, &p, &sf, &|s: &mut App| {
                s.config.show_minimap = !s.config.show_minimap;
                s.persist("show_minimap", if s.config.show_minimap { "true" } else { "false" });
            }),
        ];
        body = body.child(card(s.t("settings.editor"), s.t("settings.editor_desc"), parts));
    }

    // ------------------------------------------------------------ markdown
    if hit(
        SettingsCat::Markdown,
        &["settings.markdown", "markdown", "md", "预览", "preview", "双栏", "split", "live", "预览编辑", "mermaid", "latex", "公式", "图表"],
    ) {
        shown_any = true;
        let mut parts: Vec<El> = Vec::new();
        let modes = MarkdownMode::ALL;
        for chunk in modes.chunks(2) {
            let mut r = row().w_full().gap(4.0);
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
            parts.push(r);
        }
        body = body.child(card(s.t("settings.markdown"), s.t("settings.md_hint"), parts));
    }

    // ------------------------------------------------------------ git & lsp
    if hit(
        SettingsCat::Git,
        &[
            "settings.git_lsp", "git", "blame", "gutter", "变更条", "lsp", "语言服务器", "服务器", "settings.git_blame",
            "settings.git_marks", "settings.lsp_enabled",
        ],
    ) {
        shown_any = true;
        let blame_label = format!("{}: {}", s.t("settings.git_blame"), s.t(if s.config.git_blame { "settings.on" } else { "settings.off" }));
        let marks_label = format!("{}: {}", s.t("settings.git_marks"), s.t(if s.config.git_gutter_marks { "settings.on" } else { "settings.off" }));
        let lsp_label = format!("{}: {}", s.t("settings.lsp_enabled"), s.t(if s.config.lsp_enabled { "settings.on" } else { "settings.off" }));
        let running = format!("{}: {}", s.t("settings.lsp_running"), s.lsp.len());
        let parts = vec![
            toggle("set-git-blame", blame_label, s.config.git_blame, &p, &sf, &|s: &mut App| {
                s.config.git_blame = !s.config.git_blame;
                s.persist("git_blame", if s.config.git_blame { "true" } else { "false" });
                s.blame_key = None;
            }),
            toggle("set-git-marks", marks_label, s.config.git_gutter_marks, &p, &sf, &|s: &mut App| {
                s.config.git_gutter_marks = !s.config.git_gutter_marks;
                s.persist("git_gutter_marks", if s.config.git_gutter_marks { "true" } else { "false" });
            }),
            toggle("set-lsp", lsp_label, s.config.lsp_enabled, &p, &sf, &|s: &mut App| {
                s.config.lsp_enabled = !s.config.lsp_enabled;
                s.persist("lsp_enabled", if s.config.lsp_enabled { "true" } else { "false" });
                if s.config.lsp_enabled {
                    s.lsp_tried.clear();
                }
            }),
            text(running).font(type_::SECTION).color(t.text_secondary),
        ];
        body = body.child(card(s.t("settings.git_lsp"), s.t("settings.git_desc"), parts));
    }

    // ------------------------------------------------------------ keys
    if hit(SettingsCat::Keys, &["settings.keys", "key", "键位", "快捷键", "keybinding", "help", "帮助", "settings.keyboard", "settings.keymap"]) {
        shown_any = true;
        let parts = vec![
            el()
                .key("set-keymap")
                .role("button")
                .label(s.t("settings.keymap"))
                .w_full()
                .h(26.0)
                .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                .child(text(s.t("settings.keymap")).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.key_map_open = true),
            el()
                .key("set-help")
                .role("button")
                .label(s.t("settings.keyboard"))
                .w_full()
                .h(26.0)
                .radius(if sf.modern { sf.radius_xs } else { 5.0 })
                .center()
                .fill(if sf.modern { p.text.alpha(0.07) } else { t.control_off })
                .child(text(s.t("settings.keyboard")).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.help_open = true),
        ];
        body = body.child(card(s.t("settings.keys"), s.t("settings.keymap_desc"), parts));
    }

    // ------------------------------------------------------------ modules overview
    if hit(
        SettingsCat::All,
        &["settings.modules", "模块", "module", "modules", "总览", "overview", "功能开关"],
    ) {
        shown_any = true;
        let blame_label = format!("{}: {}", s.t("settings.git_blame"), s.t(if s.config.git_blame { "settings.on" } else { "settings.off" }));
        let marks_label = format!("{}: {}", s.t("settings.git_marks"), s.t(if s.config.git_gutter_marks { "settings.on" } else { "settings.off" }));
        let lsp_label = format!("{}: {}", s.t("settings.lsp_enabled"), s.t(if s.config.lsp_enabled { "settings.on" } else { "settings.off" }));
        let icons_label = format!("{}: {}", s.t("settings.file_icons"), s.t(if s.config.file_icons { "settings.on" } else { "settings.off" }));
        let glass_label = format!("{}: {}", s.t("settings.glass"), s.t(if s.config.glass_effects { "settings.on" } else { "settings.off" }));
        let parts = vec![
            row()
                .w_full()
                .gap(4.0)
                .child(toggle("mod-git-blame", blame_label, s.config.git_blame, &p, &sf, &|s: &mut App| {
                    s.config.git_blame = !s.config.git_blame;
                    s.persist("git_blame", if s.config.git_blame { "true" } else { "false" });
                    s.blame_key = None;
                }))
                .child(toggle("mod-git-marks", marks_label, s.config.git_gutter_marks, &p, &sf, &|s: &mut App| {
                    s.config.git_gutter_marks = !s.config.git_gutter_marks;
                    s.persist("git_gutter_marks", if s.config.git_gutter_marks { "true" } else { "false" });
                })),
            row()
                .w_full()
                .gap(4.0)
                .child(toggle("mod-lsp", lsp_label, s.config.lsp_enabled, &p, &sf, &|s: &mut App| {
                    s.config.lsp_enabled = !s.config.lsp_enabled;
                    s.persist("lsp_enabled", if s.config.lsp_enabled { "true" } else { "false" });
                    if s.config.lsp_enabled {
                        s.lsp_tried.clear();
                    }
                }))
                .child(toggle("mod-file-icons", icons_label, s.config.file_icons, &p, &sf, &|s: &mut App| {
                    s.config.file_icons = !s.config.file_icons;
                    s.persist("file_icons", if s.config.file_icons { "true" } else { "false" });
                })),
            toggle("mod-glass", glass_label, s.config.glass_effects, &p, &sf, &|s: &mut App| s.toggle_glass_effects()),
            text(s.t("settings.modules_hint")).font(type_::SECTION).color(t.text_secondary),
        ];
        body = body.child(card(s.t("settings.modules"), s.t("settings.modules_desc"), parts));
    }

    if !q.is_empty() && !shown_any {
        body = body.child(text(s.t("settings.no_match")).font(type_::SECTION).color(t.text_secondary).padding(8.0));
    }

    let search = text_input(&s.settings_search, type_::MONO_CAPTION)
        .key("settings-search")
        .single_line()
        .w_full()
        .h(28.0)
        .px(8.0)
        .radius(if sf.modern { sf.radius_xs } else { 4.0 })
        .color(t.text)
        .placeholder(s.t("settings.search_placeholder"), t.text_secondary)
        .on_edit(|s: &mut App| &mut s.settings_search);

    let modal_w = (view_w - 48.0).clamp(520.0, 880.0).min((view_w - 16.0).max(300.0));
    let modal_h = (view_h - 44.0).clamp(360.0, 680.0).min((view_h - 16.0).max(240.0));
    let modal_x = ((view_w - modal_w) * 0.5).max(0.0);
    let modal_y = ((view_h - modal_h) * 0.5).max(0.0);
    // Two-pane settings dialog: search + category navigation on the left, the section cards on
    // the right — a real preferences window rather than the old drawer contents in a box.
    let nav_w = if modal_w < 640.0 { 136.0 } else { 176.0 };
    let glass = sf.modern && s.glass_on();
    let mut panel = col()
        .key("settings")
        .absolute(modal_x, modal_y)
        .w(modal_w)
        .h(modal_h)
        .radius(if sf.modern { sf.radius + 4.0 } else { 8.0 })
        .fill(if glass { p.surface.alpha(if osg { 0.46 } else { 0.60 }) } else if sf.modern { p.surface } else { t.card })
        .border(1.0, if sf.modern { p.text.alpha(if glass { 0.24 } else { 0.10 }) } else { t.card_border })
        .shadow(if glass { 34.0 } else { 20.0 }, if glass { 72.0 } else { 40.0 }, liditor_ui::theme::shadow(&p))
        .instant_changes();
    if sf.modern {
        panel = panel.continuous_corners();
        if glass {
            panel = panel.backdrop_blur(sf.blur * 1.7).child(crate::views::glass_sheen(&p, sf.radius + 4.0));
        }
    }

    // ---- left navigation column
    let mut nav = col().w(nav_w).h_full().shrink().padding(14.0).gap(3.0);
    nav = if sf.modern {
        nav.fill(p.bg.alpha(if glass { if osg { 0.20 } else { 0.26 } } else { 0.35 }))
    } else {
        nav.fill(t.bg)
    };
    nav = nav.child(
        row().w_full().items_center().gap(8.0).padding(4.0).pb(8.0)
            .child(el().size(20.0, 20.0).pixels(&crate::brand::logo()))
            .child(text(s.t("settings.title")).font(type_::TITLE).color(t.text)),
    );
    nav = nav.child(search).child(el().w_full().h(6.0));
    for cat in SettingsCat::ALL {
        let active = s.settings_cat == cat && !searching;
        let label = s.t(cat.label_key());
        let glyph = match cat {
            SettingsCat::All => "◇",
            SettingsCat::Appearance => "◐",
            SettingsCat::Editor => "✎",
            SettingsCat::Markdown => "M↓",
            SettingsCat::Git => "⎇",
            SettingsCat::Keys => "⌘",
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
            .child(text(glyph).font(type_::SECTION).color(if active { p.accent } else { t.text_secondary }).w(16.0))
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
            col().w_full().gap(2.0).padding(6.0)
                .child(text("config.toml").font(type_::MONO_CAPTION).color(t.text_secondary.alpha(0.7)))
                .child(text(s.t("settings.persist_hint")).font(type_::SECTION).color(t.text_secondary.alpha(0.7))),
        );

    // ---- right content column
    let section_title = s.t(s.settings_cat.label_key());
    let header = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(text(if searching { s.t("settings.title") } else { section_title }).font(type_::TITLE).color(t.text).grow(1.0))
        .child(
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
        .gap(10.0)
        .child(header)
        .child(
            col()
                .key("settings-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(col().w_full().gap(8.0).pr(6.0).child(body)),
        );

    panel
        .child(row().w_full().h_full().items_stretch().child(nav).child(el().w(1.0).h_full().fill(p.text.alpha(if sf.modern { 0.08 } else { 0.15 }))).child(content.grow(1.0)))
}
