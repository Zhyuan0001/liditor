//! Overlay panels: find/replace bar, command palette, project search, prompts, lists,
//! help, settings and the problems panel. Split by feature; re-exported under `overlays::*`.

mod find;
mod modals;
mod palette;
mod search;
mod settings;

pub(crate) use find::find_bar;
pub(crate) use modals::{
    branches_view, code_actions_view, diff_view, encoding_view, ex_view, floating_layer, fs_prompt_view,
    git_commit_view, git_discard_view, goto_view, help_panel, history_view, keymap_view, locations_view,
    peek_view, problems_panel, rename_prompt_view, save_as_view,
};
pub(crate) use palette::palette_view;
pub(crate) use search::{replace_preview_view, search_view};
pub(crate) use settings::settings_panel;
