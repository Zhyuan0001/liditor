# Liditor Code Walkthrough & Demo Defense Guide (English)

> [English](./CODE_WALKTHROUGH.en.md) · [简体中文](./CODE_WALKTHROUGH.md)

This guide is built for **live demos and code walkthroughs (project defenses)**. It helps you build a mental map of the repository, know exactly which file and line corresponds to each feature on screen, and explain the code along coherent storylines.
How it relates to other docs: `README` explains *how to install and use* Liditor, `docs/ARCHITECTURE.en.md` explains *architectural layering and platform trade-offs*, and **this guide explains *what to click on stage, how to narrate the demo, and how to answer code-level questions***.

All inline source comments in this branch are in Chinese (with English technical terms in backticks, kept compiler-clean as pure comments). Every `crates/.../foo.rs#L123` link in this guide jumps to the **exact line number** of the annotated function in this branch's source.

## 1. 30-second pitch and 5-minute overview

**30-second elevator pitch (ready to memorize):**
> Liditor is a native, lightweight code editor written in Rust, sitting between a notepad and a full IDE. It has no Electron, no WebView, no plugin marketplace, and no telemetry—a single portable binary whose `App::init` state initialization finishes in a median ~60 ms after `main()` (~86 ms wall from process spawn to `startup root=` on the measured VM; see README's reproducible benchmark table). The UI is drawn with the declarative Rune framework, all application state is centralized in one `App` struct, and an event-driven `poll` heartbeat orchestrates language servers (LSP), a background Git thread, autosave, and file watching. Its core design principles are **works out of the box and never lose data**: local fallbacks when no language server is installed, and full encoding, comment, and in-memory buffer preservation on save and cross-file edits.

**Three story threads to organize your memory (anchor any question to one of these):**
1. **Journey of a keystroke**: key event → priority dispatch in `keys::on_key` (overlay inputs first, then completion popup, then user keybindings and Vim) → mutates `Doc.edit` (Rune's `TextEdit` buffer) → `after_editor_change` updates the dirty flag → `views::view(&App)` redraws the screen next frame while `poll` syncs the latest text incrementally to LSP.
2. **Round trip of an async LSP request**: `ensure_lsp` spawns the server on demand (only tries once per language) → `sync_doc_lsp` ensures the server sees the latest text → `request_*` sends a JSON-RPC request and records `(client_key, request_id)` in `pending_*` → background reader thread frames incoming packets and wakes the main thread → `pump_lsp` → `handle_lsp_response` applies triple anti-cross-talk checks before updating UI. Server-initiated `workspace/applyEdit` requests are also handled and acknowledged here.
3. **Protection chain of a disk write**: text edits happen in the in-memory `TextEdit` (`undo_group` batches undo) → on save, format-on-save runs (with a 3-second timeout fallback) → encode back to original encoding/EOL/BOM (`lossy`-decoded files are never written) → `write_bytes_atomic` (temp file + `sync_all` + `rename`) → update `stamp`/`saved`/`dirty`, clean Hot Exit backups, save local history, and notify LSP `didSave`. Even on a crash, Hot Exit `.bak` files restore unsaved changes on next launch.

## 2. Architecture map: 5 crates and directory responsibilities

### Dependency layering diagram (arrows point to what each crate depends on; lower layers never depend on UI above)

```
                    ┌─────────────────────────────────┐
                    │  liditor-app (binary, host)     │  App state, poll, lsp_ops, git, views/*
                    └───────┬─────────┬─────────┬─────┘
                            │         │         │
              ┌─────────────▼──┐  ┌───▼───────┐ │  ┌──────────────────┐
              │ liditor-editor │  │liditor-lsp│ │  │ liditor-ui       │
              │ text ops/folds │  │LSP client │ │  │ theme/cmds/i18n  │
              └───────┬────────┘  └─────┬─────┘ │  └────────┬─────────┘
                      │                 │       │           │
                      └────────────┐    └───────┼───────────┘
                                   ▼            ▼
                        ┌─────────────────────────────────┐
                        │ liditor-core (pure logic crate) │
                        │ text / encoding / config / srch │
                        └─────────────────────────────────┘

       External: Rune (GUI framework and TextEdit widget) and rune-kit (highlighting, code editor widget, Markdown, diff)
```

### The 5 crates at a glance

| Crate | Core responsibility | Key entry files | Safety guarantee | Demo priority |
| --- | --- | --- | --- | --- |
| `liditor-core` | Pure logic building blocks, no GUI dependency: text offsets/minimal diff, encoding detection & atomic write, comment-preserving TOML config, search/fuzzy match, folding, glob traversal, deadlock-free child-process runner, CSV/TSV parsing  | [`lib.rs`](../crates/liditor-core/src/lib.rs#L1), [`encoding.rs`](../crates/liditor-core/src/encoding.rs#L1), [`config.rs`](../crates/liditor-core/src/config.rs#L1), [`process.rs`](../crates/liditor-core/src/process.rs#L1) | Safe Rust only | ★★★★★ (UTF-8/UTF-16, encoding & atomic writes are must-haves) |
| `liditor-editor` | Editor operations layer: line moves/multi-cursor/indent/comment ops on `TextEdit`, fold-to-display mapping, decoration spans | [`lib.rs`](../crates/liditor-editor/src/lib.rs#L1), [`ops.rs`](../crates/liditor-editor/src/ops.rs#L1), [`folding.rs`](../crates/liditor-editor/src/folding.rs#L1) | `#![forbid(unsafe_code)]` | ★★★ (explain how `TextEdit` is manipulated) |
| `liditor-lsp` | LSP client library: JSON-RPC `Content-Length` framing, dual background reader/writer threads with channels, `SyncTracker` handshake state, protocol types & `WorkspaceEdit` application, default server table | [`client.rs`](../crates/liditor-lsp/src/client.rs#L1), [`protocol.rs`](../crates/liditor-lsp/src/protocol.rs#L1), [`lang.rs`](../crates/liditor-lsp/src/lang.rs#L1) | `#![forbid(unsafe_code)]` | ★★★★★ (protocol framing and sync handshake shine here) |
| `liditor-ui` | Theme palettes & frosted-glass material parameters, `COMMANDS` definition table, English/Chinese string table and `tr`, reusable controls and vector icons | [`lib.rs`](../crates/liditor-ui/src/lib.rs#L1), [`theme.rs`](../crates/liditor-ui/src/theme.rs#L1), [`commands.rs`](../crates/liditor-ui/src/commands.rs#L1) | `#![forbid(unsafe_code)]` | ★★★ (intuitive demo of theme tokens and live bilingual switching) |
| `liditor-app` | Binary executable crate (no `lib.rs`, entry `src/main.rs`): global `App` state & `poll` loop, LSP application glue, Git worker, file/session/Vim/search/key handling and all `views/` | [`main.rs`](../crates/liditor-app/src/main.rs#L1), [`app.rs`](../crates/liditor-app/src/app.rs#L1), [`lsp_ops.rs`](../crates/liditor-app/src/lsp_ops.rs#L1) | Orchestration & application host | ★★★★★ (main stage for the defense) |

### `liditor-app/src` file lookup table (each link opens that file's top module guide comment)

Each `.rs` file starts with a top-level `//!` module guide block (in Chinese, explaining scope and reading order). Use this table to jump straight to the file that owns a feature:

| File | Direct link | What lives inside |
| --- | --- | --- |
| `main.rs` | [`main.rs`](../crates/liditor-app/src/main.rs#L1) | module declarations, `AppSpec` assembly and `main` entry |
| `app.rs` | [`app.rs`](../crates/liditor-app/src/app.rs#L1) | `Doc` / `App` structs, `init`/`setup`/`open`/`save`/`poll` lifecycle |
| `commands.rs` | [`commands.rs`](../crates/liditor-app/src/commands.rs#L1) | `run_command`: shared command dispatcher for menus, palette and shortcuts |
| `keys.rs` | [`keys.rs`](../crates/liditor-app/src/keys.rs#L1) | `on_key` and `editor_overlay_key`: key priority order and popup key capture |
| `lsp_ops.rs` | [`lsp_ops.rs`](../crates/liditor-app/src/lsp_ops.rs#L1) | LSP startup/sync, anti-cross-talk response routing, completion commit, WorkspaceEdit |
| `fallback.rs` | [`fallback.rs`](../crates/liditor-app/src/fallback.rs#L1) | local definition fallback without LSP and external CLI formatters |
| `editor_ops.rs` | [`editor_ops.rs`](../crates/liditor-app/src/editor_ops.rs#L1) | line/multi-cursor edit adapters, fold toggling, outline and breadcrumbs |
| `snippets.rs` | [`snippets.rs`](../crates/liditor-app/src/snippets.rs#L1) | offline snippet library and caret landing calculation |
| `search_ops.rs` | [`search_ops.rs`](../crates/liditor-app/src/search_ops.rs#L1) | `Palette` fuzzy picker, `Find`, background project search threads, safe cross-file replace |
| `vim_ops.rs` | [`vim_ops.rs`](../crates/liditor-app/src/vim_ops.rs#L1) | Vim state machine, text objects, block insert single undo, Ex commands |
| `git.rs` | [`git.rs`](../crates/liditor-app/src/git.rs#L1) | porcelain v2 parser, LCS partial-staging patches, unborn HEAD empty tree, commit graph lanes |
| `git_worker.rs` | [`git_worker.rs`](../crates/liditor-app/src/git_worker.rs#L1) | dedicated background Git thread and request/event channels |
| `files.rs` | [`files.rs`](../crates/liditor-app/src/files.rs#L1) | file classification (text/image/other) and binary sniffing, scanning, font discovery, safe file-tree rename and delete |
| `cli.rs` | [`cli.rs`](../crates/liditor-app/src/cli.rs#L1) | CLI `path[:line[:col]]` / `-` / `--version` parsing and workspace-root inference |
| `session_ops.rs` | [`session_ops.rs`](../crates/liditor-app/src/session_ops.rs#L1) | session restore, Hot Exit backups, local file history and disk reload |
| `menu.rs / diag.rs / brand.rs / icon_rgba.rs` | [`menu.rs / diag.rs / brand.rs / icon_rgba.rs`](../crates/liditor-app/src/menu.rs#L1) | menu declarations & dynamic labels / diagnostic logger / embedded logo |
| `views/` | [`views/`](../crates/liditor-app/src/views/mod.rs#L1) | all UI views: root assembly, editor, shell, sidebar and `overlays/` modals |
| `views/table.rs / image.rs / binary.rs` | [`table.rs`](../crates/liditor-app/src/views/table.rs#L1), [`image.rs`](../crates/liditor-app/src/views/image.rs#L1), [`binary.rs`](../crates/liditor-app/src/views/binary.rs#L1) | CSV/TSV table preview, image/SVG viewer, read-only binary info pane |
## 3. Core data structures cheat sheet (read this right before going on stage)

### Three easily confused concepts: `TextEdit` vs `TextEditItem` vs `Position` (professors love asking!)

| Concept | Defined in | Shape / meaning | One-line distinction |
| --- | --- | --- | --- |
| `rune::TextEdit` | Rune UI framework | In-memory text buffer: `.text` full string, `.focus` byte caret, `.selected()`, `insert` / `set_selection` / `undo_group` | **"The live document being edited"**—mutating it is typing |
| `TextEditItem` (see [`TextEditItem`](../crates/liditor-lsp/src/protocol.rs#L69)) | Custom DTO in `liditor-lsp` | A single replacement instruction: `{ range, new_text }` | **"A change slip from LSP"**—not a text buffer itself |
| `lsp_types::{Position, Range}` | Official `lsp-types` crate | `Position { line: u32, character: u32 }`: 0-based line + **0-based UTF-16 code unit column** | **"Coordinates in protocol units"**—convert via `pos_byte` / `byte_line_col` before slicing strings |

Also remember the index convention: `active`, `split` and `split_extra` in `App` are **indices into `self.docs: Vec<Doc>`**, not independent text buffers! That is why `remove_doc_indices` remaps them after closing tabs.

### Key structs overview

| Type | Source link | Key fields | One-line summary |
| --- | --- | --- | --- |
| `App` | [`App`](../crates/liditor-app/src/app.rs#L293) | `docs`, `active`/`split`, `config`, `lsp: Vec<LspClient>`, `pending_*` request tables, `git*`, `vim_*`, modal flags | Global single source of truth; every view reads it |
| `Doc` | [`Doc`](../crates/liditor-app/src/app.rs#L102) | `edit: TextEdit`, `path`, `name`, `lang`, `dirty`, `saved`, `stamp`, `eol`/`bom`/`encoding`, `read_only`/`conflict`, `folds`/`fold_state`, `preview`/`pinned` | One open tab: wraps Rune's text buffer + disk metadata + fold and tab state |
| `CompletionState` | [`CompletionState`](../crates/liditor-app/src/app.rs#L221) | `items`, `index`, `uri`, `popup_gen` | Completion popup state; `uri` + `popup_gen` prevent stale popup leaks |
| `PendingFormat` | [`PendingFormat`](../crates/liditor-app/src/app.rs#L236) | `uri`, `save_after`, `since` | Pending formatting request: tracks target URI, whether it must save afterward, and elapsed time |
| `Loc` | [`Loc`](../crates/liditor-app/src/app.rs#L57) | `path`, `line`, `col` | Target location tuple stored in `nav_back`/`nav_forward` stacks and location lists |
| `LspClient` | [`LspClient`](../crates/liditor-lsp/src/client.rs#L225) | child process handle, stdin writer thread & JSON-RPC reader thread, `SyncTracker`, mpsc channels and `wake` handle | A running language server process exchanging JSON-RPC over pipes |
| `SyncTracker` | [`SyncTracker`](../crates/liditor-lsp/src/client.rs#L104) | LSP `version` per doc, synced byte length / dirty flags, whether `didOpen` was sent | Decides exactly when to send `didOpen`, incremental `didChange`, or `didClose`—never before handshake |
| `WorkspaceEdit` / `GitFile` | [`apply_workspace_edit_inner`](../crates/liditor-app/src/lsp_ops.rs#L1110) | WorkspaceEdit holds ordered `Text`/`Create`/`Rename`/`Delete` changes; `GitFile` holds `index` and `work` status columns | One applies safe cross-file edits; the other separates staged vs unstaged Git columns |
| `GitWorker` & messages | [`GitWorker`](../crates/liditor-app/src/git_worker.rs#L58) | `tx: Sender<GitRequest>`, `rx: Receiver<GitEvent>`; enums at [`GitRequest`](../crates/liditor-app/src/git_worker.rs#L20) / [`GitEvent`](../crates/liditor-app/src/git_worker.rs#L41) | Job drop-box and result inbox connecting the UI thread to the Git worker |
| `VimMode` / `BlockInsert` | [`VimMode`](../crates/liditor-app/src/vim_ops.rs#L29) / [`BlockInsert`](../crates/liditor-app/src/vim_ops.rs#L40) | Four modal states; block insert records start/end lines, column, and first-line insertion offset `ins_at` | Core of modal editing: mode state plus data for spreading typed text on Esc |
| `Palette` / `Surface` | [`Palette`](../crates/liditor-ui/src/theme.rs#L27) / [`Surface`](../crates/liditor-ui/src/theme.rs#L65) | Frame colors, status colors, 9 syntax colors; corner radii and glass blur `glass`/`blur` | `Palette` controls *colors*; `Surface` controls *material* (radius / frosted glass) |
| `CommandDef` | [`CommandDef`](../crates/liditor-ui/src/commands.rs#L14) | `id`, `keys`, `group` | Metadata card of a command; `id` is both the dispatch key and the i18n key |
## 4. How the source comments are organized

This release adds **about 1,000 lines of Chinese comments across 53 `.rs` files** without changing existing code semantics (behavior fixes and edge-case hardening ship with their own regression tests), and every production source file opens with a Chinese `//!` module/entry guide. Comments come in three levels:

1. **`//!` module guides** (top of each file): what the module does, where it sits in the architecture, recommended reading order, and defense talking points.
2. **`///` doc comments** on key structs, enums and nearly all production functions (`app.rs`, `lsp_ops.rs`, etc. have near-100% coverage on production functions), explaining *what* and *why* in plain language with English technical terms preserved.
3. **Inline `//` notes** above the trickiest algorithmic or safety branches (reverse-order edits, `undo_group` batching, pre-`fs::rename` path mapping, `lossy` write rejection, LCS table fill, etc.).

**Tips for navigating quickly:**
- Search the repo for `中文模块导读` ("Chinese module guide") to hop through every documented module overview.
- Generate local Rust API docs: `cargo doc --no-deps -p liditor-core -p liditor-lsp -p liditor-editor -p liditor-ui` and open `target/doc/` (verified `Doc-tests` all run **0 tests**, since no doc comment triggers code blocks).
- Or click any source link in Section 5 below to jump straight to a commented line on GitHub.

## 5. Six end-to-end call chains (with exact source line links)

Don't jump around randomly when presenting code. These six flows cover Liditor's most important engineering ideas—walk through them step by step.

### 5.1 Startup to first frame and session restore
| Step | What happens (data flow / state change) | Source location (click for line) |
| --- | --- | --- |
| 1 | Entry point: declares all `mod`s, assembles Rune `AppSpec` (title, size, callback handles) and starts the event loop via `rune::run` | [`main`](../crates/liditor-app/src/main.rs#L48) |
| 2 | Build initial `App`: root from `LIDITOR_ROOT` or `cwd`, scan file tree, load `Config` and theme, fill defaults, then call `restore_session` | [`init`](../crates/liditor-app/src/app.rs#L1281) → [`restore_session`](../crates/liditor-app/src/session_ops.rs#L106) |
| 3 | Session restore: read `session.json`; if saved root matches, restore theme/font/language/buffers; if `.bak` Hot Exit backups exist (unsaved edits), overwrite buffer text with backup content and restore carets | [`restore_session`](../crates/liditor-app/src/session_ops.rs#L106), [`save_session`](../crates/liditor-app/src/session_ops.rs#L50) |
| 4 | Post-window `setup`: spawns a background thread to scan system fonts (non-blocking first frame), builds image cache and `Waker`, calls `ensure_lsp` immediately | [`setup`](../crates/liditor-app/src/app.rs#L1578) → [`ensure_lsp`](../crates/liditor-app/src/lsp_ops.rs#L75) |
| 5 | Per-frame heartbeat `poll`: drains `pending_command`, watches disk (`watch_disk`), autosaves, refreshes Markdown preview with a trailing debounce timer wake so final edits are never stranded, calls `pump_lsp`, polls Git, refreshes folds and timeouts | [`poll`](../crates/liditor-app/src/app.rs#L2436) |
| 6 | Rune invokes `views::view` to build the whole element tree: sync scale and glass flags, assemble top bar, editor/preview pane, sidebar, status bar, and topmost overlays/toasts | [`view`](../crates/liditor-app/src/views/mod.rs#L29) |

> **Speaking tip:** Highlight three things: state initializes first, system font scanning never blocks the first frame, and `.bak` Hot Exit backups rescue unsaved work after crashes.

### 5.2 Typing a character to LSP incremental sync and diagnostics
| Step | What happens (data flow / state change) | Source location (click for line) |
| --- | --- | --- |
| 1 | `editor_doc` builds the `CodeEditor` bound via `.on_edit` to `&mut docs[idx].edit`; each text change fires `.on_change` → `after_editor_change` | [`editor_doc`](../crates/liditor-app/src/views/editor.rs#L26) → [`after_editor_change`](../crates/liditor-app/src/editor_ops.rs#L28) |
| 2 | `after_editor_change` calls `mark_edited`: sets `dirty` by comparing against `saved`, marks preview/folds dirty, turns preview tabs into permanent ones | [`mark_edited`](../crates/liditor-app/src/editor_ops.rs#L17) |
| 3 | Next frame `poll` calls `pump_lsp`: `ensure_lsp` ensures a server is running, then `sync_doc_lsp` / `sync_active_document` pushes latest text | [`pump_lsp`](../crates/liditor-app/src/lsp_ops.rs#L199) → [`sync_doc_lsp`](../crates/liditor-app/src/lsp_ops.rs#L186) |
| 4 | `SyncTracker` in `liditor-lsp` tracks LSP document versions: queues before `initialize` completes, sends `didOpen` first then incremental `didChange` per server capabilities | [`SyncTracker`](../crates/liditor-lsp/src/client.rs#L104) (client struct [`LspClient`](../crates/liditor-lsp/src/client.rs#L225)) |
| 5 | Background `writer` thread frames JSON-RPC as `Content-Length: <bytes>\r\n\r\n` + UTF-8 JSON to stdin; background `reader` thread uses `read_exact` for body bytes, pushes to inbox and calls `wake()` | [`LspClient`](../crates/liditor-lsp/src/client.rs#L225) |
| 6 | Main thread `pump_clients` collects responses and server-to-client requests into `handle_lsp_response`; `publishDiagnostics` updates the document's diagnostics | [`pump_clients`](../crates/liditor-app/src/lsp_ops.rs#L143) → [`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262) |
| 7 | On redraw, `diagnostic_spans` renders red/yellow squiggly backgrounds, `problems_counts` updates the status bar, and clicking opens the Problems panel | [`diagnostic_spans`](../crates/liditor-editor/src/decorations.rs#L27), [`problems_panel`](../crates/liditor-app/src/views/overlays/modals.rs#L768) |

> **Speaking tip:** Demo live: delete a closing brace and watch inline squiggles, the status bar error counter, and the Problems panel update together; type it back and all clear.

### 5.3 Completion, lazy resolve, and auto-import commit (the star demo)
| Step | What happens (data flow / state change) | Source location (click for line) |
| --- | --- | --- |
| 1 | `request_completion`: syncs latest document first, sends `textDocument/completion`, and records `(client_key, request_id)` in `pending_completion_req` | [`request_completion`](../crates/liditor-app/src/lsp_ops.rs#L693) |
| 2 | In `handle_lsp_response`: checks pending `(client_key, id)` and `origin_uri_matches_active` (origin file still active?)—drops stale responses; if valid, increments `popup_gen`, creates `CompletionState` and pre-resolves item 0 | [`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262), [`origin_uri_matches_active`](../crates/liditor-app/src/lsp_ops.rs#L572) |
| 3 | Requests `completionItem/resolve` on demand for full details and `additionalTextEdits` (where auto-imports often live), recording `(popup_gen, idx, label)` in `pending_completion_resolves` | [`request_completion_resolve`](../crates/liditor-app/src/lsp_ops.rs#L1525) |
| 4 | Resolve responses must match current `popup_gen`, index, and item `label` before updating fields and setting `resolved = true` (no swapped docs while pressing ↑/↓ fast) | [`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262) (`PendingKind::CompletionResolve` arm) |
| 5 | User presses Enter → `accept_completion`: checks popup belongs to active file; if item is unresolved, stashes the accept into `pending_accept_completion` and sends resolve instead of losing imports | [`accept_completion`](../crates/liditor-app/src/lsp_ops.rs#L1395) |
| 6 | `flush_pending_completion_accept` (called on resolve and in `poll`) re-checks generation, URI, label, and **that the caret has not moved**, then commits when resolved or after **800 ms timeout** | [`flush_pending_completion_accept`](../crates/liditor-app/src/lsp_ops.rs#L1423) |
| 7 | `apply_completion_entry` expands snippets and finds final caret (`strip_snippet` cleans `$1`/`${1:default}`), and `plan_completion_edit` merges main insert with `additional_edits` into non-overlapping reverse-order edits | [`apply_completion_entry`](../crates/liditor-app/src/lsp_ops.rs#L1453) → [`plan_completion_edit`](../crates/liditor-app/src/lsp_ops.rs#L2151), [`strip_snippet`](../crates/liditor-app/src/lsp_ops.rs#L2238) |
| 8 | Runs all replacements inside `d.edit.undo_group` and sets final caret: one Ctrl+Z undoes both code and auto-import! If overlap planning fails, falls back to applying the main insert alone | [`apply_completion_entry`](../crates/liditor-app/src/lsp_ops.rs#L1453) (`undo_group` closure) |

> **Speaking tip:** Demo: accept a completion that adds an `import`/`use` (e.g., `HashMap` in Rust), then press Ctrl+Z once—both the symbol and the top-of-file `use` line vanish together. Then mention the 800 ms timeout and anti-cross-talk guards.

### 5.4 Ctrl+S save and format-on-save timeout fallback
| Step | What happens (data flow / state change) | Source location (click for line) |
| --- | --- | --- |
| 1 | Ctrl+S dispatches command `save` via `run_command` → `save` → `save_path` (untitled files prompt Save As first) | [`save`](../crates/liditor-app/src/app.rs#L1724) → [`save_path`](../crates/liditor-app/src/app.rs#L1772) (dispatch [`run_command`](../crates/liditor-app/src/commands.rs#L26)) |
| 2 | With `format_on_save` and dirty doc: `try_lsp_format_for_save` sends LSP formatting and records `PendingFormat { uri, save_after: true, since }`, deferring the disk write | [`try_lsp_format_for_save`](../crates/liditor-app/src/app.rs#L1787) → [`format_document`](../crates/liditor-app/src/lsp_ops.rs#L779) |
| 3 | Normal path: `handle_formatting_response` finds the doc by `req.uri` (not current `active`), applies edits in one undo via `apply_text_edits_at`, then calls `save_doc_at`—saving user text even if formatting failed | [`handle_formatting_response`](../crates/liditor-app/src/lsp_ops.rs#L1035) → [`apply_text_edits_at`](../crates/liditor-app/src/lsp_ops.rs#L1012) |
| 4 | Fallback path: `poll` calls `handle_pending_format_timeouts` every frame; after **3 seconds** it forces `save_doc_at(..., allow_external_format=true)` (external CLI formatter fallback, else raw text) using `wake_after` timers | [`handle_pending_format_timeouts`](../crates/liditor-app/src/app.rs#L1812) (external formatter [`external_format_doc`](../crates/liditor-app/src/fallback.rs#L133)) |
| 5 | `save_doc_at` pre-write guards: reject `read_only` (`lossy` files), skip `trim_on_save` on Markdown (two trailing spaces = hard break), ensure final newline, encode via `encoding::write_file` with original encoding/EOL/BOM atomically | [`save_doc_at`](../crates/liditor-app/src/app.rs#L1855) → [`write_file`](../crates/liditor-core/src/encoding.rs#L260) → [`write_bytes_atomic`](../crates/liditor-core/src/encoding.rs#L211) |
| 6 | Post-save bookkeeping: update `saved`/`dirty=false`/`stamp` (avoids false external-change triggers), pin preview tabs, delete Hot Exit `.bak`, save local history snapshot and session, `notify_saved` LSP `didSave`; hot-reload if `config.toml` or theme file | [`save_doc_at`](../crates/liditor-app/src/app.rs#L1855), [`notify_saved`](../crates/liditor-app/src/lsp_ops.rs#L123), [`save_local_history`](../crates/liditor-app/src/session_ops.rs#L296) |

> **Speaking tip:** Strong live moment: open `config.toml`, edit a setting while keeping a custom comment, press Ctrl+S—settings apply instantly, comments stay intact, and you can point to the hot-reload hook at the bottom of `save_doc_at`.

### 5.5 Navigation history and safe cross-file WorkspaceEdit
| Step | What happens (data flow / state change) | Source location (click for line) |
| --- | --- | --- |
| 1 | F12 calls `request_definition`: syncs doc, sends `definition` to a ready server, records `(client_key, id) -> (origin_uri, is_peek)`; falls back to local text heuristic `lightweight_definition` when no LSP is present | [`request_definition`](../crates/liditor-app/src/lsp_ops.rs#L604), [`lightweight_definition`](../crates/liditor-app/src/fallback.rs#L75) |
| 2 | After response guards pass: single result opens via `open_location`, multiple results show `open_locations` picker, Peek opens a 24-line inline preview via `open_peek` | [`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262) → [`open_location`](../crates/liditor-app/src/lsp_ops.rs#L1551) / [`open_locations`](../crates/liditor-app/src/lsp_ops.rs#L1572) / [`open_peek`](../crates/liditor-app/src/lsp_ops.rs#L1596) |
| 3 | `open_location` maintains browser-style history: pushes current spot to `nav_back`, clears `nav_forward`, opens file, calls `unfold_for_line` to unfold enclosing folds, then moves caret | [`open_location`](../crates/liditor-app/src/lsp_ops.rs#L1551), [`unfold_for_line`](../crates/liditor-app/src/editor_ops.rs#L358) |
| 4 | Alt+← / Alt+→ call `nav_back` / `nav_forward`: symmetric stack push/pop so going back and forward never drifts | [`nav_back`](../crates/liditor-app/src/lsp_ops.rs#L1614) / [`nav_forward`](../crates/liditor-app/src/lsp_ops.rs#L1630) |
| 5 | F2 Rename or code actions produce a `WorkspaceEdit` handled by `apply_workspace_edit` → `apply_workspace_edit_inner`, executing `Text`/`Create`/`Rename`/`Delete` strictly in `documentChanges` order | [`submit_rename`](../crates/liditor-app/src/lsp_ops.rs#L763) → [`apply_workspace_edit`](../crates/liditor-app/src/lsp_ops.rs#L1087) → [`apply_workspace_edit_inner`](../crates/liditor-app/src/lsp_ops.rs#L1110) |
| 6 | `Text` edits go through `apply_file_edits_checked`: open files check `version` and edit **in-memory text** (preserving unsaved edits); unopened files read bytes, skip `lossy` decoding, re-encode and write atomically | [`apply_file_edits_checked`](../crates/liditor-app/src/lsp_ops.rs#L1320) |
| 7 | `Rename` precomputes affected open-buffer path/URI mappings `moves` **before** `fs::rename` (including children and avoiding Windows 8.3 names), then closes old URIs and re-syncs; `Delete` marks surviving open tabs `dirty=true` so Ctrl+S can resurrect them | [`apply_workspace_edit_inner`](../crates/liditor-app/src/lsp_ops.rs#L1110) (`Rename` / `Delete` arms) |

> **Speaking tip:** Demo cross-file rename on a function used in several files, then open Source Control: point out many files changed safely in one shot, including files that were not even open in tabs.

### 5.6 Two background-worker patterns: project search/replace and Git
| Step | What happens (data flow / state change) | Source location (click for line) |
| --- | --- | --- |
| 1 | Typing in search input triggers `start_project_search`: sets old task's `Arc<AtomicBool>` cancel flag to cooperatively stop old threads, creates new mpsc channel and spawns fresh search thread | [`start_project_search`](../crates/liditor-app/src/search_ops.rs#L576) (view input [`search_view`](../crates/liditor-app/src/views/overlays/search.rs#L20)) |
| 2 | Worker thread honors include/exclude globs, skips >2 MB, binary or non-UTF-8 files, sends periodic `Progress` updates, and stops early at hit limit or cancellation before sending `Done` | [`start_project_search`](../crates/liditor-app/src/search_ops.rs#L576) (inside `std::thread::spawn` closure) |
| 3 | Main thread calls `poll_search` in `poll` to drain progress/results via non-blocking `try_recv()` and update the hit list without freezing | [`poll_search`](../crates/liditor-app/src/search_ops.rs#L655) (called from [`poll`](../crates/liditor-app/src/app.rs#L2436)) |
| 4 | Replace preview and execution share the **same source reader** `replace_source_text` (what you preview is what gets applied); `build_replace_preview` builds red `-` / green `+` rows for confirmation | [`replace_source_text`](../crates/liditor-app/src/search_ops.rs#L808) → [`build_replace_preview`](../crates/liditor-app/src/search_ops.rs#L821) (UI [`replace_preview_view`](../crates/liditor-app/src/views/overlays/search.rs#L310)) |
| 5 | Confirmed `replace_in_project`: open files are replaced in memory inside `undo_group` (keep `dirty`, sync LSP); unopened files skip `lossy` and write atomically in original encoding | [`replace_in_project`](../crates/liditor-app/src/search_ops.rs#L704) |
| 6 | Git side: `poll_git` every 2 s (10 s outside repos) enqueues to `git_worker`; reads porcelain v2 `-z` with `--no-optional-locks`; `GitEvent` results verify `ev_root == self.root` before applying | [`poll_git`](../crates/liditor-app/src/git.rs#L1465) → [`worker`](../crates/liditor-app/src/git_worker.rs#L75) → [`read_status`](../crates/liditor-app/src/git.rs#L120) / [`parse_porcelain_v2`](../crates/liditor-app/src/git.rs#L135) → [`apply_git_event`](../crates/liditor-app/src/git.rs#L1503) |
| 7 | Checking lines in Diff view (`git_toggle_hunk_line`) and staging builds `partial_hunk_patch` via **LCS dynamic programming** and runs `git apply --cached` over stdin (`apply_cached_patch`) touching only the index | [`git_toggle_hunk_line`](../crates/liditor-app/src/git.rs#L1827) → [`partial_hunk_patch`](../crates/liditor-app/src/git.rs#L471) → [`apply_cached_patch`](../crates/liditor-app/src/git.rs#L605) (UI [`diff_view`](../crates/liditor-app/src/views/overlays/modals.rs#L485)) |

> **Speaking tip:** Use these two flows together to explain *moving blocking IO and subprocesses off the UI thread*: cooperative atomic cancellation for search vs a serial worker thread with root-tagged events for Git.

## 6. 15-minute live demo script

### 5-minute pre-demo checklist (read before going on stage!)

1. **You can open targets directly from the CLI**: `liditor <folder>` (as the workspace), `liditor src/main.rs:42:8` (open and jump to line/column), `liditor -` (stdin) or `--version`; alternatively `cd` into your demo project and run `./liditor` (or set `LIDITOR_ROOT=/path/to/demo`), then press **`Ctrl+O` to open files, `Ctrl+Shift+O` to open a folder, or `Ctrl+P` for fuzzy file open**.
2. **Prepare the demo workspace in advance**: in a clean Git repo create both staged changes and further unstaged edits on top (great for showing Staged vs Changes groups and line-level staging), and keep 2+ tabs open (great for split view, back/forward history, and LSP anti-cross-talk); include a `data.csv`, `pic.svg`/`shot.png`, a binary file and `.env` (for table preview, image viewer, all-files explorer and the read-only binary pane).
3. **Warm up LSP servers**: for Python/Rust/C++ F12 and completion demos, open a file of that language 2–3 seconds early so `pyright`/`rust-analyzer`/`clangd` finishes `initialize` handshake. If LSP is not installed on the presentation machine, demo built-in syntax highlighting, `lightweight_definition` fallback jumps, offline snippets (`fn` + Tab), and Vim/Search/Git.
4. **Readability on projector**: in `Ctrl+,` Settings increase zoom to 125%–150% so back-row students and professors can read. Pass `--diag` on launch to record per-phase timings.
5. **Two easy crowd-pleasers**: in `Ctrl+Shift+P` command mode type `>` and show **side-by-side Chinese and English command names** (both share the same i18n key!); demonstrate single-step undo after a multi-line block insert.

### Timed run-of-show table

| Time | What to do on screen | Code locations to open (clickable) | What to say (narration script) |
| --- | --- | --- | --- |
| 0:00–1:30 | Launch Liditor from project folder, open a source file; highlight fast cold start, clean UI, live Chinese/English switch | [`main`](../crates/liditor-app/src/main.rs#L48), [`init`](../crates/liditor-app/src/app.rs#L1281), [`set_language`](../crates/liditor-app/src/app.rs#L1165), [`tr`](../crates/liditor-ui/src/i18n.rs#L846) | 'Liditor is a native Rust editor between a notepad and an IDE, built on Rune with no Electron and zero telemetry. All state lives in one `App` struct and `view` renders from it.' |
| 1:30–4:00 | Add a handwritten comment in `config.toml`, change theme/font size via Settings (Ctrl+,), Ctrl+S `config.toml`: comments survive and config hot-reloads; show encoding menu | [`save_value`](../crates/liditor-core/src/config.rs#L1214), [`set_top_level`](../crates/liditor-core/src/config.rs#L1169), [`persist`](../crates/liditor-app/src/app.rs#L692), [`save_doc_at`](../crates/liditor-app/src/app.rs#L1855), [`write_bytes_atomic`](../crates/liditor-core/src/encoding.rs#L211) | 'Config writes do line-level edits instead of re-serializing, so comments survive. Files are re-encoded in their original encoding/EOL/BOM and written atomically; lossy-decoded files open read-only.' |
| 4:00–7:00 | LSP demo: trigger completion (show auto-import), F12 go to definition, Alt+← go back, F2 cross-file rename, introduce a syntax error to watch Problems panel; if LSP unavailable show local fallback | [`ensure_lsp`](../crates/liditor-app/src/lsp_ops.rs#L75), [`request_completion`](../crates/liditor-app/src/lsp_ops.rs#L693), [`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262), [`accept_completion`](../crates/liditor-app/src/lsp_ops.rs#L1395), [`plan_completion_edit`](../crates/liditor-app/src/lsp_ops.rs#L2151), [`open_location`](../crates/liditor-app/src/lsp_ops.rs#L1551), [`apply_workspace_edit_inner`](../crates/liditor-app/src/lsp_ops.rs#L1110), [`lightweight_definition`](../crates/liditor-app/src/fallback.rs#L75) | 'The hard part of async LSP is avoiding cross-talk: we isolate by `(client_key, id)`, origin URI and `popup_gen`, and batch completion plus auto-import into one `undo_group`.' |
| 7:00–9:30 | Ctrl+Shift+F project search (watch live progress), type replacement and preview red/green changes before applying; Ctrl+P quick open, Ctrl+\ split, Ctrl+E Markdown split preview | [`start_project_search`](../crates/liditor-app/src/search_ops.rs#L576), [`poll_search`](../crates/liditor-app/src/search_ops.rs#L655), [`build_replace_preview`](../crates/liditor-app/src/search_ops.rs#L821), [`replace_in_project`](../crates/liditor-app/src/search_ops.rs#L704), [`palette_command_hits`](../crates/liditor-app/src/search_ops.rs#L216), [`open_split`](../crates/liditor-app/src/app.rs#L2327), [`preview_pane`](../crates/liditor-app/src/views/editor.rs#L1050) | 'Preview and apply share the same data source. Open dirty buffers edit in memory with single undo and stay dirty; disk files write atomically in original encoding. Splits reference document indices.' |
| 9:30–12:30 | Open Source Control sidebar: show staged/unstaged files, open Diff, **select specific lines and stage partially**, commit; open branch picker to show colored commit graph lanes | [`source_control`](../crates/liditor-app/src/views/sidebar.rs#L731), [`diff_view`](../crates/liditor-app/src/views/overlays/modals.rs#L485), [`git_toggle_hunk_line`](../crates/liditor-app/src/git.rs#L1827), [`partial_hunk_patch`](../crates/liditor-app/src/git.rs#L471), [`apply_cached_patch`](../crates/liditor-app/src/git.rs#L605), [`parse_log`](../crates/liditor-app/src/git.rs#L701), [`poll_git`](../crates/liditor-app/src/git.rs#L1465) | 'All git commands run on a background `liditor-git` worker; status passes `--no-optional-locks`. Line-level staging rebuilds a clean patch with LCS dynamic programming and runs `git apply --cached`.' |
| 12:30–14:00 | Enable Vim (Ctrl+Alt+V): `ci"`, `3dd`, then Ctrl+V block select + `I` to type `//` on multiple lines, Esc then `u` to undo in one step; switch themes to show frosted glass | [`vim_cmd`](../crates/liditor-app/src/vim_ops.rs#L484), [`vim_object_range`](../crates/liditor-app/src/vim_ops.rs#L1114), [`vim_apply_op`](../crates/liditor-app/src/vim_ops.rs#L1236), [`vim_block_insert_finish`](../crates/liditor-app/src/vim_ops.rs#L188), [`glass_card`](../crates/liditor-app/src/views/mod.rs#L697) | 'Vim separates operator × motion/text-object orthogonally. Block inserts share a single `undo_group`. Frosted glass layers blur, translucent tint, gradient rim light and inner/outer shadows.' |
| 14:00–15:00 | Wrap up with the architecture map; if asked to show structure, open Section 2 crate diagram and Section 5 call chains of this walkthrough | [`App`](../crates/liditor-app/src/app.rs#L293), [`poll`](../crates/liditor-app/src/app.rs#L2436), [`view`](../crates/liditor-app/src/views/mod.rs#L29) | 'In short: pure logic in `liditor-core` for easy unit testing, protocol in `liditor-lsp`, text ops in `liditor-editor`, theme/commands/i18n in `liditor-ui`, and orchestration centered on `App` and `poll` in `liditor-app`.' |
## 7. 26 likely professor Q&As (with crisp answers and code links)

Answering tip: **lead with a one-sentence conclusion, back it up with one analogy or function name, and click open the linked code line when helpful**. (Inline source comments are in Chinese, so refer to the linked function signatures and logic below.)

### Q1. Why Rust + Rune instead of Electron or a WebView?

Electron/WebView brings higher memory use and a heavy browser runtime. Liditor renders native windows with Rust + the Rune UI framework: on a 2-logical-core software-Vulkan Linux VM, `App::init` finishes in a median ~60 ms after `main()` (~86 ms wall clock from process spawn to `startup root=`, reproducible via README's benchmark table), with a single portable binary and zero telemetry. The trade-off is building UI with Rune's declarative element tree (`views/`) rather than HTML.

### Q2. How do you handle Rust ownership and borrow checking with global editor state?

All mutable state lives in one `App` struct owned by the main thread (`&mut App`). The view function borrows `&App` read-only and event closures get `&mut App` back to mutate, avoiding locks everywhere. Cross-thread workers (LSP, Git, font scan) communicate via mpsc channels and `Arc<AtomicBool>` cancellation flags rather than sharing `&mut App`.

### Q3. What is the difference between internal caret offsets and LSP `Position` (e.g., emoji)?

In-memory carets use UTF-8 byte offsets (for direct `&str` slicing), while LSP columns are 0-based UTF-16 code units. For example, `😀` is 4 UTF-8 bytes but 2 UTF-16 code units (surrogate pair). All protocol boundaries convert via `pos_byte` / `byte_line_col` in `text.rs`, and carets are clamped to valid UTF-8 boundaries.

### Q4. How does JSON-RPC framing handle TCP fragmentation/coalescing, and why byte-based Content-Length?

TCP is a byte stream: one read can yield half a message or several. Each message starts with `Content-Length: N\r\n\r\n`; the client parses N bytes from headers and then `read_exact`s exactly N bytes for the body. N must be UTF-8 byte length (`body.len()`), never character count, or multi-byte CJK text corrupts framing.

### Q5. How do you stop late LSP completion/hover responses from a previously active tab appearing in the new tab?

Three-layer isolation: (1) pending requests are keyed by `(client_key, request_id)` because different server processes reuse request IDs starting at 1; (2) responses check `origin_uri_matches_active` against the currently active file; (3) completions carry a monotonic `popup_gen` and resolve updates verify `popup_gen` + index + `label` before applying.

### Q6. Why must multiple LSP text edits be applied from the end of the file backwards?

All edit ranges refer to the original text's coordinates. Applying edits top-down shifts every later range. The standard rule is converting all ranges to byte offsets, checking overlap/version, and applying them **in descending start-offset order** so earlier positions remain unaffected. Also, in-memory buffers are LF-only (`\n`), while Windows language servers often return `\r\n` in `newText`: [`apply_text_edits`](../crates/liditor-lsp/src/protocol.rs#L930) normalizes `\r\n` and lone `\r` to `\n` before applying so saving with CRLF later never doubles them into `\r\r\n`.

### Q7. How does completion auto-import work, and why is there a short wait on Enter?

Servers like rust-analyzer often return auto-import edits (`additionalTextEdits`) only via `completionItem/resolve`. `accept_completion` stores the pending accept and requests resolve; `flush_pending_completion_accept` completes on resolve or an **800 ms timeout** (checking the caret hasn't moved), and `apply_completion_entry` groups the main insert plus extra imports in one `undo_group`.

### Q8. How do you avoid corrupting GBK or non-losslessly decodable files?

Two guardrails: when opening a file, `encoding::decode` marks non-lossless decoding with `lossy = true` and the document opens `read_only` (asking the user to pick an encoding explicitly). Cross-file replace and WorkspaceEdit skip unopened disk files if `dec.lossy` is true. Normal saves re-encode using the original encoding, EOL and BOM and write atomically.

### Q9. What is atomic file writing, and why not just overwrite with `File::create`?

`File::create` truncates the original file immediately, so a crash mid-write leaves a half-written corrupted file. `write_bytes_atomic` writes to a sibling temp file (`create_new`), calls `sync_all()` to flush to disk, preserves permissions, and uses `fs::rename` for an atomic filesystem-level swap (cleaning up the temp file on error).

### Q10. Why are handwritten comments in `config.toml` preserved when saving settings?

Instead of deserializing and re-serializing TOML (which strips comments and formatting), `config::save_value` performs **line-level edits**: replacing the target key's line in place, or inserting it (new top-level keys must be inserted **before the first `[table]` header** so they don't end up inside another table).

### Q11. If a formatting server hangs with `format_on_save` enabled, is the file still saved?

Yes, with two safety nets: (1) `handle_formatting_response` locates the document by `req.uri` (safe even if the user switched tabs) and still calls `save_doc_at` even on formatting errors; (2) `handle_pending_format_timeouts` in `poll` times out after **3 seconds**, falls back to external formatting or saves the unformatted text, using `wake_after` timers without busy-waiting.

### Q12. Why doesn't Git integration freeze the UI or lock the user's terminal `git add`?

Two reasons: (1) all external `git` processes run sequentially on a dedicated `liditor-git` background thread (`git_worker.rs`), while the main thread sends requests and drains events non-blockingly with `try_recv()`; (2) read-only status calls pass `--no-optional-locks` to avoid grabbing `.git/index.lock`. Late results from a previous workspace are dropped by checking `ev_root`.

### Q13. How is partial line-level staging implemented internally?

Git's `git apply --cached` applies a patch to the index without touching the worktree. `partial_hunk_patch` builds the target sequence (context lines, unselected deletions kept, selected insertions added) and runs **LCS (longest common subsequence) dynamic programming** between old and target sequences to emit a clean minimal diff script with accurate `@@` counts, piped into `git apply --cached` via stdin.

### Q14. How do gutter change marks work in a freshly `git init`ed repo with no commits (unborn HEAD)?

`git diff HEAD` fails with exit code 128 when HEAD is unborn. `diff_line_marks` checks `git rev-parse --verify --quiet HEAD`; if absent, it runs `git mktree` to compute the empty tree hash (letting Git choose SHA-1 or SHA-256 for the repo) and diffs against that empty tree so all files show as added.

### Q15. What Windows pitfalls came up with LSP cross-file Rename, and how were they solved?

Order matters: after `fs::rename`, `canonicalize` on the old path fails; on Windows, resolved paths can also appear in 8.3 short-name form (`RUNNER~1`) breaking URI string equality. The fix computes the `(old_uri, new_path)` mapping `moves` for all affected open buffers **before** calling `fs::rename` (including children for directory moves), then closes old URIs and re-syncs LSP only after the rename succeeds.

### Q16. If a user deletes a symlink pointing to an external folder, could it delete the target folder's files?

No. `delete_fs_entry` uses `std::fs::symlink_metadata` (which does not follow symlinks) and only runs `remove_dir_all` when the target is a real directory (`is_dir() && !is_symlink()`); symlinks are unlinked via `remove_file`. Also, open dirty buffers inside a deleted folder stay open so unsaved work is never silently lost.

### Q17. What is the UI data flow? How does clicking a button update the screen?

Declarative single-source-of-truth: `App` holds all state, and `views::view(&App)` builds an `El` element tree from it. Button `.on_press` closures mutate `App` fields or queue a `pending_command`; Rune re-runs `view` next frame. `poll` is an event-driven heartbeat woken by input events, background `wake()` calls, or `wake_after` timers — no busy-spinning.

### Q18. How is the frosted glass effect rendered, and does it lag on low-end machines?

`glass_card` layers four effects: `.backdrop_blur()`, a translucent fill, a vertical gradient border simulating rim light, plus inner/outer shadows and continuous corners. For performance, if a software renderer (e.g., lavapipe/llvmpipe) is detected, glass is automatically disabled unless explicitly forced with `LIDITOR_GLASS=on`.

### Q19. How are commands like `dw`, `ci"`, `3dd` and Ctrl+V block insert structured?

Commands decompose into three orthogonal parts: count × operator (`d`/`c`/`y`) × suffix (Motion or Text Object). `vim_cmd` accumulates `vim_count`/`vim_op`/`vim_obj_prefix`, calls `vim_motion_range` or `vim_object_range` for the byte range, and executes via `vim_apply_op`. For Visual Block `I`, typing happens on line 1 and `vim_block_insert_finish` spreads it to all lines inside **one `undo_group`** on Esc.

### Q20. How do you verify changes don't break functionality? What is the testing setup?

Three quality gates: (1) **~200** Rust unit tests across 5 crates covering encoding/BOM/EOL, comment-preserving TOML, byte↔UTF-16 math, LSP URI/edit ordering, Vim ranges, LCS patches, plus regression tests for large-pipe deadlock prevention, process timeout kill, formatter CRLF/caret preservation and UTF-8 boundary clamping; (2) `tests/smoke.py` headless UI smoke tests driving a real window via synthetic input; (3) dual-platform CI on Linux and Windows (`build.yml`), including a live `pyright` F12 definition test on Linux. CI runs these unit tests and smoke gates on both Linux and Windows on pushes to `main`, pull requests, and manual runs.


### Q21. Why can formatting a large file with an external formatter deadlock the UI, and how is it prevented?

OS pipes are fixed-capacity ring buffers (typically 64 KB on Linux). A naive parent that does `stdin.write_all` for the whole file first and only then calls `wait_with_output` deadlocks whenever the input exceeds 64 KB and the formatter writes more than 64 KB before reading all of stdin: the child blocks writing to a full **stdout pipe** and stops reading stdin, while the parent blocks writing to a full **stdin pipe** and never reads stdout. Both wait forever on the UI thread.

In [`run_command_with_timeout`](../crates/liditor-core/src/process.rs#L72), Liditor uses **three dedicated threads** to write stdin, drain stdout, and drain stderr concurrently (stderr must also be drained so large error output cannot fill its pipe and block the child). The main thread only polls `try_wait` against a deadline: on timeout it calls `kill` + `wait` to reap the child, and **drops rather than `join`s** the reader handles so a lingering grandchild holding inherited pipe handles can never hang the UI again. Callers: [`external_format_doc`](../crates/liditor-app/src/fallback.rs#L133).

### Q22. Why doesn't the caret jump to EOF after formatting, and why never `\r\r\n` on Windows saves?

Naive whole-buffer replacement (`0..len` select + `insert`) leaves the caret at the end of the inserted text (the bottom of the file). And if `\r\n` from a Windows formatter or LSP server enters the LF-only buffer unchanged, saving with `Eol::Crlf` replaces every `\n` with `\r\n`, turning existing `\r\n` pairs into `\r\r\n`.

Current pipeline: (1) normalize `\r\n` and lone `\r` to `\n` at the boundary (in [`apply_text_edits`](../crates/liditor-lsp/src/protocol.rs#L930) for LSP and [`apply_external_format_result`](../crates/liditor-app/src/fallback.rs#L186) (invoked by `run_external_format_cmd` once the child exits) for external tools, which also enforce strict `String::from_utf8` so non-UTF-8 bytes never corrupt source with U+FFFD, plus the empty-output guard); (2) compute and apply only the **minimal diff span** via [`text_diff`](../crates/liditor-core/src/text.rs#L231) so a single undo reverts formatting; (3) map the caret with [`map_caret_after_replace`](../crates/liditor-core/src/text.rs#L268) (unchanged before the edit, shifted by length delta after it, end-of-insert inside it) and clamp to a UTF-8 char boundary. LSP formatting applies through [`apply_text_edits_at`](../crates/liditor-app/src/lsp_ops.rs#L1012).

### Q23. How do `liditor path:line:col`, `liditor -` and `--version` work, and how is the workspace root inferred?

`main.rs` handles `--version`/`-V` and (in production builds) `--help`/`-h` before creating a window. Remaining positional arguments come from `rune::extra_args()`: Rune tooling flags (`--script`, `--tree`, ...) are stripped first, and `app_args()` is always empty under `#[cfg(test)]` so `cargo test` filter words are never treated as file paths. In `cli.rs`, [`parse_open_args`](../crates/liditor-app/src/cli.rs#L31) skips `--` options; [`split_line_col`](../crates/liditor-app/src/cli.rs#L48) peels at most two trailing numeric segments (keeping Windows drive prefixes like `C:\...`); [`resolve_root`](../crates/liditor-app/src/cli.rs#L67) infers the workspace when `LIDITOR_ROOT` is unset (folder → that folder, file outside cwd → its parent, file inside cwd → cwd); [`open_cli_targets`](../crates/liditor-app/src/cli.rs#L90) opens files in order or reads stdin for `-` into an untitled buffer, then uses `goto_line_col` plus a `cli_scroll` request so `poll` scrolls the target line to the top with `scroll_to_y`.

### Q24. How do Sticky Scroll and its refresh stay lag-free and aligned? How is the minimap hover preview coloured?

[`sticky_scope_lines`](../crates/liditor-app/src/editor_ops.rs#L476) computes pinned headers: the scroll offset passes through [`top_display_line`](../crates/liditor-app/src/editor_ops.rs#L521), which subtracts CodeEditor's 8pt top padding before flooring by line height (so a header still visible at the top is never pinned early as a duplicate), maps through `model_line_at_display` across folds, and walks the scope chain for up to 3 headers. The `on_vertical_scroll` callback updates the shared offset and wakes one frame so `poll` recomputes `sticky_headers` at the final offset after a scroll animation settles. The view [`sticky_scroll`](../crates/liditor-app/src/views/editor.rs#L241) uses the editor's monospace face aligned to the gutter/code column and syntax-colours labels through `minimap::preview_lines`. The hover card [`minimap_preview`](../crates/liditor-app/src/views/editor.rs#L798) reuses [`preview_lines`](../crates/liditor-editor/src/minimap.rs#L119) for the context window, keeping multi-line comment/string highlights, with an accent bar, tinted row and accent line number on the target line.

### Q25. How does the CSV/TSV table preview parse files without stalling on large inputs?

[`parse_table`](../crates/liditor-core/src/delimited.rs#L25) in `liditor-core::delimited` is a state machine: quoted fields may contain delimiters, newlines and `""` escapes; `\n`/`\r\n`/`\r` row endings are accepted; once the row/column budget is reached it stops and sets `truncated_*` flags. [`table_preview`](../crates/liditor-app/src/views/table.rs#L19) renders at most a 200 × 24 grid (highlighted header row, row numbers, alternating rows, grid lines, two-way scrolling) with a truncation note; `Ctrl+E` or the tab-bar buttons toggle source/table (`toggle_preview` dispatches by Markdown / CSV / TSV).

### Q26. How do image/SVG preview, binary files and the all-files explorer fit together?

Explorer [`collect_entries`](../crates/liditor-app/src/views/sidebar.rs#L455) no longer filters by an extension whitelist: it lists every file/folder except `.git`; [`file_kind`](../crates/liditor-app/src/files.rs#L275) classifies by name/extension into Text/Image/Other, rendered as language badges, a picture icon, or a muted generic icon. Images ([`is_image_file`](../crates/liditor-app/src/files.rs#L258)) open in [`image_preview`](../crates/liditor-app/src/views/image.rs#L14): `ImageCache::file_scaled` decodes in the background (SVG rasterized from vector), the toolbar shows natural dimensions/format with zoom/fit/1:1 and two-way scrolling, and `App.image_handles` keeps strong handles alive so view rebuilds cannot cancel decoding. Other files are sniffed by [`file_looks_binary`](../crates/liditor-app/src/files.rs#L305) over the first 8 KiB (NUL or control-byte ratio): binaries open in the read-only [`binary_preview`](../crates/liditor-app/src/views/binary.rs#L11) info pane, while unknown-extension text files still open in the normal editor.

## 8. Testing and quality gates overview

Closing on engineering rigor helps show this is a maintainable project, not a one-off toy:

| Quality dimension | How Liditor handles it | Command / location |
| --- | --- | --- |
| Rust unit tests | **218 `#[test]` functions** across the 5 workspace crates (reproduce with `cargo test --workspace`): encoding/EOL/BOM round-trips, TOML comment preservation, UTF-8/UTF-16 offsets, LSP URIs and edit ordering, Vim block-insert undo, LCS partial-staging patches, plus child-process pipe/timeout, formatter EOL/caret and UTF-8 boundary safety | `cargo test --workspace` |
| Testable pure-function design | Error-prone string/encoding/offset/patch logic is extracted into pure functions in `liditor-core` and free functions in `git.rs`/`lsp_ops.rs`, testable headlessly in seconds | [`decode`](../crates/liditor-core/src/encoding.rs#L117), [`partial_hunk_patch`](../crates/liditor-app/src/git.rs#L471), [`plan_completion_edit`](../crates/liditor-app/src/lsp_ops.rs#L2151) |
| Headless UI smoke tests | `tests/smoke.py` launches the real binary window in a headless environment and simulates key/mouse/menu input (including a fake LSP harness `fake_lsp.py` and live LSP smoke cases) | `python3 tests/smoke.py target/debug/liditor --fast` (scripts in `tests/`) |
| Cross-platform CI | GitHub Actions `build.yml` runs on Linux (including a live `pyright` F12 definition test) and Windows (`cargo test --workspace`) | `.github/workflows/build.yml` |
| Unsafe-code boundaries | `liditor-lsp`, `liditor-editor` and `liditor-ui` all declare `#![forbid(unsafe_code)]`; disk IO and encoding in the main crate use safe Rust APIs | [`liditor-editor/src/lib.rs`](../crates/liditor-editor/src/lib.rs#L1), [`liditor-ui/src/lib.rs`](../crates/liditor-ui/src/lib.rs#L1) |
| Demo-safety hardening & edge safety | This release hardens core flows against demo edge cases: LF invariants for external/LSP formatting, pipe deadlock & timeout protection, char-boundary clamping ([`recompute_find`](../crates/liditor-app/src/search_ops.rs#L400), [`open_hit`](../crates/liditor-app/src/search_ops.rs#L889), [`move_line`](../crates/liditor-editor/src/ops.rs#L34)), last-line goto alignment and safe cross-file replace, all covered by regression tests | [`process.rs`](../crates/liditor-core/src/process.rs), [`fallback.rs`](../crates/liditor-app/src/fallback.rs), [`search_ops.rs`](../crates/liditor-app/src/search_ops.rs) |
| Cross-platform process test harness (zero unsafe) | Test stubs spawn **the test binary itself** as a child process and switch into mock mode via a CLI test filter + env flag (no Unix `sh` or Windows `cmd` dependency, no `set_var` mutating global env — compatible with Rust 2024 and `#![forbid(unsafe_code)]`). Subtle detail: libtest prints a `running 1 test` banner to the child's OS stdout, so exact-byte formatter tests either strip a unique sentinel prefix or pass a constructed `CapturedOutput` straight to the result-application layer, while real pipe/timeout tests run full `run_command_with_timeout` end-to-end | [`process_child_helper`](../crates/liditor-core/src/process.rs#L137), [`mock_formatter_helper`](../crates/liditor-app/src/fallback.rs#L268), [`apply_external_format_result`](../crates/liditor-app/src/fallback.rs#L186) |

---

> End of guide. Good luck with your demo and defense! To find any function quickly while presenting, jump back to Section 5 and click its line link.
