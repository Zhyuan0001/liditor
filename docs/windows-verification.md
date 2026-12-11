# Windows verification checklist

CI only checks that the Windows build links. Nothing has been run on a real Windows desktop
since 0.2.2, so each release needs this pass by hand. It takes about 20 minutes with the
portable zip from the Releases page.

Where the editor keeps its files on Windows:

| What | Path |
| --- | --- |
| Settings | `%USERPROFILE%\.config\editor-lite\config.toml` |
| Session (tabs, carets) | `%USERPROFILE%\.local\state\editor-lite\session.json` |
| Hot Exit backups | `%USERPROFILE%\.local\state\editor-lite\backups\*.bak` |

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
has appeared next to `editor-lite.exe`.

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

1. **Icon** — the zip's `editor-lite.exe` shows the orange "e" in Explorer, the taskbar and
   Alt+Tab. If it is still a blank page, the PE resource did not link: run
   `powershell -c "(Get-Item .\editor-lite.exe).VersionInfo"` and look for a FileDescription,
   then check that `assets/icon.ico` has more than one size with
   `magick identify assets/icon.ico`.
2. **Menus** — File/Edit/View/Help drop a vertical panel under the label, shortcut on the right,
   hairline between groups, hover wash on each row. Sliding along the bar switches menus. `Esc`
   or a click on the editor closes them. At 125% and 150% scaling the panel must still sit under
   its own label, not drift to the right.
3. **Preview** — `Ctrl+E` on a Markdown file, then type in the left half: the right half follows
   within a fifth of a second, no tab switch. Drag the 5 pt divider: the split stays between
   20% and 75%, and the editor keeps the caret.
4. **Package** — the zip holds `editor-lite.exe`, `README.txt`, `LICENSE.txt` and nothing else.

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
