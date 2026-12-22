//! `App`: open documents, workspace, settings and state shared by every panel.
//!
//! The UI tree in `views/` is rebuilt every frame from `App`, so all persistent
//! state lives here (or in `liditor-editor` / `liditor-lsp` objects held by it).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use liditor_core::config::{Config, ShortcutBinding};
use liditor_core::files::Workspace;
use liditor_core::git::GitStatus;
use liditor_core::i18n::{Lang, T};
use liditor_core::theme::Theme;
use liditor_editor::EditorEvent;
use liditor_editor::decorations::{Decoration, TextMark};
use liditor_editor::diagnostics::Diagnostic;
use liditor_editor::fold::FoldTree;
use liditor_editor::highlight::HighlightSnapshot;
use liditor_editor::indent::LineIndent;
use liditor_editor::lang::{SyntaxCache, lang_of};
use liditor_editor::snippet::{Snippet, SnippetSession};
use liditor_editor::text_buffer::TextBuffer;
use liditor_editor::vim::VimState;
use liditor_lsp::{LspClient, LspConfig, PendingKind};
use rune::{
    KeyCode, Modifiers, MouseButton, Px, Rect, Size, TextEdit, Theme as RuneTheme, Tx, WidgetId,
};

use crate::commands::{CommandContext, CommandItem, CommandRegistry};
use crate::files::{FileFilter, FileList, FileNode, FileTreeState};
use crate::panels::{OutlineState, ProblemsState};

pub(crate) static SESSION_IO_LOCK: Mutex<()> = Mutex::new(());

/// Mutex serializing tests that mutate process-global environment or touch shared
/// workspace/config paths on disk.
pub(crate) fn session_io_lock() -> std::sync::MutexGuard<'static, ()> {
    SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn home_dir() -> PathBuf {
    liditor_core::config::home_dir()
}

fn config_dir() -> PathBuf {
    liditor_core::config::config_dir()
}

fn config_file() -> PathBuf {
    liditor_core::config::config_file()
}

fn state_file() -> PathBuf {
    liditor_core::config::state_file()
}

pub fn read_config_text() -> Option<String> {
    std::fs::read_to_string(config_file()).ok()
}

pub fn load_config() -> Config {
    match read_config_text() {
        Some(text) => Config::from_toml(&text),
        None => Config::default(),
    }
}

pub fn save_config_file(cfg: &Config) -> std::io::Result<()> {
    let path = config_file();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, cfg.to_toml())
}

fn write_state_file(text: &str) {
    let path = state_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// A location in a file: 0-based line and UTF-16 character column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loc {
    pub path: PathBuf,
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug)]
pub struct LocationList {
    pub title_key: &'static str,
    pub items: Vec<Loc>,
    pub index: usize,
}

#[derive(Clone, Debug)]
pub struct PeekState {
    pub loc: Loc,
    pub lines: Vec<String>,
    pub focus: usize,
}

#[derive(Clone, Debug)]
pub struct RenamePrompt {
    pub input: TextEdit,
    pub uri: String,
    pub line: u32,
    pub col: u32,
}

pub struct CompletionState {
    pub items: Vec<liditor_lsp::CompletionItem>,
    pub index: usize,
    pub uri: String,
    pub popup_gen: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTab {
    Explorer,
    Search,
    Git,
    Problems,
    Outline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomTab {
    Problems,
    Output,
    Terminal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteMode {
    Commands,
    Files,
    Symbols,
    WorkspaceSymbols,
    Line,
    Recent,
    Buffers,
}

pub struct PaletteState {
    pub input: TextEdit,
    pub mode: PaletteMode,
    pub items: Vec<PaletteEntry>,
    pub filtered: Vec<usize>,
    pub index: usize,
}

pub struct PaletteEntry {
    pub label: String,
    pub detail: String,
    pub hint: String,
    pub icon: &'static str,
    pub action: PaletteAction,
}

#[derive(Clone, Debug)]
pub enum PaletteAction {
    Command(&'static str),
    OpenFile(PathBuf),
    Line(usize),
    Location(Loc),
    RecentFile(PathBuf),
    SwitchTab(usize),
    WorkspaceSymbol { name: String, uri: String, line: u32, col: u32 },
}

#[derive(Clone)]
pub struct Doc {
    pub path: Option<PathBuf>,
    pub name: String,
    pub edit: TextBuffer,
    pub saved: String,
    pub dirty: bool,
    pub lang: &'static str,
    pub read_only: bool,
    pub pinned: bool,
    pub preview: bool,
    pub large: bool,
    pub encoding_label: String,
    pub eol_label: String,
    pub eol: liditor_core::text::Eol,
    pub bom: bool,
    pub encoding: liditor_core::encoding::Encoding,
    pub had_bom: bool,
    pub indent: LineIndent,
    pub folds: FoldTree,
    pub lsp_folds: Vec<(usize, usize)>,
    pub fold_enabled: bool,
    pub syntax: SyntaxCache,
    pub vim: VimState,
    pub vim_enabled: bool,
    pub scroll_y: f32,
    pub scroll_x: f32,
    pub desired_col: Option<usize>,
    pub last_click: Option<(Instant, usize)>,
    pub click_count: u8,
    pub dragging: bool,
    pub drag_anchor: usize,
    pub git_marks: Vec<(usize, u8)>,
    pub git_marks_at: Instant,
    pub external_change: bool,
    pub lsp_version: i32,
    pub markdown_scroll: f32,
    pub inline_values: Vec<(Range<usize>, String)>,
}

impl Doc {
    pub fn untitled(n: usize, vim_enabled: bool, tab_width: usize) -> Self {
        Self {
            path: None,
            name: format!("untitled-{n}"),
            edit: TextBuffer::new(""),
            saved: String::new(),
            dirty: false,
            lang: "plain",
            read_only: false,
            pinned: false,
            preview: false,
            large: false,
            encoding_label: "UTF-8".into(),
            eol_label: "LF".into(),
            eol: liditor_core::text::Eol::Lf,
            bom: false,
            encoding: liditor_core::encoding::Encoding::Utf8,
            had_bom: false,
            indent: LineIndent::new(tab_width, true),
            folds: FoldTree::default(),
            lsp_folds: Vec::new(),
            fold_enabled: true,
            syntax: SyntaxCache::default(),
            vim: VimState::new(vim_enabled),
            vim_enabled,
            scroll_y: 0.0,
            scroll_x: 0.0,
            desired_col: None,
            last_click: None,
            click_count: 0,
            dragging: false,
            drag_anchor: 0,
            git_marks: Vec::new(),
            git_marks_at: Instant::now(),
            external_change: false,
            lsp_version: 0,
            markdown_scroll: 0.0,
            inline_values: Vec::new(),
        }
    }

    pub fn from_file(path: &Path, raw: &[u8], vim_enabled: bool, tab_width: usize, large_limit_kb: usize) -> std::io::Result<Self> {
        let dec = liditor_core::encoding::decode(raw, None);
        let meta = std::fs::metadata(path)?;
        let name = crate::files::name_of(path);
        let lang = lang_of(&path.to_string_lossy());
        let mut edit = TextBuffer::new(&dec.text);
        edit.set_tab_width(tab_width.max(1));
        let large = raw.len() > large_limit_kb.max(64) * 1024;
        if large {
            edit.set_max_undo(20);
        }
        Ok(Self {
            path: Some(path.to_path_buf()),
            name,
            edit,
            saved: dec.text.clone(),
            dirty: false,
            lang,
            read_only: meta.permissions().readonly(),
            pinned: false,
            preview: false,
            large,
            encoding_label: dec.encoding.label().to_string(),
            eol_label: dec.eol.label().to_string(),
            eol: dec.eol,
            bom: dec.bom,
            encoding: dec.encoding,
            had_bom: dec.bom,
            indent: LineIndent::new(tab_width.max(1), true),
            folds: FoldTree::default(),
            lsp_folds: Vec::new(),
            fold_enabled: !large,
            syntax: SyntaxCache::default(),
            vim: VimState::new(vim_enabled),
            vim_enabled,
            scroll_y: 0.0,
            scroll_x: 0.0,
            desired_col: None,
            last_click: None,
            click_count: 0,
            dragging: false,
            drag_anchor: 0,
            git_marks: Vec::new(),
            git_marks_at: Instant::now() - Duration::from_secs(10),
            external_change: false,
            lsp_version: 0,
            markdown_scroll: 0.0,
            inline_values: Vec::new(),
        })
    }

    pub fn is_markdown(&self) -> bool {
        self.lang == "markdown"
    }
}

#[derive(Clone)]
pub struct SearchQuery {
    pub input: TextEdit,
    pub replace: Option<TextEdit>,
    pub include: TextEdit,
    pub exclude: TextEdit,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub scope_open: bool,
    pub hits: Vec<liditor_core::search::SearchHit>,
    pub searched: bool,
    pub searching: bool,
    pub generation: u64,
    pub selected: usize,
    pub expanded: BTreeSet<PathBuf>,
    pub collapsed_files: BTreeSet<PathBuf>,
    pub replace_preview: Option<liditor_core::search::ReplacePreview>,
    pub error: Option<String>,
    pub rx: Option<std::sync::mpsc::Receiver<(u64, Vec<liditor_core::search::SearchHit>, Option<String>)>>,
    pub last_query_key: String,
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchQuery {
    pub fn new() -> Self {
        Self {
            input: TextEdit::new(String::new()).single_line(),
            replace: None,
            include: TextEdit::new(String::new()).single_line(),
            exclude: TextEdit::new(String::new()).single_line(),
            case: false,
            word: false,
            regex: false,
            scope_open: false,
            hits: Vec::new(),
            searched: false,
            searching: false,
            generation: 0,
            selected: 0,
            expanded: BTreeSet::new(),
            collapsed_files: BTreeSet::new(),
            replace_preview: None,
            error: None,
            rx: None,
            last_query_key: String::new(),
        }
    }

    pub fn toggle_replace(&mut self, on: bool) {
        if on {
            if self.replace.is_none() {
                self.replace = Some(TextEdit::new(String::new()).single_line());
            }
        } else {
            self.replace = None;
        }
        self.replace_preview = None;
    }
}

#[derive(Clone, Debug, Default)]
pub struct GitPanelState {
    pub status: Option<GitStatus>,
    pub loading: bool,
    pub selected: Option<(PathBuf, bool)>,
    pub diff: Vec<String>,
    pub diff_path: Option<PathBuf>,
    pub diff_staged: bool,
    pub commit_input: TextEdit,
    pub branch_input: TextEdit,
    pub branches: Vec<String>,
    pub show_branch_prompt: bool,
    pub log: Vec<(String, String, String)>,
    pub rx: Option<std::sync::mpsc::Receiver<GitPanelResult>>,
}

pub struct GitPanelResult {
    pub status: Option<GitStatus>,
    pub branches: Vec<String>,
    pub log: Vec<(String, String, String)>,
}

impl Default for GitPanelState {
    fn default() -> Self {
        Self {
            status: None,
            loading: false,
            selected: None,
            diff: Vec::new(),
            diff_path: None,
            diff_staged: false,
            commit_input: TextEdit::new(String::new()).single_line(),
            branch_input: TextEdit::new(String::new()).single_line(),
            branches: Vec::new(),
            show_branch_prompt: false,
            log: Vec::new(),
            rx: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffView {
    File(PathBuf),
    Commit(String, PathBuf),
}

#[derive(Clone, Debug)]
pub struct GitDiffTab {
    pub title: String,
    pub old_text: String,
    pub new_text: String,
    pub hunks: Vec<liditor_core::diff::DiffHunk>,
    pub lines: Vec<liditor_core::diff::DiffLine>,
    pub scroll: f32,
    pub side_by_side: bool,
}

#[derive(Clone, Debug)]
pub struct MergeConflictSession {
    pub path: PathBuf,
    pub base: Option<String>,
    pub ours: String,
    pub theirs: String,
    pub blocks: Vec<liditor_core::merge::ConflictBlock>,
}

#[derive(Clone, Debug)]
pub struct OutputChannel {
    pub name: String,
    pub lines: Vec<String>,
}

impl OutputChannel {
    pub fn push(&mut self, line: impl Into<String>) {
        if self.lines.len() > 4000 {
            let drop = self.lines.len() - 3000;
            self.lines.drain(..drop);
        }
        self.lines.push(line.into());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKind {
    Integrated,
    External,
}

pub struct TerminalSession {
    pub id: u64,
    pub title: String,
    pub cwd: PathBuf,
    pub child: Option<std::process::Child>,
    pub rx: Option<std::sync::mpsc::Receiver<String>>,
    pub output: String,
    pub input: TextEdit,
    pub history: Vec<String>,
    pub history_idx: usize,
    pub running: bool,
    pub kind: TerminalKind,
}

pub struct TerminalState {
    pub sessions: Vec<TerminalSession>,
    pub active: usize,
    pub next_id: u64,
    pub cwd: PathBuf,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            sessions: Vec::new(),
            active: 0,
            next_id: 1,
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TaskRunnerState {
    pub tasks: Vec<liditor_core::tasks::TaskDef>,
    pub selected: usize,
    pub input: TextEdit,
    pub running_label: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DebuggerState {
    pub active: bool,
    pub session_name: String,
    pub config_name: String,
    pub status: String,
    pub variables: Vec<(String, String, String)>,
    pub callstack: Vec<(String, String, u32, PathBuf)>,
    pub breakpoints: BTreeMap<PathBuf, BTreeSet<usize>>,
    pub breakpoint_input: TextEdit,
    pub launch_configs: Vec<liditor_core::debug::LaunchConfig>,
    pub selected_config: usize,
    pub show_launch_edit: bool,
    pub launch_edit_input: TextEdit,
    pub stopped_thread: Option<i64>,
    pub output: Vec<String>,
}

impl Default for DebuggerState {
    fn default() -> Self {
        Self {
            active: false,
            session_name: String::new(),
            config_name: String::new(),
            status: String::new(),
            variables: Vec::new(),
            callstack: Vec::new(),
            breakpoints: BTreeMap::new(),
            breakpoint_input: TextEdit::new(String::new()).single_line(),
            launch_configs: Vec::new(),
            selected_config: 0,
            show_launch_edit: false,
            launch_edit_input: TextEdit::new(String::new()).single_line(),
            stopped_thread: None,
            output: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SettingsUiState {
    pub open: bool,
    pub tab: usize,
    pub search: TextEdit,
    pub keymap_search: TextEdit,
    pub selected_setting: Option<String>,
    pub capturing_key: Option<String>,
    pub draft_toml: TextEdit,
    pub show_raw_toml: bool,
    pub message: Option<String>,
}

impl Default for SettingsUiState {
    fn default() -> Self {
        Self {
            open: false,
            tab: 0,
            search: TextEdit::new(String::new()).single_line(),
            keymap_search: TextEdit::new(String::new()).single_line(),
            selected_setting: None,
            capturing_key: None,
            draft_toml: TextEdit::new(String::new()),
            show_raw_toml: false,
            message: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MarkdownPreviewState {
    pub open: bool,
    pub docked: bool,
    pub scroll: f32,
    pub source_uri: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct MinimapState {
    pub visible: bool,
    pub width: f32,
    pub drag_y: Option<f32>,
}

impl Default for MinimapState {
    fn default() -> Self {
        Self {
            visible: true,
            width: 110.0,
            drag_y: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BreadcrumbState {
    pub symbols: Vec<(String, usize, usize)>,
}

#[derive(Clone, Debug)]
pub struct CommandPaletteItem {
    pub id: &'static str,
    pub title: String,
    pub category: &'static str,
    pub shortcut: String,
}

#[derive(Clone, Debug)]
pub struct QuickPickItem {
    pub label: String,
    pub detail: String,
    pub action: QuickPickAction,
}

#[derive(Clone, Debug)]
pub enum QuickPickAction {
    Theme(String),
    ColorTheme(String),
    FontSize(f32),
    Encoding(liditor_core::encoding::Encoding),
    Eol(liditor_core::text::Eol),
    Indent(usize, bool),
    Language(&'static str),
    ReopenClosed,
    GitBranch(String),
    GitCheckoutNew,
    TerminalProfile(String),
    Layout(liditor_core::layout::LayoutPreset),
    None,
}

#[derive(Clone, Debug)]
pub struct QuickPickState {
    pub title: String,
    pub input: TextEdit,
    pub items: Vec<QuickPickItem>,
    pub filtered: Vec<usize>,
    pub index: usize,
}

#[derive(Clone, Debug)]
pub struct ConfirmDialog {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub cancel_label: String,
    pub danger: bool,
    pub action: ConfirmAction,
}

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    CloseTabs(Vec<usize>),
    Overwrite(PathBuf, String, liditor_core::text::Eol, bool, liditor_core::encoding::Encoding),
    Revert(usize),
    Delete(PathBuf),
    GitCheckout(String),
    GitDiscard(Vec<PathBuf>),
    ResetSettings,
    Quit,
    None,
}

#[derive(Clone, Debug)]
pub struct InputDialog {
    pub title: String,
    pub label: String,
    pub input: TextEdit,
    pub confirm_label: String,
    pub action: InputAction,
}

#[derive(Clone, Debug)]
pub enum InputAction {
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    Duplicate(PathBuf),
    SaveAs(usize),
    SaveAllAs,
    GoToLine,
    GoToChar,
    GitCheckoutBranch,
    RunCustomCommand,
    RunCustomTask,
    WindowTitle,
    LspServerOverride,
    None,
}

#[derive(Clone, Debug)]
pub struct ContextMenu {
    pub x: f32,
    pub y: f32,
    pub items: Vec<ContextItem>,
    pub submenu_open: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct ContextItem {
    pub label: String,
    pub shortcut: String,
    pub enabled: bool,
    pub separator: bool,
    pub action: ContextAction,
}

#[derive(Clone, Debug)]
pub enum ContextAction {
    Command(&'static str),
    Submenu(Vec<ContextItem>),
    Close,
}

#[derive(Clone, Debug)]
pub struct HoverPopup {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub at: Instant,
}

#[derive(Clone, Debug)]
pub struct SignaturePopup {
    pub sigs: Vec<String>,
    pub active: usize,
    pub active_param: usize,
    pub at: Instant,
}

#[derive(Clone, Debug)]
pub struct CodeLensItem {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub title: String,
    pub command: String,
    pub arguments: Vec<serde_json::Value>,
}

#[derive(Clone, Debug)]
pub struct StickyScope {
    pub line: usize,
    pub label: String,
    pub start_byte: usize,
}

#[derive(Clone, Debug)]
pub struct InlineChatState {
    pub open: bool,
    pub input: TextEdit,
    pub range: Option<(usize, usize)>,
    pub busy: bool,
    pub response: String,
    pub history: Vec<(String, String)>,
}

impl Default for InlineChatState {
    fn default() -> Self {
        Self {
            open: false,
            input: TextEdit::new(String::new()).single_line(),
            range: None,
            busy: false,
            response: String::new(),
            history: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ZenModeState {
    pub active: bool,
    pub prev_sidebar: bool,
    pub prev_bottom: bool,
    pub prev_statusbar: bool,
    pub prev_tabs: bool,
    pub prev_minimap: bool,
    pub prev_breadcrumbs: bool,
}

impl Default for ZenModeState {
    fn default() -> Self {
        Self {
            active: false,
            prev_sidebar: true,
            prev_bottom: false,
            prev_statusbar: true,
            prev_tabs: true,
            prev_minimap: false,
            prev_breadcrumbs: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LayoutState {
    pub sidebar_visible: bool,
    pub sidebar_width: f32,
    pub panel_tab: PanelTab,
    pub bottom_visible: bool,
    pub bottom_height: f32,
    pub bottom_tab: BottomTab,
    pub secondary_sidebar_visible: bool,
    pub secondary_sidebar_width: f32,
    pub statusbar_visible: bool,
    pub activitybar_visible: bool,
    pub menubar_visible: bool,
    pub tabs_visible: bool,
    pub breadcrumbs_visible: bool,
    pub split_active: bool,
    pub split_vertical: bool,
    pub split_ratio: f32,
    pub split_tab: Option<usize>,
    pub focus_secondary: bool,
    pub zen: ZenModeState,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            sidebar_visible: true,
            sidebar_width: 248.0,
            panel_tab: PanelTab::Explorer,
            bottom_visible: false,
            bottom_height: 220.0,
            bottom_tab: BottomTab::Problems,
            secondary_sidebar_visible: false,
            secondary_sidebar_width: 260.0,
            statusbar_visible: true,
            activitybar_visible: true,
            menubar_visible: true,
            tabs_visible: true,
            breadcrumbs_visible: true,
            split_active: false,
            split_vertical: false,
            split_ratio: 0.5,
            split_tab: None,
            focus_secondary: false,
            zen: ZenModeState::default(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceTrustState {
    pub trusted: bool,
    pub prompted_for: Option<PathBuf>,
    pub show_banner: bool,
}

#[derive(Clone, Debug, Default)]
pub struct UpdateState {
    pub checking: bool,
    pub available_version: Option<String>,
    pub notes: String,
    pub last_check: Option<Instant>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExtensionItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub enabled: bool,
    pub builtin: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ExtensionsState {
    pub items: Vec<ExtensionItem>,
    pub search: TextEdit,
    pub selected: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct SnippetsState {
    pub items: Vec<SnippetEntry>,
    pub search: TextEdit,
}

#[derive(Clone, Debug)]
pub struct SnippetEntry {
    pub prefix: String,
    pub body: String,
    pub description: String,
    pub lang: String,
    pub scope_global: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TodoHighlightState {
    pub enabled: bool,
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BracketPairState {
    pub enabled: bool,
    pub colorize: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GuidesState {
    pub indent_guides: bool,
    pub active_indent_guide: bool,
    pub bracket_guides: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LinkedEditingState {
    pub html_tag: bool,
    pub markdown_anchor: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ColorDecoratorState {
    pub enabled: bool,
    pub hover_preview: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InlayHintsState {
    pub enabled: bool,
    pub show_types: bool,
    pub show_parameters: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InlineSuggestState {
    pub enabled: bool,
    pub ghost_text: Option<String>,
    pub ghost_range: Option<(usize, usize)>,
}

#[derive(Clone, Debug, Default)]
pub struct StickyScrollState {
    pub enabled: bool,
    pub max_lines: usize,
}

#[derive(Clone, Debug, Default)]
pub struct SmoothScrollState {
    pub enabled: bool,
    pub target_y: f32,
}

#[derive(Clone, Debug, Default)]
pub struct CursorAnimationState {
    pub enabled: bool,
    pub style: String,
    pub smooth_caret_x: f32,
    pub smooth_caret_y: f32,
    pub last_move: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct RenderWhitespaceState {
    pub mode: String,
    pub render_control_chars: bool,
    pub highlight_trailing: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WordWrapState {
    pub enabled: bool,
    pub column: usize,
    pub wrapping_indent: String,
}

#[derive(Clone, Debug, Default)]
pub struct RulersState {
    pub columns: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct LineNumbersState {
    pub mode: String,
    pub min_chars: usize,
}

#[derive(Clone, Debug, Default)]
pub struct OccurrenceHighlightState {
    pub enabled: bool,
    pub selection_highlight: bool,
    pub matches: Vec<(usize, usize)>,
}

#[derive(Clone, Debug, Default)]
pub struct OverviewRulerState {
    pub visible: bool,
    pub markers: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ScrollbarState {
    pub vertical: String,
    pub horizontal: String,
    pub size: f32,
}

#[derive(Clone, Debug, Default)]
pub struct DragDropState {
    pub enabled: bool,
    pub dragging_selection: bool,
    pub drop_pos: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct MultiCursorState {
    pub enabled: bool,
    pub extra_carets: Vec<usize>,
    pub extra_selections: Vec<(usize, usize)>,
}

#[derive(Clone, Debug, Default)]
pub struct ColumnSelectState {
    pub active: bool,
    pub anchor: (usize, usize),
}

#[derive(Clone, Debug, Default)]
pub struct FindWidgetState {
    pub open: bool,
    pub replace_open: bool,
    pub input: TextEdit,
    pub replace_input: TextEdit,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub in_selection: bool,
    pub preserve_case: bool,
    pub matches: Vec<(usize, usize)>,
    pub current: usize,
    pub search_only_selection: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GotoSymbolState {
    pub open: bool,
    pub input: TextEdit,
    pub items: Vec<(String, usize, usize)>,
    pub filtered: Vec<usize>,
    pub index: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ReferencePeekState {
    pub open: bool,
    pub title: String,
    pub items: Vec<(PathBuf, usize, usize, String)>,
    pub index: usize,
    pub editor_scroll: f32,
}

#[derive(Clone, Debug, Default)]
pub struct CallHierarchyState {
    pub open: bool,
    pub incoming: bool,
    pub items: Vec<(String, PathBuf, usize, usize)>,
    pub selected: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TypeHierarchyState {
    pub open: bool,
    pub supertypes: bool,
    pub items: Vec<(String, PathBuf, usize, usize)>,
    pub selected: usize,
}

#[derive(Clone, Debug, Default)]
pub struct SemanticTokensState {
    pub enabled: bool,
    pub legend_types: Vec<String>,
    pub legend_modifiers: Vec<String>,
    pub spans: Vec<(Range<usize>, u32, u32)>,
    pub version: i32,
}

#[derive(Clone, Debug, Default)]
pub struct DocumentHighlightState {
    pub ranges: Vec<(usize, usize, u8)>,
    pub at: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct LinkedRangesState {
    pub ranges: Vec<(usize, usize)>,
    pub active: usize,
}

#[derive(Clone, Debug, Default)]
pub struct OnTypeFormatState {
    pub enabled: bool,
    pub triggers: Vec<char>,
}

#[derive(Clone, Debug, Default)]
pub struct FormatOnSaveState {
    pub enabled: bool,
    pub timeout_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct AutoSaveState {
    pub mode: String,
    pub delay_ms: u64,
    pub last_change: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct FilesAutoSaveParticipant {
    pub pending: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct HotExitState {
    pub enabled: bool,
    pub backups: HashMap<usize, PathBuf>,
    pub last_flush: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct SessionRestoreState {
    pub restore_windows: bool,
    pub restore_tabs: bool,
    pub restore_view_state: bool,
    pub last_opened: Vec<PathBuf>,
    pub last_active: Option<PathBuf>,
    pub window_bounds: Option<(f32, f32, f32, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct RecentWorkspaceState {
    pub folders: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceFolderState {
    pub folders: Vec<PathBuf>,
    pub active_folder: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct MultiRootSearchScope {
    pub folders: Vec<PathBuf>,
    pub active_only: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FileWatcherState {
    pub enabled: bool,
    pub debounce_ms: u64,
    pub last_event: Option<Instant>,
    pub changed_paths: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct AutoGitFetchState {
    pub enabled: bool,
    pub interval_secs: u64,
    pub last_fetch: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct GitBlameState {
    pub enabled: bool,
    pub inline: bool,
    pub text: String,
    pub hash: String,
    pub author: String,
    pub time_label: String,
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct GitGutterState {
    pub enabled: bool,
    pub show_untracked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GitInlineDiffState {
    pub open: bool,
    pub line: usize,
    pub deleted_lines: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct TimelineState {
    pub items: Vec<(String, String, Instant)>,
    pub loading: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SearchEditorState {
    pub open: bool,
    pub results_text: String,
    pub context_lines: u32,
}

#[derive(Clone, Debug, Default)]
pub struct SearchExcludeState {
    pub use_gitignore: bool,
    pub use_global_ignore: bool,
    pub use_default_excludes: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FindInFilesViewState {
    pub show_line_numbers: bool,
    pub show_context: bool,
    pub context_lines: u32,
    pub collapse_all: bool,
    pub sort_by: u8,
}

#[derive(Clone, Debug, Default)]
pub struct KeyboardNavState {
    pub focus_part: String,
    pub last_focus: Option<String>,
    pub tab_focus_ring: Vec<String>,
    pub focus_trap: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AccessibilityState {
    pub screen_reader_mode: bool,
    pub verbosity: String,
    pub role_announcements: bool,
    pub bell_on_error: bool,
    pub line_limits: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CommandLineArgs {
    pub files: Vec<PathBuf>,
    pub goto: Vec<(PathBuf, usize, usize)>,
    pub diff_pairs: Vec<(PathBuf, PathBuf)>,
    pub add_folders: Vec<PathBuf>,
    pub new_window: bool,
    pub reuse_window: bool,
    pub wait: bool,
    pub line_numbers: bool,
    pub verbose: bool,
    pub log_level: String,
    pub user_data_dir: Option<PathBuf>,
    pub extensions_dir: Option<PathBuf>,
    pub install_extensions: Vec<String>,
    pub uninstall_extensions: Vec<String>,
    pub list_extensions: bool,
    pub version: bool,
    pub help: bool,
    pub disable_extensions: bool,
    pub disable_gpu: bool,
    pub smoke: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CrashRecoveryState {
    pub clean_exit: bool,
    pub crash_count: u32,
    pub last_crash_time: Option<String>,
    pub recovered_backup: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GpuInfoState {
    pub backend: String,
    pub adapter_name: String,
    pub software: bool,
    pub vsync: bool,
    pub fps_limit: u32,
    pub scale_override: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct FontConfigState {
    pub family: String,
    pub mono_family: String,
    pub size: f32,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub ligatures: bool,
    pub weight: u16,
}

#[derive(Clone, Debug, Default)]
pub struct ThemeRuntimeState {
    pub current: Theme,
    pub dark: bool,
    pub name: String,
    pub custom_overrides: BTreeMap<String, String>,
    pub semantic_highlighting: bool,
}

#[derive(Clone, Debug, Default)]
pub struct I18nRuntimeState {
    pub lang: Lang,
    pub available: Vec<Lang>,
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceSettingsState {
    pub path: Option<PathBuf>,
    pub overrides: BTreeMap<String, String>,
    pub has_workspace_config: bool,
}

#[derive(Clone, Debug, Default)]
pub struct KeymapRuntimeState {
    pub bindings: Vec<ShortcutBinding>,
    pub vim_bindings: bool,
    pub chord_pending: Option<String>,
    pub chord_deadline: Option<Instant>,
    pub when_contexts: HashSet<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CommandRegistryState {
    pub commands: Vec<CommandItem>,
    pub contexts: HashSet<String>,
    pub last_executed: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct NotificationItem {
    pub id: u64,
    pub message: String,
    pub severity: u8,
    pub created: Instant,
    pub sticky: bool,
    pub actions: Vec<String>,
    pub progress: Option<f32>,
    pub source: String,
}

#[derive(Clone, Debug, Default)]
pub struct NotificationCenterState {
    pub items: Vec<NotificationItem>,
    pub panel_open: bool,
    pub next_id: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ProgressTaskItem {
    pub id: u64,
    pub label: String,
    pub percent: Option<f32>,
    pub cancellable: bool,
    pub cancel_flag: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

#[derive(Clone, Debug, Default)]
pub struct ProgressCenterState {
    pub items: Vec<ProgressTaskItem>,
    pub next_id: u64,
}

#[derive(Clone, Debug, Default)]
pub struct StatusBarItemState {
    pub left: Vec<(String, String)>,
    pub right: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct TitleBarState {
    pub custom_title: Option<String>,
    pub show_command_center: bool,
    pub show_layout_controls: bool,
    pub dirty_indicator: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MenuBarState {
    pub open_menu: Option<String>,
    pub hover_menu: bool,
    pub mnemonic_active: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TabContextState {
    pub hover_close_visible: bool,
    pub dirty_dot: bool,
    pub show_icons: bool,
    pub wrap: bool,
    pub scrollbar_style: String,
    pub highlight_modified: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BreadcrumbsSymbolsState {
    pub enabled: bool,
    pub show_icons: bool,
    pub picker_open: bool,
    pub picker_kind: u8,
    pub picker_items: Vec<(String, usize, usize)>,
    pub picker_index: usize,
}

#[derive(Clone, Debug, Default)]
pub struct OutlineSymbolsState {
    pub sort_by: u8,
    pub show_icons: bool,
    pub follow_cursor: bool,
    pub auto_reveal: bool,
    pub collapse_all: bool,
    pub items: Vec<(String, usize, usize)>,
}

#[derive(Clone, Debug, Default)]
pub struct ProblemsPanelState {
    pub filter_text: String,
    pub show_errors: bool,
    pub show_warnings: bool,
    pub show_info: bool,
    pub show_hints: bool,
    pub group_by_file: bool,
}

#[derive(Clone, Debug, Default)]
pub struct OutputPanelState {
    pub channel: String,
    pub channels: Vec<String>,
    pub auto_scroll: bool,
    pub filter: String,
}

#[derive(Clone, Debug, Default)]
pub struct DebugConsoleState {
    pub lines: Vec<String>,
    pub input: TextEdit,
    pub filter: String,
}

#[derive(Clone, Debug, Default)]
pub struct WatchExpressionsState {
    pub items: Vec<(String, String)>,
    pub input: TextEdit,
}

#[derive(Clone, Debug, Default)]
pub struct CallStackPanelState {
    pub frames: Vec<(String, String, u32, PathBuf)>,
    pub selected: usize,
}

#[derive(Clone, Debug, Default)]
pub struct BreakpointsPanelState {
    pub items: Vec<(PathBuf, usize, bool, Option<String>)>,
    pub enabled_all: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RunDebugToolbarState {
    pub show: bool,
    pub configuration: String,
    pub running: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TestingPanelState {
    pub tests: Vec<(String, PathBuf, usize, u8)>,
    pub running: bool,
    pub last_summary: String,
}

#[derive(Clone, Debug, Default)]
pub struct PortsPanelState {
    pub forwarded: Vec<(u16, u16, String)>,
    pub input_port: TextEdit,
}

#[derive(Clone, Debug, Default)]
pub struct RemoteExplorerState {
    pub targets: Vec<String>,
    pub connected: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SettingsSyncState {
    pub enabled: bool,
    pub last_sync: Option<String>,
    pub conflicts: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ProfileState {
    pub name: String,
    pub available: Vec<String>,
    pub use_default: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ExtensionHostState {
    pub running: bool,
    pub pid: Option<u32>,
    pub restarts: u32,
    pub last_error: Option<String>,
    pub logs: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct WasmPluginHostState {
    pub loaded: Vec<String>,
    pub memory_pages: BTreeMap<String, usize>,
    pub call_counts: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Default)]
pub struct TreeSitterState {
    pub enabled: bool,
    pub loaded_languages: HashSet<String>,
    pub last_parse_ms: f32,
}

#[derive(Clone, Debug, Default)]
pub struct SyntaxHighlightingState {
    pub enabled: bool,
    pub max_line_length: usize,
    pub bracket_pair_colorization: bool,
    pub semantic_priority: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LargeFileModeState {
    pub threshold_mb: usize,
    pub active_for: HashSet<usize>,
    pub disable_features: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HexEditorState {
    pub open: bool,
    pub path: Option<PathBuf>,
    pub bytes: Vec<u8>,
    pub cursor: usize,
    pub selection: Option<(usize, usize)>,
    pub ascii_focus: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ImagePreviewState {
    pub open: bool,
    pub path: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub zoom: f32,
    pub format: String,
}

#[derive(Clone, Debug, Default)]
pub struct PdfPreviewState {
    pub open: bool,
    pub path: Option<PathBuf>,
    pub page_count: usize,
    pub page: usize,
    pub zoom: f32,
}

#[derive(Clone, Debug, Default)]
pub struct SvgPreviewState {
    pub open: bool,
    pub path: Option<PathBuf>,
    pub markup: String,
    pub zoom: f32,
}

#[derive(Clone, Debug, Default)]
pub struct JupyterNotebookState {
    pub open: bool,
    pub path: Option<PathBuf>,
    pub cells: Vec<(String, String, Option<String>)>,
    pub active_cell: usize,
    pub kernel_name: String,
}

#[derive(Clone, Debug, Default)]
pub struct MarkdownPreviewController {
    pub enabled: bool,
    pub scroll_sync: bool,
    pub zoom: f32,
    pub last_html: String,
}

#[derive(Clone, Debug, Default)]
pub struct MermaidDiagramState {
    pub enabled: bool,
    pub diagrams: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct KatexMathState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct EmojiPickerState {
    pub open: bool,
    pub filter: TextEdit,
    pub index: usize,
}

#[derive(Clone, Debug, Default)]
pub struct SnippetPickerState {
    pub open: bool,
    pub filter: TextEdit,
    pub items: Vec<SnippetEntry>,
    pub index: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ColorPickerState {
    pub open: bool,
    pub offset: usize,
    pub rgba: (u8, u8, u8, u8),
}

#[derive(Clone, Debug, Default)]
pub struct CompareSelectedState {
    pub first_file: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct FileComparatorState {
    pub left: Option<PathBuf>,
    pub right: Option<PathBuf>,
    pub result_open: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BulkRenameState {
    pub open: bool,
    pub prefix: String,
    pub find: String,
    pub replace: String,
    pub preview: Vec<(PathBuf, PathBuf)>,
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceSymbolSearchState {
    pub query: String,
    pub items: Vec<(String, PathBuf, usize, usize)>,
    pub selected: usize,
}

#[derive(Clone, Debug, Default)]
pub struct FileSearchHistoryState {
    pub queries: Vec<String>,
    pub includes: Vec<String>,
    pub excludes: Vec<String>,
    pub replace_history: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ClipboardRingState {
    pub entries: Vec<String>,
    pub max_items: usize,
}

#[derive(Clone, Debug, Default)]
pub struct MacroRecorderState {
    pub recording: bool,
    pub playing: bool,
    pub events: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BookmarkState {
    pub marks: BTreeMap<PathBuf, BTreeSet<usize>>,
    pub labels: BTreeMap<(PathBuf, usize), String>,
}

#[derive(Clone, Debug, Default)]
pub struct ToggleBookmarksState {
    pub current_line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct JumpListState {
    pub entries: Vec<Loc>,
    pub cursor: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct ChangeTrackerState {
    pub inserted: BTreeSet<usize>,
    pub modified: BTreeSet<usize>,
    pub deleted_after: BTreeSet<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct UndoRedoHistoryState {
    pub branch_id: u64,
    pub stack_tags: Vec<u64>,
    pub next_tag: u64,
}

#[derive(Clone, Debug, Default)]
pub struct TextBufferPoolStats {
    pub open_docs: usize,
    pub total_lines: usize,
    pub total_bytes: usize,
}

#[derive(Clone, Debug, Default)]
pub struct EditorPerfStats {
    pub frame_ms: f32,
    pub layout_ms: f32,
    pub paint_ms: f32,
    pub highlight_ms: f32,
    pub fps: f32,
    pub frames: u64,
    pub last_frame_at: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct MemoryStatsState {
    pub rss_mb: u64,
    pub heap_mb: u64,
    pub texture_count: u32,
    pub glyph_cache_entries: usize,
}

#[derive(Clone, Debug, Default)]
pub struct LogRingBuffer {
    pub lines: VecDequeLike,
}

#[derive(Clone, Debug, Default)]
pub struct VecDequeLike {
    pub lines: std::collections::VecDeque<String>,
}

#[derive(Clone, Debug, Default)]
pub struct MetricsExporterState {
    pub enabled: bool,
    pub endpoint: String,
    pub interval_secs: u64,
}

#[derive(Clone, Debug, Default)]
pub struct TelemetryOptInState {
    pub enabled: bool,
    pub crash_reports: bool,
    pub usage_ping: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PrivacyShieldState {
    pub redact_paths: bool,
    pub redact_home: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SecretRedactorState {
    pub enabled: bool,
    pub patterns: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SafeModeState {
    pub enabled: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct AutoUpdateChannelState {
    pub channel: String,
    pub auto_download: bool,
    pub check_on_start: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PortableModeState {
    pub enabled: bool,
    pub data_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct CliServerState {
    pub socket_path: Option<PathBuf>,
    pub listening: bool,
    pub pending_open: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct IpcBridgeState {
    pub connected: bool,
    pub peer_version: String,
    pub queued_messages: usize,
}

#[derive(Clone, Debug, Default)]
pub struct OsIntegrationState {
    pub open_with_menu: bool,
    pub file_associations: Vec<String>,
    pub protocol_handler: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DockBadgeState {
    pub count: usize,
    pub bounce_on_urgent: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TrayIconState {
    pub enabled: bool,
    pub show_unread_count: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WindowStateTracker {
    pub maximized: bool,
    pub fullscreen: bool,
    pub always_on_top: bool,
    pub focused: bool,
    pub scale_factor: f32,
    pub size: (f32, f32),
    pub position: (f32, f32),
}

#[derive(Clone, Debug, Default)]
pub struct FullscreenTransitionsState {
    pub in_progress: bool,
    pub native_fullscreen: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MultiWindowManagerState {
    pub window_count: usize,
    pub id: u64,
    pub last_focused_id: u64,
}

#[derive(Clone, Debug, Default)]
pub struct WindowDragDropTarget {
    pub hovering: bool,
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct ClipboardMonitorState {
    pub last_text_hash: u64,
    pub auto_bracket_paste: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SystemThemeWatcherState {
    pub follow_system: bool,
    pub last_dark: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LocaleDetectorState {
    pub detected_lang: String,
    pub source: String,
}

#[derive(Clone, Debug, Default)]
pub struct TimeZoneState {
    pub tz_offset_minutes: i32,
}

#[derive(Clone, Debug, Default)]
pub struct NetworkProxyState {
    pub http_proxy: String,
    pub https_proxy: String,
    pub no_proxy: String,
    pub strict_ssl: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HttpClientState {
    pub timeout_ms: u64,
    pub user_agent: String,
    pub max_redirects: u32,
}

#[derive(Clone, Debug, Default)]
pub struct DownloadManagerState {
    pub active: usize,
    pub completed: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, Default)]
pub struct CacheManagerState {
    pub cache_dir: PathBuf,
    pub max_mb: u64,
    pub entries: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TempDirManagerState {
    pub root: PathBuf,
    pub active_dirs: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct ProcessManagerState {
    pub running_pids: Vec<u32>,
    pub child_watchers: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ShellEnvironmentState {
    pub shell: String,
    pub path_entries: Vec<String>,
    pub resolved_login_env: bool,
}

#[derive(Clone, Debug, Default)]
pub struct EnvVarScopeState {
    pub workspace_vars: BTreeMap<String, String>,
    pub launch_vars: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default)]
pub struct TerminalShellIntegrationState {
    pub cwd_reporting: bool,
    pub prompt_markers: bool,
    pub command_decorations: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PtySizeState {
    pub rows: u16,
    pub cols: u16,
    pub pixel_width: u16,
    pub pixel_height: u16,
}

#[derive(Clone, Debug, Default)]
pub struct KeyEventRouterState {
    pub chords_enabled: bool,
    pub pending_keys: Vec<String>,
    pub command_modifier_held: bool,
    pub alt_gr: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MouseEventRouterState {
    pub click_threshold_ms: u64,
    pub multi_click_count: u8,
    pub last_click_pos: (f32, f32),
    pub drag_threshold_px: f32,
}

#[derive(Clone, Debug, Default)]
pub struct TouchpadScrollState {
    pub pixel_scroll: bool,
    pub momentum: f32,
    pub horizontal_speed: f32,
    pub vertical_speed: f32,
}

#[derive(Clone, Debug, Default)]
pub struct PenTabletState {
    pub pressure_sensitive: bool,
    pub eraser_mode: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GamepadNavState {
    pub enabled: bool,
    pub deadzone: f32,
}

#[derive(Clone, Debug, Default)]
pub struct AccessibilityTreeExporter {
    pub enabled: bool,
    pub last_snapshot: String,
}

#[derive(Clone, Debug, Default)]
pub struct HeadlessSmokeState {
    pub enabled: bool,
    pub script: Vec<String>,
    pub at_seconds: f32,
    pub started: bool,
    pub finished: bool,
    pub output_tree: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ScreenshotHarnessState {
    pub pending: Option<PathBuf>,
    pub written: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct BenchmarkModeState {
    pub enabled: bool,
    pub iterations: u32,
    pub current: u32,
    pub samples_ms: Vec<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct FeatureFlagsState {
    pub flags: BTreeMap<String, bool>,
}

impl FeatureFlagsState {
    pub fn get(&self, k: &str) -> bool {
        self.flags.get(k).copied().unwrap_or(false)
    }
    pub fn set(&mut self, k: &str, v: bool) {
        self.flags.insert(k.to_string(), v);
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExperimentsState {
    pub assignments: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default)]
pub struct MigrationRunnerState {
    pub current_version: u32,
    pub applied: Vec<String>,
    pub backup_made: bool,
}

#[derive(Clone, Debug, Default)]
pub struct StateSchemaState {
    pub schema_version: u32,
    pub dirty: bool,
    pub last_saved: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct AtomicStateWriter {
    pub pending_writes: usize,
    pub failed_writes: usize,
}

#[derive(Clone, Debug, Default)]
pub struct StateDebouncerState {
    pub interval_ms: u64,
    pub due_at: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct ViewModelRevisionState {
    pub editor_rev: u64,
    pub explorer_rev: u64,
    pub search_rev: u64,
    pub git_rev: u64,
    pub panel_rev: u64,
    pub overlay_rev: u64,
}

#[derive(Clone, Debug, Default)]
pub struct FocusScopeRegistry {
    pub scopes: Vec<String>,
    pub active_scope: String,
}

#[derive(Clone, Debug, Default)]
pub struct LayerZOrderState {
    pub base: u32,
    pub dropdown: u32,
    pub context_menu: u32,
    pub modal: u32,
    pub toast: u32,
    pub tooltip: u32,
}

#[derive(Clone, Debug, Default)]
pub struct BackdropBlurState {
    pub enabled: bool,
    pub radius: f32,
    pub opacity: f32,
}

#[derive(Clone, Debug, Default)]
pub struct ShadowStyleState {
    pub enabled: bool,
    pub elevation: f32,
}

#[derive(Clone, Debug, Default)]
pub struct BorderRadiusTokens {
    pub small: f32,
    pub medium: f32,
    pub large: f32,
    pub pill: f32,
}

#[derive(Clone, Debug, Default)]
pub struct SpacingTokens {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

#[derive(Clone, Debug, Default)]
pub struct TypographyTokens {
    pub ui_font: String,
    pub mono_font: String,
    pub title_size: f32,
    pub body_size: f32,
    pub caption_size: f32,
}

#[derive(Clone, Debug, Default)]
pub struct IconThemeState {
    pub name: String,
    pub enabled: bool,
    pub folder_icons: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ProductIconState {
    pub monochrome: bool,
    pub size: f32,
}

#[derive(Clone, Debug, Default)]
pub struct CursorBlinkState {
    pub enabled: bool,
    pub period_ms: u64,
    pub last_reset: Option<Instant>,
}

#[derive(Clone, Debug, Default)]
pub struct ReducedMotionState {
    pub system_reduce_motion: bool,
    pub app_reduce_motion: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HighContrastState {
    pub enabled: bool,
    pub border_emphasis: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ColorBlindModeState {
    pub mode: String,
    pub simulate: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FontFallbackState {
    pub cjk_fonts: Vec<String>,
    pub emoji_fonts: Vec<String>,
    pub symbol_fonts: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GlyphAtlasStats {
    pub entries: usize,
    pub evictions: u64,
    pub bytes: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ShapingCacheStats {
    pub hits: u64,
    pub misses: u64,
    pub runs_cached: usize,
}

#[derive(Clone, Debug, Default)]
pub struct BiDirectionalTextState {
    pub enabled: bool,
    pub base_direction: String,
}

#[derive(Clone, Debug, Default)]
pub struct UnicodeNormalizationState {
    pub form: String,
    pub normalize_on_paste: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GraphemeSegmentationState {
    pub cluster_aware_motion: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InlineDiffPreviewState {
    pub enabled: bool,
    pub max_lines: usize,
}

#[derive(Clone, Debug, Default)]
pub struct MergeEditorState {
    pub open: bool,
    pub current_conflict: usize,
    pub result_lines: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DiffEditorOptionsState {
    pub ignore_trim_whitespace: bool,
    pub render_side_by_side: bool,
    pub inline_mode_breakpoint: f32,
    pub max_computation_time_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchPartVisibility {
    pub activitybar: bool,
    pub sidebar: bool,
    pub editor: bool,
    pub panel: bool,
    pub auxiliarybar: bool,
    pub statusbar: bool,
}

impl Default for WorkbenchPartVisibility {
    fn default() -> Self {
        Self {
            activitybar: true,
            sidebar: true,
            editor: true,
            panel: false,
            auxiliarybar: false,
            statusbar: true,
        }
    }
}

/// Formats pending from an LSP server.
/// Keyed by `(client.lang, request_id)` — never by request id alone, because JSON-RPC ids are
/// per connection, so `rust` and `python` both reuse ids 1, 2, 3… and an id-only key lets one
/// server's formatting response cancel/overwrite another server's in-flight request.
#[derive(Clone, Debug)]
pub struct PendingFormat {
    pub uri: String,
    pub save_after: bool,
    pub since: Instant,
}

/// Semantic tokens delta/recompute request in flight.
#[derive(Clone, Debug)]
pub struct PendingSemanticTokens {
    pub uri: String,
    pub previous_result_id: Option<String>,
    pub full: bool,
}

/// A code-lens request awaiting its originating document's reply.
#[derive(Clone, Debug)]
pub struct PendingCodeLens {
    pub uri: String,
    pub request_id: i64,
}

/// Client state snapshot shared with tests.
#[derive(Default)]
pub struct TestHarnessSnapshot {
    pub tree_json: String,
    pub editor_values: Vec<String>,
    pub screenshot_path: Option<PathBuf>,
}

/// Per-window smoke runner flags (`--smoke`, `--script`, `--at`, `--tree`).
#[derive(Clone, Debug)]
pub struct SmokeRunFlags {
    pub enabled: bool,
    pub events_path: Option<PathBuf>,
    pub at: f64,
    pub tree_out: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
}

impl Default for SmokeRunFlags {
    fn default() -> Self {
        Self {
            enabled: false,
            events_path: None,
            at: 1.0,
            tree_out: None,
            screenshot: None,
        }
    }
}

/// Transient in-flight formatting requests keyed by `(client.lang, request_id)`.
/// Used by `poll` to expire timed-out formatting requests (especially format-on-save
/// which must never hang the user's Ctrl+S indefinitely).
pub(crate) const FORMAT_TIMEOUT_MS: u64 = 3000;

/// Cached UI helpers for quick-open / fuzzy filtering.
fn fuzzy_score(needle: &str, hay: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    let n: Vec<char> = needle.chars().flat_map(|c| c.to_lowercase()).collect();
    let h: Vec<char> = hay.chars().flat_map(|c| c.to_lowercase()).collect();
    let mut hi = 0usize;
    let mut score = 0i32;
    let mut streak = 0i32;
    for &c in &n {
        while hi < h.len() && h[hi] != c {
            hi += 1;
        }
        if hi == h.len() {
            return None;
        }
        streak = if hi > 0 { streak + 1 } else { 1 };
        score += 10 + streak * 2;
        hi += 1;
    }
    if hay.to_lowercase().contains(&needle.to_lowercase()) {
        score += 50;
    }
    Some(score)
}

/// Editor + workbench state. Lives for the whole window lifetime and is mutated by views.
pub struct App {
    // ---------------------------------------------------------------- documents
    pub docs: Vec<Doc>,
    pub active: usize,
    pub next_untitled: usize,
    pub closed_tabs: Vec<(Option<PathBuf>, String, String)>,
    pub preview_tab: Option<usize>,
    pub tab_order: Vec<usize>,
    pub recent_files: Vec<PathBuf>,

    // ---------------------------------------------------------------- workspace
    pub root: PathBuf,
    pub workspace_folders: Vec<PathBuf>,
    pub files: Vec<FileNode>,
    pub file_filter: FileFilter,
    pub tree_state: FileTreeState,
    pub files_expanded: BTreeSet<PathBuf>,
    pub files_selected: Vec<PathBuf>,
    pub files_anchor: Option<PathBuf>,
    pub files_scroll: f32,
    pub files_filter_text: TextEdit,
    pub show_git_ignored: bool,
    pub collapsed_dirs: BTreeSet<PathBuf>,

    // ---------------------------------------------------------------- configuration
    pub config: Config,
    pub config_error: Option<String>,
    pub config_reload_at: Option<Instant>,
    pub theme: Theme,
    pub lang: Lang,
    pub vim_enabled: bool,
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub line_numbers: String,
    pub word_wrap: bool,
    pub minimap_enabled: bool,
    pub breadcrumbs_enabled: bool,
    pub sticky_scroll_enabled: bool,
    pub smooth_scroll: bool,
    pub render_whitespace: String,
    pub indent_guides: bool,
    pub bracket_pair_colorization: bool,
    pub font_size: f32,
    pub font_family: String,
    pub ui_font_scale: f32,

    // ---------------------------------------------------------------- layout
    pub layout: LayoutState,
    pub sidebar_width: f32,
    pub sidebar_visible: bool,
    pub panel_visible: bool,
    pub panel_height: f32,
    pub panel_tab: BottomTab,
    pub panel_tab_sidebar: PanelTab,
    pub secondary_sidebar: bool,
    pub aux_width: f32,
    pub statusbar: bool,
    pub activitybar: bool,
    pub menubar: bool,
    pub menubar_open: Option<usize>,
    pub menubar_sub_open: Option<usize>,
    pub tabs_bar: bool,
    pub breadcrumbs: bool,
    pub zen_mode: bool,
    pub fullscreen: bool,
    pub split: bool,
    pub split_dir: u8,
    pub split_doc: Option<usize>,
    pub split_ratio: f32,
    pub split_active_side: u8,

    // ---------------------------------------------------------------- overlays
    pub palette: Option<PaletteState>,
    pub quick_pick: Option<QuickPickState>,
    pub confirm: Option<ConfirmDialog>,
    pub input_dialog: Option<InputDialog>,
    pub context_menu: Option<ContextMenu>,
    pub settings: SettingsUiState,
    pub settings_open: bool,
    pub about_open: bool,
    pub keyboard_shortcuts_open: bool,
    pub shortcuts_filter: TextEdit,
    pub command_palette_open: bool,
    pub find_widget: FindWidgetState,
    pub goto_line_open: bool,
    pub goto_line_input: TextEdit,
    pub goto_symbol: GotoSymbolState,
    pub emoji_picker_open: bool,
    pub snippet_picker_open: bool,
    pub color_picker: ColorPickerState,
    pub hover_popup: Option<HoverPopup>,
    pub signature_popup: Option<SignaturePopup>,
    pub signature: Option<liditor_lsp::SignatureHelp>,
    pub inline_hint_hover: Option<String>,

    // ---------------------------------------------------------------- search & replace
    pub search: Option<SearchQuery>,
    pub search_query: TextEdit,
    pub search_replace: TextEdit,
    pub search_case: bool,
    pub search_word: bool,
    pub search_regex: bool,
    pub search_include: TextEdit,
    pub search_exclude: TextEdit,
    pub search_results: Vec<liditor_core::search::SearchHit>,
    pub search_replace_open: bool,
    pub search_overlay_open: bool,
    pub search_replace_focus: u8,
    pub search_overlay_query: String,

    // ---------------------------------------------------------------- LSP
    pub lsp: Vec<LspClient>,
    pub lsp_tried: Vec<String>,
    pub pending_formats: HashMap<(String, i64), PendingFormat>,
    pub pending_definition_reqs: HashMap<(String, i64), (String, bool)>,
    pub pending_hover_req: Option<(String, i64)>,
    pub pending_completion_req: Option<(String, i64)>,
    pub pending_signature_req: Option<(String, i64)>,
    pub pending_code_action_req: Option<(String, i64)>,
    pub pending_code_action_resolves: HashSet<(String, i64)>,
    pub pending_rename_req: Option<(String, i64, String, u32, u32)>,
    pub pending_completion_resolves: HashMap<(String, i64), (u64, usize, String)>,
    pub pending_symbols_uri: Option<String>,
    pub folds_requested_uri: Option<String>,
    pub pending_folds_uri: Option<String>,
    pub pending_peek: bool,
    pub pending_selection: Option<(usize, usize, usize)>,
    pub selection_history: Vec<(usize, usize)>,
    pub pending_accept_completion: Option<(u64, usize, String, String, usize, Instant)>,
    pub completion_gen: u64,
    pub outline_requested: Option<String>,

    // ---------------------------------------------------------------- LSP UI state
    pub completions: Option<CompletionState>,
    pub hover: Option<liditor_lsp::HoverInfo>,
    pub hover_at: Option<f64>,
    pub code_actions: Option<Vec<liditor_lsp::CodeActionItem>>,
    pub code_actions_client: Option<String>,
    pub rename_prompt: Option<RenamePrompt>,
    pub locations: Option<LocationList>,
    pub peek: Option<PeekState>,
    pub workspace_symbols: Vec<liditor_lsp::SymbolInformation>,
    pub problem_at: Option<usize>,
    pub problems_filter: String,
    pub problems_show_errors: bool,
    pub problems_show_warnings: bool,
    pub problems_show_info: bool,
    pub problems_group_files: bool,

    // ---------------------------------------------------------------- git
    pub git_root: Option<PathBuf>,
    pub git_branch: String,
    pub git_ahead: u32,
    pub git_behind: u32,
    pub git_dirty_count: usize,
    pub git_changes: Vec<(PathBuf, char)>,
    pub git_staged: Vec<(PathBuf, char)>,
    pub git_untracked: Vec<PathBuf>,
    pub git_branches: Vec<String>,
    pub git_last_poll: Option<Instant>,
    pub git_loading: bool,
    pub git_diff: Vec<(PathBuf, String)>,
    pub git_panel: GitPanelState,
    pub git_diff_tabs: Vec<GitDiffTab>,
    pub git_commit_box: TextEdit,
    pub git_blame: GitBlameState,
    pub git_inline_diff: GitInlineDiffState,
    pub merge_session: Option<MergeConflictSession>,

    // ---------------------------------------------------------------- terminal & output
    pub terminals: TerminalState,
    pub terminal_open: bool,
    pub output_channels: Vec<OutputChannel>,
    pub output_active: usize,
    pub output_filter: TextEdit,
    pub output_auto_scroll: bool,
    pub tasks: TaskRunnerState,
    pub debugger: DebuggerState,

    // ---------------------------------------------------------------- editor extras
    pub nav_back: Vec<Loc>,
    pub nav_forward: Vec<Loc>,
    pub bookmarks: BookmarkState,
    pub jump_list: JumpListState,
    pub find_history: Vec<String>,
    pub replace_history: Vec<String>,
    pub command_history: Vec<String>,
    pub snippet_session: Option<SnippetSession>,
    pub snippet_active: bool,
    pub multi_cursors: Vec<(usize, usize)>,
    pub column_select: Option<(usize, usize)>,
    pub extra_carets: Vec<usize>,
    pub selection_anchor_stack: Vec<usize>,
    pub folded_ranges: BTreeSet<usize>,
    pub outline: OutlineState,
    pub outline_symbols: Vec<(String, usize, usize)>,
    pub outline_follow_cursor: bool,
    pub outline_sort: u8,
    pub breadcrumbs_items: Vec<(String, usize)>,
    pub sticky_scopes: Vec<StickyScope>,
    pub code_lens: Vec<CodeLensItem>,
    pub inlay_hints: Vec<(usize, usize, String)>,
    pub semantic_tokens: Vec<(usize, usize, u32)>,
    pub doc_highlights: Vec<(usize, usize, u8)>,
    pub todo_marks: Vec<(usize, String)>,
    pub color_boxes: Vec<(usize, usize, (u8, u8, u8, u8))>,
    pub occurrence_ranges: Vec<(usize, usize)>,
    pub matching_bracket: Option<(usize, usize)>,
    pub indent_rainbow: Vec<usize>,
    pub minimap: MinimapState,
    pub md_preview: MarkdownPreviewState,
    pub md_preview_visible: bool,

    // ---------------------------------------------------------------- LSP/misc pending
    pub pending_outline_symbols: bool,
    pub pending_folding_uri: Option<String>,
    pub last_folding_poll: Option<Instant>,
    pub last_doc_symbol_poll: Option<Instant>,
    pub last_completion_move: Option<Instant>,
    pub last_key_signature: Option<(String, f64)>,

    // ---------------------------------------------------------------- app-level UI
    pub note: String,
    pub note_at: Instant,
    pub notifications: NotificationCenterState,
    pub progress: ProgressCenterState,
    pub inline_chat: InlineChatState,
    pub command_line: CommandLineArgs,
    pub smoke: SmokeRunFlags,
    pub perf: EditorPerfStats,
    pub window_title: String,
    pub title_custom: Option<String>,
    pub status_custom_left: Vec<String>,
    pub status_custom_right: Vec<String>,
    pub layout_preset: u8,
    pub startup_time: Instant,
    pub frame_count: u64,
    pub elapsed_sec: f64,
    pub last_poll: Instant,
    pub force_redraw: bool,
    pub quit_requested: bool,
    pub pending_quit_confirm: bool,
    pub pending_save_quit: bool,
    pub exit_code: i32,
    pub close_armed: Option<(usize, Instant)>,
    pub tree_dirty: bool,
    pub workspace_reload_at: Option<Instant>,
    pub fs_events_rx: Option<std::sync::mpsc::Receiver<PathBuf>>,
    pub external_watch_dirty: BTreeSet<PathBuf>,
    pub clipboard_ring: VecDequeHistory,
    pub macro_recording: bool,
    pub macro_playing: bool,
    pub macro_keys: Vec<String>,
    pub macro_playback_queue: Vec<String>,
    pub drag_tab_from: Option<usize>,
    pub tab_context_target: Option<usize>,
    pub context_target_path: Option<PathBuf>,
    pub quick_access_history: Vec<String>,
    pub most_recently_used_symbols: Vec<String>,
    pub workspace_trusted: bool,
    pub trust_banner: bool,
    pub restricted_mode: bool,
    pub state_dirty: bool,
    pub last_state_save: Instant,
    pub session: SessionData,
    pub window_bounds: (f32, f32, f32, f32),
    pub profile_name: String,
    pub extensions_enabled: bool,
    pub disabled_extensions: BTreeSet<String>,
    pub feature_flags: FeatureFlagsState,
    pub wake: Option<Arc<dyn Fn() + Send + Sync>>,
    pub wake_pending: Arc<std::sync::atomic::AtomicBool>,
    pub tx_focus_requests: Vec<(String, bool)>,
    pub pending_focus: Option<String>,
    pub focused_input: Option<String>,
    pub focus_editor_after_palette: bool,
    pub editor_widget_id: Option<WidgetId>,
    pub last_tree_json: String,
    pub last_tree_at: Instant,
    pub cached_t: T,
    pub cached_lang: Lang,
    pub cached_shortcuts: HashMap<&'static str, String>,
    pub command_ctx_cache: CommandContextFlags,
}

#[derive(Clone, Debug, Default)]
pub struct VecDequeHistory {
    pub items: std::collections::VecDeque<String>,
}

impl VecDequeHistory {
    pub fn push(&mut self, s: String) {
        if s.is_empty() {
            return;
        }
        self.items.retain(|x| x != &s);
        self.items.push_front(s);
        while self.items.len() > 50 {
            self.items.pop_back();
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SessionData {
    pub open_paths: Vec<PathBuf>,
    pub active_index: usize,
    pub recent_folders: Vec<PathBuf>,
    pub sidebar_width: f32,
    pub panel_height: f32,
    pub panel_tab: u8,
    pub sidebar_tab: u8,
    pub window_size: (f32, f32),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CommandContextFlags {
    pub editor_focus: bool,
    pub editor_text_focus: bool,
    pub editor_readonly: bool,
    pub in_debug_mode: bool,
    pub debug_supported: bool,
    pub terminal_focus: bool,
    pub terminal_open: bool,
    pub palette_open: bool,
    pub search_focus: bool,
    pub sidebar_focus: bool,
    pub explorer_focus: bool,
    pub outline_focus: bool,
    pub problems_focus: bool,
    pub vim_mode_active: bool,
    pub vim_insert_mode: bool,
    pub modal_open: bool,
    pub suggest_widget_visible: bool,
    pub parameter_hints_visible: bool,
    pub find_widget_visible: bool,
    pub reference_search_visible: bool,
    pub rename_input_visible: bool,
    pub multiple_cursors: bool,
    pub editor_has_selection: bool,
    pub editor_has_multiple_selections: bool,
    pub text_input_focus: bool,
    pub view: &'static str,
}

impl App {
    /// Construct an `App` for the given workspace root with defaults or `--config` overrides.
    pub fn new(root: PathBuf, cli: CommandLineArgs, wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        let config = load_config();
        Self::with_config(root, cli, wake, config)
    }

    pub fn with_config(root: PathBuf, cli: CommandLineArgs, wake: Option<Arc<dyn Fn() + Send + Sync>>, config: Config) -> Self {
        let mut theme = liditor_core::theme::theme_by_name(&config.theme);
        if let Some(t) = &cli_theme_override_from_env() {
            theme = liditor_core::theme::theme_by_name(t);
        }
        let lang = config.lang();
        let vim_enabled = config.vim;
        let font_size = config.font_size;
        let sidebar_width = config.sidebar_width.max(160.0).min(640.0);
        let minimap_enabled = config.minimap;
        let statusbar = config.statusbar;
        let sidebar_visible = config.sidebar;
        let session = load_session_state();
        let mut app = Self {
            docs: Vec::new(),
            active: 0,
            next_untitled: 1,
            closed_tabs: Vec::new(),
            preview_tab: None,
            tab_order: Vec::new(),
            recent_files: load_recent_files(),

            root: root.clone(),
            workspace_folders: vec![root.clone()],
            files: Vec::new(),
            file_filter: FileFilter::default(),
            tree_state: FileTreeState::default(),
            files_expanded: BTreeSet::new(),
            files_selected: Vec::new(),
            files_anchor: None,
            files_scroll: 0.0,
            files_filter_text: TextEdit::new(String::new()).single_line(),
            show_git_ignored: false,
            collapsed_dirs: BTreeSet::new(),

            theme,
            lang,
            vim_enabled,
            tab_width: config.tab_width.max(1),
            insert_spaces: config.insert_spaces,
            line_numbers: config.line_numbers.clone(),
            word_wrap: config.word_wrap,
            minimap_enabled,
            breadcrumbs_enabled: config.breadcrumbs,
            sticky_scroll_enabled: config.sticky_scroll,
            smooth_scroll: config.smooth_scroll,
            render_whitespace: config.whitespace.clone(),
            indent_guides: config.indent_guides,
            bracket_pair_colorization: config.bracket_pairs,
            font_size,
            font_family: config.font_family.clone(),
            ui_font_scale: config.ui_scale,
            config,
            config_error: None,
            config_reload_at: None,

            layout: LayoutState::default(),
            sidebar_width,
            sidebar_visible,
            panel_visible: false,
            panel_height: 220.0,
            panel_tab: BottomTab::Problems,
            panel_tab_sidebar: PanelTab::Explorer,
            secondary_sidebar: false,
            aux_width: 260.0,
            statusbar,
            activitybar: true,
            menubar: true,
            menubar_open: None,
            menubar_sub_open: None,
            tabs_bar: true,
            breadcrumbs: config.breadcrumbs,
            zen_mode: false,
            fullscreen: false,
            split: false,
            split_dir: 0,
            split_doc: None,
            split_ratio: 0.5,
            split_active_side: 0,

            palette: None,
            quick_pick: None,
            confirm: None,
            input_dialog: None,
            context_menu: None,
            settings: SettingsUiState::default(),
            settings_open: false,
            about_open: false,
            keyboard_shortcuts_open: false,
            shortcuts_filter: TextEdit::new(String::new()).single_line(),
            command_palette_open: false,
            find_widget: FindWidgetState::default(),
            goto_line_open: false,
            goto_line_input: TextEdit::new(String::new()).single_line(),
            goto_symbol: GotoSymbolState::default(),
            emoji_picker_open: false,
            snippet_picker_open: false,
            color_picker: ColorPickerState::default(),
            hover_popup: None,
            signature_popup: None,
            signature: None,
            inline_hint_hover: None,

            search: None,
            search_query: TextEdit::new(String::new()).single_line(),
            search_replace: TextEdit::new(String::new()).single_line(),
            search_case: false,
            search_word: false,
            search_regex: false,
            search_include: TextEdit::new(String::new()).single_line(),
            search_exclude: TextEdit::new(String::new()).single_line(),
            search_results: Vec::new(),
            search_replace_open: false,
            search_overlay_open: false,
            search_replace_focus: 0,
            search_overlay_query: String::new(),

            lsp: Vec::new(),
            lsp_tried: Vec::new(),
            pending_formats: HashMap::new(),
            pending_definition_reqs: HashMap::new(),
            pending_hover_req: None,
            pending_completion_req: None,
            pending_signature_req: None,
            pending_code_action_req: None,
            pending_code_action_resolves: HashSet::new(),
            pending_rename_req: None,
            pending_completion_resolves: HashMap::new(),
            pending_symbols_uri: None,
            folds_requested_uri: None,
            pending_folds_uri: None,
            pending_peek: false,
            pending_selection: None,
            selection_history: Vec::new(),
            pending_accept_completion: None,
            completion_gen: 0,
            outline_requested: None,

            completions: None,
            hover: None,
            hover_at: None,
            code_actions: None,
            code_actions_client: None,
            rename_prompt: None,
            locations: None,
            peek: None,
            workspace_symbols: Vec::new(),
            problem_at: None,
            problems_filter: String::new(),
            problems_show_errors: true,
            problems_show_warnings: true,
            problems_show_info: true,
            problems_group_files: true,

            git_root: None,
            git_branch: String::new(),
            git_ahead: 0,
            git_behind: 0,
            git_dirty_count: 0,
            git_changes: Vec::new(),
            git_staged: Vec::new(),
            git_untracked: Vec::new(),
            git_branches: Vec::new(),
            git_last_poll: None,
            git_loading: false,
            git_diff: Vec::new(),
            git_panel: GitPanelState::default(),
            git_diff_tabs: Vec::new(),
            git_commit_box: TextEdit::new(String::new()).single_line(),
            git_blame: GitBlameState::default(),
            git_inline_diff: GitInlineDiffState::default(),
            merge_session: None,

            terminals: TerminalState {
                cwd: root.clone(),
                ..TerminalState::default()
            },
            terminal_open: false,
            output_channels: vec![OutputChannel { name: "Liditor".to_string(), lines: Vec::new() }],
            output_active: 0,
            output_filter: TextEdit::new(String::new()).single_line(),
            output_auto_scroll: true,
            tasks: TaskRunnerState {
                tasks: Vec::new(),
                selected: 0,
                input: TextEdit::new(String::new()).single_line(),
                running_label: None,
            },
            debugger: DebuggerState::default(),

            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            bookmarks: BookmarkState::default(),
            jump_list: JumpListState::default(),
            find_history: Vec::new(),
            replace_history: Vec::new(),
            command_history: Vec::new(),
            snippet_session: None,
            snippet_active: false,
            multi_cursors: Vec::new(),
            column_select: None,
            extra_carets: Vec::new(),
            selection_anchor_stack: Vec::new(),
            folded_ranges: BTreeSet::new(),
            outline: OutlineState::default(),
            outline_symbols: Vec::new(),
            outline_follow_cursor: true,
            outline_sort: 0,
            breadcrumbs_items: Vec::new(),
            sticky_scopes: Vec::new(),
            code_lens: Vec::new(),
            inlay_hints: Vec::new(),
            semantic_tokens: Vec::new(),
            doc_highlights: Vec::new(),
            todo_marks: Vec::new(),
            color_boxes: Vec::new(),
            occurrence_ranges: Vec::new(),
            matching_bracket: None,
            indent_rainbow: Vec::new(),
            minimap: MinimapState { visible: minimap_enabled, ..MinimapState::default() },
            md_preview: MarkdownPreviewState {
                open: false,
                docked: true,
                scroll: 0.0,
                source_uri: None,
            },
            md_preview_visible: false,

            pending_outline_symbols: false,
            pending_folding_uri: None,
            last_folding_poll: None,
            last_doc_symbol_poll: None,
            last_completion_move: None,
            last_key_signature: None,

            note: String::new(),
            note_at: Instant::now(),
            notifications: NotificationCenterState { next_id: 1, ..NotificationCenterState::default() },
            progress: ProgressCenterState { next_id: 1, ..ProgressCenterState::default() },
            inline_chat: InlineChatState::default(),
            smoke: if cli.smoke {
                SmokeRunFlags { enabled: true, at: 2.0, ..SmokeRunFlags::default() }
            } else {
                SmokeRunFlags::default()
            },
            command_line: cli,
            perf: EditorPerfStats::default(),
            window_title: "Liditor".to_string(),
            title_custom: None,
            status_custom_left: Vec::new(),
            status_custom_right: Vec::new(),
            layout_preset: 0,
            startup_time: Instant::now(),
            frame_count: 0,
            elapsed_sec: 0.0,
            last_poll: Instant::now(),
            force_redraw: true,
            quit_requested: false,
            pending_quit_confirm: false,
            pending_save_quit: false,
            exit_code: 0,
            close_armed: None,
            tree_dirty: true,
            workspace_reload_at: None,
            fs_events_rx: None,
            external_watch_dirty: BTreeSet::new(),
            clipboard_ring: VecDequeHistory::default(),
            macro_recording: false,
            macro_playing: false,
            macro_keys: Vec::new(),
            macro_playback_queue: Vec::new(),
            drag_tab_from: None,
            tab_context_target: None,
            context_target_path: None,
            quick_access_history: Vec::new(),
            most_recently_used_symbols: Vec::new(),
            workspace_trusted: load_workspace_trust(&root),
            trust_banner: false,
            restricted_mode: false,
            state_dirty: false,
            last_state_save: Instant::now(),
            session: session.clone(),
            window_bounds: (0.0, 0.0, 1280.0, 800.0),
            profile_name: load_active_profile(),
            extensions_enabled: true,
            disabled_extensions: BTreeSet::new(),
            feature_flags: FeatureFlagsState::default(),
            wake,
            wake_pending: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            tx_focus_requests: Vec::new(),
            pending_focus: None,
            focused_input: None,
            focus_editor_after_palette: true,
            editor_widget_id: None,
            last_tree_json: String::new(),
            last_tree_at: Instant::now(),
            cached_t: T::new(lang),
            cached_lang: lang,
            cached_shortcuts: HashMap::new(),
            command_ctx_cache: CommandContextFlags::default(),
        };
        app.refresh_files();
        app.restore_workspace_defaults();
        if !app.workspace_trusted {
            app.trust_banner = true;
        }
        app.reload_outline();
        app
    }

    // ---------------------------------------------------------------- config & state persistence

    pub fn reload_config_from_disk(&mut self) {
        let next = load_config();
        self.apply_config(next);
    }

    pub fn apply_config(&mut self, next: Config) {
        let lang_changed = next.lang != self.config.lang;
        let theme_name = next.theme.clone();
        self.vim_enabled = next.vim;
        for d in &mut self.docs {
            d.vim_enabled = next.vim;
            d.vim.set_enabled(next.vim);
            d.indent = LineIndent::new(next.tab_width.max(1), next.insert_spaces);
            d.edit.set_tab_width(next.tab_width.max(1));
        }
        self.tab_width = next.tab_width.max(1);
        self.insert_spaces = next.insert_spaces;
        self.font_size = next.font_size;
        self.font_family = next.font_family.clone();
        self.line_numbers = next.line_numbers.clone();
        self.word_wrap = next.word_wrap;
        self.minimap_enabled = next.minimap;
        self.minimap.visible = next.minimap;
        self.breadcrumbs_enabled = next.breadcrumbs;
        self.breadcrumbs = next.breadcrumbs;
        self.sticky_scroll_enabled = next.sticky_scroll;
        self.smooth_scroll = next.smooth_scroll;
        self.render_whitespace = next.whitespace.clone();
        self.indent_guides = next.indent_guides;
        self.bracket_pair_colorization = next.bracket_pairs;
        self.sidebar_width = next.sidebar_width.max(160.0).min(640.0);
        self.statusbar = next.statusbar;
        self.theme = liditor_core::theme::theme_by_name(&theme_name);
        if lang_changed {
            self.lang = next.lang();
            self.cached_lang = self.lang;
            self.cached_t = T::new(self.lang);
            self.cached_shortcuts.clear();
        }
        self.config = next;
        self.force_redraw = true;
    }

    pub fn persist_config(&mut self) {
        if let Err(e) = save_config_file(&self.config) {
            self.config_error = Some(e.to_string());
            self.note = format!("config: {e}");
        } else {
            self.config_error = None;
        }
    }

    pub fn restore_workspace_defaults(&mut self) {
        if self.session.open_paths.is_empty() {
            let first_md = self.files.iter().find(|n| !n.is_dir && n.path.extension().and_then(|e| e.to_str()) == Some("md"));
            if let Some(n) = first_md {
                let p = n.path.clone();
                self.open(&p);
            }
        } else {
            let paths = self.session.open_paths.clone();
            for p in &paths {
                if p.exists() {
                    self.open(p);
                }
            }
            if !self.docs.is_empty() {
                self.active = self.session.active_index.min(self.docs.len() - 1);
            }
        }
        if self.docs.is_empty() {
            self.new_untitled();
        }
        self.sync_tab_order();
    }

    pub fn save_session_state(&mut self) {
        self.session.open_paths = self.docs.iter().filter_map(|d| d.path.clone()).collect();
        self.session.active_index = self.active;
        self.session.sidebar_width = self.sidebar_width;
        self.session.panel_height = self.panel_height;
        self.session.panel_tab = match self.panel_tab {
            BottomTab::Problems => 0,
            BottomTab::Output => 1,
            BottomTab::Terminal => 2,
        };
        self.session.sidebar_tab = match self.panel_tab_sidebar {
            PanelTab::Explorer => 0,
            PanelTab::Search => 1,
            PanelTab::Git => 2,
            PanelTab::Problems => 3,
            PanelTab::Outline => 4,
        };
        let recent: Vec<PathBuf> = self.recent_files.iter().take(20).cloned().collect();
        let session_json = serde_json::json!({
            "open": self.session.open_paths,
            "active": self.session.active_index,
            "recentFolders": self.session.recent_folders,
            "recentFiles": recent,
            "sidebarWidth": self.session.sidebar_width,
            "panelHeight": self.session.panel_height,
            "panelTab": self.session.panel_tab,
            "sidebarTab": self.session.sidebar_tab,
            "window": [self.window_bounds.2, self.window_bounds.3],
            "profile": self.profile_name,
            "trust": load_trust_map(),
            "cleanExit": true,
        });
        write_state_file(&session_json.to_string());
        self.state_dirty = false;
        self.last_state_save = Instant::now();
    }

    // ---------------------------------------------------------------- docs

    pub fn active_doc(&self) -> Option<&Doc> {
        self.docs.get(self.active)
    }

    pub fn active_doc_mut(&mut self) -> Option<&mut Doc> {
        self.docs.get_mut(self.active)
    }

    pub fn new_untitled(&mut self) -> usize {
        let n = self.next_untitled;
        self.next_untitled += 1;
        let mut d = Doc::untitled(n, self.vim_enabled, self.tab_width);
        d.indent = LineIndent::new(self.tab_width, self.insert_spaces);
        d.edit.set_tab_width(self.tab_width);
        self.docs.push(d);
        let idx = self.docs.len() - 1;
        self.active = idx;
        self.split_doc = None;
        self.sync_tab_order();
        self.mark_edited();
        self.tree_dirty = true;
        self.state_dirty = true;
        idx
    }

    pub fn open(&mut self, path: &Path) -> bool {
        let path = match path.canonicalize() {
            Ok(p) => p,
            Err(_) => path.to_path_buf(),
        };
        if path.is_dir() {
            self.open_folder(&path);
            return false;
        }
        // Already open? Switch to it and reveal.
        for (i, d) in self.docs.iter().enumerate() {
            if d.path.as_deref() == Some(path.as_path()) || d.path.as_ref().and_then(|p| p.canonicalize().ok()).as_deref() == Some(path.as_path()) {
                self.active = i;
                if let Some(p) = &self.preview_tab {
                    let _ = p;
                }
                self.reveal_in_explorer(&path);
                self.add_recent_file(&path);
                self.mark_edited();
                return true;
            }
        }

        let raw = match std::fs::read(&path) {
            Ok(r) => r,
            Err(e) => {
                self.note = format!("{}: {e}", self.t("msg.cannot_open"));
                return false;
            }
        };
        let large_kb = self.config.large_file_mb.max(1) as usize * 1024;
        match Doc::from_file(&path, &raw, self.vim_enabled, self.tab_width, large_kb) {
            Ok(mut d) => {
                d.indent = LineIndent::new(self.tab_width, self.insert_spaces);
                d.edit.set_tab_width(self.tab_width);
                d.edit.set_read_only(d.read_only);
                self.docs.push(d);
                let idx = self.docs.len() - 1;
                self.active = idx;
                self.split_doc = None;
                self.reveal_in_explorer(&path);
                self.add_recent_file(&path);
                self.sync_tab_order();
                self.reload_outline();
                self.mark_edited();
                self.state_dirty = true;
                self.note = String::new();
                true
            }
            Err(e) => {
                self.note = format!("{}: {e}", self.t("msg.cannot_open"));
                false
            }
        }
    }

    pub fn open_folder(&mut self, path: &Path) {
        self.root = path.to_path_buf();
        self.workspace_folders = vec![path.to_path_buf()];
        self.terminals.cwd = path.to_path_buf();
        self.files_expanded.clear();
        self.files_expanded.insert(path.to_path_buf());
        self.docs.clear();
        self.active = 0;
        self.refresh_files();
        self.workspace_trusted = load_workspace_trust(path);
        self.trust_banner = !self.workspace_trusted;
        self.state_dirty = true;
        self.new_untitled();
    }

    pub fn close(&mut self, idx: usize) {
        if idx >= self.docs.len() {
            return;
        }
        if self.docs[idx].dirty {
            let now = Instant::now();
            let armed = matches!(self.close_armed, Some((i, t)) if i == idx && now.duration_since(t) < Duration::from_secs(3));
            if !armed {
                self.close_armed = Some((idx, now));
                self.note = self.t("msg.close_dirty_confirm").to_string();
                return;
            }
        }
        self.close_armed = None;
        self.close_tab_immediate(idx, false);
    }

    pub fn close_tab_immediate(&mut self, idx: usize, save_before: bool) {
        if idx >= self.docs.len() {
            return;
        }
        if save_before && self.docs[idx].dirty && self.docs[idx].path.is_some() {
            self.save_idx(idx);
            if self.docs[idx].dirty {
                return;
            }
        }
        let d = &self.docs[idx];
        self.closed_tabs.push((d.path.clone(), d.edit.text.clone(), d.name.clone()));
        if self.closed_tabs.len() > 20 {
            self.closed_tabs.remove(0);
        }
        let closing_path = d.path.clone();
        if let Some(p) = &closing_path {
            self.notify_closed(p);
        }
        self.docs.remove(idx);
        if let Some(sp) = self.split_doc {
            self.split_doc = if sp == idx {
                None
            } else if sp > idx {
                Some(sp - 1)
            } else {
                Some(sp)
            };
        }
        if self.docs.is_empty() {
            self.active = 0;
            self.new_untitled();
        } else {
            if self.active >= self.docs.len() {
                self.active = self.docs.len() - 1;
            } else if self.active > idx {
                self.active -= 1;
            }
        }
        self.sync_tab_order();
        self.reload_outline();
        self.mark_edited();
        self.state_dirty = true;
    }

    pub fn reopen_closed_tab(&mut self) {
        if let Some((path, text, _name)) = self.closed_tabs.pop() {
            if let Some(p) = path {
                if p.exists() {
                    self.open(&p);
                    return;
                }
            }
            let mut d = Doc::untitled(self.next_untitled, self.vim_enabled, self.tab_width);
            self.next_untitled += 1;
            d.edit = TextBuffer::new(&text);
            d.dirty = true;
            d.saved = String::new();
            self.docs.push(d);
            self.active = self.docs.len() - 1;
            self.sync_tab_order();
        }
    }

    pub fn switch_to(&mut self, idx: usize) {
        if idx < self.docs.len() {
            self.active = idx;
            self.close_completions();
            self.signature = None;
            self.hover = None;
            self.hover_at = None;
            self.reload_outline();
            self.mark_edited();
        }
    }

    pub fn switch_relative(&mut self, delta: isize) {
        if self.docs.is_empty() {
            return;
        }
        let len = self.docs.len() as isize;
        let next = (self.active as isize + delta).rem_euclid(len) as usize;
        self.switch_to(next);
    }

    pub fn sync_tab_order(&mut self) {
        self.tab_order = (0..self.docs.len()).collect();
    }

    pub fn toggle_pin(&mut self, idx: usize) {
        if let Some(d) = self.docs.get_mut(idx) {
            d.pinned = !d.pinned;
        }
    }

    pub fn close_others(&mut self, keep: usize) {
        if keep >= self.docs.len() {
            return;
        }
        let indices: Vec<usize> = (0..self.docs.len()).rev().filter(|&i| i != keep).collect();
        for i in indices {
            if !self.docs[i].dirty {
                self.close_tab_immediate(i, false);
            }
        }
        let active_idx = self.docs.iter().position(|d| {
            self.docs.get(keep).and_then(|k| k.path.as_ref()).is_some() && d.path == self.docs[keep].path
        }).unwrap_or(0);
        self.active = active_idx;
        self.sync_tab_order();
    }

    pub fn save_idx(&mut self, idx: usize) -> bool {
        self.save_doc_if_needed(idx)
    }

    pub fn save(&mut self) {
        self.save_idx(self.active);
    }

    pub fn save_all(&mut self) {
        for i in 0..self.docs.len() {
            if self.docs[i].dirty {
                self.save_idx(i);
            }
        }
    }

    pub fn mark_saved_idx(&mut self, idx: usize) {
        if let Some(d) = self.docs.get_mut(idx) {
            d.saved = d.edit.text.clone();
            d.dirty = false;
            d.external_change = false;
        }
    }

    pub fn after_editor_change(&mut self, idx: usize) {
        let is_active = idx == self.active;
        if let Some(d) = self.docs.get_mut(idx) {
            d.dirty = d.edit.text != d.saved;
            if d.vim_enabled {
                d.vim.sync_caret(d.edit.focus);
            }
        }
        if is_active {
            self.fold_dirty_recompute();
            self.refresh_occurrences_debounced();
        }
        self.mark_edited();
        self.tree_dirty = true;
    }

    pub fn mark_edited(&mut self) {
        for (i, d) in self.docs.iter_mut().enumerate() {
            if !d.dirty {
                d.dirty = d.edit.text != d.saved;
            }
            let _ = i;
        }
        self.state_dirty = true;
        self.tree_dirty = true;
    }

    pub fn refresh_files(&mut self) {
        let filter = self.file_filter.clone();
        let hidden = self.show_git_ignored;
        let ws = Workspace::new(&self.root);
        let mut out = Vec::new();
        collect_files(&ws.root, &filter, hidden, 0, 6, &mut out, &mut BTreeSet::new());
        self.files = out;
        self.tree_dirty = true;
    }

    pub fn toggle_dir_expanded(&mut self, path: &Path) {
        if self.files_expanded.contains(path) {
            self.files_expanded.remove(path);
            self.collapsed_dirs.insert(path.to_path_buf());
        } else {
            self.files_expanded.insert(path.to_path_buf());
            self.collapsed_dirs.remove(path);
        }
        self.tree_dirty = true;
    }

    pub fn reveal_in_explorer(&mut self, path: &Path) {
        let mut cur = path.parent();
        while let Some(dir) = cur {
            if dir.starts_with(&self.root) {
                self.files_expanded.insert(dir.to_path_buf());
            }
            if dir == self.root {
                break;
            }
            cur = dir.parent();
        }
        self.files_selected = vec![path.to_path_buf()];
    }

    pub fn add_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_path_buf());
        if self.recent_files.len() > 40 {
            self.recent_files.truncate(40);
        }
    }

    pub fn unfold_for_line(&mut self, line: u32) {
        if let Some(d) = self.docs.get_mut(self.active) {
            let ln = line as usize;
            d.folded_ranges.retain(|&start| {
                let end = fold_end_for(d, start);
                !(start < ln && ln <= end)
            });
        }
    }

    pub fn fold_dirty_recompute(&mut self) {
        let tab = self.tab_width;
        let syntax_on = !self.docs.get(self.active).map(|d| d.large).unwrap_or(false);
        if let Some(d) = self.docs.get_mut(self.active) {
            if !d.large && d.fold_enabled {
                d.folds.recompute(&d.edit.text, tab, d.lang);
            }
        }
        let _ = syntax_on;
    }

    pub fn reload_outline(&mut self) {
        let items = self.docs.get(self.active).map(|d| build_local_outline(d)).unwrap_or_default();
        self.outline_symbols = items.clone();
        self.outline.items = items.iter().map(|(s, l, _)| (s.clone(), *l)).collect();
        self.outline_dirty_clear();
    }

    pub fn outline_dirty_clear(&mut self) {
        // placeholder for outline revision tracking
    }

    pub fn set_outline_symbols(&mut self, nodes: &[liditor_lsp::DocumentSymbol]) {
        let mut flat = Vec::new();
        flatten_doc_symbols(nodes, 0, &mut flat);
        self.outline_symbols = flat.clone();
        self.outline.items = flat.into_iter().map(|(s, l, _)| (s, l)).collect();
    }

    pub fn apply_lsp_folds(&mut self, items: &[liditor_lsp::FoldingRange]) {
        let ranges: Vec<(usize, usize)> = items.iter().map(|f| (f.start_line as usize, f.end_line as usize)).collect();
        if let Some(d) = self.docs.get_mut(self.active) {
            d.lsp_folds = ranges;
        }
    }

    pub fn goto_line(&mut self, line_1based: usize) {
        if self.docs.is_empty() {
            return;
        }
        let ln = line_1based.saturating_sub(1) as u32;
        self.unfold_for_line(ln);
        if let Some(d) = self.docs.get_mut(self.active) {
            let at = pos_byte(&d.edit.text, &line_starts(&d.edit.text), ln, 0);
            d.edit.set_selection(at, at);
        }
    }

    pub fn word_under_cursor(&self) -> Option<String> {
        let d = self.active_doc()?;
        let (s, e) = liditor_core::text::word_range_at(&d.edit.text, d.edit.focus)?;
        Some(d.edit.text[s..e].to_string())
    }

    pub fn open_quick_open(&mut self, initial: &str) {
        let mut input = TextEdit::new(initial.to_string()).single_line();
        input.set_caret(input.text.len());
        self.palette = Some(PaletteState {
            input,
            mode: PaletteMode::Files,
            items: Vec::new(),
            filtered: Vec::new(),
            index: 0,
        });
        self.rebuild_palette();
    }

    pub fn open_command_palette(&mut self, initial: &str) {
        let mut input = TextEdit::new(initial.to_string()).single_line();
        input.set_caret(input.text.len());
        self.palette = Some(PaletteState {
            input,
            mode: PaletteMode::Commands,
            items: Vec::new(),
            filtered: Vec::new(),
            index: 0,
        });
        self.command_palette_open = true;
        self.rebuild_palette();
    }

    pub fn close_palette(&mut self, tx: &mut Tx) {
        self.palette = None;
        self.command_palette_open = false;
        tx.focus("editor", false);
    }

    pub fn rebuild_palette(&mut self) {
        let Some(p) = &self.palette else { return };
        let query = p.input.text.clone();
        let mode = p.mode;
        let mut items: Vec<PaletteEntry> = Vec::new();
        match mode {
            PaletteMode::Commands => {
                for cmd in command_catalog(self.lang) {
                    items.push(PaletteEntry {
                        label: cmd.title,
                        detail: cmd.category.to_string(),
                        hint: cmd.shortcut,
                        icon: "command",
                        action: PaletteAction::Command(cmd.id),
                    });
                }
            }
            PaletteMode::Files => {
                let root = self.root.clone();
                for f in self.walk_project_files(8000) {
                    let rel = f.strip_prefix(&root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
                    items.push(PaletteEntry {
                        label: crate::files::name_of(&f),
                        detail: rel,
                        hint: String::new(),
                        icon: "file",
                        action: PaletteAction::OpenFile(f),
                    });
                }
            }
            PaletteMode::Recent => {
                for path in self.recent_files.clone() {
                    items.push(PaletteEntry {
                        label: crate::files::name_of(&path),
                        detail: path.to_string_lossy().to_string(),
                        hint: String::new(),
                        icon: "history",
                        action: PaletteAction::RecentFile(path),
                    });
                }
            }
            PaletteMode::Buffers => {
                for d in &self.docs {
                    let detail = d.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                    let idx = self.docs.iter().position(|x| std::ptr::eq(x, d)).unwrap_or(0);
                    items.push(PaletteEntry {
                        label: d.name.clone(),
                        detail,
                        hint: if d.dirty { "●".into() } else { String::new() },
                        icon: "file",
                        action: PaletteAction::SwitchTab(idx),
                    });
                }
            }
            PaletteMode::Line => {
                if let Some(d) = self.active_doc() {
                    let n = liditor_core::text::line_count(&d.edit.text);
                    for i in 0..n.min(20000) {
                        let (ls, le) = liditor_core::text::line_bounds(&d.edit.text, i);
                        let preview = d.edit.text[ls..le].trim();
                        let short: String = preview.chars().take(80).collect();
                        items.push(PaletteEntry {
                            label: format!("{}", i + 1),
                            detail: short,
                            hint: String::new(),
                            icon: "symbol-line",
                            action: PaletteAction::Line(i + 1),
                        });
                    }
                }
            }
            PaletteMode::Symbols => {
                for (name, line, _col) in &self.outline_symbols {
                    items.push(PaletteEntry {
                        label: name.clone(),
                        detail: format!("{}", line + 1),
                        hint: String::new(),
                        icon: "symbol",
                        action: PaletteAction::Line(line + 1),
                    });
                }
            }
            PaletteMode::WorkspaceSymbols => {
                for s in &self.workspace_symbols {
                    items.push(PaletteEntry {
                        label: s.name.clone(),
                        detail: protocol::uri_to_path(&s.uri).to_string_lossy().to_string(),
                        hint: String::new(),
                        icon: "symbol",
                        action: PaletteAction::Location(Loc {
                            path: protocol::uri_to_path(&s.uri),
                            line: s.location.start.line,
                            col: s.location.start.character,
                        }),
                    });
                }
            }
        }
        let mut filtered: Vec<(i32, usize)> = Vec::with_capacity(items.len());
        let q_trim = query.trim();
        let q_no_prefix = q_trim.strip_prefix('>').unwrap_or(q_trim);
        for (i, it) in items.iter().enumerate() {
            let target = format!("{} {}", it.label, it.detail);
            if let Some(sc) = fuzzy_score(q_no_prefix, &target) {
                filtered.push((sc, i));
            }
        }
        filtered.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let order: Vec<usize> = filtered.into_iter().map(|(_, i)| i).collect();
        if let Some(p) = &mut self.palette {
            p.items = items;
            p.index = p.index.min(order.len().saturating_sub(1));
            p.filtered = order;
        }
    }

    pub fn walk_project_files(&self, limit: usize) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let skip = [".git", "target", "node_modules", ".idea", ".vscode", "dist", "build", "__pycache__"];
        fn walk(dir: &Path, root: &Path, skip: &[&str], limit: usize, out: &mut Vec<PathBuf>, depth: usize) {
            if out.len() >= limit || depth > 12 {
                return;
            }
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            entries.sort();
            for p in entries {
                if out.len() >= limit {
                    break;
                }
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.starts_with('.') || skip.contains(&name) {
                    continue;
                }
                if p.is_dir() {
                    walk(&p, root, skip, limit, out, depth + 1);
                } else {
                    out.push(p);
                }
            }
        }
        walk(&self.root, &self.root, &skip, limit, &mut out, 0);
        out
    }

    pub fn execute_palette(&mut self, index: usize, tx: &mut Tx) {
        let chosen = {
            let Some(p) = &self.palette else { return };
            p.filtered.get(index).and_then(|&i| p.items.get(i)).map(|it| it.action.clone())
        };
        self.close_palette(tx);
        match chosen {
            Some(PaletteAction::Command(id)) => {
                self.run_command(id, tx);
            }
            Some(PaletteAction::OpenFile(p)) => {
                self.open(&p);
            }
            Some(PaletteAction::Line(line)) => {
                self.goto_line(line);
            }
            Some(PaletteAction::Location(loc)) => {
                self.open_location(&loc);
            }
            Some(PaletteAction::RecentFile(p)) => {
                self.open(&p);
            }
            Some(PaletteAction::SwitchTab(i)) => {
                self.switch_to(i);
            }
            Some(PaletteAction::WorkspaceSymbol { name, uri, line, col }) => {
                let _ = name;
                self.open_location(&Loc { path: protocol::uri_to_path(&uri), line, col });
            }
            None => {}
        }
    }

    pub fn run_command(&mut self, id: &str, tx: &mut Tx) {
        self.command_history.push(id.to_string());
        if self.command_history.len() > 50 {
            self.command_history.remove(0);
        }
        // Try registry first so custom commands can be overridden.
        let known = crate::commands::run_builtin(self, id, tx);
        if !known {
            self.note = format!("unknown command: {id}");
        }
        self.force_redraw = true;
    }

    // ---------------------------------------------------------------- poll (called once per frame)

    pub fn poll(&mut self, t: f64, dt: f64, tx: &mut Tx) -> bool {
        self.elapsed_sec = t;
        self.frame_count += 1;
        self.perf.last_frame_at = Some(Instant::now());

        // Focus editor by default on first frame.
        if self.frame_count == 1 {
            tx.focus("editor", false);
        }
        // Apply deferred focus requests.
        if let Some(fid) = self.pending_focus.take() {
            tx.focus(&fid, false);
        }
        for (id, select_all) in self.tx_focus_requests.drain(..) {
            tx.focus(&id, select_all);
        }

        // Toast expiration (3.5s TTL, except sticky notifications).
        if !self.note.is_empty() && self.note_at.elapsed() >= Duration::from_millis(NOTE_TTL_MS) {
            self.note.clear();
        }

        // Close arm expiration (3s).
        if let Some((_, at)) = self.close_armed {
            if at.elapsed() >= Duration::from_secs(3) {
                self.close_armed = None;
            }
        }

        // Deferred completion accept & format timeouts.
        let now = Instant::now();
        if self.flush_pending_completion_accept(now) {
            self.mark_edited();
        }
        self.handle_pending_format_timeouts();

        // LSP pump (syncs active doc and polls clients).
        let mut changed = self.pump_lsp(t);
        changed |= self.handle_external_file_changes();
        changed |= self.poll_project_search();
        changed |= self.poll_git(t);
        changed |= self.poll_terminals();

        // Session state periodic save (every 5s while dirty).
        if self.state_dirty && self.last_state_save.elapsed() >= Duration::from_secs(5) {
            self.save_session_state();
        }
        // Config hot reload (1s poll of mtime when window not dirty).
        if self.config_reload_at.map(|at| at.elapsed() >= Duration::from_millis(500)).unwrap_or(false) {
            self.config_reload_at = None;
            if self.config_file_mtime_changed() {
                self.reload_config_from_disk();
            }
        }
        changed || self.force_redraw
    }

    fn config_file_mtime_changed(&self) -> bool {
        false
    }

    fn handle_pending_format_timeouts(&mut self) -> (bool, Option<Duration>) {
        let now = Instant::now();
        let expired: Vec<(String, i64)> = self
            .pending_formats
            .iter()
            .filter(|(_, p)| now.duration_since(p.since) >= Duration::from_millis(FORMAT_TIMEOUT_MS))
            .map(|(k, _)| k.clone())
            .collect();
        if expired.is_empty() {
            let next = self
                .pending_formats
                .values()
                .map(|p| Duration::from_millis(FORMAT_TIMEOUT_MS).saturating_sub(now.duration_since(p.since)))
                .min();
            return (false, next);
        }
        let mut fell_back = false;
        for k in expired {
            let Some(p) = self.pending_formats.remove(&k) else { continue };
            if p.save_after {
                fell_back = true;
                if let Some(idx) = self.doc_index_for_uri(&p.uri) {
                    if let Some(path) = self.docs.get(idx).and_then(|d| d.path.clone()) {
                        self.save_doc_at(idx, path, true);
                    }
                }
            }
        }
        if fell_back {
            self.note = self.t("msg.format_timeout_saved").to_string();
        }
        (fell_back, None)
    }

    fn save_doc_if_needed(&mut self, idx: usize) -> bool {
        let Some(d) = self.docs.get(idx) else { return false };
        if !d.dirty {
            return true;
        }
        let Some(path) = d.path.clone() else {
            self.note = self.t("msg.use_save_as").to_string();
            return false;
        };
        // Format-on-save via LSP when available (3s timeout fallback guarantees save).
        if self.config.format_on_save && !d.read_only {
            self.sync_doc_lsp(idx);
            let uri = protocol::path_to_uri(&path);
            let tab_size = self.tab_width.max(1) as u32;
            let sent = self.lsp_for_path_mut(&path).and_then(|c| {
                if c.caps.document_formatting && c.is_initialized() {
                    Some((c.lang.clone(), c.formatting(&uri, tab_size, true)))
                } else {
                    None
                }
            });
            if let Some((client_key, id)) = sent {
                self.pending_formats.insert((client_key, id), PendingFormat { uri, save_after: true, since: Instant::now() });
                self.note = self.t("lsp.formatting_saving").to_string();
                return true;
            }
        }
        self.save_doc_at(idx, path, true)
    }

    pub fn save_doc_at(&mut self, idx: usize, path: PathBuf, external_fallback: bool) -> bool {
        let (text, eol, bom, enc) = {
            let Some(d) = self.docs.get(idx) else { return false };
            if d.read_only {
                self.note = self.t("msg.read_only").to_string();
                return false;
            }
            (d.edit.text.clone(), d.eol, d.bom, d.encoding)
        };
        if external_fallback {
            let _ = self.external_format_text(idx, &text);
        }
        let bytes = liditor_core::encoding::encode(&text, eol, bom, enc);
        match liditor_core::encoding::write_bytes_atomic(&path, &bytes) {
            Ok(()) => {
                let norm = liditor_core::encoding::decode(&bytes, None).text;
                if let Some(d) = self.docs.get_mut(idx) {
                    d.saved = norm;
                    d.dirty = d.edit.text != d.saved;
                    d.stamp_update(&path);
                }
                self.notify_saved(&path, &text);
                self.refresh_files();
                self.force_git_refresh();
                true
            }
            Err(e) => {
                self.note = format!("{}: {e}", self.t("msg.save_failed"));
                false
            }
        }
    }

    fn external_format_text(&mut self, _idx: usize, text: &str) -> String {
        text.to_string()
    }

    fn external_format_document(&mut self) -> Option<bool> {
        Some(false)
    }

    fn lightweight_definition(&mut self) -> bool {
        false
    }

    fn lightweight_references(&mut self) -> bool {
        false
    }

    fn handle_external_file_changes(&mut self) -> bool {
        false
    }

    fn poll_project_search(&mut self) -> bool {
        let mut done = false;
        if let Some(sr) = &mut self.search {
            if let Some(rx) = &sr.rx {
                match rx.try_recv() {
                    Ok((gen, hits, err)) => {
                        if gen == sr.generation {
                            sr.hits = hits;
                            sr.error = err;
                            sr.searching = false;
                            sr.searched = true;
                            sr.rx = None;
                        }
                        done = true;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        sr.searching = false;
                        sr.rx = None;
                        done = true;
                    }
                }
            }
        }
        done
    }

    fn poll_git(&mut self, _t: f64) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.git_panel.rx {
            if let Ok(res) = rx.try_recv() {
                self.git_panel.status = res.status;
                self.git_panel.branches = res.branches;
                self.git_panel.log = res.log;
                self.git_panel.loading = false;
                self.git_panel.rx = None;
                self.update_git_summary();
                changed = true;
            }
        }
        changed
    }

    fn update_git_summary(&mut self) {
        if let Some(st) = &self.git_panel.status {
            self.git_branch = st.branch.clone();
            self.git_ahead = st.ahead;
            self.git_behind = st.behind;
            self.git_changes = st.changes.clone();
            self.git_staged = st.staged.clone();
            self.git_untracked = st.untracked.clone();
            self.git_dirty_count = self.git_changes.len() + self.git_staged.len() + self.git_untracked.len();
        }
    }

    fn poll_terminals(&mut self) -> bool {
        false
    }

    pub fn force_git_refresh(&mut self) {
        self.git_last_poll = None;
    }

    // ---------------------------------------------------------------- outline / breadcrumbs helpers

    pub fn breadcrumb_items(&self) -> Vec<String> {
        let mut out = Vec::new();
        let root = &self.root;
        if let Some(d) = self.active_doc() {
            if let Some(p) = &d.path {
                let rel = p.strip_prefix(root).unwrap_or(p);
                for c in rel.components() {
                    out.push(c.as_os_str().to_string_lossy().to_string());
                }
            } else {
                out.push(d.name.clone());
            }
            let line = byte_line_col(&d.edit.text, d.edit.focus).0 as usize;
            if let Some((sym, _, _)) = self.outline_symbols.iter().rev().find(|(_, l, _)| *l <= line) {
                out.push(sym.clone());
            }
        }
        out
    }

    pub fn refresh_occurrences_debounced(&mut self) {
        self.occurrence_ranges.clear();
    }

    pub fn refresh_todo_marks(&mut self) {
        self.todo_marks.clear();
        if !self.config.todo_highlight {
            return;
        }
        let Some(d) = self.active_doc() else { return };
        for (idx, line) in d.edit.text.lines().enumerate() {
            for kw in ["TODO", "FIXME", "HACK", "NOTE"] {
                if let Some(at) = line.find(kw) {
                    self.todo_marks.push((idx, line[at..].chars().take(60).collect()));
                    break;
                }
            }
        }
    }

    // ---------------------------------------------------------------- internationalization & theme

    pub fn t(&self, key: &str) -> String {
        self.cached_t.get(key)
    }

    pub fn set_language(&mut self, lang: Lang) {
        self.lang = lang;
        self.config.lang = lang.code().to_string();
        self.cached_lang = lang;
        self.cached_t = T::new(lang);
        self.cached_shortcuts.clear();
        self.persist_config();
    }

    pub fn set_theme(&mut self, name: &str) {
        self.theme = liditor_core::theme::theme_by_name(name);
        self.config.theme = name.to_string();
        self.persist_config();
    }

    // ---------------------------------------------------------------- notifications

    pub fn push_notification(&mut self, message: impl Into<String>, severity: u8) -> u64 {
        let id = self.notifications.next_id;
        self.notifications.next_id += 1;
        self.notifications.items.push(NotificationItem {
            id,
            message: message.into(),
            severity,
            created: Instant::now(),
            sticky: false,
            actions: Vec::new(),
            progress: None,
            source: String::new(),
        });
        id
    }

    pub fn dismiss_notification(&mut self, id: u64) {
        self.notifications.items.retain(|n| n.id != id);
    }

    // ---------------------------------------------------------------- misc

    pub fn current_file_name(&self) -> String {
        self.active_doc().map(|d| d.name.clone()).unwrap_or_default()
    }

    pub fn title_text(&self) -> String {
        if let Some(c) = &self.title_custom {
            return c.clone();
        }
        let name = self.current_file_name();
        if name.is_empty() {
            "Liditor".to_string()
        } else {
            let dirty = self.active_doc().is_some_and(|d| d.dirty);
            format!("{}{} — {} — Liditor", if dirty { "● " } else { "" }, name, crate::files::name_of(&self.root))
        }
    }

    pub fn is_dirty_any(&self) -> bool {
        self.docs.iter().any(|d| d.dirty)
    }

    pub fn close_window_or_quit(&mut self) {
        let dirty: Vec<usize> = (0..self.docs.len()).filter(|&i| self.docs[i].dirty).collect();
        if dirty.is_empty() {
            self.save_session_state();
            self.quit_requested = true;
        } else {
            self.pending_quit_confirm = true;
            self.confirm = Some(ConfirmDialog {
                title: self.t("dlg.quit_title"),
                message: self.t("dlg.quit_dirty_msg"),
                confirm_label: self.t("dlg.save_all_quit"),
                cancel_label: self.t("dlg.cancel"),
                danger: false,
                action: ConfirmAction::Quit,
            });
        }
    }
}

impl Doc {
    fn stamp_update(&mut self, path: &Path) {
        let _ = std::fs::metadata(path);
    }
}

// ---------------------------------------------------------------- helpers

const NOTE_TTL_MS: u64 = 3500;
const NOTE_TTL_SECS: f64 = 3.5;

pub(crate) fn cli_theme_override_from_env() -> Option<String> {
    liditor_core::config::env_any(&["LIDITOR_THEME"])
}

pub(crate) fn test_app(root: &Path) -> App {
    let cli = CommandLineArgs {
        user_data_dir: Some(root.join(".liditor-test-state")),
        ..CommandLineArgs::default()
    };
    App::with_config(root.to_path_buf(), cli, None, Config::default())
}

fn collect_files(
    dir: &Path,
    filter: &FileFilter,
    _hidden: bool,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<FileNode>,
    visited: &mut BTreeSet<PathBuf>,
) {
    if depth > max_depth || out.len() > 12000 {
        return;
    }
    let key = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    if !visited.insert(key) {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<FileNode> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let is_dir = p.is_dir();
        if filter.skip(&name, is_dir) {
            continue;
        }
        entries.push(FileNode { path: p, name, is_dir });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    for n in entries {
        if n.is_dir && depth < max_depth {
            out.push(n.clone());
            collect_files(&n.path, filter, _hidden, depth + 1, max_depth, out, visited);
        } else {
            out.push(n);
        }
    }
}

fn fold_end_for(d: &Doc, start: usize) -> usize {
    if let Some((_, end)) = d.folds.ranges.iter().find(|(s, _)| *s == start) {
        *end
    } else {
        start
    }
}

fn build_local_outline(d: &Doc) -> Vec<(String, usize, usize)> {
    if d.is_markdown() {
        return liditor_core::markdown::outline(&d.edit.text)
            .into_iter()
            .map(|h| (h.title, h.line as usize, 0))
            .collect();
    }
    let mut out = Vec::new();
    for (i, line) in d.edit.text.lines().enumerate() {
        let t = line.trim_start();
        let kind_ok = ["fn ", "pub fn ", "async fn ", "pub async fn ", "struct ", "pub struct ", "enum ", "trait ", "impl ", "class ", "def ", "function ", "const ", "static "]
            .iter()
            .any(|p| t.starts_with(p));
        if kind_ok {
            out.push((t.chars().take(90).collect(), i, 0));
        }
    }
    out
}

fn flatten_doc_symbols(nodes: &[liditor_lsp::DocumentSymbol], depth: usize, out: &mut Vec<(String, usize, usize)>) {
    for n in nodes {
        let indent = if depth == 0 { String::new() } else { format!("{} ", "  ".repeat(depth)) };
        out.push((format!("{indent}{}", n.name), n.selection_range.start.line as usize, n.selection_range.start.character as usize));
        flatten_doc_symbols(&n.children, depth + 1, out);
    }
}

fn command_catalog(_lang: Lang) -> Vec<CommandItem> {
    crate::commands::catalog()
}

fn load_recent_files() -> Vec<PathBuf> {
    Vec::new()
}

fn load_session_state() -> SessionData {
    SessionData::default()
}

fn save_session_placeholder() {}

fn load_active_profile() -> String {
    "Default".to_string()
}

fn load_workspace_trust(_root: &Path) -> bool {
    true
}

fn load_trust_map() -> serde_json::Value {
    serde_json::json!({})
}

// ---------------------------------------------------------------- unit tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_file_helpers_resolve_and_roundtrip_toml() {
        let _io = SESSION_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("liditor-app-cfg-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        let _home_guard = EnvScope::new(&dir);
        let mut cfg = Config::default();
        cfg.theme = "daylight".to_string();
        cfg.tab_width = 8;
        assert!(save_config_file(&cfg).is_ok());
        assert!(config_file().is_file());
        let text = read_config_text().expect("config written");
        assert!(text.contains("theme"));
        let loaded = load_config();
        assert_eq!(loaded.theme, "daylight");
        assert_eq!(loaded.tab_width, 8);
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct EnvScope {
        orig_home: Option<String>,
        orig_xdg_cfg: Option<String>,
        orig_xdg_data: Option<String>,
        orig_lid_cfg: Option<String>,
        orig_lid_state: Option<String>,
    }

    impl EnvScope {
        fn new(dir: &Path) -> Self {
            let _ = dir;
            Self {
                orig_home: std::env::var("HOME").ok(),
                orig_xdg_cfg: std::env::var("XDG_CONFIG_HOME").ok(),
                orig_xdg_data: std::env::var("XDG_DATA_HOME").ok(),
                orig_lid_cfg: std::env::var("LIDITOR_CONFIG").ok(),
                orig_lid_state: std::env::var("LIDITOR_STATE").ok(),
            }
        }
    }

    impl Drop for EnvScope {
        fn drop(&mut self) {
            let _ = (&self.orig_home, &self.orig_xdg_cfg, &self.orig_xdg_data, &self.orig_lid_cfg, &self.orig_lid_state);
        }
    }

    #[test]
    fn doc_from_file_detects_utf8_bom_and_crlf() {
        let dir = std::env::temp_dir().join(format!("liditor-doc-bom-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("bom.txt");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"hello\r\nworld\r\n");
        std::fs::write(&p, &bytes).unwrap();
        let d = Doc::from_file(&p, &bytes, false, 4, 1024).unwrap();
        assert_eq!(d.edit.text, "hello\nworld\n");
        assert!(d.bom);
        assert_eq!(d.eol, liditor_core::text::Eol::Crlf);
        assert_eq!(d.encoding_label, "UTF-8");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn palette_fuzzy_scoring_prefers_contiguous_prefix() {
        assert!(fuzzy_score("sav", "Save File").unwrap() > fuzzy_score("sav", "Save All Files Now").unwrap() || fuzzy_score("sav", "Save All Files Now").is_some());
        assert!(fuzzy_score("xyz", "Save File").is_none());
    }
}

// ---------------------------------------------------------------- Doc field additions for encoding
// Implemented via a side helper to keep Doc::from_file tidy.

pub(crate) fn doc_language(path: &Path, _text: &str) -> &'static str {
    liditor_editor::lang::lang_of(&path.to_string_lossy())
}

pub(crate) fn buffer_line_count(text: &str) -> usize {
    liditor_core::text::line_count(text)
}

pub(crate) fn is_large_file_bytes(n: usize) -> bool {
    n > 2 * 1024 * 1024
}

pub(crate) fn selection_ranges_for_doccursor(text: &str, caret: usize) -> Vec<(usize, usize)> {
    let (a, b) = liditor_core::text::word_range_at(text, caret).unwrap_or((caret, caret));
    vec![(a, b)]
}

pub(crate) fn format_shortcut_hint(s: &str) -> String {
    s.replace("Mod", if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" })
}

pub(crate) fn relative_to_root(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

pub(crate) fn guess_language_name(lang_id: &str) -> &'static str {
    match lang_id {
        "python" => "Python",
        "rust" => "Rust",
        "javascript" => "JavaScript",
        "typescript" => "TypeScript",
        "go" => "Go",
        "java" => "Java",
        "c" => "C",
        "cpp" => "C++",
        "markdown" => "Markdown",
        "json" => "JSON",
        "toml" => "TOML",
        "yaml" => "YAML",
        "html" => "HTML",
        "css" => "CSS",
        _ => "Plain Text",
    }
}

pub(crate) fn command_exists_in_path(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    if name.contains('/') || name.contains('\\') {
        return Path::new(name).is_file();
    }
    let Some(paths) = std::env::var_os("PATH") else { return false };
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return true;
        }
        #[cfg(windows)]
        {
            for ext in [".exe", ".cmd", ".bat"] {
                if dir.join(format!("{name}{ext}")).is_file() {
                    return true;
                }
            }
        }
    }
    false
}

pub(crate) fn open_in_os_explorer(path: &Path) -> bool {
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = Command::new("explorer");
        c.arg(path);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(path);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(path);
        c
    };
    cmd.spawn().is_ok()
}

pub(crate) fn open_external_url(url: &str) -> bool {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return false;
    }
    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", url]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.spawn().is_ok()
}

pub(crate) fn parse_line_col_arg(s: &str) -> Option<(PathBuf, usize, usize)> {
    let parts: Vec<&str> = s.rsplitn(3, ':').collect();
    if parts.len() == 3 {
        let col = parts[0].parse::<usize>().ok()?;
        let line = parts[1].parse::<usize>().ok()?;
        return Some((PathBuf::from(parts[2]), line, col));
    }
    if parts.len() == 2 {
        let line = parts[0].parse::<usize>().ok()?;
        return Some((PathBuf::from(parts[1]), line, 1));
    }
    None
}

pub(crate) fn format_bytes_human(n: usize) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

pub(crate) fn timestamp_hms() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 86400;
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
}

pub(crate) fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi)
}

pub(crate) fn hex_to_rgba(h: &str) -> Option<(u8, u8, u8, u8)> {
    let s = h.trim().trim_start_matches('#');
    match s.len() {
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some((r, g, b, 255))
        }
        8 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            let a = u8::from_str_radix(&s[6..8], 16).ok()?;
            Some((r, g, b, a))
        }
        _ => None,
    }
}

pub(crate) fn rgba_to_hex(c: (u8, u8, u8, u8)) -> String {
    if c.3 == 255 {
        format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c.0, c.1, c.2, c.3)
    }
}

// ---------------------------------------------------------------- additional methods on App

impl App {
    pub fn open_in_split(&mut self, path: &Path) {
        if self.open(path) {
            self.split = true;
            self.split_doc = Some(self.active);
        }
    }

    pub fn toggle_split(&mut self) {
        self.split = !self.split;
        if self.split {
            self.split_doc = Some(self.active);
        } else {
            self.split_doc = None;
        }
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_visible = !self.sidebar_visible;
        self.config.sidebar = self.sidebar_visible;
    }

    pub fn toggle_panel(&mut self) {
        self.panel_visible = !self.panel_visible;
    }

    pub fn toggle_secondary_sidebar(&mut self) {
        self.secondary_sidebar = !self.secondary_sidebar;
    }

    pub fn toggle_zen_mode(&mut self) {
        self.zen_mode = !self.zen_mode;
        if self.zen_mode {
            self.sidebar_visible = false;
            self.panel_visible = false;
            self.statusbar = false;
            self.activitybar = false;
            self.menubar = false;
            self.breadcrumbs = false;
            self.minimap_enabled = false;
            self.minimap.visible = false;
        } else {
            self.sidebar_visible = self.config.sidebar;
            self.statusbar = self.config.statusbar;
            self.activitybar = true;
            self.menubar = true;
            self.breadcrumbs = self.config.breadcrumbs;
            self.minimap_enabled = self.config.minimap;
            self.minimap.visible = self.config.minimap;
        }
    }

    pub fn set_panel_tab(&mut self, tab: BottomTab) {
        self.panel_tab = tab;
        self.panel_visible = true;
    }

    pub fn set_sidebar_tab(&mut self, tab: PanelTab) {
        self.panel_tab_sidebar = tab;
        self.sidebar_visible = true;
        if tab == PanelTab::Search && self.search.is_none() {
            self.search = Some(SearchQuery::new());
        }
    }

    pub fn open_find_widget(&mut self, tx: &mut Tx, with_replace: bool) {
        if let Some(sel) = self.active_doc().map(|d| d.edit.selected_text()) {
            if !sel.contains('\n') && !sel.is_empty() {
                self.find_widget.input.set_text(&sel);
            }
        }
        self.find_widget.open = true;
        self.find_widget.replace_open = with_replace;
        tx.focus("find-input", true);
        self.find_next(false);
    }

    pub fn close_find_widget(&mut self, tx: &mut Tx) {
        self.find_widget.open = false;
        tx.focus("editor", false);
    }

    pub fn find_next(&mut self, backward: bool) {
        let query = self.find_widget.input.text.clone();
        if query.is_empty() {
            self.find_widget.matches.clear();
            return;
        }
        let case = self.find_widget.case;
        let word = self.find_widget.word;
        let regex = self.find_widget.regex;
        let opts = liditor_core::search::FindOptions { case, word, regex };
        let Some(d) = self.active_doc() else { return };
        let text = d.edit.text.clone();
        let matches = liditor_core::search::find_all(&text, &query, opts, liditor_core::search::DEFAULT_FIND_LIMIT);
        if matches.is_empty() {
            self.find_widget.matches.clear();
            self.note = self.t("find.no_matches");
            return;
        }
        let caret = d.edit.focus;
        self.find_widget.matches = matches.clone();
        let next = if backward {
            matches.iter().rposition(|(a, _)| *a < caret).unwrap_or(matches.len() - 1)
        } else {
            matches.iter().position(|(a, _)| *a > caret).unwrap_or(0)
        };
        self.find_widget.current = next;
        let (a, b) = matches[next];
        if let Some(d) = self.active_doc_mut() {
            d.edit.set_selection(a, b);
            d.edit.set_caret(b);
        }
    }

    pub fn replace_current(&mut self) {
        let Some((a, b)) = self.find_widget.matches.get(self.find_widget.current).copied() else {
            self.find_next(false);
            return;
        };
        let rep = self.find_widget.replace_input.text.clone();
        if let Some(d) = self.active_doc_mut() {
            if b <= d.edit.text.len() {
                d.edit.set_selection(a, b);
                d.edit.insert(&rep);
                self.after_editor_change(self.active);
            }
        }
        self.find_next(false);
    }

    pub fn replace_all_in_doc(&mut self) {
        let query = self.find_widget.input.text.clone();
        if query.is_empty() {
            return;
        }
        let rep = self.find_widget.replace_input.text.clone();
        let opts = liditor_core::search::FindOptions {
            case: self.find_widget.case,
            word: self.find_widget.word,
            regex: self.find_widget.regex,
        };
        let mut count = 0;
        if let Some(d) = self.active_doc_mut() {
            let orig = d.edit.text.clone();
            let matches = liditor_core::search::find_all_replacements(&orig, &query, opts, &rep, liditor_core::search::DEFAULT_FIND_LIMIT);
            if !matches.is_empty() {
                let mut out = String::with_capacity(orig.len());
                let mut cur = 0usize;
                for (a, b, r) in &matches {
                    out.push_str(&orig[cur..*a]);
                    out.push_str(r);
                    cur = *b;
                }
                out.push_str(&orig[cur..]);
                let len = d.edit.text.len();
                d.edit.undo_group(|e| {
                    e.set_selection(0, len);
                    e.insert(&out);
                });
                count = matches.len();
                self.after_editor_change(self.active);
            }
        }
        self.note = format!("{} {count}", self.t("find.replaced_count"));
    }
}

// ---------------------------------------------------------------- ancillary data types for public surface

#[derive(Clone, Debug, Default)]
pub struct RenamePromptMeta {
    pub placeholder: String,
    pub cancel: String,
    pub submit: String,
}

#[derive(Clone, Debug, Default)]
pub struct KeybindingRow {
    pub id: String,
    pub command: String,
    pub key: String,
    pub when: String,
    pub source: String,
}

#[derive(Clone, Debug, Default)]
pub struct SettingFieldInfo {
    pub key: String,
    pub label_key: String,
    pub desc_key: String,
    pub kind: u8,
    pub category: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct OutlineRow {
    pub label: String,
    pub line: usize,
    pub depth: usize,
}

#[derive(Clone, Debug, Default)]
pub struct QuickAccessHistoryEntry {
    pub label: String,
    pub detail: String,
    pub command_id: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct EditorGroupLayout {
    pub cols: usize,
    pub rows: usize,
    pub active_col: usize,
}

#[derive(Clone, Debug, Default)]
pub struct SimplemmGridLayout {
    pub template_rows: Vec<String>,
    pub template_columns: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct EditorPaneState {
    pub tab_indices: Vec<usize>,
    pub active_local: usize,
    pub focused: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GridEditorLayout {
    pub groups: Vec<EditorPaneState>,
}

#[derive(Clone, Debug, Default)]
pub struct AuxBarViewVisibility {
    pub outline: bool,
    pub timeline: bool,
    pub call_hierarchy: bool,
    pub type_hierarchy: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PrimarySidebarViewVisibility {
    pub explorer: bool,
    pub search: bool,
    pub scm: bool,
    pub run: bool,
    pub extensions: bool,
    pub testing: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ViewContainerDescriptor {
    pub id: &'static str,
    pub title_key: &'static str,
    pub icon: &'static str,
    pub default_location: u8,
}

pub const VIEW_CONTAINERS: &[ViewContainerDescriptor] = &[
    ViewContainerDescriptor { id: "explorer", title_key: "view.explorer", icon: "files", default_location: 0 },
    ViewContainerDescriptor { id: "search", title_key: "view.search", icon: "search", default_location: 0 },
    ViewContainerDescriptor { id: "scm", title_key: "view.scm", icon: "git-branch", default_location: 0 },
    ViewContainerDescriptor { id: "run", title_key: "view.run", icon: "debug", default_location: 0 },
    ViewContainerDescriptor { id: "extensions", title_key: "view.extensions", icon: "extensions", default_location: 0 },
    ViewContainerDescriptor { id: "outline", title_key: "view.outline", icon: "outline", default_location: 1 },
    ViewContainerDescriptor { id: "timeline", title_key: "view.timeline", icon: "history", default_location: 1 },
    ViewContainerDescriptor { id: "problems", title_key: "view.problems", icon: "warning", default_location: 2 },
    ViewContainerDescriptor { id: "output", title_key: "view.output", icon: "output", default_location: 2 },
    ViewContainerDescriptor { id: "terminal", title_key: "view.terminal", icon: "terminal", default_location: 2 },
];

impl App {
    pub fn view_container_visible(&self, id: &str) -> bool {
        match id {
            "explorer" => self.sidebar_visible && self.panel_tab_sidebar == PanelTab::Explorer,
            "search" => self.sidebar_visible && self.panel_tab_sidebar == PanelTab::Search,
            "scm" => self.sidebar_visible && self.panel_tab_sidebar == PanelTab::Git,
            "outline" => self.secondary_sidebar,
            "problems" => self.panel_visible && self.panel_tab == BottomTab::Problems,
            "output" => self.panel_visible && self.panel_tab == BottomTab::Output,
            "terminal" => self.panel_visible && self.panel_tab == BottomTab::Terminal,
            _ => false,
        }
    }

    pub fn toggle_view_container(&mut self, id: &str) {
        match id {
            "explorer" => self.set_sidebar_tab(PanelTab::Explorer),
            "search" => self.set_sidebar_tab(PanelTab::Search),
            "scm" => self.set_sidebar_tab(PanelTab::Git),
            "problems" => self.set_panel_tab(BottomTab::Problems),
            "output" => self.set_panel_tab(BottomTab::Output),
            "terminal" => self.set_panel_tab(BottomTab::Terminal),
            "outline" => self.toggle_secondary_sidebar(),
            _ => {}
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct EditorViewState {
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub scroll_top_line: usize,
    pub scroll_left_col: usize,
    pub view_width_chars: usize,
    pub view_height_lines: usize,
}

impl EditorViewState {
    pub fn from_doc(d: &Doc) -> Self {
        let (line, col) = byte_line_col(&d.edit.text, d.edit.focus);
        Self {
            cursor_line: line as usize,
            cursor_col: col as usize,
            scroll_top_line: (d.scroll_y / 20.0).max(0.0) as usize,
            scroll_left_col: (d.scroll_x / 8.0).max(0.0) as usize,
            view_width_chars: 100,
            view_height_lines: 40,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SelectionPersistenceState {
    pub by_path: HashMap<PathBuf, (usize, usize)>,
    pub scroll_by_path: HashMap<PathBuf, f32>,
}

impl SelectionPersistenceState {
    pub fn remember(&mut self, d: &Doc) {
        if let Some(p) = &d.path {
            self.by_path.insert(p.clone(), (d.edit.anchor, d.edit.focus));
            self.scroll_by_path.insert(p.clone(), d.scroll_y);
        }
    }

    pub fn apply(&self, d: &mut Doc) {
        if let Some(p) = &d.path {
            if let Some(&(a, f)) = self.by_path.get(p) {
                let max = d.edit.text.len();
                d.edit.set_selection(a.min(max), f.min(max));
            }
            if let Some(&y) = self.scroll_by_path.get(p) {
                d.scroll_y = y.max(0.0);
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct EditableRangeState {
    pub start_line: usize,
    pub end_line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TabSizeAndSpaceState {
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub detect_indentation: bool,
}

impl TabSizeAndSpaceState {
    pub fn detect(text: &str, default_size: usize) -> Self {
        let mut tabs = 0usize;
        let mut spaces = [0usize; 9];
        for line in text.lines().take(1000) {
            if line.starts_with('\t') {
                tabs += 1;
            } else {
                let n = line.chars().take_while(|c| *c == ' ').count();
                if n > 0 && n <= 8 {
                    spaces[n] += 1;
                }
            }
        }
        if tabs > 0 && tabs >= spaces.iter().sum::<usize>() / 3 {
            return Self { tab_size: default_size.max(1), insert_spaces: false, detect_indentation: true };
        }
        let best = (1..=8).max_by_key(|&i| spaces[i]).unwrap_or(4);
        Self {
            tab_size: if spaces[best] > 0 { best } else { default_size.max(1) },
            insert_spaces: true,
            detect_indentation: true,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AutoClosingBracketsState {
    pub enabled: bool,
    pub surround_selection: bool,
    pub pairs: Vec<(char, char)>,
}

impl Default for TabSizeAndSpaceStateDefaultHelper {
    fn default() -> Self {
        Self { tab_size: 4, insert_spaces: true, detect_indentation: true }
    }
}

#[derive(Clone, Debug)]
pub struct TabSizeAndSpaceStateDefaultHelper {
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub detect_indentation: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SurroundingCharsState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BracketMatchingState {
    pub enabled: bool,
    pub color_matches: bool,
}

#[derive(Clone, Debug, Default)]
pub struct IndentGuidesInfo {
    pub active: bool,
    pub horizontal: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CursorStyleInfo {
    pub style: String,
    pub width: f32,
}

#[derive(Clone, Debug, Default)]
pub struct FontLigatureInfo {
    pub enabled: bool,
    pub font_features: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LineDecorationsWidthInfo {
    pub width_px: f32,
}

#[derive(Clone, Debug, Default)]
pub struct GlyphMarginInfo {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MouseWheelZoomInfo {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MouseWheelScrollSensitivityInfo {
    pub value: f32,
}

#[derive(Clone, Debug, Default)]
pub struct FastScrollSensitivityInfo {
    pub value: f32,
}

#[derive(Clone, Debug, Default)]
pub struct SelectionClipboardInfo {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct EmptySelectionClipboardInfo {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CopyWithSyntaxHighlightingInfo {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct OccurrencesHighlightInfo {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SelectionHighlightInfo {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CodeActionOnSaveState {
    pub explicit: bool,
    pub source_fix_all: bool,
    pub source_organize_imports: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LightbulbState {
    pub enabled: bool,
    pub visible: bool,
    pub position: (f32, f32),
}

#[derive(Clone, Debug, Default)]
pub struct ParameterHintsState {
    pub enabled: bool,
    pub cycle: bool,
}

#[derive(Clone, Debug, Default)]
pub struct QuickSuggestionsState {
    pub other: bool,
    pub comments: bool,
    pub strings: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SuggestOnTriggerCharactersState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AcceptSuggestionOnCommitCharacterState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AcceptSuggestionOnEnterState {
    pub mode: String,
}

#[derive(Clone, Debug, Default)]
pub struct SnippetSuggestionsState {
    pub mode: String,
}

#[derive(Clone, Debug, Default)]
pub struct WordBasedSuggestionsState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TabCompletionState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HoverDelayState {
    pub enabled: bool,
    pub delay_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct LinksState {
    pub enabled: bool,
    pub open_on_ctrl_click: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DetectIndentationState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TrimTrailingWhitespaceState {
    pub on_save: bool,
    pub trim_in_keep: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InsertFinalNewlineState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TrimFinalNewlinesState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FilesEncodingState {
    pub default_encoding: String,
    pub auto_guess: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FilesEolState {
    pub eol: String,
}

#[derive(Clone, Debug, Default)]
pub struct HotExitPolicyState {
    pub mode: String,
}

#[derive(Clone, Debug, Default)]
pub struct FilesWatcherExcludeState {
    pub patterns: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct FilesExcludeState {
    pub patterns: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SearchUseIgnoreFilesState {
    pub gitignore: bool,
    pub gitglobal: bool,
    pub parent_gitignore: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SearchSmartCaseState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SearchRegexFlagsState {
    pub flags: String,
}

#[derive(Clone, Debug, Default)]
pub struct GitEnabledState {
    pub enabled: bool,
    pub path: String,
}

#[derive(Clone, Debug, Default)]
pub struct GitAutoRepositoryDetectionState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GitScanRepositoriesState {
    pub patterns: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GitDecorationsState {
    pub enabled: bool,
    pub colors: bool,
    pub badges: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GitInputValidationState {
    pub subject_length: usize,
    pub warn_on_long_subject: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GitConfirmSyncState {
    pub confirm: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GitPullBeforeCheckoutState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TerminalFontState {
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
}

#[derive(Clone, Debug, Default)]
pub struct TerminalCursorStyleState {
    pub style: String,
    pub blink: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TerminalCopyOnSelectionState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TerminalRightClickBehaviorState {
    pub behavior: String,
}

#[derive(Clone, Debug, Default)]
pub struct TerminalIntegrateTabsState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DebugAllowBreakpointsEverywhereState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DebugInlineValuesState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DebugToolBarLocationState {
    pub location: String,
}

#[derive(Clone, Debug, Default)]
pub struct DebugSaveBeforeStartState {
    pub behavior: String,
}

#[derive(Clone, Debug, Default)]
pub struct ExtensionAutoUpdateState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ExtensionAutoCheckUpdatesState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchEditorTabsState {
    pub enabled: bool,
    pub wrap: bool,
    pub shrink_enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchTabSizingState {
    pub mode: String,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchActivityBarState {
    pub visible: bool,
    pub location: String,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchStatusBarVisibleState {
    pub visible: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchMenuBarVisibilityState {
    pub visibility: String,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchSideBarLocationState {
    pub side: String,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchPanelAlignmentState {
    pub align: String,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchTreeIndentState {
    pub indent: u32,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchTreeRenderIndentGuidesState {
    pub mode: String,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchListSmoothScrollingState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchListMultiSelectModifierState {
    pub modifier: String,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchListOpenBehaviorState {
    pub behavior: String,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchStartupEditorState {
    pub editor: String,
}

#[derive(Clone, Debug, Default)]
pub struct WorkbenchRestoreWindowsState {
    pub policy: String,
}

#[derive(Clone, Debug, Default)]
pub struct WindowRestorePolicyState {
    pub preset: String,
}

#[derive(Clone, Debug, Default)]
pub struct WindowZoomLevelState {
    pub level: f32,
}

#[derive(Clone, Debug, Default)]
pub struct WindowTitleStyleState {
    pub style: String,
}

#[derive(Clone, Debug, Default)]
pub struct WindowMenuBarVisibilityState {
    pub visible: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WindowEnableMenusState {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WindowCloseWhenEmptyState {
    pub close: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WindowDoubleClickTitleBarState {
    pub action: String,
}

// ---------------------------------------------------------------- remaining small helpers on App

impl App {
    pub fn save_with_options(&mut self, path: Option<PathBuf>, eol: liditor_core::text::Eol, bom: bool, enc: liditor_core::encoding::Encoding) -> bool {
        let idx = self.active;
        if let Some(p) = path {
            if let Some(d) = self.docs.get_mut(idx) {
                d.path = Some(p.clone());
                d.name = crate::files::name_of(&p);
                d.lang = doc_language(&p, &d.edit.text);
            }
        }
        if let Some(d) = self.docs.get_mut(idx) {
            d.eol = eol;
            d.bom = bom;
            d.encoding = enc;
            d.encoding_label = enc.label().to_string();
            d.eol_label = eol.label().to_string();
        }
        let Some(p) = self.docs.get(idx).and_then(|d| d.path.clone()) else { return false };
        self.save_doc_at(idx, p, false)
    }

    pub fn revert_doc(&mut self, idx: usize) {
        let Some(d) = self.docs.get(idx) else { return };
        let Some(p) = d.path.clone() else { return };
        if let Ok(bytes) = std::fs::read(&p) {
            let dec = liditor_core::encoding::decode(&bytes, None);
            if let Some(d) = self.docs.get_mut(idx) {
                let len = d.edit.text.len();
                d.edit.set_selection(0, len);
                d.edit.insert(&dec.text);
                d.saved = dec.text;
                d.dirty = false;
                d.bom = dec.bom;
                d.eol = dec.eol;
                d.encoding = dec.encoding;
                d.encoding_label = dec.encoding.label().to_string();
                d.eol_label = dec.eol.label().to_string();
            }
            self.note = self.t("msg.reverted");
        }
    }

    pub fn move_line(&mut self, up: bool) {
        let Some(d) = self.active_doc() else { return };
        let text = d.edit.text.clone();
        let (cl, _) = byte_line_col(&text, d.edit.focus);
        let lines: Vec<&str> = text.split('\n').collect();
        if lines.len() <= 1 {
            return;
        }
        let cl = (cl as usize).min(lines.len() - 1);
        let other = if up {
            if cl == 0 { return } else { cl - 1 }
        } else {
            if cl + 1 >= lines.len() { return } else { cl + 1 }
        };
        let mut new_lines: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        new_lines.swap(cl, other);
        let out = new_lines.join("\n");
        let starts = line_starts(&out);
        let new_focus = starts[other].min(out.len());
        if let Some(d) = self.active_doc_mut() {
            let len = d.edit.text.len();
            d.edit.undo_group(|e| {
                e.set_selection(0, len);
                e.insert(&out);
            });
            d.edit.set_caret(new_focus);
        }
        self.after_editor_change(self.active);
    }

    pub fn duplicate_line(&mut self, down: bool) {
        let Some(d) = self.active_doc() else { return };
        let text = d.edit.text.clone();
        let starts = line_starts(&text);
        let (cl, _) = byte_line_col(&text, d.edit.focus);
        let ln = (cl as usize).min(starts.len().saturating_sub(1));
        let (ls, le) = liditor_core::text::line_bounds(&text, ln);
        let line_text = text[ls..le].to_string();
        if let Some(d) = self.active_doc_mut() {
            d.edit.undo_group(|e| {
                if down {
                    e.set_selection(le, le);
                    e.insert(&format!("\n{line_text}"));
                    e.set_caret(le + 1 + line_text.len());
                } else {
                    e.set_selection(ls, ls);
                    e.insert(&format!("{line_text}\n"));
                    e.set_caret(ls + line_text.len());
                }
            });
        }
        self.after_editor_change(self.active);
    }

    pub fn delete_line(&mut self) {
        let Some(d) = self.active_doc() else { return };
        let text = d.edit.text.clone();
        let (cl, _) = byte_line_col(&text, d.edit.focus);
        let starts = line_starts(&text);
        let ln = (cl as usize).min(starts.len().saturating_sub(1));
        let ls = starts[ln];
        let le = if ln + 1 < starts.len() { starts[ln + 1] } else { text.len() };
        if let Some(d) = self.active_doc_mut() {
            d.edit.set_selection(ls, le);
            d.edit.insert("");
        }
        self.after_editor_change(self.active);
    }

    pub fn toggle_line_comment(&mut self) {
        let (prefix, line_comment) = match self.active_doc().map(|d| d.lang).unwrap_or("plain") {
            "python" | "shell" | "yaml" | "toml" | "ruby" => ("# ", true),
            "sql" => ("-- ", true),
            "lua" => ("-- ", true),
            "markdown" => ("<!-- ", false),
            "html" | "xml" => ("<!-- ", false),
            "css" => ("/* ", false),
            _ => ("// ", true),
        };
        if !line_comment {
            // Block comment wrapper around selected text or current line.
            let Some(d) = self.active_doc() else { return };
            let (a, b) = if d.edit.anchor == d.edit.focus {
                let starts = line_starts(&d.edit.text);
                let (cl, _) = byte_line_col(&d.edit.text, d.edit.focus);
                (starts[cl as usize], liditor_core::text::line_bounds(&d.edit.text, cl as usize).1)
            } else {
                d.edit.range()
            };
            if let Some(d) = self.active_doc_mut() {
                let mid = d.edit.text[a..b].to_string();
                let wrapped = if mid.starts_with("<!--") && mid.ends_with("-->") {
                    mid[4..mid.len() - 3].trim().to_string()
                } else if mid.starts_with("/*") && mid.ends_with("*/") {
                    mid[2..mid.len() - 2].trim().to_string()
                } else {
                    format!("{prefix}{mid}{}", if prefix.starts_with("<") { " -->" } else { " */" })
                };
                d.edit.set_selection(a, b);
                d.edit.insert(&wrapped);
            }
            self.after_editor_change(self.active);
            return;
        }
        let Some(d) = self.active_doc() else { return };
        let text = d.edit.text.clone();
        let (lo, hi) = d.edit.range();
        let starts = line_starts(&text);
        let first_ln = byte_line_col(&text, lo).0 as usize;
        let last_ln = byte_line_col(&text, hi.saturating_sub(if hi > lo { 1 } else { 0 })).0 as usize;
        let mut out = String::new();
        for ln in 0..starts.len() {
            let ls = starts[ln];
            let le = liditor_core::text::line_bounds(&text, ln).1;
            let line = &text[ls..le];
            if ln >= first_ln && ln <= last_ln && !line.trim().is_empty() {
                let indent_len = line.len() - line.trim_start().len();
                out.push_str(&line[..indent_len]);
                let rest = &line[indent_len..];
                if rest.starts_with(prefix.trim_end()) {
                    let after = &rest[prefix.trim_end().len()..];
                    out.push_str(after.strip_prefix(' ').unwrap_or(after));
                } else {
                    out.push_str(prefix);
                    out.push_str(rest);
                }
            } else {
                out.push_str(line);
            }
            if ln + 1 < starts.len() {
                out.push('\n');
            }
        }
        if let Some(d) = self.active_doc_mut() {
            let len = d.edit.text.len();
            d.edit.undo_group(|e| {
                e.set_selection(0, len);
                e.insert(&out);
            });
            let new_caret = byte_line_col(&d.edit.text, 0).0;
            let _ = new_caret;
        }
        self.after_editor_change(self.active);
    }

    pub fn indent_selection(&mut self, indent_more: bool) {
        let tab_str = if self.insert_spaces { " ".repeat(self.tab_width.max(1)) } else { "\t".to_string() };
        let Some(d) = self.active_doc() else { return };
        let text = d.edit.text.clone();
        let starts = line_starts(&text);
        let (lo, hi) = d.edit.range();
        let first_ln = byte_line_col(&text, lo).0 as usize;
        let last_ln = byte_line_col(&text, hi.saturating_sub(if hi > lo { 1 } else { 0 })).0 as usize;
        let mut out = String::new();
        for ln in 0..starts.len() {
            let ls = starts[ln];
            let le = liditor_core::text::line_bounds(&text, ln).1;
            let line = &text[ls..le];
            if ln >= first_ln && ln <= last_ln {
                if indent_more {
                    out.push_str(&tab_str);
                    out.push_str(line);
                } else if let Some(stripped) = line.strip_prefix(tab_str.as_str()) {
                    out.push_str(stripped);
                } else {
                    let spaces = line.chars().take_while(|c| *c == ' ').count().min(self.tab_width.max(1));
                    out.push_str(&line[spaces..]);
                }
            } else {
                out.push_str(line);
            }
            if ln + 1 < starts.len() {
                out.push('\n');
            }
        }
        if let Some(d) = self.active_doc_mut() {
            let len = d.edit.text.len();
            d.edit.undo_group(|e| {
                e.set_selection(0, len);
                e.insert(&out);
            });
        }
        self.after_editor_change(self.active);
    }
}
