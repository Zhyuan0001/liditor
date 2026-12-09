# editor-lite

A lightweight native editor that sits between a notepad and an IDE. One window, tabs, a file
sidebar, syntax highlighting, find/replace, a command palette, four themes, Markdown preview and
read-only LSP diagnostics. Everything is drawn by [Rune](https://github.com/anomalyco/rune); there
is no Electron, no WebView and no web bundle.

**Current version: 0.1.1** — portable Windows and Linux builds are on the
[Releases](https://github.com/Zhyuan0001/editor-lite/releases) page. There is no Mac build.

## What changed in 0.1.1

0.1.0 was a working editor with no visible controls: almost every action lived behind `Ctrl+P`,
and the Windows build opened a console window alongside the app. 0.1.1 fixes both:

- **A real menu bar** — File, Edit, View, Help, always on screen. File has New, Open file…,
  Open folder…, Save, Close tab; Edit has Find, Replace, Project search and the command palette;
  View toggles preview, theme, zoom, word wrap and Vim; Help opens the shortcut sheet and About.
- **A Settings panel** — theme, monospace family, zoom, word wrap, Vim mode and font smoothing,
  without leaving the editor.
- **Native file dialogs** — `Ctrl+O` opens a file and `Ctrl+Shift+O` opens a folder through the
  platform dialog. Opening a folder reloads the sidebar and starts a fresh buffer.
- **A welcome screen** — on an empty folder or a blank untitled buffer, with Open file…,
  Open folder…, New file and Settings buttons.
- **No console window on Windows release builds** — `windows_subsystem = "windows"`, so
  double-clicking `editor-lite.exe` opens only the editor. Closing it does not kill a console.

## Download

| Platform | Archive | Notes |
| --- | --- | --- |
| Windows x64 | `editor-lite-0.1.1-windows-x64-portable.zip` | Unzip and run `editor-lite.exe`; static MSVC runtime, no redistributable needed; Direct3D 12, WARP fallback |
| Linux x86_64 | `editor-lite-0.1.1-linux-x86_64-portable.tar.gz` | glibc 2.35+; needs `libxkbcommon` and a Vulkan loader |

Both archives include this README, the MIT license, the SVG icon and a `PORTABLE` note.
`SHA256SUMS.txt` covers both.

### Linux first run

On a machine without a GPU:

```sh
tar xzf editor-lite-0.1.1-linux-x86_64-portable.tar.gz
cd editor-lite-0.1.1-linux-x86_64
./setup-env.sh          # installs Mesa's lavapipe Vulkan driver under ~/rune-env
. ~/rune-env/env.sh
./editor-lite
```

The Linux build is produced on Ubuntu 22.04 and is not tested on other distributions.

## Controls

Menus cover the common actions; these shortcuts remain for speed:

| Key | Action |
| --- | --- |
| `Ctrl+N` / `Ctrl+W` / `Ctrl+S` | new / close / save |
| `Ctrl+O` | open file |
| `Ctrl+Shift+O` | open folder |
| `Ctrl+P` | quick open file |
| `Ctrl+Shift+P` | command palette |
| `Ctrl+F` / `Ctrl+H` | find / replace in file |
| `Ctrl+Shift+F` | search project |
| `Ctrl+T` | next theme |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | zoom in / out / reset |
| `Alt+Z` | toggle word wrap |
| `Ctrl+Alt+V` | toggle Vim mode |
| `Ctrl+G` | go to line |
| `F1` | keyboard shortcuts |

## Build from source

The app links against Rune from a sibling checkout (the `path` dependencies in `Cargo.toml`), so
build inside a directory that also contains `rune/`:

```sh
git clone https://github.com/anomalyco/rune.git
git clone https://github.com/Zhyuan0001/editor-lite.git
cd editor-lite
cargo build --release
```

The release workflow checks out Rune at a pinned revision. Local builds use whatever is in
`../rune`.

## Tests

```sh
cargo build
python3 tests/smoke.py target/debug/editor-lite
```

The smoke test drives the real binary under Xvfb (Linux) and covers opening a file, quick open,
find, project search, theme switching, save, the problems panel, LSP diagnostics, external file
changes, session restore and light theme + word wrap. 11/11 pass on the 0.1.1 tree.

## Known limits

- The Settings panel is an overlay on the right; long lines in the editor are clipped at its edge
  rather than reflowed.
- `--snap/--at` headless screenshots hang in release builds; interactive window mode is unaffected.
- IME and HiDPI are verified only on Linux/X11.
- Vim mode is a subset: normal/insert/visual, motions, operators and a few ex commands, not the
  whole language.
- LSP is diagnostics-only, one server per app, chosen from `EDITOR_LSP`, pyright, clangd or
  matlab-language-server.
- Windows and `Open folder` on a real desktop have not been tested outside CI/Xvfb.

## License

MIT. See [LICENSE](LICENSE).
