# Windows verification checklist

CI only checks that the Windows build links. Nothing has been run on a real Windows desktop
since 0.2.2, so each release needs this pass by hand. It takes about 20 minutes with the
portable zip from the Releases page.

Where the editor keeps its files on Windows:

| What | Path |
| --- | --- |
| Settings | `%USERPROFILE%\.config\liditor\config.toml` |
| Session (tabs, carets) | `%USERPROFILE%\.local\state\liditor\session.json` |
| Hot Exit backups | `%USERPROFILE%\.local\state\liditor\backups\*.bak` |

Windows does not set `HOME`; the editor falls back to `USERPROFILE`. Before the module split
these paths resolved against whatever folder the program was started from, so a portable copy
launched from `Downloads` kept its settings there.

## 1. Chinese interface and font fallback

1. Open Settings, switch the language to 中文.
2. Look at the menu bar, the Settings panel, the command palette (`Ctrl+P`) and the status bar.

Pass: every label is whole (no clipped tail such as `另存…`), Chinese characters are drawn
(no empty boxes), and no label overlaps its neighbour.

3. Narrow the window to about 600 px and open Settings again.

Pass: labels wrap or shorten; nothing overlaps.

## 2. Caret and diagnostics in a file with Chinese text

Language-server positions count UTF-16 units, so a line of Chinese text is the place where an
offset bug shows. Create `cjk.py`:

```python
s = "中文测试"
x =
```

Pass: the error squiggle sits on `x =` of line 2 (not shifted right by the four Chinese
characters), and the Problems panel reports line 2. Move the caret along line 1 with `→`:
one press per character, Chinese or not.

## 3. Go to definition, then back

With `def.py`:

```python
def greet():
    return "hi"

x = greet()
```

Put the caret on `greet` in the last line and press `F12`.

Pass: the caret lands on `greet` in line 1 (`Ln 1, Col 5`), and `Alt+Left` returns to line 4,
column 5.

## 4. Hot Exit and backups

1. Type into a file, then close the window with the title-bar `X` without saving.
2. Open the editor again.

Pass: the tab and the text you typed are back, caret included.

3. Look at the folders above.

Pass: `backups\` holds one `.bak` per changed file, and **no** `.local\` or `backups\` folder
has appeared next to `liditor.exe`.

4. Quit, delete `session.json`, start again.

Pass: the editor opens on the welcome screen with no error.

## 5. Vim mode and the system clipboard

Put this in `config.toml`, then start the editor:

```toml
vim = true
```

Pass, in order:

- The status bar starts in `NORMAL`.
- `yy` on a line, then paste into Notepad: the line is there.
- Copy a word in Notepad, click into the editor, press `p`: the word is inserted.
- `v`, move, `y` copies the selection to Notepad as well.
- Type `:%s/old/new/` and press Enter: the replacement runs and the find bar never opens.

## 6. Line endings and paths

1. Open a file with CRLF line endings (a `.bat` file is a safe pick), add a line, save.

   Pass: the file keeps CRLF (no mixed endings; `git diff` shows only the added line).

2. Open a file whose path contains spaces and Chinese characters, for example
   `C:\Users\<you>\桌面\新建 文件夹\a b.txt`. Save it, press `F12` inside it, restart.

   Pass: it opens, saves, jumps and is restored by the session.

## 7. Language server (if you use Python)

The editor starts `pyright-langserver` for `.py` files and looks for it on `PATH`. npm installs
it on Windows as a `.cmd` shim, which may not be started the way the editor spawns programs.

Pass: a `.py` file with an error shows a squiggle.

If nothing appears: set `EDITOR_LSP` to the full path of the server executable, or to
`cmd /c pyright-langserver --stdio`, and write down which of the two worked. That answer
decides the fix for the next release.

## 8. What 0.2.5 added (check these first)

1. **Icon** — the zip's `liditor.exe` shows the orange "e" in Explorer, the taskbar and
   Alt+Tab. If it is still a blank page, the PE resource did not link: run
   `powershell -c "(Get-Item .\liditor.exe).VersionInfo"` and look for a FileDescription,
   then check that `assets/icon.ico` has more than one size with
   `magick identify assets/icon.ico`.
2. **Menus** — File/Edit/View/Help drop a vertical panel under the label, shortcut on the right,
   hairline between groups, hover wash on each row. Sliding along the bar switches menus. `Esc`
   or a click on the editor closes them. At 125% and 150% scaling the panel must still sit under
   its own label, not drift to the right.
3. **Preview** — `Ctrl+E` on a Markdown file, then type in the left half: the right half follows
   within a fifth of a second, no tab switch. Drag the 5 pt divider: the split stays between
   20% and 75%, and the editor keeps the caret.
4. **Package** — the zip holds `liditor.exe`, `README.txt`, `LICENSE.txt` and nothing else.

## 9. 0.4.0 quick pass (new since 0.2.x, about 10 minutes)

Use the portable zip from the v0.4.0 GitHub Release; nothing here needs a build.

1. **Launch + portable data + diag** — the zip carries a `data\` folder next to `liditor.exe`.
   Run `liditor.exe --diag` from that folder, use the editor for ~30 seconds, change one setting
   and close it. Everything must land inside `data\` (`data\config.toml`,
   `data\state\session.json`, `data\state\diag.log`); `%USERPROFILE%\.config\liditor` and
   `%USERPROFILE%\.local\state\liditor` must stay absent/unchanged. `diag.log` should start
   with `=== Liditor 0.4.2 diag session`, log `init scan=... total=...` and a `renderer cpu=...`
   line, and have no crash. On a machine without a hardware GPU (WARP-only) `renderer cpu=true`
   must stay true; on a hardware GPU `renderer cpu=false` should appear. Rename `data\` away and
   relaunch: settings now go under `%USERPROFILE%`; rename it back to stay portable.
2. **Glass never takes over on WARP** — with a fresh config (default `glass_effects=true` on
   Windows is false, so first enable it in Settings → 编辑器/外观) open `Ctrl+F` and type: the
   editor must not freeze; on CPU rendering the glass row shows `开 (已自动降级)` with the CPU
   notice. `set LIDITOR_GLASS=on` before launching forces glass for a visual check.
3. **Follow system appearance** — switch Windows between light and dark while Liditor is open:
   the UI follows (`color_mode = auto`), and Settings → 外观 → 颜色模式 `浅色/深色` persists.
4. **Start page** — launch in an empty folder: the welcome tab appears with actions and recent
   workspaces, no sidebar/tabs; `Ctrl+N` opens a plain untitled editor.
5. **Chrome alignment** — top bar preview/settings buttons keep their width; typing the first
   character does not move tab titles; open Find (`Ctrl+F`) and Settings (`Ctrl+,`) and confirm
   the top bar and tabs do not shift.
6. **Title bar** — dragging the top bar moves the window; double-click maximises/restores;
   dragging an edge resizes; caption buttons (− □ ×) respond.
7. **New editor options** — Settings → 编辑器: `保存时末尾补换行` (save a file without a trailing
   newline → it gains one), `文件树排序: 修改时间` and `文件树显示文件大小` update the explorer.
8. **Command palette + tabs** — `Ctrl+Shift+P` shows Chinese + English subtitles (e.g.
   `关闭标签页  Close Tab`); double-click a tab closes it; `Ctrl+P` quick open shows hit count
   and relative paths.
9. **Git (optional)** — in a Git for Windows repository: stage one hunk in the diff view,
   switch local branch from the SCM header, commit history lists commits.

## 10. 0.4.2 quick pass — interface overhaul (about 10 minutes)

Use `liditor-0.4.2-windows-x64-portable.zip`. This build answers the Windows 0.4.1 feedback;
the default window (1320×880) and 125% display scaling are the interesting cases.

1. **No blank band under the editor** — open a long file, type a few lines and scroll to the
   end: the text/scroll area must reach the status bar exactly, at 100% and 125% scaling and
   with `ui_density = auto`. The white/dark band seen in the 0.4.1 screenshot is gone.
2. **Shell layout** — tabs now start to the right of the sidebar (not above it); the sidebar
   runs from the top bar to the status bar; drag its right edge to resize (width persists);
   the top bar has a sidebar toggle icon on the left and a single settings gear on the right.
3. **Explorer** — folder/file rows are flat 22pt rows with consistent indentation; folders have
   chevrons and folder icons, files have colour-coded type icons; the header has icon buttons
   for new file / new folder / rename / delete / collapse / filter; the filter box is hidden
   until its button is pressed; an empty folder shows Open Folder / Open File / New File buttons.
4. **Preview vs pinned tabs** — single-click a file in the explorer: it opens italic as a
   preview; single-click another file: the preview is replaced; double-click a file (or click
   the already-active preview tab) to pin it; double-click a tab to close it.
5. **Split panes** — tab bar right side: split right and split down buttons; the second pane has
   its own file header (click to swap focus, × to close) and a draggable divider; View menu and
   command palette also have `向右拆分编辑器 / 向下拆分编辑器 / 关闭分屏`.
6. **Settings modal** — `Ctrl+,` or the gear opens a centered modal dialog over a dimmed scrim
   (frosted glass when modern style + glass are on); Esc or clicking the scrim closes it; the
   search box still finds every option; `保存时自动格式化`, `小地图`, `文件树排序/显示大小`,
   `保存时末尾补换行`, `清除行尾空白` are all present.
7. **Minimap** — right side of the editor shows the code minimap; scrolling moves the viewport
   indicator; the indicator is accent-coloured on the current line. Settings → 编辑器 can turn
   it off (`show_minimap`); it hides when the editor pane is narrow (<520pt) or the file is
   larger than 512 KB.
8. **Status bar** — left: `0 错误 0 警告` (click toggles the Problems panel) and the Git branch;
   right: `行 1，列 1`, `空格: 4` (click opens Settings → 编辑器), encoding, EOL (click cycles),
   BOM, read-only and language. With Vim on, `NORMAL/INSERT/VISUAL` appears; with multiple
   cursors, `N 光标` appears.
9. **Menus feel instant** — open File/Edit/View menus and the tab context: hover switching and
   selection highlight react immediately (no spring lag); the glass menu panel keeps its blur.
10. **Since 0.4.1** — `format_on_save` formats a dirty buffer with an installed external
    formatter on save; trailing-space trim no longer strips Markdown hard breaks; `Ctrl+wheel`
    inside the editor zooms 70%–200% and persists (`zoom`); the portable `data/` folder is
    unchanged (nothing written to `%USERPROFILE%`).

## Recording results

Copy this table into the issue or the release notes and fill it in:

| # | Check | Result | Notes |
| --- | --- | --- | --- |
| 1 | Chinese labels and fonts | | |
| 2 | Caret and diagnostics with Chinese text | | |
| 3 | `F12` and back | | |
| 4 | Hot Exit, backups, clean start | | |
| 5 | Vim and system clipboard | | |
| 6 | CRLF and paths with spaces / Chinese | | |
| 7 | Language server | | |
| 8 | Icon, menus, preview, zip contents | | |
