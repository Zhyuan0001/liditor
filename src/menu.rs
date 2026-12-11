//! The menu bar, its action callbacks, Settings, the welcome and help panels

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    File,
    Edit,
    View,
    Help,
}

pub(crate) fn top_menu_button(id: &str, label: &str, which: Menu, open: bool, t: &tok::Theme) -> El {
    el()
        .key(format!("menu-{id}"))
        .role("button")
        .label(label)
        .h(26.0)
        .padding(9.0)
        .radius(5.0)
        .center()
        .fill(if open { t.card } else { t.bg })
        .hover_fill(t.control_off)
        .child(text(label).font(type_::LABEL).color(if open { t.text } else { t.text_secondary }))
        .on_press(move |s: &mut App| {
            s.menu = if s.menu == Some(which) { None } else { Some(which) };
            s.settings_open = false;
        })
        .on_hover(move |s: &mut App| {
            // Once a menu is open, sliding along the bar switches menus without a click.
            if s.menu.is_some() {
                s.menu = Some(which);
            }
        })
}

pub(crate) fn slug(label: &str) -> String {
    label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// The shortcut a menu row shows on its right. These are the defaults from `COMMANDS`; a user
/// who rebinds a key through `config.toml` keeps the default hint, which is what most editors do
/// until a keymap UI exists.
fn hint_for(id: &str) -> &'static str {
    match id {
        "new" => "Ctrl+N",
        "open-file" => "Ctrl+O",
        "open-folder" => "Ctrl+K O",
        "save" => "Ctrl+S",
        "reload" => "",
        "save-as" => "Ctrl+Shift+S",
        "close-tab" => "Ctrl+W",
        "find" => "Ctrl+F",
        "replace" => "Ctrl+H",
        "project-search" => "Ctrl+Shift+F",
        "palette" => "Ctrl+P",
        "goto" => "Ctrl+G",
        "definition" => "F12",
        "hover" => "Ctrl+K I",
        "complete" => "Ctrl+Space",
        "preview" => "Ctrl+E",
        "theme" => "Ctrl+T",
        "zoom-out" => "Ctrl+-",
        "zoom-in" => "Ctrl+=",
        "zoom-reset" => "Ctrl+0",
        "wrap" => "Alt+Z",
        "vim" => "",
        "problems" => "Ctrl+Shift+M",
        "split" => "Ctrl+\\",
        "help" => "F1",
        "about" => "",
        _ => "",
    }
}

/// A one pixel rule between groups of menu rows.
fn menu_sep(t: &tok::Theme) -> El {
    el().w_full().h(1.0).fill(t.control_off)
}

pub(crate) fn menu_action(id: &str, label: &str, f: fn(&mut App), t: &tok::Theme) -> El {
    menu_row(id, label, t, move |s: &mut App| {
        s.menu = None;
        f(s);
    })
}

/// One row of an open menu: the label on the left, its shortcut greyed on the right, and a
/// hover wash instead of the solid block the row used to be. Rows sit in a vertical panel, not
/// in a strip beside each other.
fn menu_row(id: &str, label: &str, t: &tok::Theme, press: impl Fn(&mut App) + 'static) -> El {
    let hint = hint_for(id).to_string();
    row()
        .key(format!("act-{id}"))
        .role("button")
        .label(label)
        .w_full()
        .h(26.0)
        .items_center()
        .gap(12.0)
        .padding(8.0)
        .radius(4.0)
        .fill(t.card)
        .hover_fill(t.control_off)
        .child(text(label).font(type_::SECTION).color(t.text).grow(1.0))
        .child(text(hint).font(type_::SECTION).color(t.text_secondary))
        .on_press(move |s: &mut App| press(s))
}

pub(crate) fn menu_action_tx(id: &str, label: &str, f: fn(&mut App, &mut Tx), t: &tok::Theme) -> El {
    let hint = hint_for(id).to_string();
    row()
        .key(format!("act-{id}"))
        .role("button")
        .label(label)
        .w_full()
        .h(26.0)
        .items_center()
        .gap(12.0)
        .padding(8.0)
        .radius(4.0)
        .fill(t.card)
        .hover_fill(t.control_off)
        .child(text(label).font(type_::SECTION).color(t.text).grow(1.0))
        .child(text(hint).font(type_::SECTION).color(t.text_secondary))
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            s.menu = None;
            f(s, tx);
        })
}

/// The open menu, as a vertical panel that floats over the editor instead of a strip of solid
/// blocks under the menu bar. Groups are separated by a hairline, as every desktop menu does it.
pub(crate) fn menu_panel(s: &App, t: &tok::Theme) -> El {
    let mut panel = col()
        .key("menu-panel")
        .w(248.0)
        .padding(5.0)
        .radius(8.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(12.0, 28.0, oklcha(0.0, 0.0, 0.0, 0.45));
    match s.menu {
        Some(Menu::File) => {
            panel = panel
                .child(menu_action("new", s.tr("New", "新建"), act_new, t))
                .child(menu_action_tx("open-file", s.tr("Open file…", "打开文件…"), pick_file, t))
                .child(menu_action_tx("open-folder", s.tr("Open folder…", "打开文件夹…"), pick_folder, t))
                .child(menu_sep(t))
                .child(menu_action("save", s.tr("Save", "保存"), act_save, t))
                .child(menu_action_tx("save-as", s.tr("Save as…", "另存为…"), open_save_as, t))
                .child(menu_action_tx("reload", s.tr("Reload from disk", "从磁盘重载"), act_reload, t))
                .child(menu_sep(t))
                .child(menu_action("close-tab", s.tr("Close tab", "关闭标签页"), act_close_tab, t));
        }
        Some(Menu::Edit) => {
            panel = panel
                .child(menu_action_tx("find", s.tr("Find", "查找"), act_find, t))
                .child(menu_action_tx("replace", s.tr("Replace", "替换"), act_replace, t))
                .child(menu_action_tx("project-search", s.tr("Project search", "项目搜索"), act_project_search, t))
                .child(menu_sep(t))
                .child(menu_action_tx("palette", s.tr("Command palette", "命令面板"), act_palette, t))
                .child(menu_action_tx("goto", s.tr("Go to line", "转到行"), act_goto, t))
                .child(menu_sep(t))
                .child(menu_action("definition", s.tr("Go to definition", "转到定义"), act_definition, t))
                .child(menu_action("hover", s.tr("Hover", "悬停提示"), act_hover, t))
                .child(menu_action("complete", s.tr("Complete", "补全"), act_completion, t));
        }
        Some(Menu::View) => {
            panel = panel
                .child(menu_action("preview", s.tr(if s.preview { "Preview off" } else { "Preview on" }, if s.preview { "关闭预览" } else { "开启预览" }), act_preview, t))
                .child(menu_action("theme", s.tr("Next theme", "下一主题"), act_theme, t))
                .child(menu_sep(t))
                .child(menu_action("zoom-in", s.tr("Zoom in", "放大"), act_zoom_in, t))
                .child(menu_action("zoom-out", s.tr("Zoom out", "缩小"), act_zoom_out, t))
                .child(menu_action("zoom-reset", s.tr("Actual size", "实际大小"), act_zoom_reset, t))
                .child(menu_sep(t))
                .child(menu_action("wrap", s.tr(if s.wrap { "Wrap off" } else { "Wrap on" }, if s.wrap { "关闭换行" } else { "开启换行" }), act_wrap, t))
                .child(menu_action("vim", s.tr(if s.vim { "Vim off" } else { "Vim on" }, if s.vim { "关闭 Vim" } else { "开启 Vim" }), act_vim, t))
                .child(menu_action("split", s.tr(if s.split.is_some() { "Split off" } else { "Split" }, if s.split.is_some() { "关闭分屏" } else { "分屏" }), act_split, t))
                .child(menu_action("problems", s.tr(if s.problems_open { "Problems off" } else { "Problems" }, if s.problems_open { "关闭问题" } else { "问题" }), act_problems, t));
        }
        Some(Menu::Help) => {
            panel = panel
                .child(menu_action("help", s.tr("Keyboard shortcuts", "键盘快捷键"), act_help, t))
                .child(menu_action("about", s.tr("About editor-lite", "关于 editor-lite"), act_about, t));
        }
        None => {}
    }
    panel
}
pub(crate) fn settings_panel(s: &App, t: &tok::Theme) -> El {
    let themes = [
        (Look::Nocturne, "nocturne"),
        (Look::Daylight, "daylight"),
        (Look::Sepia, "sepia"),
        (Look::Ink, "ink"),
    ];
    let mut chips = row().w_full().gap(3.0);
    for (look, name) in themes {
        let shown = match (s.zh, name) {
            (true, "nocturne") => "夜曲",
            (true, "daylight") => "日光",
            (true, "sepia") => "棕褐",
            (true, "ink") => "墨黑",
            _ => name,
        };
        chips = chips.child(
            el()
                .key(format!("set-theme-{name}"))
                .h(24.0)
                .grow(1.0)
                .radius(5.0)
                .center()
                .fill(if s.look == look { tok::accent(0, true) } else { t.control_off })
                .child(text(shown).font(type_::SECTION).color(if s.look == look { t.bg } else { t.text_secondary }))
                .on_press(move |s: &mut App| s.look = look),
        );
    }
    let mut fonts = col().w_full().gap(3.0);
    for chunk in (0..MONO_PICKS.len()).collect::<Vec<_>>().chunks(3) {
        let mut row_fonts = row().w_full().gap(3.0);
        for &i in chunk {
            let label = MONO_PICKS[i].0;
            row_fonts = row_fonts.child(
                el()
                    .key(format!("set-font-{label}"))
                    .h(24.0)
                    .grow(1.0)
                    .radius(5.0)
                    .center()
                    .fill(if s.mono == i { tok::accent(0, true) } else { t.control_off })
                    .child(text(label).font(type_::SECTION).color(if s.mono == i { t.bg } else { t.text_secondary }))
                    .on_press_tx(move |s: &mut App, tx: &mut Tx| {
                        s.mono = i;
                        tx.set_font_families(SANS, MONO_PICKS[i].1);
                    }),
            );
        }
        fonts = fonts.child(row_fonts);
    }

    col()
        .key("settings")
        .w(252.0)
        .h_full()
        .gap(8.0)
        .padding(12.0)
        .fill(t.card)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text(s.tr("SETTINGS", "设置")).font(type_::SECTION).color(t.text_secondary))
                .child(
                    el()
                        .key("settings-close")
                        .size(22.0, 22.0)
                        .radius(5.0)
                        .center()
                        .child(text("×").font(type_::LABEL).color(t.text_secondary))
                        .on_press(|s: &mut App| s.settings_open = false),
                ),
        )
        .child(text(s.tr("Interface language", "界面语言")).font(type_::SECTION).color(t.text_secondary))
        .child(
            row()
                .w_full()
                .gap(3.0)
                .child(
                    el()
                        .key("set-lang-en")
                        .h(24.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if !s.zh { tok::accent(0, true) } else { t.control_off })
                        .child(text("English").font(type_::SECTION).color(if !s.zh { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.zh = false;
                            s.config.zh = false;
                            Config::save_lang(false);
                            s.note = "interface language: English".into();
                        }),
                )
                .child(
                    el()
                        .key("set-lang-zh")
                        .h(24.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if s.zh { tok::accent(0, true) } else { t.control_off })
                        .child(text("中文").font(type_::SECTION).color(if s.zh { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.zh = true;
                            s.config.zh = true;
                            Config::save_lang(true);
                            s.note = "界面语言：中文".into();
                        }),
                ),
        )
        .child(text(s.tr("Theme", "主题")).font(type_::SECTION).color(t.text_secondary))
        .child(chips)
        .child(text(s.tr("Monospace font", "等宽字体")).font(type_::SECTION).color(t.text_secondary))
        .child(fonts)
        .child(text(s.tr("Zoom", "缩放")).font(type_::SECTION).color(t.text_secondary))
        .child(
            row()
                .w_full()
                .gap(3.0)
                .items_center()
                .child(
                    el()
                        .key("set-zoom-out")
                        .size(30.0, 24.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .hover_fill(t.card)
                        .child(text("−").color(t.text))
                        .on_press(|s: &mut App| s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0)),
                )
                .child(text(format!("{:.0}%", s.zoom * 100.0)).font(type_::SECTION).color(t.text).grow(1.0).center())
                .child(
                    el()
                        .key("set-zoom-in")
                        .size(30.0, 24.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .hover_fill(t.card)
                        .child(text("+").color(t.text))
                        .on_press(|s: &mut App| s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0)),
                )
                .child(
                    el()
                        .key("set-zoom-reset")
                        .h(24.0)
                        .padding(8.0)
                        .radius(5.0)
                        .center()
                        .fill(t.control_off)
                        .hover_fill(t.card)
                        .child(text(s.tr("Reset", "重置")).font(type_::SECTION).color(t.text_secondary))
                        .on_press(|s: &mut App| s.zoom = 1.0),
                ),
        )
        .child(text(s.tr("Behavior", "行为")).font(type_::SECTION).color(t.text_secondary))
        .child(
            row()
                .w_full()
                .gap(3.0)
                .child(
                    el()
                        .key("set-wrap")
                        .h(26.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if s.wrap { tok::accent(0, true) } else { t.control_off })
                        .child(text(s.tr(if s.wrap { "wrap: on" } else { "wrap: off" }, if s.wrap { "换行：开" } else { "换行：关" })).font(type_::SECTION).color(if s.wrap { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| s.wrap = !s.wrap),
                )
                .child(
                    el()
                        .key("set-vim")
                        .h(26.0)
                        .grow(1.0)
                        .radius(5.0)
                        .center()
                        .fill(if s.vim { tok::accent(0, true) } else { t.control_off })
                        .child(text(s.tr(if s.vim { "vim: on" } else { "vim: off" }, if s.vim { "Vim：开" } else { "Vim：关" })).font(type_::SECTION).color(if s.vim { t.bg } else { t.text_secondary }))
                        .on_press(|s: &mut App| {
                            s.vim = !s.vim;
                            s.vim_mode = if s.vim { VimMode::Normal } else { VimMode::Insert };
                        }),
                ),
        )
        .child(text(s.tr("Tab width (soft tabs)", "制表符宽度（软 Tab）")).font(type_::SECTION).color(t.text_secondary))
        .child(
            row().w_full().gap(3.0).children([2usize, 4, 8].into_iter().map(|w| {
                el()
                    .key(format!("set-tab-{w}"))
                    .h(24.0)
                    .grow(1.0)
                    .radius(5.0)
                    .center()
                    .fill(if s.config.tab_width == w { tok::accent(0, true) } else { t.control_off })
                    .child(text(format!("{w}")).font(type_::SECTION).color(if s.config.tab_width == w { t.bg } else { t.text_secondary }))
                    .on_press(move |s: &mut App| {
                        s.config.tab_width = w;
                        s.note = if s.zh { format!("制表符宽度：{w} 空格") } else { format!("tab width: {w} spaces") };
                    })
            })),
        )
        .child(text(s.tr("Font smoothing", "字体平滑")).font(type_::SECTION).color(t.text_secondary))
        .child(
            el()
                .key("set-aa")
                .w_full()
                .h(26.0)
                .radius(5.0)
                .center()
                .fill(t.control_off)
                .child(text(s.current_smoothing().1).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.cycle_aa()),
        )
        .child(
            el()
                .key("set-help")
                .w_full()
                .h(26.0)
                .radius(5.0)
                .center()
                .fill(t.control_off)
                .child(text(s.tr("Keyboard shortcuts", "键盘快捷键")).font(type_::SECTION).color(t.text))
                .on_press(|s: &mut App| s.help_open = true),
        )
}

pub(crate) fn welcome(s: &App, t: &tok::Theme, pane_h: f32) -> El {
    col()
        .w_full()
        .h(pane_h)
        .grow(1.0)
        .center()
        .gap(10.0)
        .fill(t.bg)
        .child(text(s.tr("Open a file or a folder", "打开文件或文件夹")).font(type_::TITLE).color(t.text))
        .child(
            text(s.tr(
                "editor-lite has no project model: pick a folder and it lists the text files inside.",
                "editor-lite 没有项目模型：选择一个文件夹，它会列出里面的文本文件。",
            ))
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
        .child(
            row()
                .gap(8.0)
                .child(menu_action_tx("open-file", s.tr("Open file…", "打开文件…"), pick_file, t))
                .child(menu_action_tx("open-folder", s.tr("Open folder…", "打开文件夹…"), pick_folder, t))
                .child(menu_action("new", s.tr("New file", "新建文件"), act_new, t))
                .child(menu_action("settings", s.tr("Settings", "设置"), act_settings, t)),
        )
}

pub(crate) fn help_panel(s: &App, t: &tok::Theme) -> El {
    let rows: [(&str, &str, &str); 14] = [
        ("Ctrl+N / Ctrl+W / Ctrl+S", "new tab / close tab / save", "新建标签页 / 关闭标签页 / 保存"),
        ("Ctrl+O", "open a file", "打开文件"),
        ("Ctrl+Shift+O", "open a folder", "打开文件夹"),
        ("Ctrl+P", "quick open (files)", "快速打开文件"),
        ("Ctrl+Shift+P", "command palette", "命令面板"),
        ("Ctrl+F / Ctrl+H", "find / replace", "查找 / 替换"),
        ("Ctrl+Shift+F", "project search", "项目搜索"),
        ("Ctrl+E", "Markdown preview", "Markdown 预览"),
        ("Ctrl+T", "next theme", "切换下一主题"),
        ("Ctrl+= / Ctrl+- / Ctrl+0", "zoom in / out / reset", "放大 / 缩小 / 重置缩放"),
        ("Alt+Z", "toggle word wrap", "切换自动换行"),
        ("Ctrl+Alt+V", "toggle Vim mode", "切换 Vim 模式"),
        ("Ctrl+G", "go to line", "转到行"),
        ("F8 / Shift+F8", "next / previous diagnostic", "下一个 / 上一个诊断"),
    ];
    let mut list = col().w_full().gap(6.0);
    for (keys, en, zh) in rows {
        list = list.child(
            row()
                .w_full()
                .h(24.0)
                .items_center()
                .justify_between()
                .child(text(keys).font(type_::MONO_CAPTION).color(t.text))
                .child(text(s.tr(en, zh)).font(type_::SECTION).color(t.text_secondary)),
        );
    }
    col()
        .key("help")
        .w_full()
        .grow(1.0)
        .h_full()
        .padding(28.0)
        .gap(10.0)
        .fill(t.bg)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text(s.tr("KEYBOARD SHORTCUTS", "键盘快捷键")).font(type_::TITLE).color(t.text))
                .child(
                    el()
                        .key("help-close")
                        .size(24.0, 24.0)
                        .radius(5.0)
                        .center()
                        .child(text("×").font(type_::LABEL).color(t.text_secondary))
                        .on_press(|s: &mut App| s.help_open = false),
                ),
        )
        .child(list.grow(1.0).scroll(ScrollSpec { stick_bottom: false }))
}

pub(crate) fn act_new(s: &mut App) { s.new_doc(); }

pub(crate) fn act_save(s: &mut App) { s.save(); }

pub(crate) fn act_reload(s: &mut App, tx: &mut Tx) { s.run_command("reload from disk", tx); }

pub(crate) fn act_goto(s: &mut App, tx: &mut Tx) { s.run_command("go to line", tx); }

pub(crate) fn act_close_tab(s: &mut App) { let i = s.active; s.close(i); }

pub(crate) fn act_preview(s: &mut App) { s.preview = !s.preview; }

pub(crate) fn act_theme(s: &mut App) { s.look = s.look.next(); }

pub(crate) fn act_zoom_in(s: &mut App) { s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0); }

pub(crate) fn act_zoom_out(s: &mut App) { s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0); }

pub(crate) fn act_zoom_reset(s: &mut App) { s.zoom = 1.0; }

pub(crate) fn act_wrap(s: &mut App) { s.wrap = !s.wrap; }

pub(crate) fn act_vim(s: &mut App) {
    s.vim = !s.vim;
    s.vim_mode = if s.vim { VimMode::Normal } else { VimMode::Insert };
}

pub(crate) fn act_help(s: &mut App) { s.help_open = true; }

pub(crate) fn act_about(s: &mut App) { s.note = if s.zh { "editor-lite 0.2.3 — MIT，无遥测".into() } else { "editor-lite 0.2.3 — MIT, no telemetry".into() }; }

pub(crate) fn act_settings(s: &mut App) { s.settings_open = true; s.help_open = false; }

pub(crate) fn act_definition(s: &mut App) { s.request_definition(); }

pub(crate) fn act_hover(s: &mut App) { s.request_hover(); }

pub(crate) fn act_completion(s: &mut App) { s.request_completion(); }

pub(crate) fn act_split(s: &mut App) { s.toggle_split(); }

pub(crate) fn act_problems(s: &mut App) { s.problems_open = !s.problems_open; s.problem_at = None; }

pub(crate) fn act_find(s: &mut App, tx: &mut Tx) { open_find(s, tx, false); }

pub(crate) fn act_replace(s: &mut App, tx: &mut Tx) { open_find(s, tx, true); }

pub(crate) fn act_project_search(s: &mut App, tx: &mut Tx) {
    let mut input = TextEdit::new(String::new());
    input.set_single_line(true);
    s.search = Some(Search::new());
    tx.focus("search-input", false);
}

pub(crate) fn act_palette(s: &mut App, tx: &mut Tx) {
    let mut input = TextEdit::new(String::new());
    input.set_single_line(true);
    s.palette = Some(Palette { input, index: 0, commands: true });
    tx.focus("palette-input", false);
}
