//! The command dispatcher shared by the keyboard, the menus and the command palette.

use liditor_core::config::AutoSaveMode;
use liditor_ui::commands::command;
use rune::Tx;

use crate::app::{App, EncodingPrompt};
use crate::files::{open_save_as, pick_file, pick_folder};
use crate::search_ops::{Palette, Search};
use crate::vim_ops::VimMode;

impl App {
    fn remember_command(&mut self, id: &str) {
        self.recent_commands.retain(|c| c != id);
        self.recent_commands.insert(0, id.to_string());
        self.recent_commands.truncate(12);
    }

    /// Execute a command by its stable id (see `liditor_ui::commands::COMMANDS`).
    pub(crate) fn run_command(&mut self, name: &str, tx: &mut Tx) {
        if command(name).is_some() {
            self.remember_command(name);
        }
        match name {
            "new file" => {
                self.new_doc();
            }
            "open file" => pick_file(self, tx),
            "open folder" => pick_folder(self, tx),
            "save" => self.save(),
            "save all" => self.save_all(),
            "save as" => open_save_as(self, tx),
            "reload from disk" => {
                let i = self.active;
                if self.docs.get(i).map(|d| d.dirty).unwrap_or(false) {
                    self.note = self.t("msg.unsaved_no_reload").to_string();
                } else {
                    self.reload_from_disk(i);
                }
            }
            "close tab" => {
                let i = self.active;
                self.close(i);
            }
            "reopen closed tab" => self.reopen_closed_tab(),
            "close all tabs" => {
                let mut i = self.docs.len();
                while i > 0 {
                    i -= 1;
                    if i == self.active && self.docs.len() > 1 {
                        continue;
                    }
                    if self.docs.get(i).is_some_and(|d| !d.dirty) && self.docs.len() > 1 {
                        self.close(i);
                    }
                    if self.docs.len() <= 1 {
                        break;
                    }
                }
            }
            "close other tabs" => self.close_clean_tabs(|_| true),
            "close saved tabs" => self.close_clean_tabs(|_| true),
            "close tabs to the right" => {
                let active = self.active;
                self.close_clean_tabs(|i| i > active);
            }
            "reopen with encoding" => {
                if self.docs.get(self.active).is_some_and(|d| d.path.is_some()) {
                    self.encoding_prompt = Some(EncodingPrompt { reopen: true });
                } else {
                    self.note = self.t("msg.no_server").to_string();
                }
            }
            "save with encoding" => {
                if self.docs.get(self.active).is_some_and(|d| d.path.is_some()) {
                    self.encoding_prompt = Some(EncodingPrompt { reopen: false });
                }
            }
            "open config file" => {
                let path = liditor_core::config::config_path();
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if !path.exists() {
                    let sample = "# Liditor configuration (saving this file reloads live settings)\n# theme = \"night\"       # night | day | mirage | gruvbox\n# style = \"modern\"      # modern | classic\n# lang = \"zh\"           # zh | en\n# markdown_mode = \"source\"  # source | preview | live | split\n# glass_effects = true\n# window_backdrop = true    # Windows 11 Desktop Acrylic behind the whole window (restart)\n# glass_blur = 28           # backdrop blur sigma in pt (4-56)\n# glass_tint = 0.50         # glass fill opacity: lower is clearer (0.22-0.92)\n# glass_highlight = 0.65    # specular sheen, rim light and inner depth (0-1.2)\n# glass_ambient = 1.0       # ambient background glow strength (0-1.5)\n# background = \"aurora\"     # aurora | sunset | ocean | solid | image\n# background_image = \"\"     # absolute path used when background = \"image\"\n# background_dim = 0.18     # dim the background toward the theme colour (0-0.8)\n# sidebar_opacity = 0.82    # sidebar/file-tree opacity: 1.0 solid, lower is frostier\n# snippets = true           # built-in snippets: type fn/def/for/if/main then Tab\n# git_blame = true          # inline blame in the status bar\n# git_gutter_marks = true   # changed-line marks in the gutter\n# git_program = \"git\"      # optional path to the git executable\n\n[lsp]\n# LSP auto-starts by default; set lsp_enabled = false above to turn LSP off\n# python = \"pyright-langserver --stdio\"\n# c = \"clangd --compile-commands-dir=build\"\n# rust = \"rust-analyzer\"\n# json = \"vscode-json-language-server --stdio\"\n# toml = \"taplo lsp stdio\"\n# lua = \"off\"\n";
                    let _ = std::fs::write(&path, sample);
                }
                let p = path.clone();
                self.open(&p);
                self.note = self.t("msg.config_opened").to_string();
            }
            "commit changes" => {
                self.git_prompt = true;
                self.pending_focus = Some("git-commit-input".to_string());
            }
            "compare with saved" => {
                let Some(d) = self.docs.get(self.active) else { return };
                let name = d.path.as_ref().map(|p| crate::files::name_of(p)).unwrap_or_else(|| d.name.clone());
                if d.saved == d.edit.text {
                    self.note = self.t("diff.no_change").to_string();
                    return;
                }
                let diff = rune_kit::diff::FileDiff::from_texts(name, &d.saved, &d.edit.text);
                self.diff_title = self.t("diff.title").to_string();
                self.diff.set_files(vec![diff]);
                self.diff_open = true;
            }
            "local history" => self.open_local_history(),
            "undo" => {
                let i = self.active;
                if let Some(d) = self.docs.get_mut(i) {
                    d.edit.undo();
                    d.dirty = d.edit.text != d.saved;
                    d.folds_dirty = true;
                }
                self.mark_edited();
            }
            "redo" => {
                let i = self.active;
                if let Some(d) = self.docs.get_mut(i) {
                    d.edit.redo();
                    d.dirty = d.edit.text != d.saved;
                    d.folds_dirty = true;
                }
                self.mark_edited();
            }
            "toggle comment" => self.toggle_comment(),
            "trim trailing whitespace" => self.trim_trailing_whitespace(),
            "duplicate line" => self.duplicate_current_line(),
            "delete line" => self.delete_current_line(),
            "select line" => self.select_current_line(),
            "expand selection" => self.expand_selection(true),
            "shrink selection" => self.expand_selection(false),
            "move line up" => {
                self.move_current_line(-1);
            }
            "move line down" => {
                self.move_current_line(1);
            }
            "select next occurrence" => self.select_next_occurrence(),
            "select all occurrences" => self.select_all_occurrences(),
            "add cursor above" => {
                self.add_caret_above();
            }
            "add cursor below" => {
                self.add_caret_below();
            }
            "undo last cursor" => self.undo_last_cursor(),
            "find in file" => self.open_find(false, tx),
            "replace in file" => self.open_find(true, tx),
            "search project" => {
                self.cancel_project_search();
                self.search = Some(Search::new());
                tx.focus("search-input", false);
            }
            "replace in files" => {
                self.cancel_project_search();
                self.search = Some(Search::with_replace(true));
                tx.focus("search-input", false);
            }
            "command palette" => {
                self.palette = Some(Palette::new(true));
                tx.focus("palette-input", false);
            }
            "go to line" => {
                let mut input = rune::TextEdit::new(String::new());
                input.set_single_line(true);
                self.goto = Some(input);
                tx.focus("goto-input", false);
            }
            "go to symbol" => {
                self.palette = Some(Palette::with_prefix("@"));
                tx.focus("palette-input", false);
            }
            "workspace symbol" => {
                self.palette = Some(Palette::with_prefix("#"));
                tx.focus("palette-input", false);
            }
            "go to matching bracket" => {
                if !self.jump_to_matching_bracket() {
                    self.note = self.t("msg.no_result").to_string();
                }
            }
            "go to definition" => self.request_definition(),
            "go to declaration" => self.request_declaration(),
            "go to type definition" => self.request_type_definition(),
            "go to implementation" => self.request_implementation(),
            "go to references" => self.request_references(),
            "peek definition" => self.request_peek_definition(),
            "hover info" => self.request_hover(),
            "completion" => self.request_completion(),
            "signature help" => self.request_signature_help(),
            "rename symbol" => self.request_rename(tx),
            "format document" => self.format_document(),
            "format selection" => self.format_selection(),
            "code actions" => self.request_code_actions(),
            "next diagnostic" => self.step_diagnostic(1, false),
            "previous diagnostic" => self.step_diagnostic(-1, false),
            "problems panel" => {
                self.problems_open = !self.problems_open;
                self.problem_at = None;
            }
            "outline panel" => {
                self.sidebar_tab = crate::views::sidebar::SidebarTab::Outline;
                self.sidebar_open = !self.sidebar_open;
            }
            "server info" => self.note = self.server_info(),
            "restart language server" => {
                for c in self.lsp.iter_mut() {
                    c.shutdown();
                }
                self.lsp.clear();
                self.lsp_tried.clear();
                self.outline_requested = None;
                self.folds_requested_uri = None;
                self.pending_folds_uri = None;
                self.pending_symbols_uri = None;
                self.note = self.t("msg.no_server").to_string();
                self.ensure_lsp();
            }
            "toggle theme" => {
                let next = self.active_theme().next();
                self.set_theme(next);
            }
            "toggle word wrap" => {
                self.wrap = !self.wrap;
                self.persist("wrap", if self.wrap { "true" } else { "false" });
            }
            "zoom in" => {
                self.zoom = (self.zoom + 0.1).clamp(0.7, 2.0);
                self.persist("zoom", &format!("{:.2}", self.zoom));
            }
            "zoom out" => {
                self.zoom = (self.zoom - 0.1).clamp(0.7, 2.0);
                self.persist("zoom", &format!("{:.2}", self.zoom));
            }
            "reset zoom" => {
                self.zoom = 1.0;
                self.persist("zoom", "1.00");
            }
            "cycle mono font" => {
                let next = (self.mono + 1) % liditor_core::config::MONO_NAMES.len();
                self.set_font_preset(next, tx);
                let name = liditor_core::config::MONO_NAMES[next];
                self.persist("font", name);
                self.note = format!("font: {name}");
            }
            "move tab left" => {
                if self.active > 0 {
                    self.move_tab(self.active, self.active - 1);
                }
            }
            "move tab right" => {
                if self.active + 1 < self.docs.len() {
                    self.move_tab(self.active, self.active + 1);
                }
            }
            "pin tab" => {
                if let Some(d) = self.docs.get_mut(self.active) {
                    d.pinned = !d.pinned;
                    let (pinned, name) = (d.pinned, d.name.clone());
                    self.note = format!("{}: {name}", self.t(if pinned { "msg.pinned" } else { "msg.unpinned" }));
                }
            }
            "edit keybindings" => {
                self.key_map_open = true;
                self.help_open = false;
                self.menu = None;
            }
            "filter files" => {
                self.sidebar_open = true;
                self.sidebar_tab = crate::views::sidebar::SidebarTab::Explorer;
                self.tree_filter_open = true;
                self.pending_focus = Some("tree-filter".to_string());
            }
            "cycle antialiasing" => self.cycle_aa(),
            "toggle vim mode" => {
                self.vim = !self.vim;
                self.vim_mode = if self.vim { VimMode::Normal } else { VimMode::Insert };
                self.persist("vim", if self.vim { "true" } else { "false" });
                self.vim_count = 0;
                self.vim_pending = None;
                self.vim_op = None;
                self.vim_block_insert = None;
                self.note = self.t(if self.vim { "msg.vim_on" } else { "msg.vim_off" }).to_string();
            }
            "toggle split" => self.toggle_split(),
            "split editor right" => self.open_split(crate::app::SplitAxis::Right),
            "split editor down" => self.open_split(crate::app::SplitAxis::Down),
            "close split" => self.close_split(),
            "toggle preview" => self.toggle_md_preview(),
            "markdown source" => self.set_md_mode(liditor_core::config::MarkdownMode::Source),
            "markdown preview" => self.set_md_mode(liditor_core::config::MarkdownMode::Preview),
            "markdown live edit" => self.set_md_mode(liditor_core::config::MarkdownMode::Live),
            "markdown split" => self.set_md_mode(liditor_core::config::MarkdownMode::Split),
            "toggle surface style" => {
                let next = match self.style {
                    liditor_core::config::StyleChoice::Modern => liditor_core::config::StyleChoice::Classic,
                    liditor_core::config::StyleChoice::Classic => liditor_core::config::StyleChoice::Modern,
                };
                self.set_surface_style(next);
            }
            "toggle sidebar" => self.sidebar_open = !self.sidebar_open,
            "toggle fold" => {
                if !self.toggle_fold_at_cursor() {
                    self.note = self.t("msg.nothing_to_fold").to_string();
                }
            }
            "fold" => {
                if !self.fold_at_cursor(true) {
                    self.note = self.t("msg.nothing_to_fold").to_string();
                }
            }
            "unfold" => {
                if !self.unfold_at_cursor() {
                    self.note = self.t("msg.nothing_to_fold").to_string();
                }
            }
            "fold all" => self.fold_all(),
            "unfold all" => self.unfold_all(),
            "toggle line endings" => {
                if let Some(d) = self.docs.get_mut(self.active) {
                    d.eol = d.eol.next();
                    d.dirty = true;
                    let label = d.eol.label();
                    let note = format!("{}: {label}", self.t("msg.eol"));
                    self.note = note;
                }
            }
            "toggle bom" => {
                let key;
                if let Some(d) = self.docs.get_mut(self.active) {
                    d.bom = !d.bom;
                    d.dirty = true;
                    key = if d.bom { "msg.bom_on" } else { "msg.bom_off" };
                } else {
                    key = "msg.bom_off";
                }
                self.note = self.t(key).to_string();
            }
            "toggle autosave" => {
                self.config.auto_save = match self.config.auto_save {
                    AutoSaveMode::Off => AutoSaveMode::AfterDelay,
                    AutoSaveMode::AfterDelay => AutoSaveMode::OnFocusChange,
                    AutoSaveMode::OnFocusChange => AutoSaveMode::Off,
                };
                self.persist("auto_save", self.config.auto_save.name());
                self.note = format!("{}: {}", self.t("settings.autosave"), self.config.auto_save.name());
            }
            "show settings" => {
                self.settings_open = !self.settings_open;
                self.menu = None;
                self.help_open = false;
            }
            "search settings" => {
                self.settings_open = true;
                self.menu = None;
                self.help_open = false;
                self.pending_focus = Some("settings-search".to_string());
            }
            "source control" => {
                self.sidebar_tab = crate::views::sidebar::SidebarTab::SourceControl;
                self.sidebar_open = true;
            }
            "keyboard shortcuts" => {
                self.help_open = true;
                self.settings_open = false;
            }
            "about" => self.note = format!("Liditor {} — {}", env!("CARGO_PKG_VERSION"), self.t("msg.about")),
            other => self.note = format!("{}: {other}", self.t("msg.unknown_command")),
        }
    }

    /// Deferred focus handling for commands that open a prompt from a view callback.
    pub(crate) fn request_focus(&mut self, key: &str) {
        self.pending_focus = Some(key.to_string());
    }
}
