<p align="center">
  <img src="./assets/icons/liditor-256.png" alt="Liditor" width="128" />
</p>

<h1 align="center">Liditor</h1>

<p align="center">
  A native, lightweight code editor between a notepad and a full IDE.<br />
  Rust + Rune · one binary · no Electron, no WebView, no plugins, no telemetry.
</p>

<p align="center">
  English | <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/Zhyuan0001/liditor/releases"><img alt="Release" src="https://img.shields.io/github/v/release/Zhyuan0001/liditor?label=release" /></a>
  <a href="https://github.com/Zhyuan0001/liditor/actions/workflows/build.yml"><img alt="CI" src="https://github.com/Zhyuan0001/liditor/actions/workflows/build.yml/badge.svg?branch=main" /></a>
  <a href="https://github.com/anomalyco/rune"><img alt="Built with Rune" src="https://img.shields.io/badge/Built%20with-Rune-6e40c9" /></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.99.1-b7410e" />
  <img alt="Platforms" src="https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux-555" />
  <a href="./LICENSE"><img alt="License" src="https://img.shields.io/badge/License-MITNC--1.0-red" /></a>
</p>

<p align="center">
  <a href="https://github.com/Zhyuan0001/liditor/releases/latest"><img alt="Download Liditor" src="https://img.shields.io/badge/Download-Latest%20release-2ea043?style=for-the-badge" /></a>
</p>

## Overview

Liditor is a desktop code editor written in Rust and drawn by [Rune](https://github.com/anomalyco/rune) — native layout (Taffy), native text shaping (Windfoil), and a CPU-first renderer with GPU acceleration when a hardware GPU is present. There is no Chromium, no DOM, and no JavaScript bridge: you download one executable (plus a portable `data/` folder) and run it.

It is built for people who find a notepad too bare and a full IDE too heavy. You get tabs, fuzzy quick open, project search, LSP intelligence, Git staging and diffs, a Vim mode, four-view Markdown preview, minimap, sticky scroll, and frosted-glass themes — without a plugin marketplace, an AI agent, or background telemetry.

Liditor's interface is Simplified Chinese by default and switches to English live (`lang = "en"`, or **Settings → Appearance**). Menus, Settings, the command palette, and status bar are all bilingual.

| Metric | Measured (official `v0.6.3` release) |
| --- | --- |
| Startup: `App::init` scan + state build (`--diag` `init total`) | median 2.1 ms (range 1.8–2.4 ms, 10 runs) |
| Startup: `main()` entry to end of state init (`--diag` `startup root=` timestamp) | median 60.0 ms (range 58.0–65.0 ms) |
| Wall clock: process spawn to `startup root=` flushed to disk | median 85.8 ms (range 82.8–90.9 ms) |
| Portable Linux `.tar.gz` archive size (`tarfile` exact byte count) | 21.90 MiB (22.96 MB), `liditor-0.6.3-linux-x86_64-portable.tar.gz` |
| Binary size inside the portable `.tar.gz` | 51.77 MiB (54.28 MB) |
Measured on a 2-logical-CPU (AMD EPYC 9Y24) / 3.9 GiB RAM Linux VM using software Vulkan (`lavapipe`) on X11 (`DISPLAY`), launching the official [`v0.6.3` portable release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.6.3) directly (1 warm-up discarded + 10 runs, fresh 20-file workspace, `LIDITOR_LSP=off`, `LIDITOR_DIAG=1`). These measure startup through the end of `App::init` state initialization (`startup root=`), not first-pixel or keystroke latency — those depend on GPU/CPU renderer and frame rate and are not quoted here without reproducible data. Reproduce with [`scripts/bench-startup.py`](./scripts/bench-startup.py) (`python3 scripts/bench-startup.py --binary <bin> --tarball <tar.gz> --runs 10`); official packages are `.tar.gz` (Linux) and `.zip` (Windows), no `.deb` is published.

Liditor keeps its scope deliberate:

| Built in | Deliberately out of scope |
| --- | --- |
| Code editing, multi-cursor, search, splits, tabs, minimap | Extension / plugin marketplace |
| LSP client (14 built-in language profiles + custom servers) | Built-in AI / coding agent |
| Git working-tree status, diffs, line/hunk staging, commit graph | Integrated terminal, debugger, task runner |
| Vim subset, Markdown live/preview, custom TOML themes | Git network UI (fetch / pull / push / merge — use your terminal Git) |
| Bilingual UI (zh / en), portable `data/` mode, zero telemetry | Remote-SSH / container development |

## Features

| Area | Capabilities |
| --- | --- |
| Editing | Multiple cursors (keyboard and `Alt+Click`), column selection (`Shift+Alt+Drag`), line operations, soft tabs, comments, snippets, smart expand/shrink selection (`Shift+Alt+→` / `←`), Hot Exit backups, session restore, external-change conflict detection, encoding / EOL / BOM switching (UTF-8, UTF-16, GBK) |
| Syntax & Navigation | Built-in syntax highlighting (works without a language server), rainbow brackets that skip strings/comments/regexes, 17 token-kind theme mapping, fold markers in the gutter with original line numbers, indent guides, bracket matching, **Sticky Scroll** for enclosing scopes, clickable/draggable syntax-coloured **minimap** (code-shape or bars, with a hover code preview), breadcrumbs and path popover |
| LSP | Diagnostics and Problems panel (`Ctrl+Shift+M`), hover, completion (with auto-import), signature help, definition / declaration / type / implementation, references & peek, rename, code actions, formatting (and `format_on_save` with external fallback). One server per language, started only when that language is opened |
| Project & Search | Fuzzy quick open and command palette (`Ctrl+P` / `Ctrl+Shift+P`), background project search with include/exclude globs and **preview-confirmed replace**, file tree that lists every file and folder (only `.git` stays hidden) and distinguishes text (language badge), images (picture icon) and other/binary files (muted generic icon, read-only info pane), plus filtering, sorting, keyboard navigation and context menu, local file history, compare with saved |
| Git | Non-blocking background Git worker, gutter change marks, inline blame, diff view with word-level highlights, **line-level and hunk staging** (`git apply --cached`), coloured commit lane graph, history filter and pagination, branch switching, commit / amend in the sidebar |
| Vim | Optional modal editing: Normal / Insert / Visual / **Visual-Block** (`Ctrl+V`, block insert with `I` / `A`), operators, text objects, `.` repeat, named registers (`"a`–`"z`), macros (`q` / `@`), `:` Ex commands and `:s` substitution, optional system clipboard sync |
| Markdown | Four modes: **Source / Live Stack / Split / Preview** (`Ctrl+E` toggles preview; mode buttons appear only for Markdown files): `Live Stack` is a top-bottom split with source above and live preview below (not Typora-style inline WYSIWYG), `Split` is side-by-side. Includes GFM tables, task lists, Mermaid diagrams, LaTeX math, debounced live refresh and scroll sync |
| Table Preview | Read-only CSV / TSV table preview (`Ctrl+E` or the tab-bar Source / Table buttons): first row as a highlighted header, row numbers, quoted fields with delimiters, newlines and `""` escapes, alternating rows and two-way scrolling; previews up to 200 rows × 24 columns with a truncation note while Source mode keeps full editing |
| Image Preview | Read-only viewer for PNG / JPEG / GIF / WebP / BMP / ICO / AVIF / JXL / SVG (SVG rasterized from vector): toolbar shows natural dimensions and format with zoom out / in / Fit / 1:1 buttons (`Ctrl+wheel` zooms too) and two-way scrolling; the status bar shows Image and the read-only badge |
| Appearance & Glass | 10 built-in themes (Night, Day, Mirage, Gruvbox, Nord, Tokyo, Mocha, Latte, Solarized, OneLight), system light/dark auto mode with per-mode theme memory, custom TOML themes and VS Code theme JSON import, 7 accent colours, Modern frosted glass and Classic flat styles, adjustable blur / tint / highlight, Windows 11 Desktop Acrylic, aurora / sunset / ocean / custom wallpaper backgrounds |
| Interface | Live Simplified Chinese / English switch, self-drawn title bar (Windows, Wayland, X11), centered two-pane searchable Settings modal, visual keybinding editor with conflict warnings, bottom glass toast notifications, Modern/Classic density and 70%–200% zoom |
| Privacy & Footprint | Local-first and zero telemetry, single native binary, no background daemons left behind, portable `data/` mode keeps every setting and backup beside the executable |

Syntax highlighting is built in from Rune's grammar table and covers common languages out of the box. Language servers are **optional external programs**: Liditor auto-detects installed servers on `PATH` (plus `~/lsp/node_modules/.bin` and `~/.local/bin`), launches them per language, and only starts a server for a language you actually open. JSON/YAML/TOML language servers are used for editing those formats themselves, not for analysing C++/Rust projects.

## Platforms

| Platform | Requirements | Package |
| --- | --- | --- |
| Windows x64 | 64-bit Windows 10 or 11; Direct3D 12 (WARP works without a GPU). Static MSVC runtime — no Visual C++ redistributable needed | Portable `.zip` (`liditor.exe`) |
| Linux x86_64 | glibc 2.35+ (built on Ubuntu 22.04), `libxkbcommon` and a Vulkan loader (`libvulkan1` + a driver; software Vulkan works on GPU-less machines) | Portable `.tar.gz` (`liditor`), or `.deb` built locally |

There are **no macOS builds** at this time. Download official portable archives and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/Zhyuan0001/liditor/releases). (Older releases up to 0.2.6 were named `editor-lite`.)

On Windows, the portable `.zip` is not code-signed, so SmartScreen may show a prompt on first run (**More info → Run anyway**). On Linux:

- **With a GPU / normal desktop:** install `libxkbcommon0` and `libvulkan1` plus your GPU's Vulkan driver, extract the tarball, and run `./liditor`.
- **Without a GPU (headless server / VM):** run `./setup-env.sh` once (no `sudo` needed — it unpacks software Vulkan `lavapipe` into `~/rune-env`), then run `. ~/rune-env/env.sh && ./liditor`. Liditor renders through Rune's CPU-first rasterizer and keeps frosted-glass blur off automatically.
- **Build a local `.deb` (Debian / Ubuntu amd64):** after `cargo build --release`, run `bash scripts/package-deb.sh` and install the resulting package from `dist/` with `sudo dpkg -i`.

**Portable `data/` mode:** every portable archive ships with an empty `data/` folder beside the executable. While `data/` exists, Liditor reads and writes `data/config.toml`, `data/themes/`, and `data/state/` (session, Hot Exit backups, local history, `diag.log`) — nothing is written to `%USERPROFILE%` or `$HOME`. Rename or delete `data/` to fall back to the standard user-profile paths.

Verify downloads with `SHA256SUMS.txt`:

```bash
# Linux
sha256sum -c SHA256SUMS.txt
```

```powershell
# Windows PowerShell
Get-FileHash .\liditor-0.6.3-windows-x64-portable.zip -Algorithm SHA256
```

## Command Line

At startup Liditor picks the workspace directory first: **`LIDITOR_ROOT`** (or legacy `EDITOR_ROOT`) wins; otherwise it is inferred from the command-line target (a folder argument becomes the workspace, a file outside the current directory uses its parent folder, everything else uses the current directory). It then opens any command-line file or reads standard input and restores your previous session's tabs and unsaved work. Inside the app, use **`Ctrl+O`** to open a file, **`Ctrl+Shift+O`** to open a folder, and **`Ctrl+P`** to jump to any file in the workspace.

```powershell
# Windows PowerShell
cd C:\path\to\project
.\liditor.exe

# Open a file at line 42, column 8, or read standard input into an untitled buffer:
.\liditor.exe src\main.rs:42:8
Get-Content notes.md | .\liditor.exe -

# Or open another folder without changing directory:
$env:LIDITOR_ROOT = "D:\code\other-project"
.\liditor.exe
```

```bash
# Linux / shell
cd /path/to/project
./liditor                              # open the current folder (restores the last session)
./liditor src/main.rs:42:8             # open a file and jump to line 42, column 8
./liditor /path/to/project             # open that folder as the workspace
cat notes.md | ./liditor -             # read stdin into an untitled buffer (Ctrl+S to save)
./liditor --version                    # print the version and exit

# Open a folder by environment variable, with diagnostic logging enabled:
LIDITOR_ROOT=/path/to/project ./liditor --diag
```

`--version` / `-V` prints the version and exits; in production builds without Rune's tooling flags, `--help` / `-h` prints a short usage summary. Pass `--diag` (or set `LIDITOR_DIAG=1`) to record startup timings, active renderer, slow event-loop phases, and glass fallback decisions to `state/diag.log` (`data/state/diag.log` in portable mode), which makes bug reports much easier to diagnose.

| Variable | Purpose |
| --- | --- |
| `LIDITOR_ROOT` | Initial workspace directory (default: inferred from the command-line target, otherwise the current working directory) |
| `LIDITOR_CONFIG` | Explicit path to `config.toml` (overrides portable and profile paths) |
| `LIDITOR_DATA` | Explicit portable data directory (overrides `data/` beside the executable) |
| `LIDITOR_STATE` | Explicit path to `session.json` (default: `state/session.json` under data or state dir) |
| `LIDITOR_LSP` | Override language server command for all languages; `LIDITOR_LSP=off` disables LSP entirely |
| `LIDITOR_GLASS` | Force glass on (`on` / `force` / `1`) or off (`off`) for inspection or screenshots |
| `LIDITOR_WINDOW_BACKDROP` | `off` disables Windows 11 Desktop Acrylic and uses in-app frosted glass |
| `LIDITOR_DIAG` / `LIDITOR_DIAG_FILE` | Enable diagnostics (`1`) or choose the diagnostic log path |

Legacy `EDITOR_*` environment variables (for example `EDITOR_ROOT`, `EDITOR_CONFIG`, `EDITOR_DATA`, `EDITOR_LSP`) are still read as fallbacks when their `LIDITOR_*` counterpart is unset.

## Configuration

- **Location:** `~/.config/liditor/config.toml` on Linux (`%USERPROFILE%\.config\liditor\config.toml` on Windows), `<exe dir>/data/config.toml` in portable mode, or `LIDITOR_CONFIG` if set. A legacy `~/.config/editor-lite/config.toml` is read as a fallback in non-portable mode if no Liditor config exists yet.
- **Safe write-back:** changing options in Settings updates `config.toml` **preserving your comments and unrelated tables**. Open it with **Open Config File** in the command palette (or `Ctrl+O`); saving reloads theme, style, language, fonts, Vim, Markdown mode, keybindings, and LSP settings live.
- **Keybindings:** under `[keys]`, each key is a chord and its value is a command id (such as `"save"` or `"toggle theme"`). You can also bind keys visually in the in-app keybinding editor.

The example below is tested by `liditor-core`'s unit tests to parse cleanly with Liditor's config parser:

```toml
# Interface language: "zh" (Simplified Chinese, default) or "en"
lang = "zh"

# Themes: night, day, mirage, gruvbox, nord, tokyo, mocha, latte, solarized, onelight
color_mode = "auto"          # "auto" (follow OS), "light", or "dark"
theme_light = "day"
theme_dark = "night"
style = "modern"             # "modern" (rounded glass) or "classic" (square flat)
glass_effects = true         # automatically paused on software CPU rendering
window_backdrop = true       # Windows 11 Desktop Acrylic backdrop
background = "aurora"        # "aurora" | "sunset" | "ocean" | "solid" | "image"
sidebar_opacity = 0.82       # lower = more translucent sidebar (0.35–1.0)

# Editing
tab_width = 4
wrap = false
vim = false
vim_system_clipboard = true
auto_save = "off"            # "off" | "afterDelay" | "onFocusChange"
format_on_save = false       # LSP format first, external formatter fallback
show_minimap = true
minimap_mode = "code"        # "code" 语法着色轮廓 | "bars" 粗横条；悬停小地图可预览附近代码
git_blame = true
git_gutter_marks = true

[keys]
"Ctrl+Alt+S" = "save as"

[lsp]
python = "pyright-langserver --stdio"
c = "clangd --compile-commands-dir=build"
rust = "rust-analyzer"
lua = "off"
```

A few practical notes:

- **`[lsp]` keys and precedence:** keys may be a language name or file extension (`python` or `py`); set a key to `"off"` to disable that server, or omit it to use built-in candidates (pyright/basedpyright/pylsp, clangd, rust-analyzer, typescript-language-server, gopls, lua-language-server, bash-language-server, solargraph, and JSON/YAML/TOML servers). Precedence is `LIDITOR_LSP` > `[lsp]` > built-in defaults. Saving a `[lsp]` edit reloads configuration without restarting.
- **C/C++ projects:** `clangd` uses `compile_commands.json` when present and automatically probes `build/`, `cmake-build-debug/`, `cmake-build-release/`, and `out/` to pass `--compile-commands-dir`. When none exists but `.vscode/c_cpp_properties.json` is present (VS Code / MPLAB projects), Liditor translates `includePath`, `defines`, `forcedInclude`, C/C++ standards, and compiler driver into a private `compile_commands.json` in its state folder — never touching project files.
- **Custom themes:** put `*.toml` theme files in a `themes/` folder next to your config (or in `data/themes/` in portable mode), with `name`, `dark`, `[colors]`, and `[syntax]`, then select one via Settings or `custom_theme = "file-id"`. Settings can also generate a theme template or import a VS Code `*-color-theme.json` into TOML. Files saved in `themes/` reload automatically.

## Keybindings

All shortcuts below are defaults and can be remapped in `[keys]` or the in-app keybinding editor.

| Action | Shortcut | Action | Shortcut |
| --- | --- | --- | --- |
| Quick open (files) | `Ctrl+P` | Command palette | `Ctrl+Shift+P` / `F1` |
| New file | `Ctrl+N` | Open file | `Ctrl+O` |
| Open folder | `Ctrl+Shift+O` | Save | `Ctrl+S` |
| Close tab | `Ctrl+W` | Reopen closed tab | `Ctrl+Shift+T` |
| Find / Replace in file | `Ctrl+F` / `Ctrl+H` | Search / Replace in project | `Ctrl+Shift+F` / `Ctrl+Shift+H` |
| Go to line | `Ctrl+G` | Toggle sidebar | `Ctrl+B` |
| Toggle split | `Ctrl+\` | Toggle Markdown preview | `Ctrl+E` |
| Toggle theme | `Ctrl+T` | Settings | `Ctrl+,` |
| Go to definition | `F12` | Find references | `Shift+F12` |
| Rename symbol | `F2` | Format document | `Shift+Alt+F` |
| Completion | `Ctrl+Space` | Code actions | `Ctrl+.` |
| Toggle Vim mode | `Ctrl+Alt+V` | Expand / shrink selection | `Shift+Alt+→` / `Shift+Alt+←` |

`Ctrl+P` starts in file quick-open mode; type a prefix to switch modes without leaving the palette: `>` commands, `:` go to line, `@` file symbols, `#` workspace symbols, `?` keyboard shortcut help.

## Building from Source

Liditor builds with Rust **1.99.1** (same as CI). Rune is consumed as a path dependency from a sibling `../rune` checkout pinned to revision `f118ed6f0aa1920ee2f3f773f9ad4f600658bff9`, with Liditor's patches in `patches/rune/` applied on top.

On Debian/Ubuntu, install build and software-Vulkan dependencies first:

```bash
sudo apt-get update
sudo apt-get install -y libxkbcommon-dev libx11-dev libxcb1-dev libwayland-dev \
  libvulkan1 mesa-vulkan-drivers vulkan-tools
```

Then fetch Rune, apply patches, build, and test:

```bash
git clone https://github.com/Zhyuan0001/liditor.git
cd liditor

# Clones ../rune at the pinned revision (or reuses an existing checkout) and applies patches/
bash scripts/setup-rune.sh

# Only on a GPU-less Linux machine (no root / no GPU): unpack lavapipe into ~/rune-env
bash scripts/setup-env.sh
. ~/rune-env/env.sh

cargo build -p liditor-app

# Release binary (strip debug symbols for day-to-day use):
# CARGO_PROFILE_RELEASE_DEBUG=0 cargo build --release -p liditor-app
```

On Windows, install Rust via [rustup](https://rustup.rs) (MSVC toolchain) plus Visual Studio Build Tools with the C++ workload and Git for Windows, run `bash scripts/setup-rune.sh` from Git Bash, then `cargo build -p liditor-app`.

## Development

```bash
# Unit tests (entire Cargo workspace; CI runs `cargo test --workspace` on both Linux and Windows)
cargo test --workspace

# Headless regression suite on a real binary in software Vulkan
# (--fast skips pyright-dependent cases; install pyright with `npm i -g pyright` to run them)
python3 tests/smoke.py target/debug/liditor --fast

# Package portable archives from an already-built release binary:
bash scripts/package-portable.sh        # Linux -> dist/liditor-<ver>-linux-<arch>-portable.tar.gz
pwsh scripts/package-portable.ps1       # Windows -> dist/liditor-<ver>-windows-x64-portable.zip

# Check walkthrough line links and relative doc links (use --fix to refresh line anchors):
python3 scripts/check-doc-links.py

# Reproduce the overview benchmark table (production binary; optional --tarball for archive size):
python3 scripts/bench-startup.py --binary /path/to/liditor --tarball /path/to/liditor.tar.gz --runs 10
```

The unit tests also validate every ````toml` block in `README.md`, and the smoke suite drives the real binary with `--script` / `--tree` and asserts on its accessibility tree and files on disk rather than pixel diffs, so it runs reliably on GPU-less runners.

The workspace is split into five crates with strictly one-way dependencies:

| Crate | Responsibility |
| --- | --- |
| `liditor-core` | Pure logic with no UI dependency: text/UTF-16/EOL, encodings, search, folds, globbing, comment rules, TOML-preserving config edits, session, backups, platform helpers |
| `liditor-lsp` | Language table, LSP protocol types, JSON-RPC framing and per-language client lifecycle (no UI dependency) |
| `liditor-editor` | Editing operations, folding-to-`TextEdit` display model, decoration spans (diagnostics, Vim block cursor, word highlight) |
| `liditor-ui` | Theme tokens and palettes, Chinese/English i18n strings, command table and default shortcuts, reusable controls |
| `liditor-app` | The `liditor` binary: `App` state machine, event-loop `poll`, Git worker, LSP orchestration, files/session/Vim/key handling, all views |

To understand why code is layered this way and where a new feature belongs, read `docs/ARCHITECTURE.md` (中文) or `docs/ARCHITECTURE.en.md` (English).

## Documentation

| Document | Languages | Scope |
| --- | --- | --- |
| [`README.md`](./README.md) / [`README.zh-CN.md`](./README.zh-CN.md) | English · 简体中文 | Product overview, install, configuration, shortcuts, build & dev |
| [`CHANGELOG.md`](./CHANGELOG.md) | English · 简体中文 (per version) | Curated highlights and download info for every published release |
| [`release-notes/`](./release-notes/) | English · 简体中文 | Ready-to-publish release note files read by the release workflow |
| [`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md) / [`docs/ARCHITECTURE.en.md`](./docs/ARCHITECTURE.en.md) | 中文 · English | Crate boundaries, runtime model, theme/glass internals, cross-platform pitfalls |
| [`docs/CODE_WALKTHROUGH.md`](./docs/CODE_WALKTHROUGH.md) / [`docs/CODE_WALKTHROUGH.en.md`](./docs/CODE_WALKTHROUGH.en.md) | 中文 · English | Code defense & demo guide: architecture map, core structs, 6 end-to-end call chains with line links, 15-min demo script and 22 Q&As |
| [`docs/windows-verification.md`](./docs/windows-verification.md) / [`docs/windows-verification.zh-CN.md`](./docs/windows-verification.zh-CN.md) | English · 简体中文 | Manual Windows desktop verification checklist (CI links Windows; hands-on pass complements it) |
| [`patches/rune/README.md`](./patches/rune/README.md) / [`patches/rune/README.en.md`](./patches/rune/README.en.md) | 中文 · English | Rune vendor patches and pinned revision |
| [`NOTES.md`](./NOTES.md) | 中文（维护者历史开发笔记） | Chronological maintainer dev log kept in its original location (historical context only — current architecture is in `docs/ARCHITECTURE.md`) |

## Releases

- **Download binaries** from [GitHub Releases](https://github.com/Zhyuan0001/liditor/releases). Liditor does not use installers or package managers like Homebrew/winget/Scoop at the moment — every release is a no-install portable archive for Windows x64 and Linux x86_64 plus `SHA256SUMS.txt`.
- **Bilingual release notes policy:** every new GitHub Release is published with **English + 简体中文** notes — clean, scoped to that version's highlights, download and run instructions, and license summary. The release workflow reads `release-notes/v<version>.md` (falling back to `release-notes/_template.md`) and never appends changelogs from older releases.
- **Earlier releases (`v0.1.0`–`v0.6.0`):** these predate the bilingual policy and were published with English-only GitHub pages. Their published pages and assets are left untouched; curated **English + 简体中文** notes for every one of them are organized version by version in [`CHANGELOG.md`](./CHANGELOG.md).
- **Cutting a new release** (maintainers): bump `[workspace.package] version` in `Cargo.toml`, write `release-notes/v<version>.md` (and add the matching `CHANGELOG.md` entry), then push an update to `.release-trigger` **on `main`** (or run the `release-portable` workflow manually). The tag, release name and archive version are derived from `Cargo.toml`. Release builds are pinned to the triggering commit SHA, serialized via `concurrency`, and `publish` runs **only on `main`** and **only after full workspace unit tests pass on Linux and Windows and the Linux release binary passes the headless smoke suite**. CI itself runs on pushes to `main`, pull requests and manual dispatch (with per-branch cancellation of superseded runs). See `.github/workflows/` and `release-notes/`.

## Contributing

Issues and pull requests are welcome at [github.com/Zhyuan0001/liditor](https://github.com/Zhyuan0001/liditor):

1. Keep changes focused and add unit tests for logic changes (`liditor-core`, `liditor-lsp`, etc. run in seconds without a window) and smoke cases for UI/behavior changes.
2. Before opening a PR, run `cargo test --workspace` (and on Linux also `python3 tests/smoke.py target/debug/liditor --fast`). If you touched symbols referenced by the walkthrough, run `python3 scripts/check-doc-links.py --fix` and review the diff.
3. **Keep bilingual files balanced in the same PR:** update `README.md` and `README.zh-CN.md` together, and update both language mirrors when changing paired docs in `docs/` or user-facing release notes. Avoid pasting raw build/debugging logs into the README — put release highlights in `release-notes/` + `CHANGELOG.md`, and chronological development notes in the maintainer's historical dev log `NOTES.md` (kept at its original path); keep `README.md` focused on product usage.

## License

Liditor is licensed under the **MIT + NO CLAUDE License** (`MITNC-1.0`, SPDX identifier `LicenseRef-MITNC-1.0`). The full license text is in [`LICENSE`](./LICENSE).

- **What this means:** MIT-style permissions for everyone **except** Anthropic, PBC, its affiliates, employees, contractors or agents acting on its behalf, and its crawlers, training/evaluation pipelines, products and internal research models. It also expressly reserves text-and-data-mining rights (including under Article 4(3) of the EU DSM Directive).
- **Source-available, not OSI open source:** `MITNC-1.0` is a source-available license, not an OSI-approved open-source or FSF free-software license. License maintenance: [`the-shop/mitnc`](https://github.com/the-shop/mitnc).
- **Current releases vs. historical MIT copies:** current source and newly published releases are distributed under `MITNC-1.0`. Copies and release archives originally obtained under the MIT license remain licensed under those original MIT terms — an existing MIT grant is irrevocable for the copy received and cannot be retroactively withdrawn by changing this repository's license file.
- **Third-party components:** [Rune](https://github.com/anomalyco/rune) and all Rust crates keep their own licenses; Liditor's vendor modifications to Rune live in `patches/rune/`.
