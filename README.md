# editor-lite

A lightweight native editor that sits between a notepad and an IDE. One window, tabs, a lazy
file tree, syntax highlighting, find/replace with case/word/regex switches, project search,
encoding/EOL/BOM handling, a real command palette, four themes, Markdown preview, read-only
LSP (diagnostics, hover, completion, go-to-definition) and a Vim subset with operators and
text objects. Everything is drawn by [Rune](https://github.com/anomalyco/rune); there is no
Electron, no WebView and no web bundle.

**Current version: 0.2.3** — portable Windows and Linux builds are on the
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
  zoom, wrap, Vim, system-clipboard yanks, tab width, `[keys]` shortcut overrides and `[lsp]`
  extension→command mapping. `EDITOR_CONFIG=/path/to/config.toml` overrides the location.
- **Build** — no `build.rs`; `src/main.rs` is a normal, committed source file.
- **0.2.1** — Settings exposes soft-tab width (2/4/8), the font list wraps to two rows instead of clipping the fifth family, View has a Problems-panel toggle, File has Reload from disk and Edit has Go to line.
- **0.2.2** — the interface can switch between English and Simplified Chinese in Settings (no restart). Menus, Settings, welcome screen, keyboard-shortcut panel and status bar are translated; the choice is written to `config.toml` as `lang = "zh"` or `lang = "en"`. Code language detection stays automatic.
- **0.2.3** — command-palette names and search now have Chinese labels/aliases, and `tests/smoke.py` grows from 11 to 13 cases covering the live language switch and Chinese command search.

## Download

| Platform | Archive | Notes |
| --- | --- | --- |
| Windows x64 | `editor-lite-0.2.3-windows-x64-portable.zip` | Static MSVC runtime, no redistributable; Direct3D 12 or WARP. |
| Linux x86_64 | `editor-lite-0.2.3-linux-x86_64-portable.tar.gz` | Ubuntu 22.04/glibc 2.35+, Vulkan loader; `setup-env.sh` for GPU-less boxes. |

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
py = "pyright-langserver --stdio"
rs = "rust-analyzer"
```

Unknown keys are ignored; a missing file means defaults. Editing commands available in
`[keys]` are the palette command names (`save`, `save as`, `find in file`, `replace in file`,
`search project`, `go to definition`, `hover info`, `completion`, `toggle theme`,
`toggle word wrap`, `problems panel`, `go to line`, `split editor`, …).

## Limits

- LSP is read-only: diagnostics, hover, completion and definitions; no rename, code actions or
  workspace edits.
- No plugins, extension marketplace, terminal, debugger or Git panel.
- Session restores the cursor but not an exact pixel scroll offset (the text widget exposes no
  scroll position).
- Vim covers common normal-mode operators and text objects, not registers, macros or
  visual-block mode.
- IME and HiDPI have only been verified on Linux/X11; Windows launch is verified in CI by
  linking, not by a physical desktop run.

## Build

The Rune checkout must sit next to this repository at the revision pinned in `Cargo.toml`
(`../rune`). On Linux with a GPU-less host:

```sh
git clone https://github.com/anomalyco/rune.git ../rune
git -C ../rune checkout f118ed6f0aa1920ee2f3f773f9ad4f600658bff9
source ~/rune-env/env.sh      # Vulkan loader + lavapipe on a GPU-less box
cargo build
python3 tests/smoke.py target/debug/editor-lite
```

`EDITOR_ROOT=/path cargo run` opens a folder; `-- --tree out.json --at 1.5` dumps the
accessibility tree headlessly and exits. `cargo build --release` for a portable binary.

## License

MIT.
