# Liditor Architecture and Platform Notes

> Language: [简体中文](./ARCHITECTURE.md) | **English** (current)

> For maintainers: module boundaries, the runtime model, cross-platform lessons learned, and where to
> put new features. Complements the feature overview in `README.md` by answering *why* code is layered
> this way and *which file* a given change belongs in.

## 1. Crate layering

```text
liditor-core ── pure logic, no Rune / no windowing dependency
liditor-lsp  ── LSP protocol and process client, no Rune dependency (depends on liditor-core)
liditor-ui   ── theme tokens, i18n strings, command table, reusable widgets (depends on core + Rune)
liditor-editor ── editing ops, folding display and span decorations above CodeEditor/TextEdit
liditor-app  ── the `liditor` binary: state, service orchestration, views, key dispatch (depends on all above)
```

Dependencies flow strictly one way: `core` and `lsp` unit tests never start a graphical environment, and
`cargo test --workspace` runs in seconds on both Linux and Windows. Anything that needs rendering is
verified through the headless smoke suite (`tests/smoke.py`).

### Responsibilities per crate

| Crate | Key modules | Notes |
| --- | --- | --- |
| `liditor-core` | `text` `encoding` `search` `fold` `glob` `config` `session` `comment` `process` | Text/UTF-16/encoding, search and fold algorithms, config I/O (comment-preserving TOML edits), session & backups, cross-platform `hidden_command` |
| `liditor-lsp` | `lang` `protocol` `client` | Default server table for 14 languages and `resolve()` executable detection, URI normalization, JSON-RPC framing and async client (`pump` driven by UI poll) |
| `liditor-editor` | `ops` `folding` `decorations` | Line operations, indent/comment helpers, multi-cursor helpers, fold model, decoration span computation |
| `liditor-ui` | `theme` `i18n` `commands` `widgets` | `StyleChoice`/`Surface` design tokens, `density_scale`, theme/accent palettes, Chinese & English string tables, command definitions, chip/toggle widgets |
| `liditor-app` | `app` `commands` `editor_ops` `files` `search_ops` `lsp_ops` `git` `git_worker` `session_ops` `vim_ops` `keys` `menu` `fallback` `diag` `views/*` | Application state machine, event loop, background tasks, and every view |

## 2. Application runtime

`liditor-app` runs a single-threaded event loop driven by Rune:

1. **Startup** (`app.rs::init`): parses workspace root (`LIDITOR_ROOT` or cwd), loads `config.toml`,
   session and recent lists, scans the workspace (bounded), restores Hot Exit backups, and builds `App`
   state. `main.rs` creates a Rune window with a self-drawn `Titlebar`.
2. **Per-frame poll** (`App::poll`, called by Rune each frame): file-watcher events → external disk
   change checks → UI frame commit → Markdown preview sync → LSP `pump` → Git event collection → other
   maintenance. `diag` logs stage timings for stages exceeding 16 ms.
3. **View** (`views::view`): builds the `El` tree purely from `&App`. `cx.zoom(zoom * density)` applies
   scaling uniformly; layout uses logical points (600 pt is the baseline for density 1.0).

### Background task model

- **Git:** all `git` commands run on the single-threaded `git_worker` (request and event `mpsc` channels).
  The UI thread only calls `queue_git(...)` and drains events in `poll_git_events()`; inflight flags
  deduplicate requests, events carry the workspace root so stale replies from a previous repository are
  dropped, and non-repositories back off for 10 s.
- **LSP:** one client process per language server with reader/writer threads and channels; non-blocking
  `pump` in the UI poll drains notifications and responses.
- **Project search:** background thread scan, cancellable, with results delivered back over a channel.
- **External formatters (fallback):** short-lived subprocesses spawned on demand (`fallback.rs`) with
  tool detection and user-visible failure notes.

### View module map (`crates/liditor-app/src/views/`)

| File | Contents |
| --- | --- |
| `mod.rs` | Root layout: top bar / sidebar (with 5 pt drag handle) / editor column (tab bar + editor + minimap) / status bar / modal layers (settings dialog + scrim); `modal_card`; logical viewport sizing (`view_scale` recovers real window point size) and density scaling; `Ctrl+wheel` zoom in the editor; field context-menu popover |
| `shell.rs` | Top bar (sidebar toggle icon + brand + menus + settings gear), instant menu buttons/items without spring lag, menu overlays and scrim, tab strip inside the editor column (italic preview tabs, dirty dot, close, split right/down, new tab), VS Code-style status bar (problem counts / branch / line & col / indent / encoding / EOL / BOM / read-only / language / Vim / multi-cursor) |
| `sidebar.rs` | Resizable sidebar (glass or solid surface): Explorer / Outline / Git tabs; 6 SVG toolbar icon buttons in Explorer header, filter box hidden by default, empty-workspace actions; flat 22 pt file-tree rows (`TreeEntry`, chevron/folder/color-coded file-type SVG icons, single-click preview / double-click pin), SCM rows and commit history |
| `editor.rs` | Editor container (`on_vertical_scroll` feeds minimap offset), breadcrumbs, Markdown preview panel and splitter, welcome screen, LSP popups, large-document decoration offload guard, split-pane headers `pane_header` and dividers `split_divider` (right/down axes), code `minimap` |
| `overlays/mod.rs` | Overlay module declarations and `pub(crate)` re-exports (callers keep writing `overlays::xxx`) |
| `overlays/find.rs` | In-editor find/replace bar |
| `overlays/palette.rs` | Command palette / quick open / go-to-line / symbol search / help mode |
| `overlays/search.rs` | Project search and cross-file replace panel |
| `overlays/modals.rs` | Centered modals and lists: go to line, Ex command line, save-as, filesystem prompts, encoding picker, LSP locations / Peek / code actions, diff, history, problems panel, help, Git discard/commit confirmations, keybinding editor |
| `overlays/settings.rs` | Two-pane centered settings modal (`settings_panel(s,t,view_w,view_h)`): left brand + search + category navigation, right VS Code/Winc-style preference rows per category (`row_toggle` pill switches, `row_with`, `block`, `segmented`, `choice`, hairline-separated `section`). Dynamic sections/rows use stable `.key(...)`; pages cover Appearance (themes, glass & background, font, editor, Markdown, Git & LSP, keybindings). Glass section includes sliders (`glass_slider_row`), background preset cards and `set-background-image` input/reset. Git page shows repo status, refresh, blame & mark toggles and `git_program`; LSP page toggles built-in servers and add/edits custom `[lsp]` entries and opens `config.toml` |

Overlays are split by "cohesion + call graph": `centered_panel` in `modals.rs` only serves prompts in the
same file, `palette_row`/`no_match_row` in `palette.rs` only serve the command palette, and modules
interact across boundaries only through the entry functions re-exported by `mod.rs`.

## 3. Themes, surface styles, and glass tuning

- `StyleChoice::{Modern, Classic}` selects rounded/blur/shadow tokens in `theme::surface(style)`. Views
  read `s.surface_style()` / `s.glass_on()` / `s.palette_colors()` instead of branching on theme enums.
- Glass is enabled by default on all platforms (default `glass_effects = true` since 0.4.3) and gated per
  frame by the active renderer: at the start of `view()` we sync `App.renderer_cpu` from
  `Cx::renderer_kind()`. When CPU rendering is active (CPU-first stage before a GPU adapter takes over,
  or a software adapter), `glass_on()` returns `false` so `backdrop_blur` in a fading layer never triggers
  `NeedsGpu::BackdropBlur` and hands the window to lavapipe/WARP. Glass turns back on automatically once a
  hardware GPU owns rendering. `LIDITOR_GLASS=on/off` overrides this (`on` forces glass even on CPU
  rendering, for screenshots and inspection).
- Adjustable feel is persisted in `config.toml`: `theme` `accent` `file_icons` `font_smoothing`
  `ui_density` `style` `glass_effects` `window_backdrop` `glass_blur` `glass_tint` `glass_highlight`
  `glass_ambient` `background` `background_image` `background_dim` `sidebar_opacity` `font` `font_primary`
  `font_fallback` `zoom` `git_blame` `git_gutter_marks` `git_program` `lsp_enabled` and the `[lsp]` table
  (`liditor_core::config::set_lsp_entry` upserts/removes while preserving other tables and comments).
  - **Glass rendering details (in `views/mod.rs`):**
    - `glass_card` composes blur + tint + gradient rim + inner/outer shadows + accent halo + `glass_sheen`
      (radial highlight, diagonal light band, conic wave caustics, bottom accent caustics). Used for
      menus, path popovers, settings/find/modal cards.
    - The sidebar uses `App::sidebar_alpha` (`sidebar_opacity`) for high text contrast over busy backgrounds.
    - Transient notices are bottom-centered glass toast pills (`note_toast`): `poll` watches `note` changes
      and auto-clears via `tx.wake_after` after 3.5 s.
    - Explorer supports keyboard tree navigation (`tree_key`), nested reveal (`expand_tree_to`) and a
      context menu (`tree_menu_overlay`); project replace confirms via `build_replace_preview` /
      `replace_preview_view`.
    - `save_path` under `format_on_save` tries LSP `textDocument/formatting` first (`pending_format_save`
      + 3 s timeout) and falls back to `save_path_inner` / external formatters.
    - Git log fetches 60 entries per page filtered/paged by `git_log_filter` / `git_log_limit`.
    - Vim adds `Y` and linewise paste fixes.
    - `background_layers` renders aurora/sunset/ocean layers (`background`), `bg_image`
      (`rune::ImageCache::file_scaled` async load) and a dim layer. All surfaces go through
      `App::glass_fill_alpha` / `glass_sigma` for unified parameter application; when `os_glass` is active,
      tinting is reduced and `tx.set_window_backdrop` switches OS Acrylic live.
- **Fonts:** `mono_stack(preset, primary, fallback)` combines preset, primary and fallback families into a
  comma-separated list. Installed fonts are discovered via `fc-list` (Unix) or the registry (Windows);
  `pending_font` applies custom font stacks after the first frame.
- **Custom themes:** `liditor-core::theme_file` reads `themes/*.toml` next to the config (`name` / `dark` /
  `[colors]` / `[syntax]`) and converts VS Code `*-color-theme.json` into TOML. When `App` selects a
  `custom_theme`, `theme::palette_from_custom` overrides the built-in palette and derived `Kit` and
  `SyntaxTheme` are cached on `App`; saving files in `themes/` auto-reloads the list and caches.

## 4. Cross-platform retrospective (green on Linux ≠ green on Windows)

Once Linux CI stayed green, the first Windows job still exposed several classes of failures. They are
recorded here so they are not rediscovered:

| Symptom | Root cause | Fix strategy |
| --- | --- | --- |
| Console window flashes every frame | `Command::new` under the Windows subsystem allocates a console | `liditor-core::process::hidden_command` uniformly adds `CREATE_NO_WINDOW` (keeping `#![forbid(unsafe_code)]`) |
| Git status freezes the UI | Synchronous `Command::output()` blocks the event loop on slow disks or large repos | `git_worker` background thread + inflight deduplication + non-repo backoff |
| Unit tests fail in real temp git repos | Git for Windows defaults to `core.autocrlf=true`, rewriting line endings | Test fixtures explicitly set `core.autocrlf=false`; paths compared as normalized POSIX relative paths |
| URI round-trip test fails / open buffers not matched on rename | Fallback branch decoded literal `%20` in paths; Windows 8.3 short TEMP paths (`RUNNER~1`) or junction/symlink aliases made `app.open` path and canonical URI diverge (and canonicalize failed after moving the file) | `encode_uri_path` fallback only encodes (never decodes); `normalize_uri_key` unifies drive letters/`%3A`/`\\?\`; compute canonical URI keys *before* rename/delete and match via `doc_index_for_uri` |
| Config/state written to startup folder | Windows does not set `HOME` | Path resolution falls back to `USERPROFILE`; portable policy keys off `data/` next to the executable |
| README TOML test fails on Windows checkout | Windows `core.autocrlf=true` rewrites `README.md` to CRLF line endings, so scanning for a literal LF right after the TOML fence finds zero blocks | Normalize with `.replace("\r\n", "\n")` before scanning fences in tests |
| Unit tests disagree across platforms | Defaults differ by design across platforms (fonts, platform policies) | Assert platform policy (`!cfg!(windows)`) or assert invariants rather than one OS's literal default |

Lessons learned:

1. **Push testable logic into Rune-free crates.** Path, URI, CRLF and config parsing belong in `core`/`lsp`
   unit tests so regressions surface in seconds, not after a 15-minute GUI run.
2. **CI matrix must actually run on the target OS.** The Windows job runs `cargo test --workspace`;
   headless GUI smoke runs on Linux with software Vulkan.
3. **Black-box diagnostics:** `--diag` / `LIDITOR_DIAG=1` / `LIDITOR_DIAG_FILE` logs startup environment,
   slow `poll` stages, slow frames and renderer/glass fallbacks. Check the log first on real machines
   instead of guessing.

## 5. Testing and quality gates

| Layer | Location | Notes |
| --- | --- | --- |
| Unit tests | `#[cfg(test)]` in each crate | `liditor-core`/`lsp` pure logic; theme/config/git parsing and temp-repo cases. `liditor-core` also runs `readme_toml_blocks_have_unique_keys_and_parse` against `README.md` so shipped TOML examples stay copy-pasteable |
| Headless smoke | `tests/smoke.py` | Real binary + software Vulkan (lavapipe); each case gets a clean isolated workspace; `--fast` skips pyright cases |
| Fake LSP server | `tests/fake_lsp.py` | Records `didOpen` language/URI and protocol messages to verify LSP lifecycle and routing without real servers |
| Core benchmark | `crates/liditor-core/examples/bench.rs` | Wall-clock timings for 100k-line text/folding/search and 10k-file directory walk/search |

Changing UI strings triggers `liditor-ui`'s i18n tests (key uniqueness and non-empty text). New settings
must cover both parse round-trip unit tests and smoke clicks.

## 6. Where to add things

- **New command:** add definition and default shortcut in `liditor-ui/src/commands.rs` → dispatch in
  `liditor-app/src/commands.rs` → Chinese & English strings in `liditor-ui/src/i18n.rs` → menu entry /
  default binding if needed.
- **New setting:** field + parse/write-back + unit test in `liditor-core/src/config.rs` → `App` logic and
  persistence → row/control and search keywords in `overlays/settings.rs` → smoke case.
- **New overlay:** if it is an independent panel, add a module under `overlays/` and re-export from
  `mod.rs`, add a branch in `views/mod.rs`'s priority chain, and reuse `modal_card` / `centered_panel` for
  shared centered cards.
- **New language LSP:** add entry to `LANGS` / default server table + detection paths in
  `liditor-lsp/src/lang.rs` → shared server logic in `lsp_ops.rs` (e.g. C/C++ header sharing) → unit tests
  and a fake-LSP smoke case.

## 7. Known technical debt

- `app.rs` (~1500 lines) is still the largest state file and can be split further along "edit session /
  settings / Git presentation" lines.
- `overlays/modals.rs` (~860 lines) can be split into `prompts` and `lists` if it keeps growing.
- Typing into very large single files (around 100k lines) is bounded by Rune's full-text layout cost on
  each edit. Today we offload decorations above 300 KB and keep core-layer algorithms O(n); viewport-level
  layout virtualization remains open for evaluation.
