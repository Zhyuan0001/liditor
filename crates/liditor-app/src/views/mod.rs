//! The root view and its layout: top bar, tabs, sidebar, editor, overlays and status bar.

pub(crate) mod editor;
pub(crate) mod overlays;
pub(crate) mod shell;
pub(crate) mod sidebar;

use rune::{Cx, El, col, row};

use crate::app::App;

/// Window layout constants (logical points at 100% zoom).
pub(crate) const TOP_H: f32 = 40.0;
pub(crate) const TAB_H: f32 = 34.0;
pub(crate) const STATUS_H: f32 = 24.0;
pub(crate) const SIDEBAR_W: f32 = 226.0;
pub(crate) const SETTINGS_W: f32 = 252.0;
pub(crate) const PROBLEMS_H: f32 = 200.0;

/// The Rune view callback: chrome, the active body view, status bar and floating layers.
pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    cx.zoom(s.zoom);
    let t = s.tokens();
    let k = s.kit();
    let window = cx.window_size();
    let view_h = window.1 / s.zoom;
    let view_w = window.0 / s.zoom;
    let (line, column) = s.caret();
    let selected = s.docs.get(s.active).map(|d| d.edit.selected().chars().count()).unwrap_or(0);

    let top = shell::top_bar(s, &t);
    let tabs = shell::tab_bar(s, &t);
    let status = shell::status_bar(s, &t, line, column, selected);

    let body = if s.help_open {
        overlays::help_panel(s, &t)
    } else if s.goto.is_some() {
        overlays::goto_view(s, &t)
    } else if s.ex.is_some() {
        overlays::ex_view(s, &t)
    } else if s.save_as.is_some() {
        overlays::save_as_view(s, &t)
    } else if s.fs_prompt.is_some() {
        overlays::fs_prompt_view(s, &t)
    } else if s.rename_prompt.is_some() {
        overlays::rename_prompt_view(s, &t)
    } else if s.encoding_prompt.is_some() {
        overlays::encoding_view(s, &t)
    } else if s.git_discard.is_some() {
        overlays::git_discard_view(s, &t)
    } else if s.git_prompt {
        overlays::git_commit_view(s, &t)
    } else if s.key_map_open {
        overlays::keymap_view(s, &t)
    } else if s.code_actions.is_some() {
        overlays::code_actions_view(s, &t)
    } else if s.locations.is_some() {
        overlays::locations_view(s, &t)
    } else if s.peek.is_some() {
        overlays::peek_view(s, &t)
    } else if s.diff_open {
        overlays::diff_view(s, &k, &t)
    } else if s.history.is_some() {
        overlays::history_view(s, &t)
    } else if s.palette.is_some() {
        overlays::palette_view(s, &t)
    } else if s.search.is_some() {
        overlays::search_view(s, &t)
    } else {
        let problems_h = if s.problems_open { PROBLEMS_H } else { 0.0 };
        let find_h = match &s.find {
            Some(f) if f.replace.is_some() => 76.0,
            Some(_) => 38.0,
            None => 0.0,
        };
        let crumbs_h = if s.docs.get(s.active).is_some_and(|d| d.path.is_some()) { 24.0 } else { 0.0 };
        let chrome = TOP_H + TAB_H + STATUS_H + find_h + problems_h + crumbs_h;
        let pane_h = (view_h - chrome - 6.0).max(180.0);

        let main = if s.preview {
            let frac = s.preview_frac.clamp(0.2, 0.75);
            row()
                .w_full()
                .grow(1.0)
                .child(col().grow(1.0 - frac).shrink().h_full().child(editor::editor_doc(s, s.active, &k, &t, pane_h, None)))
                .child(editor::preview_divider(&t, view_w))
                .child(editor::preview_pane(s, &k, &t, pane_h, frac))
        } else if let Some(second) = s.split.filter(|i| *i < s.docs.len() && *i != s.active) {
            row()
                .w_full()
                .grow(1.0)
                .gap(1.0)
                .child(col().grow(1.0).shrink().h_full().child(editor::editor_doc(s, s.active, &k, &t, pane_h, None)))
                .child(col().grow(1.0).shrink().h_full().child(editor::editor_doc(s, second, &k, &t, pane_h, None)))
        } else if s.welcome_blank() {
            row().w_full().grow(1.0).child(editor::welcome(s, &t, pane_h))
        } else {
            row().w_full().grow(1.0).child(editor::editor_doc(s, s.active, &k, &t, pane_h, None))
        };

        let editor_col = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .fill(t.bg)
            .child(if s.docs.get(s.active).is_some_and(|d| d.path.is_some()) { editor::breadcrumbs(s, &t) } else { col().w_full().h(0.0) })
            .child(overlays::find_bar(s, &t))
            .child(main)
            .child(editor::lsp_overlay(s, &t))
            .child(if s.problems_open { overlays::problems_panel(s, &t) } else { col().w_full().h(0.0) });

        let mut body_row = row().w_full().grow(1.0).h_full();
        if s.sidebar_open {
            body_row = body_row.child(sidebar::sidebar(s, &t));
        }
        body_row = body_row.child(editor_col);
        if s.settings_open {
            body_row = body_row.child(overlays::settings_panel(s, &t));
        }
        body_row
    };

    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(top)
        .child(tabs)
        .child(body)
        .child(status)
        .child(shell::menu_scrim(s))
        .child(shell::menu_overlay(s, &t))
}

/// A reusable centered modal card used by the overlay views.
pub(crate) fn modal_card(width: f32, t: &rune::tok::Theme) -> El {
    col()
        .w(width)
        .gap(8.0)
        .padding(14.0)
        .radius(10.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(16.0, 36.0, rune::oklcha(0.0, 0.0, 0.0, 0.45))
}
