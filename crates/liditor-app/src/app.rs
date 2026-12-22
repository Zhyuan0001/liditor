//! Application state, buffers, startup, polling and watching.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use liditor_core::config::{AutoSaveMode, ColorMode, Config, Language, ThemeChoice};
use liditor_core::encoding::{self, TextEncoding};
use liditor_core::fold::{FoldRange, FoldState};
use liditor_core::session::backup_path;
use liditor_core::text::{Eol, markdown_sections, section_at};
use liditor_lsp::protocol::HoverInfo;
use liditor_lsp::LspClient;
use liditor_ui::i18n::tr;
use liditor_ui::theme;
use rune::{FontSmoothing, TextEdit, Tx, Waker};

use crate::files::{name_of, scan_files};
use crate::menu::Menu;
use crate::search_ops::{Find, Palette, Search};
use crate::views::sidebar::SidebarTab;

/// A font-smoothing choice in the cycle order of `Ctrl+Alt+A`; `aa == 0` means follow the system.
pub(crate) const SMOOTH_PICKS: [(FontSmoothing, &str); 5] = [
    (FontSmoothing::WindfoilChromium, "gray"),
    (FontSmoothing::Windfoil, "dilated"),
    (FontSmoothing::WindfoilRgb, "rgb"),
    (FontSmoothing::Off, "off"),
    (FontSmoothing::Slug, "slug"),
];

pub(crate) const AA_COUNT: usize = SMOOTH_PICKS.len() + 1;

/// Map a config `font_smoothing` value back to the cycle index (`auto`/unknown -> 0).
pub(crate) fn aa_from_name(name: &str) -> usize {
    SMOOTH_PICKS
        .iter()
        .position(|(_, label)| label.eq_ignore_ascii_case(name.trim()))
        .map(|i| i + 1)
        .unwrap_or(0)
}

/// Config value for a cycle index.
pub(crate) fn aa_name(aa: usize) -> &'static str {
    if aa == 0 { "auto" } else { SMOOTH_PICKS[aa.min(AA_COUNT - 1) - 1].1 }
}

/// A jump target in the navigation history.
#[derive(Clone, Debug)]
pub(crate) struct Loc {
    pub path: PathBuf,
    pub line: u32,
    pub col: u32,
}

/// Per-frame decoration cache for the editor surface: whole-text scans (brackets, indent guides,
/// same-word highlight) are only redone when the text, caret or theme inputs change.
pub(crate) struct DecorCache {
    pub doc: usize,
    pub text: String,
    pub colors: [rune::Color; 3],
    pub lang: Option<&'static str>,
    pub guide_color: rune::Color,
    pub tab_width: usize,
    pub indent_guides: bool,
    pub base: Vec<rune::Span>,
    pub word_doc: usize,
    pub word_focus: usize,
    pub word_accent: rune::Color,
    pub word: Vec<rune::Span>,
}

impl DecorCache {
    pub(crate) fn new() -> DecorCache {
        DecorCache {
            doc: usize::MAX,
            text: String::new(),
            colors: [rune::Color::WHITE; 3],
            lang: None,
            guide_color: rune::Color::WHITE,
            tab_width: 0,
            indent_guides: false,
            base: Vec::new(),
            word_doc: usize::MAX,
            word_focus: usize::MAX,
            word_accent: rune::Color::WHITE,
            word: Vec::new(),
        }
    }
}

/// One open buffer.
pub(crate) struct Doc {
    pub path: Option<PathBuf>,
    pub name: String,
    pub edit: TextEdit,
    pub lang: Option<&'static str>,
    pub saved: String,
    pub dirty: bool,
    /// mtime the buffer was last reconciled with; `None` before the first stat.
    pub stamp: Option<SystemTime>,
    pub eol: Eol,
    pub bom: bool,
    pub encoding: TextEncoding,
    /// A file decoded lossily (not valid UTF-8, no encoding chosen) refuses to write over itself.
    pub read_only: bool,
    /// Disk and buffer both moved since the last reconcile: the next save would clobber.
    pub conflict: bool,
    /// Folding state for this buffer.
    pub folds: Vec<FoldRange>,
    pub fold_state: FoldState,
    pub folds_dirty: bool,
    /// Fold ranges reported by the language server (0-based lines, converted to our model).
    pub lsp_folds: Vec<FoldRange>,
    pub pinned: bool,
    /// True while this tab is a reusable preview tab (single click in the tree / quick open).
    pub preview: bool,
    /// The startup welcome/start page tab (an untitled buffer that shows the start view).
    pub welcome: bool,
}

impl Doc {
    pub(crate) fn new(path: Option<PathBuf>, name: String, text: String, lang: Option<&'static str>, eol: Eol, bom: bool, encoding: TextEncoding, read_only: bool) -> Doc {
        let mut edit = TextEdit::new(text);
        edit.set_line_home_end(true);
        edit.set_caret(0);
        let saved = if path.is_some() { edit.text.clone() } else { String::new() };
        let dirty = path.is_none() && !edit.text.is_empty();
        Doc {
            path,
            name,
            edit,
            lang,
            saved,
            dirty,
            stamp: None,
            eol,
            bom,
            encoding,
            read_only,
            conflict: false,
            folds: Vec::new(),
            fold_state: FoldState::new(),
            folds_dirty: true,
            lsp_folds: Vec::new(),
            pinned: false,
            preview: false,
            welcome: false,
        }
    }

    pub(crate) fn is_markdown(&self) -> bool {
        self.lang == Some("markdown") || self.name.to_lowercase().ends_with(".md")
    }

    /// Current 1-based (line, character column) of the primary caret for the status bar.
    pub(crate) fn caret_line_col(&self) -> (usize, usize) {
        let byte = self.edit.focus.min(self.edit.text.len());
        let line = self.edit.line_of_byte(byte);
        let (start, _) = liditor_core::text::line_bounds(&self.edit.text, line);
        let col = self.edit.text[start..byte.min(self.edit.text.len())].chars().count() + 1;
        (line + 1, col)
    }
}

/// A prompt asking the user to pick an encoding either to reopen or to save the active buffer.
pub(crate) struct EncodingPrompt {
    /// True: reopen from disk with the chosen encoding. False: change the save encoding.
    pub reopen: bool,
}

/// The rename-symbol input overlay: the new name and the symbol position it replaces.
pub(crate) struct RenamePrompt {
    pub input: TextEdit,
    pub uri: String,
    pub line: u32,
    pub col: u32,
}

/// Completion popup state.
pub(crate) struct CompletionState {
    pub items: Vec<liditor_lsp::CompletionEntry>,
    pub index: usize,
    /// Document URI that requested this list. Accepting a completion only touches this document
    /// (and only while it is still the active document), never whichever tab was switched to later.
    pub uri: String,
    /// Monotonic popup generation so resolve results from an earlier list never touch a newer one.
    pub popup_gen: u64,
}

/// A list of jump targets shown in an overlay (references, definitions, peek).
/// An in-flight LSP formatting request. Request ids are only unique per server connection, so the
/// map key is `(client.lang, request_id)`; `uri` binds both the reply and the timeout fallback to
/// the file that asked for formatting, not whichever tab happens to be active later.
pub(crate) struct PendingFormat {
    pub uri: String,
    pub save_after: bool,
    pub since: std::time::Instant,
}

pub(crate) struct LocationList {
    pub title_key: &'static str,
    pub items: Vec<Loc>,
    pub index: usize,
}

/// A single location previewed inline (Peek Definition).
pub(crate) struct PeekState {
    pub loc: Loc,
    pub lines: Vec<String>,
    /// Index inside `lines` of the target line.
    pub focus: usize,
}

/// Outline item flattened for the sidebar.
#[derive(Clone, Debug)]
pub(crate) struct OutlineItem {
    pub name: String,
    pub line: u32,
    pub depth: usize,
    pub kind: u32,
}

/// Local-history browser state: the file and its snapshots (newest first).
pub(crate) struct HistoryView {
    pub path: PathBuf,
    /// `(label, snapshot file)` pairs, newest first.
    pub entries: Vec<(String, PathBuf)>,
}

/// A tab closed recently, kept for "Reopen Closed Tab".
#[derive(Clone)]
pub(crate) struct ClosedTab {
    pub path: Option<PathBuf>,
    pub text: String,
}

/// How a split editor lays out its second pane.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SplitAxis {
    Right,
    Down,
}

pub(crate) struct App {
    // Workspace and buffers
    pub root: PathBuf,
    pub files: Vec<PathBuf>,
    pub docs: Vec<Doc>,
    pub active: usize,
    pub split: Option<usize>,
    /// Optional third pane showing another buffer (active + split + split_extra side by side or
    /// stacked); `open_split` adds it when two panes are already visible.
    pub split_extra: Option<usize>,
    /// Direction of the split editor (right / down) and its fraction of the pane.
    pub split_axis: SplitAxis,
    pub split_frac: f32,
    pub tree_expanded: HashSet<PathBuf>,
    pub tree_sel: Option<PathBuf>,
    pub sidebar_tab: SidebarTab,
    pub sidebar_open: bool,
    /// Explorer width in view points; dragged by its right-edge handle and persisted.
    pub sidebar_w: f32,
    pub outline_filter: String,
    pub tree_filter_open: bool,
    pub tree_filter: TextEdit,

    // UI overlays and chrome
    pub menu: Option<Menu>,
    /// Menu label that hover just switched the open menu to (so the click that follows keeps it
    /// open instead of toggling it closed).
    pub menu_hover: Option<Menu>,
    pub settings_open: bool,
    pub settings_cat: SettingsCat,
    pub settings_search: TextEdit,
    pub font_primary_input: TextEdit,
    pub font_fallback_input: TextEdit,
    pub git_program_input: TextEdit,
    pub bg_image_input: TextEdit,
    /// Image cache for the user wallpaper (`background = "image"`), created in `setup`.
    pub bg_cache: Option<rune::ImageCache>,
    /// Loaded wallpaper: `(path, handle)`; the handle decodes on Rune's image worker.
    pub bg_image: Option<(String, rune::Image)>,
    pub lsp_key_input: TextEdit,
    pub lsp_cmd_input: TextEdit,
    pub lsp_form_error: String,
    pub local_fonts: Vec<String>,
    /// Whether the long local-font picker in Settings is expanded (collapsed by default keeps
    /// the All-settings page light: 100+ font rows otherwise shaped on every open).
    pub fonts_expanded: bool,
    /// Receives the local font families discovered on a background thread in `setup`; empty
    /// until the first poll after they arrive.
    pub local_fonts_rx: Option<std::sync::mpsc::Receiver<Vec<String>>>,
    pub help_open: bool,
    pub key_map_open: bool,
    pub key_record: Option<usize>,
    pub md_mode: liditor_core::config::MarkdownMode,
    pub md_last_preview: liditor_core::config::MarkdownMode,
    /// True when glass was turned off from the startup software-render hint (`LIDITOR_GLASS=off`
    /// or a lavapipe/llvmpipe ICD in the environment). Runtime CPU rendering is tracked by
    /// `renderer_cpu` instead, so hardware GPU handover can re-enable glass automatically.
    pub glass_degraded: bool,
    pub glass_forced: bool,
    /// Whether Rune is currently presenting with its CPU renderer, synced from
    /// `Cx::renderer_kind()` at the top of every view build.
    pub renderer_cpu: std::cell::Cell<bool>,
    /// True while the OS window backdrop (Windows 11 Desktop Acrylic / Mica) is active and glass
    /// is on: surfaces lower their fill alpha so the blurred desktop shows through the window.
    pub os_glass: std::cell::Cell<bool>,
    /// Zoom applied to the last view build (`s.zoom * ui_density`). `Cx::window_size()` reports
    /// the window divided by the previously committed zoom, so the view multiplies by this to
    /// recover the real window size before choosing the next zoom.
    pub view_scale: std::cell::Cell<f32>,
    /// Logical view size of the last frame (window points divided by scale), for overlays that
    /// size lists relative to the available area.
    pub view_w: std::cell::Cell<f32>,
    pub view_h: std::cell::Cell<f32>,
    /// The status-bar path popover (breadcrumb segments and path actions) is open.
    pub path_menu: bool,
    /// Live bindings updated by the editor's scroll callback for the minimap viewport indicator.
    pub minimap_offset: rune::Live<[f32; 2]>,
    pub minimap_height_frac: rune::Live<f32>,
    /// Vertical scroll offset (points) of the active code editor, shared with its scroll callback.
    pub editor_scroll: std::rc::Rc<std::cell::Cell<f32>>,
    /// Fold-header model lines currently pinned by sticky scroll.
    pub sticky_headers: std::cell::RefCell<Vec<u32>>,
    pub preview_text: String,
    pub preview_blocks: Vec<String>,
    pub preview_doc: usize,
    pub preview_section: usize,
    pub preview_at: f64,
    pub preview_dirty: bool,
    pub preview_frac: f32,
    pub decor_cache: std::cell::RefCell<DecorCache>,
    pub palette: Option<Palette>,
    /// In-window text context menu request from Rune's field-menu hook (Linux/fallback).
    pub field_menu: Option<rune::FieldMenuRequest>,
    pub find: Option<Find>,
    pub find_history: Vec<String>,
    pub search: Option<Search>,
    /// Diff-like preview of a project-wide replace before it is applied.
    pub replace_preview: Option<crate::search_ops::ReplacePreview>,
    pub goto: Option<TextEdit>,
    pub ex: Option<TextEdit>,
    pub save_as: Option<TextEdit>,
    pub fs_prompt: Option<crate::files::FsPrompt>,
    pub encoding_prompt: Option<EncodingPrompt>,
    pub rename_prompt: Option<RenamePrompt>,
    pub close_armed: Option<usize>,
    pub closed_tabs: Vec<ClosedTab>,
    pub note: String,
    /// Last note text seen by the poll timer (to detect new toasts) and when the current toast
    /// expires. Notes float as a bottom toast instead of living in the status bar.
    pub note_seen: String,
    pub note_until: f64,

    // Settings/state mirrored from config and session
    pub config: Config,
    pub theme: ThemeChoice,
    /// Follow system / force light / force dark.
    pub color_mode: ColorMode,
    pub theme_light: ThemeChoice,
    pub theme_dark: ThemeChoice,
    /// Latest system dark preference seen in the view (`Cx::system_dark`).
    pub system_dark: std::cell::Cell<bool>,
    /// Effective built-in theme for the current color mode and system appearance.
    pub resolved_theme: std::cell::Cell<ThemeChoice>,
    /// User theme files found in `<config dir>/themes`.
    pub custom_themes: Vec<liditor_core::theme_file::CustomTheme>,
    /// Selected user theme id; overrides `theme` while present.
    pub custom_theme: Option<String>,
    pub custom_kit: Option<rune_kit::Kit>,
    pub custom_syntax: Option<rune_kit::syntax::SyntaxTheme>,
    pub style: liditor_core::config::StyleChoice,
    pub lang: Language,
    pub zoom: f32,
    pub mono: usize,
    pub wrap: bool,
    pub aa: usize,
    pub aa_dirty: bool,
    pub recent_commands: Vec<String>,

    // Vim state
    pub vim: bool,
    pub vim_mode: crate::vim_ops::VimMode,
    pub vim_count: usize,
    pub vim_pending: Option<char>,
    pub vim_op: Option<(char, usize)>,
    pub vim_obj_prefix: Option<char>,
    pub vim_repeat: Option<crate::vim_ops::VimRepeat>,
    pub vim_yank: String,
    pub vim_yank_line: bool,
    /// Named Vim registers (`"a` … `"z`): `(text, linewise)`.
    pub vim_regs: std::collections::HashMap<char, (String, bool)>,
    /// Register selected by `"x` for the next yank/delete/paste, and pending-input flags.
    pub vim_reg: Option<char>,
    pub vim_pending_reg: bool,
    pub vim_q_pending: bool,
    pub vim_at_pending: bool,
    /// Vim macro recording: register being recorded, its keys, and saved macros.
    pub vim_recording: Option<char>,
    pub vim_macro_buf: Vec<rune::Key>,
    pub vim_macros: std::collections::HashMap<char, Vec<rune::Key>>,
    pub vim_anchor: Option<usize>,
    /// Pending block insert/change started from a visual-block `I`/`A`/`c`.
    pub vim_block_insert: Option<crate::vim_ops::BlockInsert>,
    pub vim_search: Option<String>,

    // LSP
    pub lsp: Vec<LspClient>,
    pub lsp_tried: Vec<String>,
    pub wake: Option<Waker>,
    pub problems_open: bool,
    pub problem_at: Option<usize>,
    pub hover: Option<HoverInfo>,
    pub hover_at: Option<f64>,
    pub completions: Option<CompletionState>,
    pub signature: Option<liditor_lsp::SignatureHelpInfo>,
    pub outline: Vec<OutlineItem>,
    pub outline_doc: Option<PathBuf>,
    pub outline_requested: Option<String>,
    pub locations: Option<LocationList>,
    pub peek: Option<PeekState>,
    pub code_actions: Option<Vec<liditor_lsp::CodeActionItem>>,
    /// Server key (`client.lang`) that produced the current code action list or single-item action.
    pub code_actions_client: Option<String>,
    pub pending_folds_uri: Option<String>,
    pub pending_symbols_uri: Option<String>,
    pub folds_requested_uri: Option<String>,
    /// Latest `textDocument/completion` request `(client.lang, id)`; older replies are ignored.
    pub pending_completion_req: Option<(String, i64)>,
    pub completion_gen: u64,
    /// In-flight `completionItem/resolve` requests by `(client.lang, request_id)` -> `(popup_gen, item_index, label)`.
    pub pending_completion_resolves: std::collections::HashMap<(String, i64), (u64, usize, String)>,
    /// Deferred accept waiting for an item's `completionItem/resolve` (automatic imports):
    /// `(popup_gen, item_index, label, doc_uri, expected_caret, started_at)`. Bounded by a short timeout in `poll`.
    pub pending_accept_completion: Option<(u64, usize, String, String, usize, std::time::Instant)>,
    pub pending_hover_req: Option<(String, i64)>,
    pub pending_signature_req: Option<(String, i64)>,
    pub pending_code_action_req: Option<(String, i64)>,
    pub pending_code_action_resolves: std::collections::HashSet<(String, i64)>,
    /// In-flight `textDocument/definition` requests `(client.lang, id)` -> `(origin_uri, is_peek)`.
    pub pending_definition_reqs: std::collections::HashMap<(String, i64), (String, bool)>,
    /// In-flight `textDocument/formatting` requests keyed by `(client.lang, request_id)`.
    pub pending_formats: std::collections::HashMap<(String, i64), PendingFormat>,
    pub pending_focus: Option<String>,
    pub pending_font: Option<usize>,
    pub pending_peek: bool,
    pub pending_rename_req: Option<(String, i64, String, u32, u32)>,
    /// Previous selections saved by smart expand (`Shift+Alt+Right`) for `Shrink Selection`.
    pub selection_history: Vec<(usize, usize)>,
    /// In-flight `textDocument/selectionRange` request: `(doc_index, sel_start, sel_end)`.
    pub pending_selection: Option<(usize, usize, usize)>,
    pub recent_workspaces: Vec<PathBuf>,
    pub git: crate::git::GitStatus,
    pub git_log: Vec<crate::git::GitLogEntry>,
    /// Commit-history filter text and how many rows are shown (pagination step 20).
    pub git_log_filter: TextEdit,
    pub git_log_limit: usize,
    pub git_worker: Option<crate::git_worker::GitWorker>,
    pub git_status_inflight: bool,
    pub git_blame_inflight: bool,
    pub git_marks_inflight: bool,
    pub git_at: f64,
    pub git_commit: TextEdit,
    pub git_amend: bool,
    pub git_prompt: bool,
    pub git_discard: Option<GitDiscard>,
    pub tab_drag: Option<TabDrag>,
    /// Right-click context menu on an explorer row.
    pub tree_menu: Option<TreeMenu>,
    pub blame: Option<String>,
    pub blame_key: Option<(PathBuf, u32)>,
    pub blame_at: f64,
    pub git_marks: Vec<(u32, u8)>,
    pub git_marks_path: Option<PathBuf>,
    pub git_marks_at: f64,
    pub diff_title: String,
    /// Unstaged hunks of the single file currently shown in the diff view.
    pub diff_hunks: Vec<crate::git::DiffHunk>,
    /// Hunk index whose per-line picker is expanded in the diff view.
    pub diff_line_open: Option<usize>,
    /// `(relative path, staged)` of the single-file diff on screen, when any.
    pub diff_file: Option<(PathBuf, bool)>,
    /// Local branches shown in the branch picker overlay while it is open.
    pub branches: Option<Vec<crate::git::GitBranch>>,
    pub workspace_symbols: Vec<liditor_lsp::protocol::WorkspaceSymbol>,
    pub edit_stamp_pending: bool,
    pub diff: rune_kit::diff::DiffState,
    pub diff_open: bool,
    pub history: Option<HistoryView>,
    pub nav_back: Vec<Loc>,
    pub nav_forward: Vec<Loc>,

    // Timing
    pub last_watch: f64,
    pub last_fingerprint: String,
    pub last_edit_at: f64,
    pub pending_command: Option<String>,
}

/// Explorer right-click menu anchor and target.
pub(crate) struct TreeMenu {
    pub path: PathBuf,
    pub x: f32,
    pub y: f32,
    pub is_dir: bool,
}

/// Category filter for the settings panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SettingsCat {
    All,
    Appearance,
    Editor,
    Markdown,
    Git,
    Keys,
}

impl SettingsCat {
    pub(crate) const ALL: [SettingsCat; 6] = [
        SettingsCat::All,
        SettingsCat::Appearance,
        SettingsCat::Editor,
        SettingsCat::Markdown,
        SettingsCat::Git,
        SettingsCat::Keys,
    ];

    pub(crate) fn id(self) -> &'static str {
        match self {
            SettingsCat::All => "all",
            SettingsCat::Appearance => "appearance",
            SettingsCat::Editor => "editor",
            SettingsCat::Markdown => "markdown",
            SettingsCat::Git => "git",
            SettingsCat::Keys => "keys",
        }
    }

    pub(crate) fn label_key(self) -> &'static str {
        match self {
            SettingsCat::All => "settings.cat_all",
            SettingsCat::Appearance => "settings.cat_appearance",
            SettingsCat::Editor => "settings.cat_editor",
            SettingsCat::Markdown => "settings.cat_markdown",
            SettingsCat::Git => "settings.cat_git",
            SettingsCat::Keys => "settings.cat_keys",
        }
    }
}

/// `LIDITOR_GLASS=on|force|1` keeps glass on even in slow/software environments (screenshots).
fn glass_forced_hint() -> bool {
    std::env::var("LIDITOR_GLASS")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "on" | "1" | "true" | "force"))
        .unwrap_or(false)
}

/// Heuristic for a software Vulkan adapter (lavapipe/llvmpipe) from the environment, or an
/// explicit `LIDITOR_GLASS=on|off` override used by tests and screenshots.
fn software_render_hint() -> bool {
    for key in ["LIDITOR_GLASS", "LIDITOR_EFFECTS"] {
        if let Ok(v) = std::env::var(key) {
            match v.trim().to_ascii_lowercase().as_str() {
                "on" | "1" | "true" | "force" => return false,
                "off" | "0" | "false" => return true,
                _ => {}
            }
        }
    }
    for key in ["VK_ICD_FILENAMES", "VK_DRIVER_FILES"] {
        if let Ok(v) = std::env::var(key) {
            let lower = v.to_ascii_lowercase();
            if lower.contains("lvp") || lower.contains("lavapipe") || lower.contains("llvmpipe") {
                return true;
            }
        }
    }
    false
}

/// Whether frosted glass and ambient effects should draw. Glass is skipped while Rune draws on
/// the CPU renderer: a blurred overlay inside a fade/layer would otherwise hit
/// `NeedsGpu::BackdropBlur` and hand the window to a software Vulkan adapter (lavapipe/WARP).
/// `LIDITOR_GLASS=on` (`forced`) overrides both the startup hint and the CPU renderer.
fn glass_effective(
    style: liditor_core::config::StyleChoice,
    glass_effects: bool,
    forced: bool,
    degraded: bool,
    renderer_cpu: bool,
) -> bool {
    style == liditor_core::config::StyleChoice::Modern
        && glass_effects
        && (forced || (!degraded && !renderer_cpu))
}

/// A pending "discard changes" confirmation: `(path, untracked)` pairs.
#[derive(Clone, Debug)]
pub(crate) struct GitDiscard {
    pub paths: Vec<(PathBuf, bool)>,
}

/// In-flight pointer drag of a tab: index at press, current index and dx already consumed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TabDrag {
    pub orig: usize,
    pub cur: usize,
    pub applied: f32,
}

impl App {
    /// Translate a UI string key for the current interface language.
    pub(crate) fn t(&self, key: &'static str) -> &'static str {
        tr(self.lang, key)
    }

    pub(crate) fn is_zh(&self) -> bool {
        self.lang.is_zh()
    }

    /// Persist a top-level setting to `config.toml` (comments and other keys are kept).
    pub(crate) fn persist(&self, key: &str, value: &str) {
        liditor_core::config::save_value(key, value);
    }

    /// Update one `[lsp]` entry in memory and in `config.toml`; `None` removes the entry.
    pub(crate) fn set_lsp_override(&mut self, key: &str, command: Option<&str>) {
        let key = key.trim().trim_start_matches('.');
        if key.is_empty() {
            return;
        }
        let cmd = command.map(str::trim).filter(|c| !c.is_empty());
        liditor_core::config::save_lsp_entry(key, cmd);
        self.config.lsp.retain(|e| !e.key.trim_start_matches('.').eq_ignore_ascii_case(key));
        if let Some(cmd) = cmd {
            let mut parts = liditor_core::config::split_command_line(cmd).into_iter();
            if let Some(prog) = parts.next() {
                self.config.lsp.push(liditor_core::config::LspEntry {
                    key: key.to_string(),
                    program: prog,
                    args: parts.collect(),
                });
            }
        }
        if self.config.lsp_enabled {
            self.lsp_tried.clear();
        }
    }

    /// Record (or clear, with `None`) a keybinding override and persist it under `[keys]`.
    pub(crate) fn persist_key_override(&mut self, action: &str, combo: Option<&str>) {
        let want_combo = combo.map(liditor_core::config::normalize_combo);
        self.config.keys.retain(|(c, a)| {
            if a == action {
                return false;
            }
            match &want_combo {
                Some(n) if !n.is_empty() => liditor_core::config::normalize_combo(c) != *n,
                _ => true,
            }
        });
        if let Some(c) = combo {
            self.config.keys.push((c.to_string(), action.to_string()));
        }
        liditor_core::config::save_key_override(action, combo);
    }

    /// Record a workspace at the front of the recent list (max 10, newest first).
    pub(crate) fn remember_workspace(&mut self, dir: PathBuf) {
        self.recent_workspaces.retain(|p| p != &dir);
        self.recent_workspaces.insert(0, dir);
        self.recent_workspaces.truncate(10);
    }

    pub(crate) fn surface_style(&self) -> theme::Surface {
        theme::surface(self.style)
    }

    /// Whether frosted glass and ambient effects are currently drawn.
    pub(crate) fn glass_on(&self) -> bool {
        glass_effective(self.style, self.config.glass_effects, self.glass_forced, self.glass_degraded, self.renderer_cpu.get())
    }

    /// Keep `renderer_cpu` in step with Rune's active renderer for this window.
    pub(crate) fn sync_renderer(&self, kind: rune::RendererKind) -> bool {
        let cpu = kind.is_cpu();
        let changed = self.renderer_cpu.replace(cpu) != cpu;
        if changed {
            crate::diag::log(format!("renderer cpu={cpu}"));
        }
        changed
    }

    /// Toggle the manual frosted-glass preference; turning it on clears the startup hint.
    pub(crate) fn toggle_glass_effects(&mut self) {
        self.config.glass_effects = !self.config.glass_effects;
        if self.config.glass_effects {
            self.glass_degraded = false;
        }
        self.persist("glass_effects", if self.config.glass_effects { "true" } else { "false" });
    }

    /// Scale a base glass fill alpha by the user's `glass_tint` tuning (1.0 at the default).
    pub(crate) fn glass_alpha(&self, base: f32) -> f32 {
        let scale = (self.config.glass_tint / liditor_core::config::GLASS_TINT_DEFAULT).clamp(0.25, 2.2);
        (base * scale).clamp(0.03, 0.98)
    }

    /// Fill alpha for a glass surface; while the OS window backdrop is active the tint drops so
    /// the blurred desktop colours show through the app window.
    pub(crate) fn glass_fill_alpha(&self, base: f32) -> f32 {
        if self.os_glass.get() {
            self.glass_alpha(base * 0.78)
        } else {
            self.glass_alpha(base)
        }
    }

    /// Backdrop blur sigma (points) for a surface: `factor` keeps the original hierarchy between
    /// bars (1.35), panels/menus (1.5) and dialogs (1.55–1.7) while `glass_blur` sets the scale.
    pub(crate) fn glass_sigma(&self, factor: f32) -> f32 {
        (self.config.glass_blur * factor / 1.5).clamp(0.0, 64.0)
    }

    /// Strength of the liquid-glass specular sheen, rim and inner shadow.
    pub(crate) fn glass_highlight_k(&self) -> f32 {
        self.config.glass_highlight.clamp(0.0, 1.5)
    }

    /// Sidebar / file-manager surface opacity: readable by default, lower for a frostier side
    /// panel, and slightly lighter while the OS window backdrop supplies its own blur.
    pub(crate) fn sidebar_alpha(&self) -> f32 {
        let a = self.config.sidebar_opacity.clamp(0.35, 1.0);
        if self.os_glass.get() { (a * 0.90).clamp(0.35, 0.97) } else { a }
    }

    /// Editor column fill alpha: more translucent when a custom background is behind it.
    pub(crate) fn editor_glass_alpha(&self) -> f32 {
        use liditor_core::config::BackgroundStyle;
        let base = match self.config.background {
            BackgroundStyle::Solid => 0.80,
            BackgroundStyle::Image => 0.40,
            _ => 0.54,
        };
        self.glass_fill_alpha(base)
    }

    /// Resolve `(re)load` the wallpaper image for the current `background_image` config.
    pub(crate) fn reload_background_image(&mut self) {
        let want = self.config.background_image.clone().filter(|p| !p.trim().is_empty());
        if let Some((cur, _)) = &self.bg_image {
            if Some(cur) == want.as_ref() {
                return;
            }
        }
        self.bg_image = None;
        if let (Some(cache), Some(path)) = (self.bg_cache.as_ref(), want) {
            let img = cache.file_scaled(&path, 2560.0, 1.0);
            self.bg_image = Some((path, img));
        }
    }

    /// Restore every glass/background tuning value (but keep the on/off switches and backdrop).
    pub(crate) fn reset_glass_defaults(&mut self) {
        use liditor_core::config::*;
        let background = BackgroundStyle::Aurora;
        {
            let c = &mut self.config;
            c.glass_blur = GLASS_BLUR_DEFAULT;
            c.glass_tint = GLASS_TINT_DEFAULT;
            c.glass_highlight = GLASS_HIGHLIGHT_DEFAULT;
            c.glass_ambient = GLASS_AMBIENT_DEFAULT;
            c.background = background;
            c.background_image = None;
            c.background_dim = BACKGROUND_DIM_DEFAULT;
            c.sidebar_opacity = SIDEBAR_OPACITY_DEFAULT;
        }
        self.persist("glass_blur", &format!("{GLASS_BLUR_DEFAULT:.1}"));
        self.persist("glass_tint", &format!("{GLASS_TINT_DEFAULT:.2}"));
        self.persist("glass_highlight", &format!("{GLASS_HIGHLIGHT_DEFAULT:.2}"));
        self.persist("glass_ambient", &format!("{GLASS_AMBIENT_DEFAULT:.2}"));
        self.persist("background", background.name());
        self.persist("background_image", "");
        self.persist("background_dim", &format!("{BACKGROUND_DIM_DEFAULT:.2}"));
        self.persist("sidebar_opacity", &format!("{SIDEBAR_OPACITY_DEFAULT:.2}"));
        self.bg_image = None;
        let mut e = TextEdit::new(String::new());
        e.set_single_line(true);
        self.bg_image_input = e;
    }

    /// Set the Markdown layout mode, remember it as the last preview layout and persist it.
    pub(crate) fn set_md_mode(&mut self, mode: liditor_core::config::MarkdownMode) {
        self.md_mode = mode;
        self.config.markdown_mode = mode;
        if mode.previews() {
            self.md_last_preview = mode;
        }
        self.preview_dirty = true;
        self.persist("markdown_mode", mode.name());
    }

    /// Ctrl+E / top chip: toggle between Markdown source and the last preview layout.
    pub(crate) fn toggle_md_preview(&mut self) {
        if self.md_mode.previews() {
            self.set_md_mode(liditor_core::config::MarkdownMode::Source);
        } else {
            let mode = self.md_last_preview;
            self.set_md_mode(mode);
        }
    }

    /// Switch between the modern rounded/frosted chrome and the classic square chrome.
    pub(crate) fn set_surface_style(&mut self, style: liditor_core::config::StyleChoice) {
        self.style = style;
        self.config.style = style;
        self.persist("style", style.name());
    }

    pub(crate) fn selected_custom_theme(&self) -> Option<&liditor_core::theme_file::CustomTheme> {
        self.custom_theme.as_ref().and_then(|id| self.custom_themes.iter().find(|t| &t.id == id))
    }

    /// Built-in theme currently in effect (resolved from `color_mode` and system appearance).
    pub(crate) fn active_theme(&self) -> ThemeChoice {
        self.resolved_theme.get()
    }

    fn resolve_theme(&self) -> ThemeChoice {
        match self.color_mode {
            ColorMode::Light => self.theme_light,
            ColorMode::Dark => self.theme_dark,
            ColorMode::Auto => {
                if self.system_dark.get() {
                    self.theme_dark
                } else {
                    self.theme_light
                }
            }
        }
    }

    pub(crate) fn sync_resolved(&self) {
        self.resolved_theme.set(self.resolve_theme());
    }

    /// Record the system dark preference (from `Cx::system_dark`) and refresh the active theme.
    pub(crate) fn sync_system_dark(&self, dark: bool) -> bool {
        let changed = self.system_dark.replace(dark) != dark;
        self.sync_resolved();
        changed
    }

    pub(crate) fn palette_colors(&self) -> theme::Palette {
        if let Some(t) = self.selected_custom_theme() {
            return theme::palette_from_custom(t, self.config.accent.as_deref());
        }
        theme::palette_with_accent(self.active_theme(), self.config.accent.as_deref())
    }

    /// Rebuild the per-selection kit/syntax caches after selecting or reloading a user theme.
    pub(crate) fn refresh_theme_cache(&mut self) {
        if let Some(t) = self.selected_custom_theme() {
            let p = theme::palette_from_custom(t, self.config.accent.as_deref());
            let k = theme::kit_from_palette(&p);
            self.custom_syntax = Some(theme::syntax_from_palette(&p, &k));
            self.custom_kit = Some(k);
        } else {
            self.custom_kit = None;
            self.custom_syntax = None;
        }
    }

    /// Reload `<config dir>/themes`; drops the selection when its file disappeared.
    pub(crate) fn reload_custom_themes(&mut self) {
        self.custom_themes = liditor_core::theme_file::load_custom_themes();
        if let Some(id) = self.custom_theme.clone() {
            if !self.custom_themes.iter().any(|t| t.id == id) {
                self.custom_theme = None;
                self.config.custom_theme = None;
            }
        }
        self.refresh_theme_cache();
    }

    pub(crate) fn set_theme(&mut self, theme: ThemeChoice) {
        self.theme = theme;
        self.config.theme = theme;
        if theme.dark() {
            self.theme_dark = theme;
            self.config.theme_dark = theme;
            self.color_mode = ColorMode::Dark;
            self.persist("theme_dark", theme.name());
        } else {
            self.theme_light = theme;
            self.config.theme_light = theme;
            self.color_mode = ColorMode::Light;
            self.persist("theme_light", theme.name());
        }
        self.config.color_mode = self.color_mode;
        self.persist("color_mode", self.color_mode.name());
        self.custom_theme = None;
        self.config.custom_theme = None;
        self.persist("theme", theme.name());
        self.persist("custom_theme", "");
        self.sync_resolved();
        self.refresh_theme_cache();
    }

    /// Switch between follow-system, forced light and forced dark; each mode remembers its theme.
    pub(crate) fn set_color_mode(&mut self, mode: ColorMode) {
        self.color_mode = mode;
        self.config.color_mode = mode;
        if self.custom_theme.take().is_some() {
            self.config.custom_theme = None;
            self.persist("custom_theme", "");
        }
        self.persist("color_mode", mode.name());
        self.sync_resolved();
        self.refresh_theme_cache();
        let label = theme::color_mode_label(self.lang, mode);
        let resolved = theme::theme_label(self.lang, self.active_theme());
        self.note = format!("{label}: {resolved}");
    }

    pub(crate) fn set_custom_theme(&mut self, id: &str) {
        if !self.custom_themes.iter().any(|t| t.id == id) {
            return;
        }
        self.custom_theme = Some(id.to_string());
        self.config.custom_theme = Some(id.to_string());
        self.persist("custom_theme", id);
        self.refresh_theme_cache();
        if let Some(t) = self.selected_custom_theme() {
            let name = t.name.clone();
            self.note = format!("{}: {name}", self.t("settings.custom_themes"));
        }
    }

    /// Create a starter theme file, reload the list and open it for editing.
    pub(crate) fn create_theme_file(&mut self, name: &str) {
        match liditor_core::theme_file::create_theme_template(name) {
            Ok(path) => {
                self.reload_custom_themes();
                self.open(&path);
                let name = crate::files::name_of(&path);
                self.note = format!("{} {name}", self.t("settings.theme_created"));
            }
            Err(e) => self.note = format!("{}: {e}", self.t("settings.theme_create_failed")),
        }
    }

    /// Import a VS Code colour theme file and select the generated Liditor theme.
    pub(crate) fn import_theme_file(&mut self, path: &Path) {
        match liditor_core::theme_file::import_vscode_theme_file(path) {
            Ok(new_path) => {
                self.reload_custom_themes();
                if let Some(stem) = new_path.file_stem().and_then(|s| s.to_str()) {
                    self.set_custom_theme(stem);
                }
                let name = crate::files::name_of(&new_path);
                self.note = format!("{} {name}", self.t("settings.theme_imported"));
            }
            Err(e) => self.note = format!("{}: {e}", self.t("settings.theme_import_failed")),
        }
    }

    /// Apply the editor font stack (custom primary/fallback lists over the preset) to Rune.
    pub(crate) fn apply_editor_fonts(&self, tx: &mut rune::Tx) {
        let stack = crate::files::mono_stack(self.mono, self.config.font_primary.as_deref(), self.config.font_fallback.as_deref());
        tx.set_font_families(crate::files::SANS_FONTS, &stack);
    }

    pub(crate) fn set_input_text(input: &mut rune::TextEdit, text: &str) {
        input.set_selection(0, input.text.len());
        input.insert(text);
    }

    /// Choose a primary (Latin/mono) editor font family; empty clears the custom list.
    pub(crate) fn set_font_primary(&mut self, name: &str, tx: &mut rune::Tx) {
        let name = name.trim();
        self.config.font_primary = (!name.is_empty()).then(|| name.to_string());
        Self::set_input_text(&mut self.font_primary_input, name);
        self.persist("font_primary", name);
        self.apply_editor_fonts(tx);
    }

    /// Choose the CJK/fallback editor font family; empty clears it.
    pub(crate) fn set_font_fallback(&mut self, name: &str, tx: &mut rune::Tx) {
        let name = name.trim();
        self.config.font_fallback = (!name.is_empty()).then(|| name.to_string());
        Self::set_input_text(&mut self.font_fallback_input, name);
        self.persist("font_fallback", name);
        self.apply_editor_fonts(tx);
    }

    /// Choose a preset stack and drop custom font lists.
    pub(crate) fn set_font_preset(&mut self, i: usize, tx: &mut rune::Tx) {
        self.mono = i.min(liditor_core::config::MONO_NAMES.len() - 1);
        self.config.font = self.mono;
        self.config.font_primary = None;
        self.config.font_fallback = None;
        Self::set_input_text(&mut self.font_primary_input, "");
        Self::set_input_text(&mut self.font_fallback_input, "");
        self.persist("font_primary", "");
        self.persist("font_fallback", "");
        self.apply_editor_fonts(tx);
    }

    /// Switch the overall interface density and persist it.
    pub(crate) fn set_ui_density(&mut self, density: liditor_core::config::UiDensity) {
        self.config.ui_density = density;
        self.persist("ui_density", density.name());
    }

    /// Set or clear (`None`) the accent colour override and persist it.
    pub(crate) fn set_accent(&mut self, accent: Option<&str>) {
        self.config.accent = accent.map(str::to_string);
        self.persist("accent", accent.unwrap_or("default"));
        self.refresh_theme_cache();
    }

    pub(crate) fn tokens(&self) -> rune::tok::Theme {
        if let Some(t) = self.selected_custom_theme() {
            return theme::tokens_from_palette(&theme::palette_from_custom(t, self.config.accent.as_deref()));
        }
        theme::tokens(self.active_theme())
    }

    pub(crate) fn kit(&self) -> rune_kit::Kit {
        self.custom_kit.clone().unwrap_or_else(|| theme::kit(self.active_theme()))
    }

    pub(crate) fn syntax_theme(&self) -> rune_kit::syntax::SyntaxTheme {
        self.custom_syntax.clone().unwrap_or_else(|| theme::syntax_theme(self.active_theme()))
    }

    pub(crate) fn current_smoothing(&self) -> (FontSmoothing, &'static str) {
        if self.aa == 0 { system_smoothing() } else { SMOOTH_PICKS[self.aa - 1] }
    }

    pub(crate) fn cycle_aa(&mut self) {
        self.aa = (self.aa + 1) % AA_COUNT;
        self.aa_dirty = true;
        let (_, label) = self.current_smoothing();
        let name = aa_name(self.aa);
        self.config.font_smoothing = (self.aa != 0).then(|| name.to_string());
        self.persist("font_smoothing", name);
        let shown = if self.aa == 0 { format!("auto ({label})") } else { label.to_string() };
        self.note = format!("{}: {shown}", self.t("msg.font_smoothing"));
    }

    pub(crate) fn set_language(&mut self, lang: Language) {
        self.lang = lang;
        self.config.lang = lang;
        Config::save_lang(lang);
        self.note = self.t(if lang.is_zh() { "msg.language_zh" } else { "msg.language_en" }).to_string();
    }

    pub(crate) fn welcome_blank(&self) -> bool {
        self.docs.get(self.active).is_some_and(|d| d.welcome && d.path.is_none() && d.edit.text.is_empty())
    }

    /// Close any floating prompt, picker or popup (scrim click, Esc fallback).
    pub(crate) fn dismiss_overlay(&mut self) {
        if self.search.is_some() {
            self.cancel_project_search();
            self.search = None;
        }
        self.replace_preview = None;
        self.goto = None;
        self.ex = None;
        self.save_as = None;
        self.fs_prompt = None;
        self.rename_prompt = None;
        self.encoding_prompt = None;
        self.git_discard = None;
        self.git_prompt = false;
        self.key_map_open = false;
        self.code_actions = None;
        self.locations = None;
        self.peek = None;
        self.tree_menu = None;
        self.branches = None;
        self.history = None;
        self.palette = None;
        self.path_menu = false;
        self.settings_open = false;
        self.menu = None;
        self.request_focus("editor");
    }

    /// Expand every folder on the way from the workspace root to `path`, so opening a nested
    /// file (quick open, dialog, status path, location jump) reveals its row in the explorer.
    pub(crate) fn expand_tree_to(&mut self, path: &std::path::Path) {
        let mut dir = path.parent();
        while let Some(d) = dir {
            if !d.starts_with(&self.root) {
                break;
            }
            self.tree_expanded.insert(d.to_path_buf());
            if d == self.root {
                break;
            }
            dir = d.parent();
        }
    }

    /// Open the explorer on `path`'s folder, expanding every ancestor so the entry is visible.
    pub(crate) fn reveal_in_explorer(&mut self, path: &std::path::Path) {
        self.sidebar_tab = crate::views::sidebar::SidebarTab::Explorer;
        self.sidebar_open = true;
        self.expand_tree_to(path);
        self.tree_sel = Some(path.to_path_buf());
        self.path_menu = false;
    }

    /// Drop the recent-workspace list shown on the start page.
    pub(crate) fn clear_recent_workspaces(&mut self) {
        self.recent_workspaces.clear();
        self.save_session();
    }
}

/// Read one system font-smoothing preference and cache it: X11 looks at `Xft.rgba` /
/// `Xft.hintstyle`; Windows uses ClearType; macOS leaves it to CoreText.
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
            if let Ok(out) = liditor_core::process::hidden_command("xrdb").arg("-query").output() {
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

/// Startup: root from `LIDITOR_ROOT` / `EDITOR_ROOT` / cwd, config, first file and session restore.
pub(crate) fn init() -> App {
    let t0 = std::time::Instant::now();
    let root = liditor_core::config::env_any(&["LIDITOR_ROOT", "EDITOR_ROOT"])
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let files = scan_files(&root);
    let scan_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let config = Config::load();
    crate::git::set_git_program(config.git_program.as_deref());
    let custom_themes = liditor_core::theme_file::load_custom_themes();
    let custom_theme = config.custom_theme.clone().filter(|id| custom_themes.iter().any(|t| &t.id == id));
    let prep_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut app = App {
        root: root.clone(),
        files,
        docs: Vec::new(),
        active: 0,
        split: None,
        split_extra: None,
        split_axis: SplitAxis::Right,
        split_frac: 0.5,
        tree_expanded: HashSet::from([root.clone()]),
        tree_sel: None,
        sidebar_tab: SidebarTab::Explorer,
        sidebar_open: true,
        sidebar_w: config.sidebar_width.clamp(160.0, 480.0),
        outline_filter: String::new(),
        tree_filter_open: false,
        tree_filter: {
            let mut e = TextEdit::new(String::new());
            e.set_single_line(true);
            e
        },
        menu: None,
        menu_hover: None,
        settings_open: false,
        settings_cat: SettingsCat::All,
        settings_search: {
            let mut e = TextEdit::new(String::new());
            e.set_single_line(true);
            e
        },
        font_primary_input: {
            let mut e = TextEdit::new(config.font_primary.clone().unwrap_or_default());
            e.set_single_line(true);
            e
        },
        font_fallback_input: {
            let mut e = TextEdit::new(config.font_fallback.clone().unwrap_or_default());
            e.set_single_line(true);
            e
        },
        git_program_input: {
            let mut e = TextEdit::new(config.git_program.clone().unwrap_or_default());
            e.set_single_line(true);
            e
        },
        bg_image_input: {
            let mut e = TextEdit::new(config.background_image.clone().unwrap_or_default());
            e.set_single_line(true);
            e
        },
        bg_cache: None,
        bg_image: None,
        lsp_key_input: {
            let mut e = TextEdit::new(String::new());
            e.set_single_line(true);
            e
        },
        lsp_cmd_input: {
            let mut e = TextEdit::new(String::new());
            e.set_single_line(true);
            e
        },
        lsp_form_error: String::new(),
        local_fonts: Vec::new(),
        fonts_expanded: false,
        local_fonts_rx: None,
        help_open: false,
        key_map_open: false,
        key_record: None,
        md_mode: config.markdown_mode,
        md_last_preview: if config.markdown_mode.previews() { config.markdown_mode } else { liditor_core::config::MarkdownMode::Split },
        glass_degraded: software_render_hint() && !glass_forced_hint(),
        glass_forced: glass_forced_hint(),
        renderer_cpu: std::cell::Cell::new(false),
        os_glass: std::cell::Cell::new(false),
        view_scale: std::cell::Cell::new(1.0),
        view_w: std::cell::Cell::new(1320.0),
        view_h: std::cell::Cell::new(880.0),
        path_menu: false,
        minimap_offset: rune::Live::new([0.0, 0.0]),
        minimap_height_frac: rune::Live::new(1.0),
        editor_scroll: std::rc::Rc::new(std::cell::Cell::new(0.0)),
        sticky_headers: std::cell::RefCell::new(Vec::new()),
        preview_text: String::new(),
        preview_blocks: Vec::new(),
        preview_doc: usize::MAX,
        preview_section: 0,
        preview_at: 0.0,
        preview_dirty: false,
        preview_frac: 0.38,
        decor_cache: std::cell::RefCell::new(DecorCache::new()),
        palette: None,
        field_menu: None,
        find: None,
        find_history: Vec::new(),
        search: None,
        replace_preview: None,
        goto: None,
        ex: None,
        save_as: None,
        fs_prompt: None,
        encoding_prompt: None,
        rename_prompt: None,
        close_armed: None,
        closed_tabs: Vec::new(),
        note: String::new(),
        note_seen: String::new(),
        note_until: 0.0,
        theme: config.theme,
        color_mode: config.color_mode,
        theme_light: config.theme_light,
        theme_dark: config.theme_dark,
        system_dark: std::cell::Cell::new(true),
        resolved_theme: std::cell::Cell::new(config.theme),
        custom_themes,
        custom_theme,
        custom_kit: None,
        custom_syntax: None,
        style: config.style,
        lang: config.lang,
        zoom: config.zoom,
        mono: config.font,
        wrap: config.wrap,
        aa: config.font_smoothing.as_deref().map(aa_from_name).unwrap_or(0),
        aa_dirty: true,
        recent_commands: Vec::new(),
        vim: config.vim,
        vim_mode: if config.vim { crate::vim_ops::VimMode::Normal } else { crate::vim_ops::VimMode::Insert },
        vim_count: 0,
        vim_pending: None,
        vim_op: None,
        vim_obj_prefix: None,
        vim_repeat: None,
        vim_yank: String::new(),
        vim_yank_line: false,
        vim_regs: std::collections::HashMap::new(),
        vim_reg: None,
        vim_pending_reg: false,
        vim_q_pending: false,
        vim_at_pending: false,
        vim_recording: None,
        vim_macro_buf: Vec::new(),
        vim_macros: std::collections::HashMap::new(),
        vim_anchor: None,
        vim_block_insert: None,
        vim_search: None,
        lsp: Vec::new(),
        lsp_tried: Vec::new(),
        wake: None,
        problems_open: false,
        problem_at: None,
        hover: None,
        hover_at: None,
        completions: None,
        signature: None,
        outline: Vec::new(),
        outline_doc: None,
        outline_requested: None,
        locations: None,
        peek: None,
        code_actions: None,
        code_actions_client: None,
        pending_folds_uri: None,
        pending_symbols_uri: None,
        folds_requested_uri: None,
        pending_completion_req: None,
        completion_gen: 0,
        pending_completion_resolves: std::collections::HashMap::new(),
        pending_accept_completion: None,
        pending_hover_req: None,
        pending_signature_req: None,
        pending_code_action_req: None,
        pending_code_action_resolves: std::collections::HashSet::new(),
        pending_definition_reqs: std::collections::HashMap::new(),
        pending_formats: std::collections::HashMap::new(),
        pending_focus: None,
        pending_font: Some(config.font),
        pending_peek: false,
        pending_rename_req: None,
        selection_history: Vec::new(),
        pending_selection: None,
        recent_workspaces: Vec::new(),
        git: crate::git::GitStatus::default(),
        git_log: Vec::new(),
        git_log_filter: {
            let mut e = TextEdit::new(String::new());
            e.set_single_line(true);
            e
        },
        git_log_limit: 8,
        git_worker: Some(crate::git_worker::spawn()),
        git_status_inflight: false,
        git_blame_inflight: false,
        git_marks_inflight: false,
        git_at: -10.0,
        git_commit: {
            let mut e = TextEdit::new(String::new());
            e.set_single_line(true);
            e
        },
        git_amend: false,
        git_prompt: false,
        git_discard: None,
        tab_drag: None,
        tree_menu: None,
        blame: None,
        blame_key: None,
        blame_at: -10.0,
        git_marks: Vec::new(),
        git_marks_path: None,
        git_marks_at: -10.0,
        diff_title: String::new(),
        diff_hunks: Vec::new(),
        diff_line_open: None,
        diff_file: None,
        branches: None,
        workspace_symbols: Vec::new(),
        edit_stamp_pending: false,
        diff: rune_kit::diff::DiffState::default(),
        diff_open: false,
        history: None,
        nav_back: Vec::new(),
        nav_forward: Vec::new(),
        last_watch: 0.0,
        last_fingerprint: String::new(),
        last_edit_at: 0.0,
        pending_command: None,
        config,
    };
    let built_ms = t0.elapsed().as_secs_f64() * 1000.0;
    // The session has the last word over config (it restores buffers, look and editor prefs).
    app.restore_session();
    app.sync_system_dark(true);
    app.refresh_theme_cache();
    app.remember_workspace(root.clone());
    if app.docs.is_empty() {
        let first = app
            .files
            .iter()
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .or(app.files.first())
            .cloned();
        match first {
            Some(p) => app.open(&p),
            None => {
                app.new_doc();
                if let Some(d) = app.docs.get_mut(app.active) {
                    d.welcome = true;
                }
            }
        }
    }
    app.sync_preview();
    app.refresh_outline();
    if crate::diag::enabled() {
        crate::diag::log(format!(
            "init scan={scan_ms:.1}ms prep={prep_ms:.1}ms build={built_ms:.1}ms total={:.1}ms files={} fonts=deferred",
            t0.elapsed().as_secs_f64() * 1000.0,
            app.files.len()
        ));
    }
    crate::diag::log(format!(
        "startup root={} style={:?} glass_effects={} glass_degraded={} forced={} git={}",
        app.root.display(),
        app.style,
        app.config.glass_effects,
        app.glass_degraded,
        app.glass_forced,
        crate::git::resolved_git_binary().display()
    ));
    app
}

pub(crate) fn setup(s: &mut App, wake: Waker) {
    let (tx, rx) = std::sync::mpsc::channel();
    s.local_fonts_rx = Some(rx);
    let w = wake.clone();
    std::thread::spawn(move || {
        let fonts = crate::files::discover_local_fonts();
        if tx.send(fonts).is_ok() {
            w();
        }
    });
    s.bg_cache = Some(rune::ImageCache::new(wake.clone()));
    s.reload_background_image();
    s.wake = Some(wake);
    s.ensure_lsp();
}

impl App {
    pub(crate) fn open(&mut self, path: &Path) {
        if let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(path)) {
            self.activate(i);
            self.tree_sel = Some(path.to_path_buf());
            return;
        }
        let decoded = match encoding::read_file(path, None) {
            Ok(v) => v,
            Err(e) => {
                self.note = format!("{} {}: {e}", self.t("msg.cannot_open"), name_of(path));
                return;
            }
        };
        let lang = doc_language(path, &decoded.text);
        let name = name_of(path);
        let mut doc = Doc::new(Some(path.to_path_buf()), name, decoded.text, lang, decoded.eol, decoded.bom, decoded.encoding, decoded.lossy);
        doc.edit.set_line_home_end(true);
        doc.edit.set_caret(0);
        doc.stamp = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        self.docs.push(doc);
        let idx = self.docs.len() - 1;
        self.active = idx;
        self.palette = None;
        self.expand_tree_to(path);
        self.tree_sel = Some(path.to_path_buf());
        if self.docs[idx].read_only {
            self.note = self.t("msg.read_only_non_utf8").to_string();
        }
        self.after_activate();
    }

    /// Switch the active tab and refresh derived view state (preview, outline, LSP).
    pub(crate) fn activate(&mut self, i: usize) {
        if i >= self.docs.len() || i == self.active {
            return;
        }
        self.active = i;
        self.close_armed = None;
        self.after_activate();
    }

    pub(crate) fn after_activate(&mut self) {
        self.selection_history.clear();
        self.pending_selection = None;
        self.sync_preview();
        self.refresh_outline();
        self.ensure_lsp();
        self.mark_folds_dirty(self.active);
    }

    /// Open a buffer, optionally as a reusable preview tab (single click in tree/quick open).
    pub(crate) fn open_preview(&mut self, path: &Path) {
        if let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(path)) {
            self.activate(i);
            self.expand_tree_to(path);
            self.tree_sel = Some(path.to_path_buf());
            return;
        }
        let existing_preview = self.docs.iter().position(|d| d.preview && !d.dirty && !d.pinned);
        if let Some(i) = existing_preview {
            if let Some(old_path) = self.docs[i].path.clone() {
                let _ = std::fs::remove_file(backup_path(&self.session_path(), &old_path.to_string_lossy()));
            }
            let before = self.docs.len();
            self.open(path);
            if self.docs.len() == before + 1 && i < before {
                // Move the freshly opened buffer into the slot the old preview tab occupied.
                let fresh = self.docs.remove(self.docs.len() - 1);
                let mut fresh = fresh;
                fresh.preview = true;
                self.docs[i] = fresh;
                self.active = i;
                self.after_activate();
            }
            return;
        }
        let before = self.docs.len();
        self.open(path);
        if self.docs.len() == before + 1 {
            if let Some(d) = self.docs.last_mut() {
                d.preview = true;
            }
        }
    }

    /// Pin the active preview tab (editing or double activation turns it into a normal tab).
    pub(crate) fn pin_active(&mut self) {
        if let Some(d) = self.docs.get_mut(self.active) {
            d.preview = false;
        }
    }

    pub(crate) fn save(&mut self) {
        let Some(doc) = self.docs.get(self.active) else { return };
        let Some(path) = doc.path.clone() else {
            let mut input = TextEdit::new(self.root.join("untitled.md").to_string_lossy().to_string());
            input.set_single_line(true);
            self.save_as = Some(input);
            return;
        };
        self.save_path(path);
    }

    /// Save every dirty buffer that already has a path (untitled buffers are skipped).
    pub(crate) fn save_all(&mut self) {
        let n = self.docs.len();
        let mut saved = 0usize;
        for i in 0..n {
            let (dirty, path, ro) = match self.docs.get(i) {
                Some(d) => (d.dirty, d.path.clone(), d.read_only),
                None => continue,
            };
            let (true, Some(path), false) = (dirty, path, ro) else { continue };
            if self.active != i {
                self.activate(i);
            }
            self.save_path(path);
            if self.docs.get(i).is_some_and(|d| !d.dirty) {
                saved += 1;
            }
        }
        self.note = format!("{}: {saved}", self.t("msg.saved_all"));
    }

    /// Replace buffer `idx`'s text during save-side transforms, keeping the caret bounded.
    fn replace_doc_text(&mut self, idx: usize, text: &str) {
        let Some(d) = self.docs.get_mut(idx) else { return };
        let caret = d.edit.focus;
        d.edit.set_selection(0, d.edit.text.len());
        d.edit.insert(text);
        d.edit.set_caret(caret.min(d.edit.text.len()));
    }

    /// Write the active buffer to `path`, honouring its EOL, BOM and encoding, then adopt the
    /// path and name so Save As turns an untitled buffer into a real file. With `format_on_save`,
    /// an external formatter (rustfmt, ruff/black, gofmt, prettier, clang-format) runs first;
    /// a missing or unsupported formatter never blocks the save.
    pub(crate) fn save_path(&mut self, path: PathBuf) {
        if self.config.format_on_save
            && self.docs.get(self.active).is_some_and(|d| d.path.is_some() && d.dirty)
            && self.try_lsp_format_for_save()
        {
            return;
        }
        self.save_path_inner(path, true);
    }

    /// Ask the active language server to format before saving. Returns true when the save is
    /// deferred until the `textDocument/formatting` response arrives; false lets the caller run
    /// the external formatter (or plain save) immediately. A poll timeout falls back if the
    /// server never answers.
    fn try_lsp_format_for_save(&mut self) -> bool {
        self.sync_active_document();
        let tab_size = self.config.tab_width.max(1) as u32;
        let Some((uri, _, _)) = self.active_position() else { return false };
        let Some(c) = self.lsp_for_active_mut() else { return false };
        if !c.caps.document_formatting {
            return false;
        }
        let sent = self.lsp_for_active_mut().and_then(|c| {
            if c.caps.document_formatting { Some((c.lang.clone(), c.formatting(&uri, tab_size, true))) } else { None }
        });
        let Some((client_key, id)) = sent else { return false };
        self.pending_formats.insert(
            (client_key, id),
            PendingFormat { uri, save_after: true, since: std::time::Instant::now() },
        );
        self.note = self.t("lsp.requesting").to_string();
        true
    }

    /// Check deferred LSP format-on-save deadlines. Any `save_after` request unanswered after 3s
    /// falls back to external formatting + save **on the file that requested it** (and only once).
    /// Returns `(fell_back, next_wake_duration)` for the poll loop.
    pub(crate) fn handle_pending_format_timeouts(&mut self) -> (bool, Option<std::time::Duration>) {
        const TIMEOUT: std::time::Duration = std::time::Duration::from_millis(3000);
        let expired: Vec<(String, i64)> = self
            .pending_formats
            .iter()
            .filter(|(_, p)| p.save_after && p.since.elapsed() >= TIMEOUT)
            .map(|(k, _)| k.clone())
            .collect();
        let mut fell_back = false;
        for k in expired {
            let Some(req) = self.pending_formats.remove(&k) else { continue };
            let idx = self.docs.iter().position(|d| {
                d.path.as_ref().map(|p| liditor_lsp::protocol::path_to_uri(p)).as_deref() == Some(req.uri.as_str())
            });
            if let Some(idx) = idx
                && let Some(path) = self.docs[idx].path.clone()
            {
                self.save_doc_at(idx, path, true);
                fell_back = true;
            }
        }
        let next = self
            .pending_formats
            .values()
            .filter(|p| p.save_after)
            .map(|p| TIMEOUT.saturating_sub(p.since.elapsed()))
            .min();
        (fell_back, next)
    }

    /// Write the active buffer to `path`, honouring its EOL, BOM and encoding, then adopt the
    /// path and name so Save As turns an untitled buffer into a real file. With `format_on_save`,
    /// `allow_external_format` runs the external formatter (rustfmt, ruff/black, gofmt, prettier,
    /// clang-format) first when no language server handled the formatting; a missing or
    /// unsupported formatter never blocks the save.
    pub(crate) fn save_path_inner(&mut self, path: PathBuf, allow_external_format: bool) {
        self.save_doc_at(self.active, path, allow_external_format);
    }

    /// Write buffer `idx` to `path`, honouring its EOL, BOM and encoding. Unlike an active-only
    /// save, deferred format-on-save replies and timeouts pass the originating document index.
    pub(crate) fn save_doc_at(&mut self, idx: usize, path: PathBuf, allow_external_format: bool) {
        let (_, eol, bom, encoding, read_only) = match self.docs.get(idx) {
            Some(doc) => (doc.edit.text.clone(), doc.eol, doc.bom, doc.encoding, doc.read_only),
            None => return,
        };
        if read_only {
            self.note = self.t("msg.read_only_refuse").to_string();
            return;
        }
        if allow_external_format
            && self.config.format_on_save
            && self.docs[idx].path.is_some()
            && self.docs[idx].dirty
        {
            let _ = self.external_format_doc(idx);
        }
        let mut text = match self.docs.get(idx) {
            Some(doc) => doc.edit.text.clone(),
            None => return,
        };
        // Markdown uses two trailing spaces as a hard line break, so trim_on_save leaves it alone.
        let markdown = self.docs[idx].lang == Some("markdown")
            || path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
        if self.config.trim_on_save && !markdown {
            if let Some(trimmed) = liditor_core::text::trim_trailing_whitespace(&text) {
                text = trimmed;
                self.replace_doc_text(idx, &text);
            }
        }
        if self.config.insert_final_newline {
            if let Some(ended) = liditor_core::text::ensure_final_newline(&text) {
                text = ended;
                self.replace_doc_text(idx, &text);
            }
        }
        if let Err(e) = encoding::write_file(&path, &text, eol, bom, encoding) {
            self.note = format!("{}: {e}", self.t("msg.save_failed"));
            return;
        }
        let name = name_of(&path);
        let lang = doc_language(&path, &text);
        let saved_name;
        {
            let doc = &mut self.docs[idx];
            doc.path = Some(path.clone());
            doc.name = name;
            doc.lang = lang;
            doc.saved = text.clone();
            doc.dirty = false;
            doc.conflict = false;
            doc.read_only = false;
            doc.preview = false;
            doc.stamp = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
            saved_name = doc.name.clone();
        }
        self.note = format!("{} {saved_name}", self.t("msg.saved"));
        self.save_as = None;
        let _ = std::fs::remove_file(backup_path(&self.session_path(), &path.to_string_lossy()));
        self.save_local_history(&path, &text);
        self.save_session();
        self.notify_saved(&path, &text);
        if path == liditor_core::config::config_path() {
            self.reload_config_from_disk();
        }
        if path.starts_with(liditor_core::theme_file::themes_dir()) {
            self.reload_custom_themes();
        }
    }

    pub(crate) fn close(&mut self, i: usize) {
        if i >= self.docs.len() {
            return;
        }
        if self.docs[i].dirty && self.close_armed != Some(i) {
            self.close_armed = Some(i);
            self.note = format!("{} — {}", self.docs[i].name, self.t("msg.unsaved_close"));
            return;
        }
        self.remove_doc_indices(&[i], true);
        self.after_activate();
    }

    /// Remove the given original tab indices in one pass (callers handle dirty confirmation).
    ///
    /// Computes one `old -> new` index map up front so `active`, split panes (`split` /
    /// `split_extra`), `preview_doc` and `close_armed` all keep pointing at the **same documents**
    /// even when several tabs before them are removed. Sends LSP `didClose`, removes Hot Exit
    /// backups and optionally records closed tabs for Ctrl+Shift+T.
    pub(crate) fn remove_doc_indices(&mut self, indices: &[usize], record_history: bool) {
        let n = self.docs.len();
        if n == 0 || indices.is_empty() {
            return;
        }
        let mut removed = vec![false; n];
        for &i in indices {
            if i < n {
                removed[i] = true;
            }
        }
        if !removed.iter().any(|r| *r) {
            return;
        }

        let old_active = self.active.min(n - 1);
        let mut next = 0usize;
        let old_to_new: Vec<Option<usize>> = removed
            .iter()
            .map(|&r| {
                if r {
                    None
                } else {
                    let m = Some(next);
                    next += 1;
                    m
                }
            })
            .collect();
        let new_len = next;

        let mut closed: Vec<ClosedTab> = Vec::new();
        for (i, d) in self.docs.iter().enumerate() {
            if removed[i] {
                closed.push(ClosedTab { path: d.path.clone(), text: d.edit.text.clone() });
            }
        }
        for i in (0..n).rev() {
            if removed[i] {
                let doc = self.docs.remove(i);
                if let Some(p) = &doc.path {
                    let _ = std::fs::remove_file(backup_path(&self.session_path(), &p.to_string_lossy()));
                }
            }
        }
        for ct in &closed {
            if let Some(p) = &ct.path {
                self.notify_closed(p);
            }
        }
        if record_history {
            self.closed_tabs.extend(closed);
            while self.closed_tabs.len() > 20 {
                self.closed_tabs.remove(0);
            }
        }

        self.active = if new_len == 0 {
            0
        } else if !removed[old_active] {
            old_to_new[old_active].unwrap_or(0)
        } else {
            // Active tab closed: next surviving tab at its position, else the last surviving tab.
            (old_active..n)
                .chain((0..old_active).rev())
                .find(|&i| !removed[i])
                .and_then(|i| old_to_new[i])
                .unwrap_or(new_len - 1)
        };

        let map_pane = |p: Option<usize>| {
            p.and_then(|i| old_to_new.get(i).copied().flatten()).filter(|&i| i < new_len && i != self.active)
        };
        let mapped_split = map_pane(self.split);
        if self.split.is_some_and(|i| i < n && removed[i]) {
            // Keep the prior single-close convention: if the second pane closed, promote the third.
            self.split = map_pane(self.split_extra).or(mapped_split);
            self.split_extra = None;
        } else {
            self.split = mapped_split;
            self.split_extra = map_pane(self.split_extra).filter(|&ex| Some(ex) != self.split);
        }
        if self.split.is_none() {
            self.split_extra = None;
        }
        self.preview_doc = old_to_new
            .get(self.preview_doc.min(n - 1))
            .copied()
            .flatten()
            .filter(|&i| i < new_len)
            .unwrap_or(self.active);
        self.close_armed = self.close_armed.and_then(|i| old_to_new.get(i).copied().flatten()).filter(|&i| i < new_len);
    }

    /// Reorder tab `from` to index `to`, keeping the active tab, split pane and preview pointing
    /// at the same documents.
    pub(crate) fn move_tab(&mut self, from: usize, to: usize) {
        let n = self.docs.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let doc = self.docs.remove(from);
        self.docs.insert(to, doc);
        let map = |i: usize| -> usize {
            if i == from {
                to
            } else if from < i && i <= to {
                i - 1
            } else if to <= i && i < from {
                i + 1
            } else {
                i
            }
        };
        self.active = map(self.active);
        if let Some(sp) = self.split {
            self.split = Some(map(sp));
        }
        if let Some(ex) = self.split_extra {
            self.split_extra = Some(map(ex));
        }
        if self.preview_doc < n {
            self.preview_doc = map(self.preview_doc);
        }
    }

    /// Batch-close clean tabs selected by `should_close` (`i` is the pre-close index). Dirty tabs
    /// are never discarded implicitly (they are kept open and reported via `msg.unsaved_kept`), and
    /// pinned tabs are skipped when `skip_pinned` is true (README's documented rule for
    /// close-other / close-saved). If `include_active` is false the active tab also stays open.
    pub(crate) fn close_clean_tabs_matching(&mut self, include_active: bool, skip_pinned: bool, mut should_close: impl FnMut(usize) -> bool) {
        let mut remove = Vec::new();
        let mut skipped_dirty = 0usize;
        for (i, d) in self.docs.iter().enumerate() {
            if (!include_active && i == self.active) || (skip_pinned && d.pinned) || !should_close(i) {
                continue;
            }
            if d.dirty {
                skipped_dirty += 1;
            } else {
                remove.push(i);
            }
        }
        self.remove_doc_indices(&remove, true);
        self.after_activate();
        if skipped_dirty > 0 {
            self.note = self.t("msg.unsaved_kept").to_string();
        }
    }

    pub(crate) fn reopen_closed_tab(&mut self) {
        let Some(tab) = self.closed_tabs.pop() else { return };
        match tab.path {
            Some(p) if p.is_file() => {
                self.open(&p);
            }
            Some(p) => {
                self.new_doc_with(tab.text, Some(name_of(&p)));
            }
            None => self.new_doc_with(tab.text, None),
        }
    }

    pub(crate) fn new_doc(&mut self) {
        self.new_doc_with(String::new(), None);
    }

    pub(crate) fn new_doc_with(&mut self, text: String, recovered_name: Option<String>) {
        let n = self.docs.len() + 1;
        let mut edit = TextEdit::new(text);
        edit.set_line_home_end(true);
        edit.set_caret(0);
        let saved = String::new();
        let dirty = !edit.text.is_empty();
        let lang = Some("markdown");
        let name = recovered_name.unwrap_or_else(|| format!("untitled-{n}.md"));
        self.docs.push(Doc {
            path: None,
            name,
            edit,
            lang,
            saved,
            dirty,
            stamp: None,
            eol: Eol::Lf,
            bom: false,
            encoding: TextEncoding::Utf8,
            read_only: false,
            conflict: false,
            folds: Vec::new(),
            fold_state: FoldState::new(),
            folds_dirty: true,
            lsp_folds: Vec::new(),
            pinned: false,
            preview: false,
            welcome: false,
        });
        self.active = self.docs.len() - 1;
        self.after_activate();
    }

    /// Re-read `config.toml` after the user edited and saved it, applying every live setting.
    pub(crate) fn reload_config_from_disk(&mut self) {
        let cfg = Config::load();
        crate::git::set_git_program(cfg.git_program.as_deref());
        Self::set_input_text(&mut self.git_program_input, cfg.git_program.as_deref().unwrap_or(""));
        if cfg.font != self.mono {
            self.pending_font = Some(cfg.font);
        }
        let md = cfg.markdown_mode;
        Self::set_input_text(&mut self.font_primary_input, cfg.font_primary.as_deref().unwrap_or(""));
        Self::set_input_text(&mut self.font_fallback_input, cfg.font_fallback.as_deref().unwrap_or(""));
        Self::set_input_text(&mut self.bg_image_input, cfg.background_image.as_deref().unwrap_or(""));
        let aa = cfg.font_smoothing.as_deref().map(aa_from_name).unwrap_or(0);
        if aa != self.aa {
            self.aa = aa;
            self.aa_dirty = true;
        }
        self.theme = cfg.theme;
        self.color_mode = cfg.color_mode;
        self.theme_light = cfg.theme_light;
        self.theme_dark = cfg.theme_dark;
        self.custom_themes = liditor_core::theme_file::load_custom_themes();
        self.custom_theme = cfg.custom_theme.clone().filter(|id| self.custom_themes.iter().any(|t| &t.id == id));
        self.style = cfg.style;
        self.lang = cfg.lang;
        self.zoom = cfg.zoom;
        self.wrap = cfg.wrap;
        self.vim = cfg.vim;
        self.vim_mode = if cfg.vim { crate::vim_ops::VimMode::Normal } else { crate::vim_ops::VimMode::Insert };
        self.config = cfg;
        self.reload_background_image();
        self.sync_resolved();
        self.refresh_theme_cache();
        if self.md_mode != md {
            self.md_mode = md;
            if md.previews() {
                self.md_last_preview = md;
            }
            self.preview_dirty = true;
        }
        self.blame_key = None;
        self.force_git_refresh();
        if self.config.lsp_enabled {
            self.lsp_tried.clear();
        }
        self.note = self.t("msg.config_reloaded").to_string();
    }

    pub(crate) fn caret(&self) -> (usize, usize) {
        match self.docs.get(self.active) {
            Some(d) => d.caret_line_col(),
            None => (1, 1),
        }
    }

    /// Switch the workspace root without restarting the window. Language servers are dropped and
    /// restarted for the new root on the next frame.
    pub(crate) fn switch_root(&mut self, dir: PathBuf) {
        if !dir.is_dir() {
            self.note = format!("{}: {}", self.t("msg.not_a_folder"), dir.to_string_lossy());
            return;
        }
        for client in self.lsp.iter_mut() {
            client.shutdown();
        }
        self.lsp.clear();
        self.lsp_tried.clear();
        self.docs.clear();
        self.active = 0;
        self.split = None;
        self.split_extra = None;
        self.pending_formats.clear();
        self.pending_selection = None;
        self.outline_requested = None;
        self.folds_requested_uri = None;
        self.pending_folds_uri = None;
        self.pending_symbols_uri = None;
        self.pending_completion_req = None;
        self.pending_completion_resolves.clear();
        self.pending_accept_completion = None;
        self.pending_hover_req = None;
        self.pending_signature_req = None;
        self.pending_code_action_req = None;
        self.pending_code_action_resolves.clear();
        self.pending_definition_reqs.clear();
        self.pending_rename_req = None;
        self.pending_peek = false;
        self.completions = None;
        self.code_actions = None;
        self.code_actions_client = None;
        self.fs_prompt = None;
        self.rename_prompt = None;
        self.encoding_prompt = None;
        self.tree_menu = None;
        self.tab_drag = None;
        self.close_armed = None;
        self.closed_tabs.clear();
        // Clear Git state and in-flight flags from the old workspace: stale GitEvent replies from
        // that root are ignored in apply_git_event, and new-root requests start from clean flags.
        self.git = crate::git::GitStatus::default();
        self.git_log.clear();
        self.git_log_filter.set_selection(0, self.git_log_filter.text.len());
        self.git_log_filter.insert("");
        self.git_status_inflight = false;
        self.git_blame_inflight = false;
        self.git_marks_inflight = false;
        self.git_at = -10.0;
        self.git_amend = false;
        self.git_prompt = false;
        self.git_discard = None;
        self.git_commit.set_selection(0, self.git_commit.text.len());
        self.git_commit.insert("");
        self.blame = None;
        self.blame_key = None;
        self.blame_at = -10.0;
        self.git_marks.clear();
        self.git_marks_path = None;
        self.git_marks_at = -10.0;
        self.branches = None;
        self.diff_open = false;
        self.diff_file = None;
        self.diff_hunks.clear();
        self.diff_line_open = None;
        self.diff_title.clear();
        self.root = dir;
        self.remember_workspace(self.root.clone());
        self.files = scan_files(&self.root);
        self.tree_expanded = HashSet::from([self.root.clone()]);
        self.tree_sel = None;
        self.find = None;
        self.search = None;
        self.palette = None;
        self.locations = None;
        self.peek = None;
        self.problems_open = false;
        self.outline.clear();
        self.outline_doc = None;
        let first = self
            .files
            .iter()
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .or(self.files.first())
            .cloned();
        match first {
            Some(p) => self.open(&p),
            None => self.new_doc(),
        }
        let folder = self.root.file_name().and_then(|n| n.to_str()).unwrap_or("folder").to_string();
        self.note = format!("{} {folder} ({} {})", self.t("msg.opened"), self.files.len(), self.t("msg.text_files"));
        self.save_session();
    }

    pub(crate) fn toggle_split(&mut self) {
        if self.split.is_some() {
            self.close_split();
        } else {
            self.open_split(self.split_axis);
        }
    }

    /// Open the split pane in `axis` with the next other open buffer (or switch an open split's
    /// direction). Without a second tab the note explains why nothing opened.
    pub(crate) fn open_split(&mut self, axis: SplitAxis) {
        self.split_axis = axis;
        if self.split.is_some() {
            if self.split_extra.is_none() {
                let other = (0..self.docs.len()).find(|i| *i != self.active && Some(*i) != self.split);
                if let Some(i) = other {
                    self.split_extra = Some(i);
                    self.note = "split: three panes".into();
                    return;
                }
            }
            let msg = if axis == SplitAxis::Right { "split: side by side" } else { "split: top and bottom" };
            self.note = msg.into();
            return;
        }
        let other = (0..self.docs.len()).find(|i| *i != self.active);
        match other {
            Some(i) => {
                self.split = Some(i);
                self.split_frac = 0.5;
                let msg = if axis == SplitAxis::Right { "split: side by side" } else { "split: top and bottom" };
                self.note = msg.into();
            }
            None => self.note = "need a second tab for split".into(),
        }
    }

    pub(crate) fn close_split(&mut self) {
        self.split = None;
        self.split_extra = None;
        self.note = "split closed".into();
    }
}

/// The markdown preview follows the active buffer: rebuild sections only when the text moved.
impl App {
    pub(crate) fn sync_preview(&mut self) {
        let text = self.docs.get(self.active).map(|d| d.edit.text.clone()).unwrap_or_default();
        self.preview_text = text.clone();
        self.preview_blocks = markdown_sections(&text).into_iter().map(|(_, c)| c).collect();
        self.preview_doc = self.active;
        self.preview_section = 0;
        self.preview_dirty = false;
    }
}

impl App {
    /// Reconcile buffers with disk and refresh the file list every second.
    pub(crate) fn watch_disk(&mut self, t: f64) -> bool {
        if t - self.last_watch < 1.0 {
            return false;
        }
        self.last_watch = t;
        let mut changed = false;
        for i in 0..self.docs.len() {
            let Some(path) = self.docs[i].path.clone() else { continue };
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let stamp = meta.modified().ok();
            if self.docs[i].stamp == stamp {
                continue;
            }
            if self.docs[i].dirty {
                self.docs[i].stamp = stamp;
                self.docs[i].conflict = true;
                let name = self.docs[i].name.clone();
                self.note = format!("{name} {}", self.t("msg.disk_changed"));
            } else {
                changed |= self.reload_from_disk(i);
            }
        }
        let files = scan_files(&self.root);
        if files != self.files {
            self.files = files;
            changed = true;
        }
        changed
    }

    /// Auto save after the configured delay or on focus loss.
    pub(crate) fn maybe_autosave(&mut self, t: f64, force: bool) {
        let mode = self.config.auto_save;
        if mode == AutoSaveMode::Off {
            return;
        }
        let Some(doc) = self.docs.get(self.active) else { return };
        if !doc.dirty || doc.path.is_none() || doc.read_only {
            return;
        }
        let due = match mode {
            AutoSaveMode::Off => false,
            AutoSaveMode::OnFocusChange => force,
            AutoSaveMode::AfterDelay => t - self.last_edit_at >= (self.config.auto_save_delay_ms as f64 / 1000.0),
        };
        if due {
            self.save();
        }
    }
}

/// Poll: drain pending commands, apply settings, watch disk/session, refresh preview, drive LSP.
pub(crate) fn poll(s: &mut App, t: f64, tx: &mut Tx) -> bool {
    let diag_on = crate::diag::enabled();
    let poll_start = std::time::Instant::now();
    let mut lap = poll_start;
    let mut phases: Vec<(&'static str, f64)> = Vec::new();
    macro_rules! mark {
        ($name:literal) => {
            if diag_on {
                let now = std::time::Instant::now();
                phases.push(($name, now.duration_since(lap).as_secs_f64() * 1000.0));
                lap = now;
            }
        };
    }
    let mut changed = false;
    let loaded_fonts = s.local_fonts_rx.as_ref().and_then(|rx| rx.try_recv().ok());
    if let Some(fonts) = loaded_fonts {
        s.local_fonts = fonts;
        s.local_fonts_rx = None;
        changed = true;
    }
    if let Some(key) = s.pending_focus.take() {
        tx.focus(&key, false);
        changed = true;
    }
    if let Some(i) = s.pending_font.take() {
        s.mono = i.min(liditor_core::config::MONO_NAMES.len() - 1);
        s.apply_editor_fonts(tx);
        changed = true;
    }
    if s.edit_stamp_pending {
        s.edit_stamp_pending = false;
        s.last_edit_at = t;
    }
    if let Some(name) = s.pending_command.take() {
        s.palette = None;
        s.run_command(&name, tx);
        if s.pending_focus.is_none() && !crate::keys::typing_in_overlay(s) && s.rename_prompt.is_none() && s.encoding_prompt.is_none() {
            tx.focus("editor", false);
        }
        changed = true;
    }
    if s.aa_dirty {
        tx.set_font_smoothing(s.current_smoothing().0);
        s.aa_dirty = false;
        changed = true;
    }
    mark!("events");
    changed |= s.watch_disk(t);
    s.maybe_autosave(t, false);
    let fingerprint = s.fingerprint();
    if fingerprint != s.last_fingerprint {
        s.last_fingerprint = fingerprint;
        s.save_session();
    }
    mark!("disk");
    // Preview: one comparison per 0.18 s when visible; rebuild only when the text moved.
    if s.preview_doc != s.active {
        s.sync_preview();
        changed = true;
    } else if s.md_mode.previews() && t - s.preview_at > 0.18 {
        s.preview_at = t;
        let stale = s.docs.get(s.active).map(|d| d.edit.text != s.preview_text).unwrap_or(false);
        if stale || s.preview_dirty {
            let text = s.docs.get(s.active).map(|d| d.edit.text.clone()).unwrap_or_default();
            s.preview_text = text.clone();
            s.preview_blocks = markdown_sections(&text).into_iter().map(|(_, c)| c).collect();
            s.preview_dirty = false;
            changed = true;
        }
    }
    if s.md_mode.previews() {
        if let Some(d) = s.docs.get(s.active) {
            let sec = section_at(&d.edit.text, d.edit.focus);
            if sec != s.preview_section {
                s.preview_section = sec;
                tx.scroll_into_view(format!("preview-sec-{sec}"));
                changed = true;
            }
        }
    }
    mark!("preview");
    s.ensure_lsp();
    changed |= s.pump_lsp(t);
    // Mouse-driven result lists float over the still-mounted editor; take focus off its text
    // field so arrows/Enter/Escape reach the window key handler instead of editing the buffer.
    if (s.locations.is_some() || s.code_actions.is_some() || s.branches.is_some() || s.history.is_some() || s.peek.is_some())
        && tx.focus_within("editor")
    {
        tx.blur();
        changed = true;
    }
    mark!("lsp");
    changed |= s.poll_git(t);
    mark!("git");
    changed |= s.refresh_folds();
    {
        let sticky = s.sticky_scope_lines();
        let mut seen = s.sticky_headers.borrow_mut();
        if *seen != sticky {
            *seen = sticky;
            changed = true;
        }
    }
    changed |= s.poll_search();
    // Deferred LSP format-on-save: if the server does not answer in time, fall back to the
    // external formatter (or a plain save) on the originating file so Ctrl+S always reaches disk.
    {
        let (fell_back, next_wake) = s.handle_pending_format_timeouts();
        changed |= fell_back;
        if let Some(wait) = next_wake {
            tx.wake_after(wait);
        }
    }
    // Deferred completion accept: resolve normally lands in tens of ms; cap waiting so a slow
    // server can never leave Enter/Tab feeling stuck.
    if s.pending_accept_completion.is_some() {
        changed |= s.flush_pending_completion_accept(std::time::Instant::now());
        if let Some((_, _, _, _, _, since)) = &s.pending_accept_completion {
            let remain = std::time::Duration::from_millis(800).saturating_sub(since.elapsed());
            tx.wake_after(remain.max(std::time::Duration::from_millis(10)));
        }
    }
    // Transient notes are shown as a floating toast and dismiss themselves after a short read
    // time. Any code path that assigns `note` is picked up here; the wake schedules one poll at
    // expiry even when the window is idle.
    const NOTE_TTL_SECS: f64 = 3.5;
    if s.note != s.note_seen {
        s.note_seen = s.note.clone();
        if !s.note.is_empty() {
            s.note_until = t + NOTE_TTL_SECS;
            tx.wake_after(std::time::Duration::from_secs_f64(NOTE_TTL_SECS));
            changed = true;
        }
    } else if !s.note.is_empty() && t >= s.note_until {
        s.note.clear();
        s.note_seen.clear();
        changed = true;
    }
    mark!("rest");
    let _ = lap;
    if diag_on {
        let total = poll_start.elapsed().as_secs_f64() * 1000.0;
        if total > 16.0 {
            let detail: Vec<String> = phases.iter().map(|(n, ms)| format!("{n} {ms:.1}")).collect();
            crate::diag::log(format!("poll {total:.1} ms [{}]", detail.join(", ")));
        }
    }
    changed
}

/// Which language to announce for a buffer: Rune's syntax registry, with MATLAB/Objective-C
/// disambiguated by content for `.m` files.
pub(crate) fn doc_language(path: &Path, text: &str) -> Option<&'static str> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("m") && looks_like_matlab(text) {
        return Some("matlab");
    }
    rune_kit::syntax::lang_for_path(&path.to_string_lossy())
}

pub(crate) fn looks_like_matlab(text: &str) -> bool {
    let head: String = text.chars().take(4096).collect();
    if head.contains("#import") || head.contains("#include") || head.contains("@interface") || head.contains("@implementation") {
        return false;
    }
    head.lines().map(str::trim_start).any(|l| {
        let w = l.split_whitespace().next().unwrap_or("");
        w == "function" || w == "classdef" || w == "end" || w.starts_with('%') || l.ends_with("...")
    })
}

#[cfg(test)]
mod glass_tests {
    use super::*;
    use liditor_core::config::StyleChoice;

    #[test]
    fn glass_pauses_on_cpu_renderer_and_forced_overrides_it() {
        // Modern + enabled draws on a GPU, but pauses while Rune presents from the CPU renderer.
        assert!(glass_effective(StyleChoice::Modern, true, false, false, false));
        assert!(!glass_effective(StyleChoice::Modern, true, false, false, true));
        // LIDITOR_GLASS=on overrides both the CPU renderer and the startup hint.
        assert!(glass_effective(StyleChoice::Modern, true, true, false, true));
        assert!(glass_effective(StyleChoice::Modern, true, true, true, true));
        // Config off and classic style never draw glass, even when forced.
        assert!(!glass_effective(StyleChoice::Modern, false, true, false, false));
        assert!(!glass_effective(StyleChoice::Classic, true, true, false, false));
        // The startup software hint keeps glass off even when a GPU reports in later.
        assert!(!glass_effective(StyleChoice::Modern, true, false, true, false));
    }
}

#[cfg(test)]
mod language_tests {
    use super::*;

    #[test]
    fn doc_language_covers_single_file_config_formats() {
        assert_eq!(doc_language(Path::new("Cargo.toml"), ""), Some("toml"));
        assert_eq!(doc_language(Path::new("package.json"), ""), Some("json"));
        assert_eq!(doc_language(Path::new("config.yaml"), ""), Some("yaml"));
        assert_eq!(doc_language(Path::new("main.rs"), ""), Some("rust"));
        assert_eq!(doc_language(Path::new("notes.md"), ""), Some("markdown"));
        assert_eq!(doc_language(Path::new("script.m"), "function y = f(x)\n"), Some("matlab"));
    }
}

#[cfg(test)]
pub(crate) static SESSION_IO_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Headless App for unit tests: no LSP spawning (`wake` is None and `lsp_enabled` false), no
/// auto-save, empty buffer list rooted at `root`. Callers touching session/local-history disk IO
/// must hold `SESSION_IO_LOCK` to serialize writes.
#[cfg(test)]
pub(crate) fn test_app(root: &Path) -> App {
    let mut app = init();
    app.root = root.to_path_buf();
    app.files = crate::files::scan_files(root);
    app.docs.clear();
    app.active = 0;
    app.split = None;
    app.split_extra = None;
    app.preview_doc = 0;
    app.close_armed = None;
    app.closed_tabs.clear();
    app.lsp.clear();
    app.lsp_tried.clear();
    app.config.lsp_enabled = false;
    app.config.auto_save = AutoSaveMode::Off;
    app.config.format_on_save = false;
    app.config.trim_on_save = false;
    app.config.insert_final_newline = false;
    app
}

/// In-memory document with matching `saved` text (clean unless edited afterwards).
#[cfg(test)]
pub(crate) fn test_doc(path: Option<PathBuf>, text: &str) -> Doc {
    let name = path.as_ref().map(|p| crate::files::name_of(p)).unwrap_or_else(|| "untitled".to_string());
    Doc::new(path, name, text.to_string(), None, Eol::Lf, false, TextEncoding::Utf8, false)
}

#[cfg(test)]
mod tab_and_workspace_tests {
    use super::*;

    fn named_docs(root: &Path) -> Vec<Doc> {
        ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"]
            .iter()
            .map(|n| test_doc(Some(root.join(n)), &format!("// {n}\n")))
            .collect()
    }

    fn active_name(app: &App) -> String {
        app.docs.get(app.active).map(|d| d.name.clone()).unwrap_or_default()
    }

    fn doc_names(app: &App) -> Vec<String> {
        app.docs.iter().map(|d| d.name.clone()).collect()
    }

    #[test]
    fn closing_a_background_tab_before_active_keeps_the_same_document_active() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("liditor-close-idx-{}", std::process::id()));
        let mut app = test_app(&dir);
        app.docs = named_docs(&dir);
        app.active = 2; // c.rs
        app.split = Some(0);
        app.split_extra = Some(3);
        app.preview_doc = 3;
        app.close_armed = Some(3);

        app.remove_doc_indices(&[0], true); // closes a.rs, which sits before active

        assert_eq!(doc_names(&app), vec!["b.rs", "c.rs", "d.rs", "e.rs"]);
        assert_eq!(active_name(&app), "c.rs");
        assert_eq!(app.active, 1);
        // split pointed at removed a.rs -> promoted old split_extra (d.rs); preview/close_armed remap to surviving docs.
        assert_eq!(app.split.map(|i| app.docs[i].name.as_str()), Some("d.rs"));
        assert_eq!(app.split_extra, None);
        assert_eq!(app.docs.get(app.preview_doc).map(|d| d.name.as_str()), Some("d.rs"));
        assert_eq!(app.close_armed.map(|i| app.docs[i].name.as_str()), Some("d.rs"));

        // End-to-end close() also runs after_activate() (which syncs preview to active).
        app.close(0); // closes b.rs
        assert_eq!(doc_names(&app), vec!["c.rs", "d.rs", "e.rs"]);
        assert_eq!(active_name(&app), "c.rs");
        assert_eq!(app.preview_doc, app.active);
        assert_eq!(app.closed_tabs.len(), 2);
    }

    #[test]
    fn close_dirty_tab_requires_second_confirmation_without_losing_it() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("liditor-close-dirty-{}", std::process::id()));
        let mut app = test_app(&dir);
        app.docs = named_docs(&dir);
        app.active = 1;
        app.docs[1].dirty = true;

        app.close(1);
        assert_eq!(app.docs.len(), 5);
        assert_eq!(app.close_armed, Some(1));
        assert_eq!(active_name(&app), "b.rs");

        app.close(1);
        assert_eq!(app.docs.len(), 4);
        assert_eq!(app.close_armed, None);
        assert_eq!(active_name(&app), "c.rs", "active b.rs closed -> next surviving tab becomes active");
    }

    #[test]
    fn batch_close_commands_keep_pinned_and_dirty_tabs_and_remap_indices() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("liditor-close-batch-{}", std::process::id()));
        let mut app = test_app(&dir);
        app.docs = named_docs(&dir);
        // a: pinned clean, b: dirty unpinned, c: clean active, d: clean, e: pinned clean
        app.docs[0].pinned = true;
        app.docs[1].dirty = true;
        app.docs[4].pinned = true;
        app.active = 2;
        app.split = Some(0);
        app.split_extra = Some(4);

        // Close Other: closes clean unpinned tabs other than active (only d.rs), keeps dirty b.rs & pinned.
        app.close_clean_tabs_matching(false, true, |_| true);
        assert_eq!(doc_names(&app), vec!["a.rs", "b.rs", "c.rs", "e.rs"]);
        assert_eq!(active_name(&app), "c.rs");
        assert_eq!(app.note, app.t("msg.unsaved_kept"));
        assert_eq!(app.split.map(|i| app.docs[i].name.as_str()), Some("a.rs"));
        assert_eq!(app.split_extra.map(|i| app.docs[i].name.as_str()), Some("e.rs"));

        // Close Other Tabs To The Right of active c.rs: only clean unpinned tabs right of active (none here, e pinned).
        app.note.clear();
        let cur_active = app.active;
        app.close_clean_tabs_matching(false, true, |i| i > cur_active);
        assert_eq!(doc_names(&app), vec!["a.rs", "b.rs", "c.rs", "e.rs"]);

        // Close Saved: closes clean unpinned tabs including the active saved tab (c.rs), keeps b dirty + pinned.
        app.close_clean_tabs_matching(true, true, |_| true);
        assert_eq!(doc_names(&app), vec!["a.rs", "b.rs", "e.rs"]);
        assert_eq!(app.active, 2);
        assert_eq!(active_name(&app), "e.rs", "active c.rs closed -> next surviving tab to its right (e.rs)");

        // Close All: closes all clean tabs including pinned, never dirty ones.
        app.close_clean_tabs_matching(true, false, |_| true);
        assert_eq!(doc_names(&app), vec!["b.rs"]);
        assert_eq!(app.active, 0);
        assert!(app.docs[0].dirty);
    }

    #[test]
    fn switch_root_clears_git_panes_and_pending_formats() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("liditor-switch-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir_a = base.join("ws-a");
        let dir_b = base.join("ws-b");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();
        std::fs::write(dir_a.join("a.txt"), "from A\n").unwrap();
        std::fs::write(dir_b.join("b.txt"), "from B\n").unwrap();

        let mut app = test_app(&dir_a);
        app.docs = named_docs(&dir_a);
        app.active = 2;
        app.split = Some(0);
        app.split_extra = Some(1);
        app.preview_doc = 3;
        app.close_armed = Some(1);
        app.git.is_repo = true;
        app.git.branch = Some("old-branch".to_string());
        app.git_status_inflight = true;
        app.git_blame_inflight = true;
        app.git_marks_inflight = true;
        app.diff_open = true;
        app.diff_file = Some((PathBuf::from("a.rs"), false));
        app.branches = Some(Vec::new());
        app.pending_formats.insert(
            ("rust".to_string(), 7),
            PendingFormat { uri: "file:///a.rs".into(), save_after: true, since: std::time::Instant::now() },
        );

        app.switch_root(dir_b.clone());
        assert_eq!(app.root, dir_b);
        assert!(!app.git.is_repo);
        assert!(app.git.branch.is_none());
        assert!(!app.git_status_inflight && !app.git_blame_inflight && !app.git_marks_inflight);
        assert_eq!(app.split, None);
        assert_eq!(app.split_extra, None);
        assert!(app.diff_file.is_none() && !app.diff_open && app.branches.is_none());
        assert!(app.pending_formats.is_empty());
        assert!(app.close_armed.is_none());
        assert!(app.docs.len() <= 1, "new root opens its first file, not the old workspace's tabs");
        assert_eq!(active_name(&app), "b.txt");

        let _ = std::fs::remove_dir_all(&base);
    }
}


#[cfg(test)]
mod config_override_tests {
    use crate::app::{test_app, SESSION_IO_LOCK};

    #[test]
    fn lsp_and_key_overrides_keep_memory_and_disk_consistent() {
        let _g = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cfg_path = liditor_core::config::config_path();
        struct CfgGuard {
            path: std::path::PathBuf,
            orig: Option<Vec<u8>>,
        }
        impl Drop for CfgGuard {
            fn drop(&mut self) {
                match &self.orig {
                    Some(bytes) => {
                        let _ = liditor_core::encoding::write_bytes_atomic(&self.path, bytes);
                    }
                    None => {
                        let _ = std::fs::remove_file(&self.path);
                    }
                }
            }
        }
        let orig = std::fs::read(&cfg_path).ok();
        let _guard = CfgGuard { path: cfg_path.clone(), orig };
        liditor_core::encoding::write_bytes_atomic(&cfg_path, b"# isolated test config\n").unwrap();

        let dir = std::env::temp_dir().join(format!("liditor-app-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut app = test_app(&dir);
        let cmd = r#""/opt/My Clang/clangd" --compile-commands-dir="C:\my build" --stdio"#;
        app.set_lsp_override("rust", Some(cmd));
        assert_eq!(
            app.config.lsp.iter().filter(|e| e.key == "rust").count(),
            1,
            "set_lsp_override must not accumulate duplicate entries"
        );
        let e = app.config.lsp.iter().find(|e| e.key == "rust").unwrap();
        assert_eq!(e.program, "/opt/My Clang/clangd");
        assert_eq!(e.args, vec!["--compile-commands-dir=C:\\my build", "--stdio"]);

        app.persist_key_override("save", Some("Ctrl+S"));
        app.persist_key_override("sidebar", Some("Ctrl+B"));
        // Rebind `save` onto the shortcut already occupied by `sidebar` (case/spacing differ).
        app.persist_key_override("save", Some("ctrl + b"));
        assert_eq!(app.config.keys.len(), 1, "in-memory keys must evict combo owner: {:?}", app.config.keys);
        assert_eq!(app.config.keys[0], ("ctrl + b".to_string(), "save".to_string()));

        let disk = liditor_core::config::Config::load();
        assert_eq!(disk.keys, vec![("ctrl + b".to_string(), "save".to_string())]);
        assert_eq!(
            disk.lsp_entry("rust", "rs", &["rs"]),
            Some(Some(("/opt/My Clang/clangd".to_string(), vec!["--compile-commands-dir=C:\\my build".to_string(), "--stdio".to_string()])))
        );
        assert_eq!(liditor_core::config::validate_simple_toml(&std::fs::read_to_string(&cfg_path).unwrap()), Ok(()));

        drop(_guard);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
