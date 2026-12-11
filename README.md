# editor-lite

A lightweight native editor that sits between a notepad and an IDE. One window, tabs, a lazy
file tree, syntax highlighting, find/replace with case/word/regex switches, project search,
encoding/EOL/BOM handling, a real command palette, four themes, Markdown preview, read-only
LSP (diagnostics, hover, completion, go-to-definition) and a Vim subset with operators and
text objects. Everything is drawn by [Rune](https://github.com/anomalyco/rune); there is no
Electron, no WebView and no web bundle.

**Current version: 0.2.6** — portable Windows and Linux builds are on the
[Releases](https://github.com/Zhyuan0001/editor-lite/releases) page. There is no Mac build.

## What changed in 0.2.0 / 0.2.1 / 0.2.2 / 0.2.3

0.1.1 made the editor visible: menu bar, Settings, native file/folder dialogs and a Windows
GUI subsystem. 0.2.0 closes the gaps between that prototype and an editor you can use every
day instead of Notepad or an early VS Code.

- **Files** — Save As (`Ctrl+Shift+S`), Save As for untitled buffers, encoding/EOL/BOM in the
  status bar, EOL/BOM conversion, non-UTF-8 files open read-only with a clear badge, external
  modification detection on dirty buffers, and `.gitignore`-aware project search with a 2 MB
  per-file ceiling.
- **Search** — `Aa` case, `ab` whole word and `.*` regex switches in both in-file find and
  project search; invalid regexes fail quietly instead of crashing.
- **Command palette** — real fuzzy scoring with highlighted matched characters, no 40-item
  truncation.
- **File tree** — lazy expansion (only expanded directories are read), `+f` new file, `+d`
  new directory, rename and delete with a second confirmation. Refresh after every write.
- **Session** — restore open buffers, cursor, EOL/BOM and dirty buffers from a crash; dirty
  documents are backed up to `backups/*.bak` and restored marked dirty (Hot Exit).
- **LSP** — incremental `didChange` ranges, diagnostics for the whole file, a scrollable
  PROBLEMS panel with no six-item cap, `F12` definition and `Alt+Left/Right` back/forward
  stack, `Ctrl+K` hover, `Ctrl+Space` completion, and a language-server command map from
  `~/.config/editor-lite/config.toml` (`[lsp]`).
- **Markdown** — 180 ms debounced preview, per-heading section render cache and caret-follow
  scrolling; no full re-render on every keystroke.
- **Editing** — line move/duplicate (`Alt+Up/Down`, `Shift+Alt+Down`), select-next-occurrence
  (`Ctrl+D`), left/right split (`Ctrl+\`), soft tabs with a configurable width.
- **Vim** — operators `d/y/c` with motions and text objects (`ciw`, `da"`, `yi(`, …), `.`
  repeat, `dd`/`3dd`, `:%s/old/new/g`, `:s/…`, `:e file`, `:bn`/`:bp`, and yanks copied to the
  system clipboard; `Ctrl+Shift+V` pastes the system clipboard in insert mode.
- **Configuration** — external `~/.config/editor-lite/config.toml` for language, theme, font,
  zoom, wrap, Vim, system-clipboard yanks, tab width, `[keys]` shortcut overrides and a `[lsp]`
  table naming one server per language. `EDITOR_CONFIG=/path/to/config.toml` overrides the
  location.
- **Build** — `build.rs` exists only to embed `assets/icon.ico` in the Windows executable; on other platforms it does nothing. `src/main.rs` is a normal, committed source file.
- **0.2.1** — Settings exposes soft-tab width (2/4/8), the font list wraps to two rows instead of clipping the fifth family, View has a Problems-panel toggle, File has Reload from disk and Edit has Go to line.
- **0.2.2** — the interface can switch between English and Simplified Chinese in Settings (no restart). Menus, Settings, welcome screen, keyboard-shortcut panel and status bar are translated; the choice is written to `config.toml` as `lang = "zh"` or `lang = "en"`. Code language detection stays automatic.
- **0.2.3** — command-palette names and search now have Chinese labels/aliases, and `tests/smoke.py` grows from 11 to 13 cases covering the live language switch and Chinese command search.
- **0.2.4** — one language server per language instead of one for the whole window: a `.py` file
  gets pyright, a `.c` file gets clangd, and both can run at once. A language is off until its
  first file opens, `python = "off"` in `[lsp]` turns one off, and the command line there is
  passed through verbatim (`c = "clangd --compile-commands-dir=build"`). Servers are found on
  `PATH`, in `~/lsp/node_modules/.bin` and in `~/.local/bin`, and npm's `.cmd` shims are launched
  through `cmd /c` so they work on Windows. The handshake now announces the opened folder as the
  workspace, so clangd and rust-analyzer index the project; requests a server sends back
  (`workspace/configuration`) are answered instead of ignored. **Adds** a `server info` palette
  command. `src/main.rs` (5,156 lines) is split into topic modules under `src/`: `app`, `config`, `fs`, `keys`, `lsp`, `menu`, `search`, `session`, `ui`, `vim`. Fixes found while writing tests: `vim = true` in `config.toml` now starts in normal mode (it used to be read and ignored); letters typed into the `:` line, the find bar or the palette are no longer also run as normal-mode commands (`:%s/a/b/` used to lose the focus at `/`, and a path containing `dd` deleted a line); with the caret in the editor, `Alt+Left/Right` (back/forward) and `Alt+Up/Down` (move line) now reach the editor's own commands instead of moving the caret one word or one line as the text widget does by default; `Ctrl+Space` (completion) works, since a space press never used to match its shortcut; the caret stays at the start of a line moved down with `Alt+Down`; on Windows, where `HOME` is not set, the config, the session and the backups now fall back to `%USERPROFILE%`. `tests/smoke.py` grows to 26 cases (regex find, Vim config/text objects/`:%s`, split, Hot Exit, F12, back after F12, hover, completion, move line, incremental diagnostics). A Windows desktop checklist is in `docs/windows-verification.md`.

- **0.2.5** — the chrome stops feeling hand-rolled. File/Edit/View/Help open real drop-down
  menus that float over the editor: label left, shortcut right, a hairline between groups, hover
  on every row, `Esc` or a click elsewhere closes them, and moving along the bar switches menus
  the way VS Code does. The binary carries the app icon in its PE resources, so Explorer and the
  taskbar show the orange "e" instead of a blank page. Markdown preview follows the buffer while
  you type (180 ms debounce) instead of waiting for a tab switch, and its splitter drags between
  20% and 75% of the window; the left half stays editable. The command palette is a dimmed
  overlay pinned near the top with right-aligned shortcuts, the Settings chips answer the
  pointer, and the portable archives now hold just the binary, `README.txt` and `LICENSE.txt`.
  `tests/smoke.py` grows to 36 cases (menu rows and shortcuts, `Esc`, a real click outside,
  menu switching, preview refresh while typing).
- **0.2.6** — 0.2.5 shipped with the scrim behind an open menu unpainted, and Rune does not
  hit-test an element with no fill, so a click on the editor left the menu open (and moved the
  caret under it). The scrim now carries a 0.1% wash; a coordinate click in the editor closes
  the menu, which is what the new smoke case asserts. Nothing else changes.

## Download

| Platform | Archive | Notes |
| --- | --- | --- |
| Windows x64 | `editor-lite-0.2.6-windows-x64-portable.zip` | Static MSVC runtime, no redistributable; Direct3D 12 or WARP. |
| Linux x86_64 | `editor-lite-0.2.6-linux-x86_64-portable.tar.gz` | Ubuntu 22.04/glibc 2.35+, Vulkan loader; `setup-env.sh` for GPU-less boxes. |

`SHA256SUMS.txt` covers both. Unzip/untar and run `editor-lite.exe` or `editor-lite`; there is
no installer and no registry write.

## Keyboard

`Ctrl+P` palette · `Ctrl+O` open file · `Ctrl+Shift+O` open folder · `Ctrl+S` save ·
`Ctrl+Shift+S` save as · `Ctrl+F` find · `Ctrl+H` replace · `Ctrl+Shift+F` project search ·
`Ctrl+G` go to line · `F12` definition · `Ctrl+K` hover · `Ctrl+Space` completion ·
`Alt+Left/Right` back/forward · `Ctrl+\` split · `Ctrl+D` next occurrence ·
`Alt+Up/Down` move line · `Shift+Alt+Down` duplicate line · `Ctrl+Shift+V` paste.

## Configuration

```toml
theme = "nocturne"      # nocturne | daylight | sepia | ink
font = "JetBrains Mono"
zoom = 1.0
wrap = false
vim = false
vim_system_clipboard = true
tab_width = 4

[keys]
"Ctrl+Alt+S" = "save as"

[lsp]
python = "pyright-langserver --stdio"
c = "clangd --compile-commands-dir=build"
rust = "rust-analyzer"
lua = "off"
```

The `[lsp]` key is a language name or one of its extensions (`py` still works). Listed means
enabled: with no entry the built-in candidates are tried (`pyright-langserver`,
`basedpyright-langserver`, `pylsp` for Python; `clangd` for C and C++; `rust-analyzer` for Rust;
`typescript-language-server`, `gopls`, `lua-language-server`, `bash-language-server`,
`solargraph` for the rest), and `off` turns that language's server off entirely. Only languages
you open a file for are started. Arguments are passed through unchanged, which is how a large
project is pointed at its build: clangd reads `compile_commands.json` from the file's folder and
its parents, or from the directory named by `--compile-commands-dir`; rust-analyzer finds
`Cargo.toml` on its own. `EDITOR_LSP` still overrides every language, and `EDITOR_LSP=off`
turns all of them off.

Unknown keys are ignored; a missing file means defaults. Editing commands available in
`[keys]` are the palette command names (`save`, `save as`, `find in file`, `replace in file`,
`search project`, `go to definition`, `hover info`, `completion`, `toggle theme`,
`toggle word wrap`, `problems panel`, `go to line`, `split editor`, …).

The file is read from `~/.config/editor-lite/config.toml` (`%USERPROFILE%\.config\editor-lite\config.toml`
on Windows). The session and the Hot Exit backups go to `~/.local/state/editor-lite/`, under
the same home directory.

## Limits

- LSP is read-only: diagnostics, hover, completion and definitions; no rename, code actions or
  workspace edits.
- No plugins, extension marketplace, terminal, debugger or Git panel.
- Session restores the cursor but not an exact pixel scroll offset (the text widget exposes no
  scroll position).
- Vim covers common normal-mode operators and text objects, not registers, macros or
  visual-block mode.
- IME and HiDPI have only been verified on Linux/X11; Windows launch is verified in CI by
  linking, not by a physical desktop run. `docs/windows-verification.md` lists the checks to
  make by hand on a Windows desktop before a release.

## Build

The Rune checkout must sit next to this repository at the revision pinned in `Cargo.toml`
(`../rune`). On Linux with a GPU-less host:

```sh
git clone https://github.com/anomalyco/rune.git ../rune
git -C ../rune checkout f118ed6f0aa1920ee2f3f773f9ad4f600658bff9
source ~/rune-env/env.sh      # Vulkan loader + lavapipe on a GPU-less box
cargo build
python3 tests/smoke.py target/debug/editor-lite          # all 36 cases, about 64 minutes
python3 tests/smoke.py target/debug/editor-lite --fast   # the 28 cases that run without pyright
```

The eight pyright cases take three to four minutes each on a GPU-less box; the four routing
cases run against `tests/fake_lsp.py` instead, so `--fast` still covers the multi-language
code. Use `--fast` while iterating and `--only=split` to run the cases whose name contains a
word. The
smoke suite drives the **debug** binary; the release build's headless `--tree` path blocks.

The source is one crate split by topic; `src/main.rs` lists the modules and what each holds.

`EDITOR_ROOT=/path cargo run` opens a folder; `-- --tree out.json --at 1.5` dumps the
accessibility tree headlessly and exits. `cargo build --release` for a portable binary.

## License

MIT.
