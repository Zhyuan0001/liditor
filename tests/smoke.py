#!/usr/bin/env python3
"""Headless regression harness for editor-lite.

Drives the already-built binary with `--script`, then asserts on the accessibility tree it dumps
(`--tree`): text content, status line, and — for the save case — the file on disk. Pixels are never
compared, so the suite runs on a GPU-less box in software Vulkan.

    python3 tests/smoke.py target/debug/editor-lite          # everything, about 55 minutes
    python3 tests/smoke.py target/debug/editor-lite --fast   # skip the cases that need pyright
    python3 tests/smoke.py target/debug/editor-lite --only=split   # cases whose name matches

Exit code 0 means every case that ran passed. A case asserts on `has` / `lacks` / `matches`
(raw tree text), `count` (a needle appears exactly n times), `value_has` / `value_lacks`
(the text an editor shows), `nodes` (an accessibility node with a role and name) and, for
the save and Hot Exit cases, the files on disk.
"""

import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
# A stand-in server, so the multi-language cases need no clangd or rust-analyzer installed.
FAKE = os.path.join(HERE, "fake_lsp.py")
PY = sys.executable or "python3"

FILES = {
    "alpha.md": "# Alpha\n\nRune is here.\n\n```mermaid\ngraph LR\n  A --> B\n```\n",
    "beta.rs": "fn main() { let rune = 1; }\n",
    "notes.txt": "rune appears twice: rune\n",
    "bad.py": 'def greet(name: str) -> str:\n    return 42\n\ncount: int = "three"\n',
}

# A definition on line 1 and the call that names it on line 4, for go-to-definition, hover
# and completion. Only the cases that list it under `extra` write it.
DEF_PY = "def greet():\n    return 1\n\nx = greet()\n"


def fixture(root):
    os.makedirs(root, exist_ok=True)
    for name, body in FILES.items():
        with open(os.path.join(root, name), "w", encoding="utf-8") as f:
            f.write(body)

def _env(root, state=None):
    env = dict(os.environ, LIDITOR_ROOT=root, RUNE_PERF_WARN="0", LIDITOR_LSP="off",
               LIDITOR_CONFIG=os.path.join(root, "config.toml"))
    if state:
        env["LIDITOR_STATE"] = state
    return env


def _tree(binary, argv, env):
    proc = subprocess.run([binary, *argv], env=env, capture_output=True, text=True, timeout=600)
    if proc.returncode != 0:
        raise AssertionError(f"exit {proc.returncode}\nstderr: {proc.stderr[-400:]}")
    tree = argv[argv.index("--tree") + 1]
    with open(tree, encoding="utf-8") as f:
        return f.read()


def run_watch(binary, root, at):
    """Start the editor, append to alpha.md from outside mid-run, assert the buffer picked it up."""
    tree = os.path.join(root, "tree.json")
    env = _env(root, os.path.join(root, "session.json"))
    proc = subprocess.Popen(
        [binary, "--size", "600x420", "--at", str(at), "--tree", tree],
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    time.sleep(3)
    with open(os.path.join(root, "alpha.md"), "a", encoding="utf-8") as f:
        f.write("after-watch\n")
    proc.wait(timeout=600)
    if proc.returncode != 0:
        raise AssertionError(f"exit {proc.returncode}")
    with open(tree, encoding="utf-8") as f:
        return f.read()


def run_session(binary, root):
    """Open beta.rs + switch the look, quit, then reopen with no script and expect the same state."""
    state = os.path.join(root, "session.json")
    env = _env(root, state)
    script = os.path.join(root, "s1.json")
    with open(script, "w", encoding="utf-8") as f:
        json.dump(
            [
                key("p", 0.2, cmd=True),
                typed("be", 0.4),
                key("Enter", 0.7),
                key("t", 1.0, cmd=True),
                key("t", 1.2, cmd=True),
            ],
            f,
        )
    _tree(binary, ["--size", "600x420", "--script", script, "--at", "1.6",
                   "--tree", os.path.join(root, "t1.json")], env)
    return _tree(binary, ["--size", "600x420", "--at", "1.2",
                          "--tree", os.path.join(root, "t2.json")], env)

def run(binary, root, events, at, lsp=False, zh=False, config=False, config_text=None, reset_config=True, theme=None, workspace=None, extra_env=None, settle=False, open_args=None, stdin=None):
    script = os.path.join(root, "script.json")
    tree = os.path.join(root, "tree.json")
    with open(script, "w", encoding="utf-8") as f:
        json.dump(events, f)
    env = dict(
        os.environ,
        LIDITOR_ROOT=workspace or root,
        RUNE_PERF_WARN="0",
        LIDITOR_STATE=os.path.join(root, "session.json"),
    )
    # Always isolate the config inside the test root: a Settings language switch writes the
    # config file, and it must never leak into the real user config for later cases.
    cfg = os.path.join(root, "config.toml")
    env["LIDITOR_CONFIG"] = cfg
    if reset_config or not os.path.exists(cfg):
        with open(cfg, "w", encoding="utf-8") as f:
            if config_text is not None or zh or config:
                text = config_text if config_text is not None else ('lang = "zh"\n' if zh else 'lang = "en"\n')
                # Only the language-server cases use placeholders; plain settings pass through.
                f.write(text.format(fake=FAKE, root=root, py=PY) if "{" in text else text)
            else:
                f.write("# defaults (zh, night)\n")
    if not lsp:
        env["LIDITOR_LSP"] = "off"
    if extra_env:
        for k, v in extra_env.items():
            env[k] = v.format(fake=FAKE, root=root, py=PY) if "{" in v else v
    cmd = [binary, "--size", "600x420", "--script", script, "--at", str(at), "--tree", tree]
    if theme:
        cmd += ["--theme", theme]
    if settle:
        # Bounded wall-clock wait (App::settle_ready, <= 20 s inside the app) at the capture frame so
        # headless software rendering never samples a frame before background math workers finish.
        cmd.append("--settle")
    if open_args:
        cmd += [a.replace("{root}", root) for a in open_args]
    proc = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=180 if settle else 600,
                          input=stdin)
    if proc.returncode != 0:
        raise AssertionError(f"exit {proc.returncode}\nstderr: {proc.stderr[-400:]}")
    with open(tree, encoding="utf-8") as f:
        return f.read()


def key(name, t, cmd=False, shift=False, alt=False, ctrl=False):
    return {"t": t, "type": "key", "name": name, "cmd": cmd, "shift": shift, "alt": alt, "ctrl": ctrl}


def tap(name, t, step=0.15, times=1, **mods):
    """`times` presses of one key, `step` seconds apart."""
    return [key(name, t + step * i, **mods) for i in range(times)]


def open_by_palette(stem, t0=0.2):
    """Quick-open the one file whose name contains `stem`; the editor is focused afterwards."""
    return [key("p", t0, cmd=True), typed(stem, t0 + 0.2), key("Enter", t0 + 0.5)]


def caret_on_line_four_call(t0=0.9):
    """Go to line 4 and step right onto the call's name: `x = greet()` puts the caret on `greet`."""
    return [key("g", t0, cmd=True), typed("4", t0 + 0.2), key("Enter", t0 + 0.4),
            *tap("Right", t0 + 1.0, times=4)]


def run_hot_exit(binary, root):
    """Type into a file, leave without saving, then relaunch and expect the text back.

    Returns the relaunched tree and the session the first run wrote, so the case can assert
    that the text came from the backup and not from the file on disk.
    """
    state = os.path.join(root, "session.json")
    events = [*open_by_palette("be"), click("editor", 0.8), typed("//hot", 1.0)]
    run(binary, root, events, 1.5)
    with open(state, encoding="utf-8") as f:
        session = json.load(f)
    tree = run(binary, root, [], 1.2)
    return tree, session


def nodes(tree):
    """Every accessibility node of a dumped tree, as (role, key, name, value)."""
    out = []

    def walk(node):
        if isinstance(node, dict):
            if "role" in node:
                out.append((node.get("role"), node.get("key") or "", node.get("name") or "", node.get("value")))
            for v in node.values():
                walk(v)
        elif isinstance(node, list):
            for v in node:
                walk(v)

    try:
        walk(json.loads(tree))
    except ValueError:
        pass
    return out


def editor_texts(tree):
    return [n[3] for n in nodes(tree) if n[0] == "multiline-text-input" and isinstance(n[3], str)]


def typed(text, t):
    return {"t": t, "type": "type", "text": text}


def click(name, t):
    return {"t": t, "type": "click", "key": name}


def secondary_click(name, t):
    return {"t": t, "type": "secondary-click", "key": name}


def double_click(name, t):
    return {"t": t, "type": "double-click", "key": name}


def move_key(name, t):
    return {"t": t, "type": "move", "key": name}


CASES = [
    {
        "name": "opens the first markdown file",
        "events": [],
        "at": 0.6,
        "has": ["# Alpha", "markdown", "alpha.md"],
    },
    {
        "name": "quick open filters to one file and opens it",
        "events": [key("p", 0.2, cmd=True), typed("be", 0.4), key("Enter", 0.7)],
        "at": 1.0,
        "has": ["beta.rs", "rust"],
        "lacks": ["# Alpha"],
    },
    {
        "name": "find reports a single match",
        "events": [
            key("p", 0.2, cmd=True),
            typed("be", 0.4),
            key("Enter", 0.6),
            key("f", 0.8, cmd=True),
            typed("rune", 1.0),
        ],
        "at": 1.3,
        "has": ["1 / 1"],
    },
    {
        "name": "project search lists hits and jumps to one",
        "events": [
            key("f", 0.2, cmd=True, shift=True),
            typed("rune", 0.45),
            key("Down", 0.75),
            key("Enter", 1.0),
        ],
        "at": 1.3,
        "has": ["beta.rs"],
        "matches": [r"(Ln 1, Col|行 1，列)\s*\d+"],
        "lacks": ["search project"],
    },
    {
        "name": "theme cycles night through day into mirage",
        "events": [key("t", 0.2, cmd=True), key("t", 0.4, cmd=True)],
        "at": 0.9,
        "has": ["# Alpha"],
        "log_has": [("session.json", '"theme":"mirage"')],
    },
    {
        "name": "typing then saving writes the file",
        "events": [click("editor", 0.25), typed("//z", 0.5), key("s", 0.85, cmd=True)],
        "at": 1.1,
        "wrote": "//z",
    },
    {
        "name": "problems panel opens and F8 walks diagnostics",
        "events": [
            key("p", 0.2, cmd=True),
            typed("bad", 0.45),
            key("Enter", 0.75),
            key("m", 0.95, cmd=True, shift=True),
            key("F8", 9.0),
        ],
        "at": 10.0,
        "lsp": True,
        "pyright": True,
        "has": ["问题", "F8", "行 2"],
    },
    {
        "name": "lsp diagnostics land in the status bar and gutter",
        "events": [key("p", 0.2, cmd=True), typed("bad", 0.45), key("Enter", 0.75)],
        "at": 8.0,
        "lsp": True,
        "pyright": True,
        "has": ["python", "2E"],
        "matches": [r"Literal"],
    },
    {
        "name": "external edit reloads a clean buffer",
        "watch": True,
        "at": 8.0,
        "has": ["after-watch", "# Alpha"],
    },
    {
        "name": "session restore reopens tabs and the look",
        "session": True,
        "has": ["beta.rs", "rust"],
        "log_has": [("session.json", '"theme":"mirage"')],
    },
    {
        "name": "light theme and wrap switch without losing the file",
        "events": [key("t", 0.2, cmd=True), click("editor", 0.45), key("z", 0.6, alt=True)],
        "at": 0.95,
        "has": ["# Alpha"],
        "config_written": ['wrap = "true"'],
    },
    {
        "name": "language switches to Chinese without a restart",
        "events": [click("settings-toggle", 0.2), click("set-lang-zh", 0.55)],
        "at": 1.2,
        "config": True,
        "has": ["界面语言", "设置", "中文"],
        "lacks": ["Interface language"],
    },
    {
        "name": "command palette finds commands by their Chinese names",
        "events": [key("p", 0.2, cmd=True, shift=True), typed("切换", 0.5)],
        "at": 1.1,
        "zh": True,
        "has": ["切换主题", "切换自动换行", "切换等宽字体"],
        "lacks": ["toggle theme", "toggle word wrap"],
    },
    {
        # The palette is a glass card over the page: while it faded in (Rune's default 0.3 s
        # enter transition) `backdrop_blur` could not see the page behind it, so the card showed
        # ghosted page text and re-blurred every frame. It must mount whole on the first frame.
        "name": "command palette mounts whole without an enter fade",
        "events": [key("p", 0.25, cmd=True, shift=True)],
        "at": 0.34,
        "zh": True,
        "has": ['"key": "palette-panel"', "100 个结果", "关于 Liditor"],
        "lacks": ['"moving": true'],
    },
    {
        # About opens a real dialog with the high-resolution brand mark, app/developer/project
        # and licence information instead of only a transient status toast.
        "name": "about dialog shows app developer project and licence information",
        "events": [key("p", 0.2, cmd=True, shift=True), typed("关于", 0.45), key("Enter", 0.8)],
        "at": 1.2,
        "zh": True,
        "has": [
            '"key": "about-panel"', '"key": "about-developer"', '"key": "about-project"',
            '"key": "about-license"', '"key": "about-tech"', '"key": "about-close"',
            "Zhyuan0001", "github.com/Zhyuan0001/liditor", "MITNC-1.0", "原生轻量代码编辑器",
        ],
        "lacks": ['"key": "note-toast"'],
    },
    {
        "name": "about copy repository button copies the project URL",
        "events": [
            key("p", 0.2, cmd=True, shift=True), typed("关于", 0.45), key("Enter", 0.8),
            click("about-copy-repo", 1.2),
        ],
        "at": 1.6,
        "zh": True,
        "has": ['"key": "about-panel"', '"key": "note-toast"', "已复制项目仓库地址"],
    },
    {
        # Transient notices (save/LSP/settings/toggles) float as a glass pill toast above the
        # status bar instead of being crammed inline into the status row.
        "name": "clicking the floating toast dismisses it",
        "events": [key("p", 0.2, cmd=True, shift=True), typed("vim", 0.45), key("Enter", 0.8), click("note-toast", 1.15)],
        "at": 1.6,
        "zh": True,
        "lacks": ['"key": "note-toast"', "Vim 模式：开"],
    },
    {
        "name": "floating toast notices auto-dismiss after a few seconds",
        "events": [key("p", 0.2, cmd=True, shift=True), typed("vim", 0.45), key("Enter", 0.8)],
        "at": 4.7,
        "zh": True,
        "lacks": ['"key": "note-toast"', "Vim 模式：开"],
    },
    {
        "name": "settings about entry opens the about dialog",
        "events": [key(",", 0.2, cmd=True), click("settings-about", 0.75)],
        "at": 1.25,
        "zh": True,
        "has": ['"key": "about-panel"', "Zhyuan0001", "github.com/Zhyuan0001/liditor", "MITNC-1.0"],
        "lacks": ['"key": "settings"'],
    },
    {
        "name": "regex find matches what a literal search misses",
        "events": [*open_by_palette("notes"), key("f", 0.9, cmd=True), typed("r\\w+e", 1.1),
                   click("find-regex", 1.5)],
        "at": 1.9,
        "has": ["1 / 2"],
    },
    {
        "name": "vim = true in config.toml starts in normal mode",
        "events": [*open_by_palette("notes"), typed("ciw", 0.9), typed("X", 1.3), key("Escape", 1.6)],
        "at": 2.0,
        "cfg": "vim = true\n",
        "has": ["NORMAL"],
        "value_has": ["X appears twice: rune"],
        "value_lacks": ["rune appears twice"],
    },
    {
        "name": "vim text object edits inside the brackets",
        "events": [*open_by_palette("be"), typed("12l", 0.9), typed("ci{", 1.2), typed("y", 1.6),
                   key("Escape", 1.9)],
        "at": 2.2,
        "cfg": "vim = true\n",
        "value_has": ["fn main() {y}"],
        "value_lacks": ["let rune"],
    },
    {
        "name": "vim join toggle indent delete and replace commands",
        "events": [
            *open_by_palette("vim", 0.2),
            typed("~J>>", 0.95),
            typed("GDk0fArZ", 1.45),
        ],
        "at": 2.1,
        "cfg": "vim = true\n",
        "extra": {"vim.rs": "alpha\nbeta\ngamma\n"},
        "value_has": ["    Zlpha beta\n"],
        "value_lacks": ["gamma", "alpha\nbeta"],
    },
    {
        "name": "vim :%s replaces every occurrence in the file",
        "events": [*open_by_palette("notes"), typed(":%s/rune/RUNE/g", 0.9), key("Enter", 1.7)],
        "at": 2.1,
        "cfg": "vim = true\n",
        "value_has": ["RUNE appears twice: RUNE"],
        "value_lacks": ["rune appears"],
    },
    {
        "name": "vim Y yanks the current line and p pastes it below",
        "events": [*open_by_palette("yvim", 0.2), typed("Yjp", 0.95)],
        "at": 1.5,
        "cfg": "vim = true\n",
        "extra": {"yvim.txt": "first line\nsecond line\n"},
        "value_has": ["second line\nfirst line"],
    },
    {
        "name": "vim named register yank and paste",
        "events": [*open_by_palette("reg", 0.2), typed('"ayyj"ap', 0.95)],
        "at": 1.5,
        "cfg": "vim = true\n",
        "extra": {"reg.txt": "alpha\nbeta\n"},
        "value_has": ["beta\nalpha"],
    },
    {
        "name": "vim macro records dd and replays with at",
        "events": [*open_by_palette("macro", 0.2), typed("qaddq", 0.95), typed("@a", 1.45)],
        "at": 2.1,
        "cfg": "vim = true\n",
        "extra": {"macro.txt": "one\ntwo\nthree\n"},
        "value_has": ["three"],
        "value_lacks": ["two", "one"],
    },
    {
        "name": "vim block visual Ctrl+V deletes a rectangular selection",
        "events": [*open_by_palette("block", 0.2), key("v", 0.95, ctrl=True), typed("jll", 1.25), typed("d", 1.7)],
        "at": 2.2,
        "cfg": "vim = true\n",
        "extra": {"block.txt": "alpha\nbeta\ngamma\n"},
        "value_has": ["ha\na\ngamma"],
        "has": ["NORMAL"],
    },
    {
        "name": "vim block visual I inserts at the left edge of every line",
        "events": [*open_by_palette("iblock", 0.2), key("v", 0.95, ctrl=True), typed("jjI", 1.3), typed("// ", 1.75), key("Escape", 2.2)],
        "at": 2.7,
        "cfg": "vim = true\n",
        "extra": {"iblock.txt": "aa\nbb\ncc\n"},
        "value_has": ["// aa\n// bb\n// cc"],
    },
    {
        "name": "vim block visual A appends after the right edge of every line",
        "events": [*open_by_palette("ablock", 0.2), key("v", 0.95, ctrl=True), typed("jjA", 1.3), typed("!", 1.75), key("Escape", 2.1)],
        "at": 2.6,
        "cfg": "vim = true\n",
        "extra": {"ablock.txt": "aa\nbb\ncc\n"},
        "value_has": ["a!a\nb!b\nc!c"],
    },
    {
        "name": "typing a snippet prefix and Tab expands a template",
        "events": [*open_by_palette("snip", 0.2), typed("fn", 0.95), key("Tab", 1.25), typed("work", 1.55)],
        "at": 2.1,
        "extra": {"snip.rs": "\n"},
        "value_has": ["fn name() {", "work"],
    },
    {
        "name": "split shows a second tab side by side",
        "events": [*open_by_palette("be"), key("\\", 0.9, cmd=True)],
        "at": 1.4,
        "has": ["alpha.md", "beta.rs"],
        "count": [["multiline-text-input", 2]],
    },
    {
        "name": "split closes on the second press",
        "events": [*open_by_palette("be"), key("\\", 0.9, cmd=True), key("\\", 1.2, cmd=True)],
        "at": 1.7,
        "count": [["multiline-text-input", 1]],
    },
    {
        "name": "splitting twice opens a third pane with its own header",
        "events": [*open_by_palette("be", 0.2), *open_by_palette("notes", 0.7), click("split-right-btn", 1.25), click("split-right-btn", 1.65)],
        "at": 2.1,
        "zh": True,
        "has": ['"key": "pane-header"', '"key": "pane-header-2"', '"key": "split-divider"', '"key": "split-divider-2"', "alpha.md", "beta.rs", "notes.txt"],
        "count": [["multiline-text-input", 3]],
    },
    {
        # `Alt+Up/Down` move the line; without the editor's own handler Rune reads them as
        # a plain caret move and the text stays as it was.
        "name": "Alt+Down moves the current line down",
        "events": [*open_by_palette("lines"), key("Down", 1.0), key("Down", 1.5, alt=True)],
        "at": 3.0,
        "extra": {"lines.txt": "one\ntwo\nthree\n"},
        "value_has": ["one\nthree\ntwo\n"],
        "matches": [r"(Ln 3, Col 1|行 3，列 1)"],
    },
    {
        "name": "hot exit restores an unsaved buffer from its backup",
        "hot": True,
    },
    {
        "name": "F12 jumps to the definition",
        "events": [*open_by_palette("def.p"), *caret_on_line_four_call(), key("F12", 3.0)],
        "at": 6.0,
        "lsp": True,
        "pyright": True,
        "extra": {"def.py": DEF_PY},
        "has": ["1 个定义位置"],
        "matches": [r"(Ln 1, Col 5|行 1，列 5)"],
    },
    {
        # With the caret in the editor, `Alt+Left` must be "back", not Rune's "previous word".
        "name": "Alt+Left after F12 returns to the line it came from",
        "events": [*open_by_palette("def.p"), *caret_on_line_four_call(), key("F12", 3.0),
                   key("Left", 6.5, alt=True)],
        "at": 8.0,
        "lsp": True,
        "pyright": True,
        "extra": {"def.py": DEF_PY},
        "matches": [r"(Ln 4, Col 5|行 4，列 5)"],
    },
    {
        "name": "Ctrl+K shows the hover signature",
        "events": [*open_by_palette("def.p"), *caret_on_line_four_call(), key("k", 3.0, cmd=True)],
        "at": 8.0,
        "lsp": True,
        "pyright": True,
        "extra": {"def.py": DEF_PY},
        "has": ['"key": "hover"'],
        "matches": [r"greet"],
    },
    {
        "name": "Ctrl+Space lists the file's names as completions",
        "events": [*open_by_palette("def.p"), key("End", 1.0, cmd=True), key(" ", 1.5, cmd=True)],
        # A space press is the key " "; "space" is only its name in a shortcut string. Like
        # every Ctrl shortcut in a script it needs `cmd` (Rune reports Ctrl as both off macOS).
        "at": 8.0,
        "lsp": True,
        "pyright": True,
        "extra": {"def.py": DEF_PY},
        "has": ['"key": "completion"'],
        # At the end of the file the server offers the module's names, dunders first. The row
        # label appends the item-kind glyph ("__name__ v" for a variable), so match the prefix.
        "matches": [r'"key": "completion-0",\s*"name": "__name__'],
    },
    {
        "name": "python and rust each start their own language server",
        "events": [*open_by_palette("bad"), key("Escape", 3.0), *open_by_palette("beta", 3.4)],
        "at": 7.0,
        "lsp": True,
        "cfg": '[lsp]\npython = "{py} {fake} --tag=py --log={root}/py.log"\n'
               'rust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "log_has": [("py.log", "recv\tinitialize"), ("rs.log", "recv\tinitialize")],
        "nodes": [],
    },
    {
        "name": "a rust file gets the rust server's diagnostic",
        "events": [*open_by_palette("beta"), key("m", 3.0, cmd=True, shift=True)],
        "at": 5.0,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "has": ["fakelsp:rs", "1 错误 0 警告"],
    },
    {
        "name": "off in the lsp table disables a language",
        "events": [*open_by_palette("bad")],
        "at": 4.0,
        "lsp": True,
        "pyright": True,
        "cfg": '[lsp]\npython = "off"\n',
        "lacks": ["1E", "fakelsp"],
        "log_absent": ["py.log"],
    },
    {
        "name": "the configured arguments reach the server",
        "events": [*open_by_palette("beta")],
        "at": 4.0,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log --compile-commands-dir=build"\n',
        "log_has": [("rs.log", "--compile-commands-dir=build")],
    },
    {
        "name": "the editor answers workspace/configuration",
        "events": [*open_by_palette("beta")],
        "at": 4.0,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "log_has": [("rs.log", "config-reply\t[null]")],
    },
    {
        "name": "an appended line adds a diagnostic (incremental didChange)",
        # A valid appended line leaves the count at 2, so the new line must be broken itself
        # (a lone `(` or `"` is auto-closed into valid code).
        "events": [*open_by_palette("bad"), key("End", 1.0, cmd=True), key("Enter", 3.0),
                   typed("x = nope_name", 5.0)],
        "at": 10.0,
        "lsp": True,
        "pyright": True,
        "value_has": ["x = nope_name"],
        "matches": [r"[3-9]E"],
    },
    {
        # The menu is a real drop-down now: rows carry their shortcut on the right, and the node
        # keys the menu has always used stay put so the click helpers keep working.
        "name": "the view menu drops down with its shortcuts",
        "events": [click("menu-view", 0.25)],
        "at": 0.8,
        "has": ["act-toggle-preview", "开启预览", "Ctrl+E", "act-toggle-theme", "Ctrl+T", "act-toggle-split"],
    },
    {
        "name": "Escape closes an open menu",
        "events": [click("menu-view", 0.25), key("Escape", 0.7)],
        "at": 1.0,
        "lacks": ["act-toggle-preview", "开启预览"],
    },
    {
        # A real pointer press (coordinates, not a node key) lands on the scrim behind the panel,
        # so the menu closes without the caret jumping into the text under it.
        "name": "a click in the editor closes the menu",
        "events": [click("menu-view", 0.2), {"t": 0.7, "type": "click", "x": 70, "y": 350}],
        # The panel fades out over about a third of a second; observe after it is gone.
        "at": 1.4,
        "lacks": ["act-toggle-preview"],
    },
    {
        # Pressing another label swaps the open menu instead of stacking a second one. The
        # pointer-only scrim behind the panel cannot be exercised here: scripted clicks address
        # nodes by key, not by hit-tested coordinates.
        "name": "pressing another label swaps the open menu",
        "events": [click("menu-view", 0.25), click("menu-file", 0.7)],
        "at": 1.0,
        "lacks": ["act-toggle-preview"],
        "has": ["act-save", "Ctrl+S"],
    },
    {
        # The preview used to rebuild only when the tab changed. Typing has to reach it now:
        # once in the buffer, once in the rendered pane.
        # Two of the four hits are the editor's accessible name and value; the other two come
        # from the preview pane, so a broken refresh drops back to two.
        "name": "markdown preview follows the buffer while typing",
        "events": [key("e", 0.2, cmd=True), click("editor", 0.5), typed("zz42", 0.9)],
        "at": 1.6,
        "count": [["zz42", 4]],
    },
    # ---------------------------------------------------------------- v0.3 cases
    {
        # Chinese is the default; Settings switches to English live and writes config.toml.
        "name": "default Chinese interface switches to English in settings",
        "events": [click("settings-toggle", 0.2), click("set-lang-en", 0.55)],
        "at": 1.2,
        "has": ["Interface Language", "Settings", "Theme", "Night"],
        "lacks": ["界面语言"],
    },
    {
        # Ctrl+D selects the word under the caret, a second press adds the next occurrence,
        # and typing replaces every selection at once.
        "name": "multi cursor replaces every occurrence",
        "events": [*open_by_palette("notes"), key("d", 0.9, cmd=True), key("d", 1.25, cmd=True), typed("X", 1.6)],
        "at": 2.2,
        "value_has": ["X appears twice: X"],
        "value_lacks": ["rune appears twice"],
    },
    {
        "name": "multi cursor count shows in the status bar",
        "events": [*open_by_palette("notes"), key("d", 0.9, cmd=True), key("d", 1.25, cmd=True)],
        "at": 1.9,
        "has": ["2 光标"],
    },
    {
        "name": "toggle line comment with Ctrl+/",
        "events": [*open_by_palette("be"), key("/", 0.95, cmd=True)],
        "at": 1.4,
        "value_has": ["// fn main"],
    },
    {
        "name": "fold all hides block bodies behind an ellipsis",
        "events": [
            *open_by_palette("fold"),
            key("p", 1.0, cmd=True, shift=True),
            typed("全部折叠", 1.25),
            key("Enter", 1.65),
        ],
        "at": 2.3,
        "extra": {"fold.rs": "fn main() {\n    let a = 1;\n    let b = 2;\n}\n"},
        "value_has": ["…"],
        "value_lacks": ["let a"],
    },
    {
        "name": "save all persists dirty buffers",
        "events": [
            *open_by_palette("alpha", 0.2),
            click("editor", 0.9),
            typed("Z", 1.1),
            key("p", 1.5, cmd=True, shift=True),
            typed("保存全部", 1.7),
            key("Enter", 2.05),
        ],
        "at": 2.7,
        "has": ["已保存全部修改"],
        "value_has": ["Z"],
    },
    {
        "name": "reopen closed tab restores it with Ctrl+Shift+T",
        "events": [*open_by_palette("be"), key("w", 0.9, cmd=True), key("t", 1.3, cmd=True, shift=True)],
        "at": 1.8,
        "has": ["beta.rs", "rust"],
    },
    {
        "name": "outline lists markdown headings",
        "events": [click("side-tab-outline", 0.25)],
        "at": 0.9,
        "has": ['"key": "outline-item-0"', "Alpha"],
    },
    {
        "name": "quick open jumps to a line with the colon prefix",
        "events": [key("p", 0.2, cmd=True), typed(":2", 0.45), key("Enter", 0.8)],
        "at": 1.1,
        "matches": [r"(Ln 2, Col|行 2，列)\s*1"],
    },
    {
        "name": "settings theme chips apply instantly",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("白昼", 1.1),
            click("set-theme-day", 1.6),
        ],
        "at": 2.2,
        "has": ["白昼", "# Alpha"],
    },
    {
        "name": "Ctrl+B hides the sidebar and shows it again",
        "events": [key("b", 0.2, cmd=True)],
        "at": 0.8,
        "lacks": ['"key": "sidebar"', "tree-file-"],
    },
    {
        # Background project search with an include glob, then replace across the hit files:
        # the open buffer changes in memory and stays dirty.
        "name": "project search include glob and cross-file replace",
        "events": [
            *open_by_palette("be"),
            key("f", 0.95, cmd=True, shift=True),
            typed("rune", 1.2),
            key("Tab", 1.8),
            typed("*.rs", 2.0),
            click("search-toggle-replace", 2.6),
            typed("RUNE", 3.0),
            click("search-replace-all", 3.8),
            key("Escape", 4.5),
        ],
        "at": 5.2,
        "value_has": ["let RUNE = 1"],
        "has": ["已替换", "个文件已更新"],
    },
    {
        "name": "project replace preview lists changed lines before applying",
        "events": [
            *open_by_palette("be"),
            key("f", 0.95, cmd=True, shift=True),
            typed("rune", 1.2),
            key("Tab", 1.8),
            typed("*.rs", 2.0),
            click("search-toggle-replace", 2.6),
            typed("RUNE", 3.0),
            click("search-preview-replace", 3.7),
            click("replace-preview-apply", 4.6),
        ],
        "at": 5.3,
        "zh": True,
        "value_has": ["let RUNE = 1"],
        "has": ["已替换", "个文件已更新"],
        "lacks": ['"key": "replace-preview-panel"'],
    },
    {
        "name": "project replace preview cancel leaves files untouched",
        "events": [
            *open_by_palette("be"),
            key("f", 0.95, cmd=True, shift=True),
            typed("rune", 1.2),
            key("Tab", 1.8),
            typed("*.rs", 2.0),
            click("search-toggle-replace", 2.6),
            typed("RUNE", 3.0),
            click("search-preview-replace", 3.7),
            click("replace-preview-cancel", 4.5),
        ],
        "at": 5.2,
        "zh": True,
        "value_has": ["let rune = 1"],
        "value_lacks": ["let RUNE = 1"],
        "lacks": ['"key": "replace-preview-panel"'],
    },
    {
        "name": "project search exclude glob hides every hit",
        "events": [
            key("f", 0.2, cmd=True, shift=True),
            typed("Alpha", 0.45),
            key("Tab", 1.1),
            key("Tab", 1.35),
            typed("*.json,*.md", 1.55),
        ],
        "at": 2.8,
        "has": ["没有匹配结果"],
    },
    {
        "name": "compare with saved opens a diff view",
        "events": [
            click("editor", 0.25),
            typed("zz", 0.45),
            key("p", 0.9, cmd=True, shift=True),
            typed("与已保存", 1.1),
            key("Enter", 1.5),
        ],
        "at": 2.1,
        "has": ['"key": "diff"', "与已保存内容比较"],
    },
    {
        # Saving writes a local-history snapshot; the history browser compares it with the
        # current (dirty) buffer in the diff view.
        "name": "local history lists snapshots and compares them",
        "events": [
            click("editor", 0.25),
            typed("qq", 0.45),
            key("s", 0.8, cmd=True),
            typed("ww", 1.1),
            key("p", 1.5, cmd=True, shift=True),
            typed("本地历史", 1.7),
            key("Enter", 2.1),
            click("history-compare-0", 2.6),
        ],
        "at": 3.3,
        "has": ['"key": "diff"', "与已保存内容比较"],
    },
    {
        "name": "LSP references list jumps to the chosen site",
        "events": [*open_by_palette("be"), key("F12", 0.95, shift=True), key("Down", 2.2), key("Enter", 2.7)],
        "at": 3.4,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "has": ["beta.rs"],
        "matches": [r"(Ln 2, Col 1|行 2，列 1)"],
    },
    {
        "name": "LSP rename uses prepareRename and applies the workspace edit",
        "events": [*open_by_palette("be"), key("F2", 1.0), typed("run", 1.9), key("Enter", 2.4)],
        "at": 3.4,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "value_has": ["run main() { let rune = 1; }"],
        "has": ["已重命名"],
    },
    {
        "name": "LSP code action applies its edit with Ctrl+period",
        "events": [*open_by_palette("be"), key(".", 1.0, cmd=True)],
        "at": 2.4,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "value_has": ["pub fn main()"],
    },
    {
        "name": "LSP format document rewrites the buffer",
        "events": [*open_by_palette("be"), key("f", 1.0, shift=True, alt=True)],
        "at": 2.6,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "value_has": ["// formatted"],
        "has": ["已格式化"],
    },
    {
        "name": "format on save defers to the language server before writing",
        "events": [*open_by_palette("be", 0.2), click("editor", 1.0), typed(" ", 1.2), key("s", 2.4, cmd=True)],
        "at": 3.5,
        "lsp": True,
        "cfg": 'lang = "zh"\nformat_on_save = true\n[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "log_has": [("beta.rs", "// formatted")],
        "has": ["已格式化并保存"],
    },
    {
        "name": "LSP signature help shows the signature overlay",
        "events": [*open_by_palette("be"), key(" ", 1.0, cmd=True, shift=True)],
        "at": 2.4,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "has": ['"key": "signature"', "fn main() -> ()", "program entry"],
    },
    {
        "name": "LSP workspace symbols appear in the palette",
        "events": [*open_by_palette("be"), key("t", 1.0, cmd=True, alt=True), typed("main", 1.4)],
        "at": 2.8,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "has": ['"key": "palette-panel"', "main", "beta.rs:1"],
    },
    {
        "name": "LSP smart expand and shrink selection use selectionRange",
        "events": [
            *open_by_palette("be"),
            key("Right", 1.0, shift=True, alt=True),
            key("Right", 1.5, shift=True, alt=True),
        ],
        "at": 2.4,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "has": ["(9)"],
    },
    {
        "name": "LSP shrink selection steps back through expanded ranges",
        "events": [
            *open_by_palette("be"),
            key("Right", 1.0, shift=True, alt=True),
            key("Right", 1.5, shift=True, alt=True),
            key("Left", 2.0, shift=True, alt=True),
        ],
        "at": 2.9,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "has": ["(2)"],
    },
    {
        "name": "smart selection falls back locally without a language server",
        "events": [
            *open_by_palette("be"),
            key("Right", 1.0, shift=True, alt=True),
        ],
        "at": 1.8,
        "has": ["(2)"],
    },
    {
        "name": "LSP document symbols fill the outline",
        "events": [*open_by_palette("be"), click("side-tab-outline", 1.4)],
        "at": 2.8,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "has": ['"key": "outline-item-0"', "main"],
    },
    {
        "name": "LSP tab switches and close reopen keep clean handshake and didOpen order",
        "events": [
            *open_by_palette("be", 0.2),
            *open_by_palette("ot", 2.2),
            *open_by_palette("be", 3.8),
            key("w", 5.4, cmd=True),
            *open_by_palette("be", 6.4),
            key("w", 8.0, cmd=True),
        ],
        "at": 9.2,
        "lsp": True,
        "extra": {"other.rs": "fn other() { let x = 2; }\n"},
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=rs --log={root}/rs.log"\n',
        "log_has": [
            ("rs.log", "recv\tinitialized"),
            ("rs.log", "didOpen\trust "),
            ("rs.log", "didClose\t"),
        ],
        "log_lacks": [("rs.log", "proto-bug")],
    },
    {
        "name": "LSP completion resolve auto import matches selected duplicate label",
        "events": [
            *open_by_palette("be", 0.2),
            key(" ", 1.8, cmd=True),
            key("Down", 2.8),
            key("Enter", 3.4),
        ],
        "at": 5.6,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=w1 --log={root}/rs.log"\n',
        "value_has": ["# import_pick_2\nsecond_choice main() { let rune = 1; }"],
        "value_lacks": ["first_choice", "import_pick_1"],
        "log_has": [("rs.log", "recv\tcompletionItem/resolve")],
    },
    {
        "name": "LSP completion auto import and body undo together in one Ctrl+Z",
        "events": [
            *open_by_palette("be", 0.2),
            key(" ", 1.8, cmd=True),
            key("Down", 2.8),
            key("Enter", 3.4),
            key("z", 4.4, cmd=True),
        ],
        "at": 5.8,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=w1 --log={root}/rs.log"\n',
        "value_has": ["fn main() { let rune = 1; }"],
        "value_lacks": ["import_pick_", "second_choice", "first_choice"],
        # Prove on the server wire log that the completion+auto-import DID apply first (via a
        # didChange carrying the escaped two-line text) and that undo THEN sent it back to the
        # original text. Never passes just because the popup failed to open.
        "log_seq": [("rs.log", [
            r'"# import_pick_2\nsecond_choice main() { let rune = 1; }',
            r'"fn main() { let rune = 1; }',
        ])],
    },
    {
        "name": "LSP code action resolve with surviving data runs command and server applyEdit",
        "events": [
            *open_by_palette("be", 0.2),
            key(".", 2.0, cmd=True),
        ],
        "at": 7.0,
        "lsp": True,
        "cfg": '[lsp]\nrust = "{py} {fake} --tag=w1 --log={root}/rs.log"\n',
        "value_has": ["//SERVER_OK", "/*CA_OK*/"],
        "log_has": [
            ("rs.log", "recv\tcodeAction/resolve"),
            ("rs.log", "recv\tworkspace/executeCommand"),
            ("rs.log", 'apply-edit-reply\t{"applied": true}'),
        ],
        "log_lacks": [("rs.log", "code-action-resolve-extra")],
    },
    {
        "name": "sticky scroll pins the enclosing function header while scrolled",
        "events": [
            *open_by_palette("sticky", 0.2),
            {"t": 1.1, "type": "wheel", "key": "editor", "dy": -160},
        ],
        "at": 1.9,
        "extra": {"sticky.rs": "fn outer() {\n" + "".join(f"    let v{i} = {i};\n" for i in range(22)) + "}\n"},
        "has": ['"key": "sticky-scroll"', '"key": "sticky-line-0"', "fn outer() {"],
    },
    {
        "name": "sticky scroll stays hidden at the top of the file",
        "events": [*open_by_palette("sticky", 0.2)],
        "at": 1.4,
        "extra": {"sticky.rs": "fn outer() {\n" + "".join(f"    let v{i} = {i};\n" for i in range(22)) + "}\n"},
        "lacks": ['"key": "sticky-scroll"', '"key": "sticky-line-0"'],
    },
    {
        "name": "source control lists git changes and branch",
        "events": [click("side-tab-scm", 0.3)],
        "at": 1.4,
        "git": True,
        "has": ['"key": "git-file-', "new.txt", "alpha.md", "main", "init — Smoke"],
    },
    {
        "name": "source control opens all uncommitted changes in one diff view",
        "events": [click("side-tab-scm", 0.3), click("git-diff-all", 1.0)],
        "at": 1.8,
        "git": True,
        "has": ['"key": "diff"', "全部更改", "alpha.md", "new.txt"],
    },
    {
        "name": "source control opens a diff for a changed file",
        "events": [click("side-tab-scm", 0.3), click("git-diff-0", 1.0)],
        "at": 1.8,
        "git": True,
        "has": ['"key": "diff"', "Git 差异", "changed"],
    },
    {
        "name": "source control stages a file and commits it",
        "events": [
            click("side-tab-scm", 0.3),
            click("git-stage-0", 0.9),
            key("p", 1.8, cmd=True, shift=True),
            typed("提交更改", 2.0),
            key("Enter", 2.4),
            typed("smoke commit", 2.9),
            key("Enter", 3.4),
        ],
        "at": 4.3,
        "git": True,
        "has": ["已提交: smoke commit"],
    },
    {
        "name": "git commit history filter narrows the log",
        "git": True,
        "zh": True,
        "events": [click("side-tab-scm", 0.3), click("git-log-filter", 1.2), typed("zzz", 1.45)],
        "at": 2.2,
        "lacks": ['"key": "git-log-0"'],
        "has": ['"key": "git-log-filter"', "没有匹配的提交"],
    },
    {
        "name": "git change marks show in the gutter",
        "events": [*open_by_palette("alpha", 0.2)],
        "at": 3.0,
        "git": True,
        "has": ["2 change marks"],
    },
    {
        "name": "source control commit history opens a patch tab",
        "events": [click("side-tab-scm", 0.3), click("git-log-0", 1.0)],
        "at": 2.0,
        "git": True,
        "has": ['"key": "git-log-0"', "init", ".patch"],
        "value_has": ["Author: Smoke", "init"],
    },
    {
        "name": "diff view stages one hunk at a time",
        "events": [
            click("side-tab-scm", 0.3),
            click("git-diff-0", 1.0),
            click("hunk-stage-0", 2.0),
        ],
        "at": 3.6,
        "git": True,
        "git_modify_head": True,
        "git_index_has": ["# Alpha Changed"],
        "has": ["已暂存所选块", "hunk-stage-0"],
        "lacks": ["hunk-stage-1"],
    },
    {
        "name": "diff view stages selected lines within a hunk",
        "events": [
            click("side-tab-scm", 0.3),
            click("git-diff-0", 1.0),
            click("hunk-lines-0", 1.9),
            click("hunk-line-0-0", 2.4),
            click("hunk-stage-lines-0", 3.0),
        ],
        "at": 4.6,
        "git": True,
        "git_lines": True,
        "git_index_has": ["# Alpha", "# Zeta One"],
        "git_index_lacks": ["# Zeta Two"],
        "has": ["已暂存所选行", "hunk-lines-0"],
        "lacks": ['"key": "hunk-lines-panel"'],
    },
    {
        "name": "branch picker switches to another local branch",
        "events": [
            click("side-tab-scm", 0.3),
            click("branch-switch", 0.9),
            click("branch-row-1", 1.6),
        ],
        "at": 2.8,
        "git": True,
        "git_branches": ["aaa-feature"],
        "has": ["已切换到分支: aaa-feature", "aaa-feature"],
    },
    {
        "name": "lightweight definition jumps across files without LSP",
        "events": [
            *open_by_palette("main", 0.2),
            key("g", 1.0, cmd=True), typed("2:5", 1.2), key("Enter", 1.5),
            key("F12", 1.9),
        ],
        "at": 2.7,
        "extra": {
            "main.rs": "fn main() {\n    helper();\n}\n",
            "lib.rs": "pub fn helper() -> i32 { 1 }\n",
        },
        "has": ['"name": "lib.rs"', "lib.rs"],
        "value_has": ["fn helper() -> i32"],
    },
    {
        "name": "lightweight references lists usages without LSP",
        "events": [
            *open_by_palette("main", 0.2),
            key("g", 1.0, cmd=True), typed("2:5", 1.2), key("Enter", 1.5),
            key("F12", 1.9, shift=True),
        ],
        "at": 2.8,
        "extra": {
            "main.rs": "fn main() {\n    helper();\n}\n",
            "lib.rs": "pub fn helper() -> i32 { 1 }\n",
        },
        "has": ['"key": "locations-panel"', '"key": "loc-0"', "lib.rs", "main.rs"],
    },
    {
        "name": "external rustfmt formats when no language server is running",
        "events": [*open_by_palette("be", 0.2), key("f", 1.0, shift=True, alt=True)],
        "at": 2.2,
        "value_has": ["fn main() {\n    let rune = 1;"],
        "value_lacks": ["fn main() { let rune = 1; }"],
        "has": ["已用外部格式化器整理"],
    },
    {
        "name": "C++ headers reuse the running C++ language server",
        "events": [
            *open_by_palette("main", 0.2),
            *open_by_palette("util", 1.8),
            key("m", 3.4, cmd=True, shift=True),
        ],
        "at": 4.4,
        "lsp": True,
        "extra": {
            "main.cpp": '#include "util.h"\nint main() { return helper(); }\n',
            "util.h": "int helper();\n",
        },
        "cfg": '[lsp]\ncpp = "{py} {fake} --tag=cpp --log={root}/cpp.log"\nc = "{py} {fake} --tag=c --log={root}/c.log"\n',
        "log_has": [["cpp.log", "recv\tinitialize"], ["cpp.log", "didOpen\tcpp "]],
        "log_absent": ["c.log"],
        "has": ["fakelsp:cpp"],
    },
    {
        "name": "JSON files start the configured language server with id json",
        "events": [*open_by_palette("data", 0.2), key("m", 2.7, cmd=True, shift=True)],
        "at": 3.7,
        "lsp": True,
        "extra": {"data.json": '{"name": "liditor", "count": 1}\n'},
        "cfg": '[lsp]\njson = "{py} {fake} --tag=json --log={root}/json.log"\n',
        "log_has": [["json.log", "didOpen\tjson "], ["json.log", "recv\tinitialize"]],
        "has": ["fakelsp:json"],
    },
    {
        "name": "open config file command edits config.toml as toml",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("打开配置文件", 0.45),
            key("Enter", 0.85),
        ],
        "at": 1.4,
        "has": ['"name": "config.toml"', '"name": "toml"'],
        "value_has": ["# defaults (zh, night)"],
    },
    {
        "name": "diff view stages selected CRLF lines preserving carriage returns",
        "extra": {"zeta-crlf.txt": "alpha\r\nbeta\r\ngamma\r\n"},
        "git": True,
        "git_worktree_writes": {"zeta-crlf.txt": "alpha\r\nBETA\r\ngamma\r\n"},
        "events": [
            click("side-tab-scm", 0.3),
            click("git-diff-1", 1.0),
            click("hunk-lines-0", 1.9),
            click("hunk-line-0-0", 2.4),
            click("hunk-line-0-1", 2.8),
            click("hunk-stage-lines-0", 3.3),
        ],
        "at": 4.5,
        "git_index_exact": [["zeta-crlf.txt", "alpha\r\nBETA\r\ngamma\r\n"]],
        "has": ["暂存的更改"],
        "lacks": ["hunk-lines-panel"],
    },
    {
        "name": "diff view stages full EOF replacement without adding a trailing newline",
        "extra": {"zeta-eof.txt": "alpha\nbeta"},
        "git": True,
        "git_worktree_writes": {"zeta-eof.txt": "alpha\nBETA"},
        "events": [
            click("side-tab-scm", 0.3),
            click("git-diff-1", 1.0),
            click("hunk-lines-0", 1.9),
            click("hunk-line-0-0", 2.4),
            click("hunk-line-0-1", 2.8),
            click("hunk-stage-lines-0", 3.3),
        ],
        "at": 4.5,
        "git_index_exact": [["zeta-eof.txt", "alpha\nBETA"]],
        "has": ["暂存的更改"],
        "lacks": ["hunk-lines-panel"],
    },
    {
        "name": "diff view stages only EOF addition as a separate new line",
        "extra": {"zeta-eof.txt": "alpha\nbeta"},
        "git": True,
        "git_worktree_writes": {"zeta-eof.txt": "alpha\nBETA"},
        "events": [
            click("side-tab-scm", 0.3),
            click("git-diff-1", 1.0),
            click("hunk-lines-0", 1.9),
            click("hunk-line-0-1", 2.4),
            click("hunk-stage-lines-0", 3.0),
        ],
        "at": 4.2,
        "git_index_exact": [["zeta-eof.txt", "alpha\nbeta\nBETA"]],
        "has": ["已暂存所选行"],
    },
    {
        # Discard All touches tracked alpha.md and untracked files without depending on
        # SCM row order (the runner's untracked config.toml sorts before new.txt).
        "name": "discarding all closes an untracked open tab and restores a tracked open tab",
        "events": [
            *open_by_palette("new", 0.4),
            click("side-tab-scm", 2.0),
            click("git-discard-all", 2.8),
            click("git-discard-confirm", 3.6),
        ],
        "at": 4.6,
        "git": True,
        "log_absent": ["new.txt"],
        "count": [['"role": "tab"', 2]],
        "has": ["已放弃更改"],
        "value_has": ["# Alpha"],
        "value_lacks": ["untracked"],
    },
    {
        "name": "source control discards a file after confirmation",
        "events": [
            click("side-tab-scm", 0.3),
            click("git-discard-0", 1.0),
            click("git-discard-confirm", 1.7),
        ],
        "at": 2.7,
        "git": True,
        "has": ["已放弃更改", "new.txt", "git-discard-all"],
        "lacks": ["git-discard-confirm"],
        "value_has": ["# Alpha"],
        "value_lacks": ["changed"],
    },
    {
        "name": "source control discard cancel keeps the change",
        "events": [
            click("side-tab-scm", 0.3),
            click("git-discard-0", 1.0),
            click("git-discard-cancel", 1.7),
        ],
        "at": 2.5,
        "git": True,
        "has": ["alpha.md", "new.txt", "git-file-1"],
        "lacks": ["已放弃更改", "git-discard-confirm"],
    },
    {
        "name": "move tab left reorders open tabs",
        "events": [
            *open_by_palette("alpha", 0.2),
            *open_by_palette("beta", 1.1),
            key("p", 2.0, cmd=True, shift=True),
            typed("标签左移", 2.2),
            key("Enter", 2.6),
        ],
        "at": 3.2,
        "matches": [
            r'"key": "tab-0",\s*"name": "beta\.rs"',
            r'"key": "tab-1",\s*"name": "alpha\.md"',
        ],
    },
    {
        # Settings writes config.toml and the next launch comes back in that look.
        "name": "settings persist theme to config and survive relaunch",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("白昼", 1.1),
            click("set-theme-day", 1.6),
        ],
        "at": 2.2,
        "config_written": ['theme = "day"', "# defaults (zh, night)"],
        "relaunch": True,
        "relaunch_at": 1.2,
        "log_has": [("session.json", '"theme":"day"')],
        "has": ["# Alpha"],
    },
    {
        # Recording a chord in the keymap editor writes a [keys] override.
        "name": "keybinding recorder rebinds save as and persists",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("键位编辑器", 0.45),
            key("Enter", 0.85),
            click("keymap-record-5", 1.3),
            key("s", 1.8, ctrl=True, alt=True),
        ],
        "at": 2.5,
        "config_written": ["[keys]", '"Ctrl+Alt+S" = "save as"'],
        "has": ["Ctrl+Alt+S", "keymap-reset-5"],
        "relaunch": True,
        "relaunch_events": [key("p", 0.4, cmd=True, shift=True), typed("键位编辑器", 0.65), key("Enter", 1.05)],
        "relaunch_at": 1.6,
    },
    {
        "name": "file tree filter narrows to matching files",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("过滤文件", 0.45),
            key("Enter", 0.85),
            typed("beta", 1.25),
        ],
        "at": 1.9,
        "has": ['"key": "tree-filter"', "tree-file-", "beta.rs", "过滤"],
        "lacks": ["notes.txt"],
    },
    {
        "name": "pin tab marks the tab in the strip",
        "events": [
            *open_by_palette("alpha", 0.2),
            key("p", 1.0, cmd=True, shift=True),
            typed("固定", 1.25),
            key("Enter", 1.65),
        ],
        "at": 2.1,
        "has": ["已固定标签页", '"key": "tab-0"', "alpha.md"],
    },
    {
        "name": "gutter fold arrow collapses the block",
        "events": [*open_by_palette("fold"), click("fold-0", 1.1)],
        "at": 1.8,
        "extra": {"fold.rs": "fn main() {\n    let a = 1;\n    let b = 2;\n}\n"},
        "value_has": ["fn main() { …"],
        "value_lacks": ["let a"],
        "has": ["已折叠"],
    },
    {
        "name": "gutter fold arrow expands the block again",
        "events": [*open_by_palette("fold"), click("fold-0", 1.1), click("fold-0", 1.8)],
        "at": 2.5,
        "extra": {"fold.rs": "fn main() {\n    let a = 1;\n    let b = 2;\n}\n"},
        "value_has": ["let a = 1;"],
        "value_lacks": ["…"],
        "has": ["已展开"],
    },
    {
        "name": "go to matching bracket jumps to the closing brace",
        "events": [
            *open_by_palette("brace"),
            key("p", 0.95, cmd=True),
            typed(":1:8", 1.15),
            key("Enter", 1.5),
            key("p", 1.9, cmd=True, shift=True),
            typed("匹配括号", 2.1),
            key("Enter", 2.5),
        ],
        "at": 3.1,
        "extra": {"brace.rs": "fn a() {\n    x\n}\n"},
        "matches": [r"(Ln 3, Col 1|行 3，列 1)"],
    },
    {
        "name": "alt click adds a second caret",
        "events": [
            *open_by_palette("cols"),
            {"t": 1.0, "hold": "alt"},
            {"t": 1.2, "type": "click", "x": 341, "y": 83},
            {"t": 1.5, "hold": ""},
        ],
        "at": 2.0,
        "extra": {"cols.txt": "aa bb\ncc dd\nee ff\n"},
        "has": ["2 光标"],
    },
    {
        "name": "shift alt column drag selects one column across lines",
        "events": [
            *open_by_palette("cols"),
            {"t": 1.0, "hold": "shift+alt"},
            {"t": 1.2, "type": "drag", "x": 320, "y": 83, "dx": 18, "dy": 36, "dur": 0.4},
            {"t": 1.9, "hold": ""},
            typed("Z", 2.1),
        ],
        "at": 2.6,
        "extra": {"cols.txt": "aa bb\ncc dd\nee ff\n"},
        "value_has": ["aa Z\ncc Z\nee Z\n"],
    },
    {
        "name": "markdown preview mode renders rich content",
        "events": [*open_by_palette("rich", 0.2)],
        "at": 2.4,
        "cfg": 'markdown_mode = "preview"\n',
        "extra": {"rich.md": '# 渲染测试\n\n**粗体** 与 *斜体* 与 ~~删除线~~ 与 `行内代码`\n\n> 引用段落\n\n- [x] 已完成任务\n- [ ] 待办任务\n\n| 名称 | 数值 |\n| --- | ---: |\n| Alpha | 42 |\n| Beta | 7 |\n\n```rust\nfn main() { let x = 1; }\n```\n\n```mermaid\ngraph LR\n  A[开始] --> B{判断}\n  B -->|是| C[结束]\n```\n\n行内公式 $E = mc^2$ 与块级公式：\n\n$$\n\\int_0^1 x^2 \\, dx = \\frac{1}{3}\n$$\n\n[链接示例](https://example.com)\n'},
        "has": ["preview-scroll", "渲染测试", "粗体", "已完成任务", "Alpha", "链接示例", '"key": "diagram"', '"key": "math"'],
        "lacks": ['"role": "multiline-text-input"'],
    },
    {
        "name": "markdown live edit shows editor and preview together",
        "events": [*open_by_palette("alpha", 0.2)],
        "at": 2.4,
        "cfg": 'markdown_mode = "live"\n',
        "has": ['"key": "preview-scroll"', '"role": "multiline-text-input"', "preview-sec-0"],
    },
    {
        "name": "settings markdown mode cards switch to preview and persist",
        "events": [
            *open_by_palette("alpha", 0.2),
            click("settings-toggle", 1.0),
            click("set-cat-markdown", 1.4),
            click("set-md-preview", 1.8),
            click("settings-toggle", 2.3),
        ],
        "at": 3.2,
        "config_written": ['markdown_mode = "preview"'],
        "has": ["preview-scroll", "preview-sec-0"],
        "lacks": ['"role": "multiline-text-input"'],
    },
    {
        "name": "font antialiasing choice filters settings and persists",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("抗锯齿", 1.15),
            click("set-aa", 1.6),
        ],
        "at": 2.2,
        "config_written": ['font_smoothing = "gray"'],
        "has": ["字体抗锯齿与平滑"],
    },
    {
        "name": "font settings show custom primary fallback and local fonts",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("字体列表", 1.1),
        ],
        "at": 1.8,
        "has": ['"key": "font-primary-input"', '"key": "font-fallback-input"', "本机字体", "中文/回退字体"],
    },
    {
        "name": "ui density chips apply and persist",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("界面尺寸", 1.15),
            click("set-density-large", 1.6),
        ],
        "at": 2.3,
        "config_written": ['ui_density = "large"'],
        "has": ["界面尺寸", "自动", "舒适"],
    },
    {
        "name": "accent colour swatch applies and persists",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("强调色", 1.15),
            click("set-accent-purple", 1.6),
        ],
        "at": 2.2,
        "config_written": ['accent = "#BF5AF2"'],
        "has": ["强调色", "默认"],
    },
    {
        "name": "file icons toggle filters settings and persists off",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("文件图标", 1.15),
            click("set-file-icons", 1.6),
        ],
        "at": 2.2,
        "config_written": ['file_icons = "false"'],
        "has": ["文件图标: 关"],
    },
    {
        "name": "glass effects toggle filters settings and persists off",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("磨砂", 1.2),
            click("set-glass", 1.7),
        ],
        "at": 2.3,
        "config_written": ['glass_effects = "false"'],
        "has": ["磨砂玻璃与氛围特效: 关"],
    },
    {
        "name": "glass background presets and controls show in settings",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("玻璃", 1.2),
            click("set-bg-ocean", 1.8),
        ],
        "at": 2.4,
        "config_written": ['background = "ocean"'],
        "has": [
            '"key": "set-bg-aurora"', '"key": "set-bg-sunset"', '"key": "set-bg-ocean"',
            '"key": "set-bg-solid"', '"key": "set-bg-image"', '"key": "set-background-image"',
            '"key": "set-bg-dim"', '"key": "set-glass-ambient"', '"key": "set-glass-reset"',
            '"key": "set-window-backdrop"',
        ],
    },
    {
        "name": "glass background image path input persists and switches mode",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("背景图片", 1.2),
            {"t": 1.8, "type": "wheel", "key": "settings-scroll", "dy": -320},
            click("set-background-image", 2.2),
            typed("/tmp/bg.png", 2.45),
        ],
        "at": 3.1,
        "config_written": ['background_image = "/tmp/bg.png"', 'background = "image"'],
        "has": ['"key": "set-background-image"', '"key": "set-bg-image"'],
    },
    {
        "name": "glass tuning sliders drag and persist with glass forced",
        "env": {"LIDITOR_GLASS": "force"},
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("玻璃", 1.15),
            {"t": 1.55, "type": "drag", "key": "set-glass-blur", "dx": 40, "dur": 0.2},
            {"t": 2.1, "type": "drag", "key": "set-glass-tint", "dx": -30, "dur": 0.2},
        ],
        "at": 2.75,
        "config_written": ['glass_blur = "', 'glass_tint = "'],
        "config_lacks": ['glass_blur = "28.0"', 'glass_tint = "0.50"'],
        "has": [
            '"key": "set-glass-blur"', '"key": "set-glass-tint"', '"key": "set-glass-highlight"',
            '"key": "set-glass-reset"', '"key": "set-window-backdrop"',
        ],
    },
    {
        "name": "glass background image path and reset persist defaults",
        "cfg": 'lang = "zh"\nbackground = "image"\nbackground_image = "/tmp/none.png"\nglass_blur = 44\nglass_tint = 0.8\nsidebar_opacity = 0.4\n',
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("恢复", 1.2),
            click("set-glass-reset", 1.8),
        ],
        "at": 2.4,
        "config_written": ['background = "aurora"', 'background_image = ""', 'glass_blur = "28.0"', 'glass_tint = "0.50"', 'sidebar_opacity = "0.82"'],
        "config_lacks": ['glass_blur = "44"', 'glass_tint = "0.8"', 'sidebar_opacity = "0.4"'],
        "has": ['"key": "set-glass-reset"', "已恢复默认玻璃参数"],
    },
    {
        "name": "surface style chips switch to classic and persist",
        "events": [click("settings-toggle", 0.2), click("set-style-classic", 0.6)],
        "at": 1.4,
        "config_written": ['style = "classic"'],
        "has": ["方正简洁", "圆角现代", "外观与主题"],
        "lacks": ['"key": "ambient-a"'],
    },
    {
        "name": "settings search filters sections live",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.9),
            typed("主题", 1.3),
        ],
        "at": 1.9,
        "has": ["极夜", "白昼", "幻境", "暖棕"],
        "lacks": ["界面语言", "制表符宽度"],
    },
    {
        "name": "markdown view icons switch layout and persist",
        "events": [click("md-view-preview", 0.55)],
        "at": 1.4,
        "config_written": ['markdown_mode = "preview"'],
        "has": [
            '"key": "md-view-group"',
            '"key": "md-view-source"',
            '"key": "md-view-live"',
            '"key": "md-view-split"',
            "preview-sec-0",
        ],
    },
    {
        "name": "quick open shows a hit count and relative paths",
        "events": [key("p", 0.2, cmd=True), typed("util", 0.45)],
        "at": 0.95,
        "extra": {"pkg/util.rs": "pub fn util() {}\n"},
        "has": ['"key": "palette-count"', "1 个结果", "pkg/util.rs"],
    },
    {
        "name": "quick opening a nested file expands and reveals it in the explorer",
        "events": [*open_by_palette("util", 0.2)],
        "at": 1.0,
        "extra": {"pkg/util.rs": "pub fn util() {}\n"},
        "has": ['"key": "tree-file-pkg/util.rs"', '"key": "tree-dir-pkg"', '"key": "tab-0"'],
    },
    {
        "name": "right-clicking an explorer file opens its context menu",
        "events": [secondary_click("tree-file-beta.rs", 0.35)],
        "at": 0.9,
        "has": ['"key": "tree-ctx-open"', '"key": "tree-ctx-reveal"', '"key": "tree-ctx-rename"', '"key": "tree-ctx-delete"', '"key": "tree-ctx-copy-path"'],
    },
    {
        "name": "explorer context menu copies the row path",
        "events": [secondary_click("tree-file-beta.rs", 0.35), click("tree-ctx-copy-path", 0.85)],
        "at": 1.35,
        "zh": True,
        "has": ['"key": "note-toast"', "复制路径"],
        "lacks": ['"key": "tree-ctx-open"'],
    },
    {
        "name": "explorer keyboard navigation moves selection and opens with Enter",
        "events": [click("tree-file-beta.rs", 0.3), key("Down", 0.75), key("Enter", 1.15)],
        "at": 1.7,
        "zh": True,
        "has": ['"key": "tab-0"', '"key": "tab-1"', "notes.txt", '"key": "tab-bar"'],
    },
    {
        "name": "theme preview cards include new themes and persist",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("北境", 1.1),
            click("set-theme-nord", 1.65),
        ],
        "at": 2.3,
        "config_written": ['theme = "nord"'],
        "has": ["北境", "深色", "浅色"],
    },
    {
        "name": "custom theme file loads, applies and persists selection",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("极光", 1.1),
            click("set-custom-theme-aurora", 1.65),
        ],
        "at": 2.3,
        "theme_files": {
            "aurora.toml": 'name = "极光 Aurora"\ndark = true\n\n[colors]\nbg = "#123456"\ntext = "#F0F0F0"\naccent = "#FF00AA"\n\n[syntax]\nkeyword = "#112233"\n'
        },
        "config_written": ['custom_theme = "aurora"'],
        "has": ["极光 Aurora", "自定义主题 (1)", "深色"],
    },
    {
        "name": "custom theme selection survives relaunch",
        "events": [click("settings-toggle", 0.25)],
        "at": 0.9,
        "cfg": 'custom_theme = "aurora"\n',
        "theme_files": {
            "aurora.toml": 'name = "极光 Aurora"\ndark = true\n\n[colors]\nbg = "#123456"\ntext = "#F0F0F0"\naccent = "#FF00AA"\n'
        },
        "has": ["极光 Aurora", '"key": "settings"'],
    },
    {
        "name": "new theme button creates and opens a template",
        "events": [click("settings-toggle", 0.2), click("theme-new", 0.65)],
        "at": 1.5,
        "has": ['"name": "custom.toml"', "我的主题"],
        "value_has": ["[colors]", "[syntax]", 'name = "我的主题"'],
    },
    {
        "name": "status bar shows position, indent, encoding and language",
        "events": [],
        "at": 0.8,
        "has": ["行 1，列 1", "空格: 4", "UTF-8", "LF", "无 BOM", "markdown", "0 错误 0 警告"],
    },
    {
        "name": "settings modules overview toggles modules and persists",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("模块", 1.15),
            click("mod-glass", 1.65),
        ],
        "at": 2.3,
        "config_written": ['glass_effects = "false"'],
        "has": ['"key": "mod-git-blame"', '"key": "mod-git-marks"', '"key": "mod-lsp"', '"key": "mod-file-icons"', "磨砂玻璃与氛围特效: 关"],
    },
    {
        "name": "tab width stepper increments and persists",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("制表符", 1.15),
            click("set-tab-inc", 1.65),
        ],
        "at": 2.3,
        "config_written": ['tab_width = "5"'],
        "has": ['"key": "set-tab-dec"', '"key": "set-tab-value"', '"key": "set-tab-inc"'],
    },
    {
        "name": "editor context menu shows navigation edit and command items",
        "events": [*open_by_palette("notes", 0.2), secondary_click("editor", 0.95)],
        "at": 1.5,
        "has": [
            '"key": "ctx-liditor.definition"',
            '"key": "ctx-liditor.commands"',
            "转到定义",
            "查找引用",
            "重命名符号",
            "格式化文档",
            "命令面板",
            "全选",
            "剪切",
        ],
    },
    {
        "name": "editor context menu runs command palette",
        "events": [
            *open_by_palette("notes", 0.2),
            secondary_click("editor", 0.95),
            click("ctx-liditor.commands", 1.55),
        ],
        "at": 2.3,
        "has": ['"key": "palette-panel"', '"key": "palette-input"'],
    },
    {
        "name": "auto color mode follows light system appearance",
        "events": [],
        "at": 1.0,
        "theme": "light",
        "cfg": 'color_mode = "auto"\n',
        "has": ["# Alpha"],
        "log_has": [("session.json", '"theme":"day"')],
    },
    {
        "name": "auto color mode follows dark system appearance",
        "events": [],
        "at": 1.0,
        "theme": "dark",
        "cfg": 'color_mode = "auto"\n',
        "has": ["# Alpha"],
        "log_has": [("session.json", '"theme":"night"')],
    },
    {
        "name": "color mode chips switch to light and persist",
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("跟随系统", 1.15),
            click("set-mode-light", 1.65),
        ],
        "at": 2.3,
        "theme": "dark",
        "config_written": ['color_mode = "light"'],
        "has": ["浅色: 白昼", '"key": "set-mode-auto"', '"key": "set-mode-light"', '"key": "set-mode-dark"'],
    },
    {
        "name": "start page shows actions and recent workspaces on empty workspace",
        "events": [],
        "at": 1.0,
        "empty": True,
        "has": ['"key": "welcome-panel"', "Liditor", "版本", "开始", '"key": "welcome-settings"', '"key": "welcome-new"', "转到文件", "最近", "清空"],
        "lacks": ['"key": "side-tab-explorer"', '"key": "tab-0"'],
    },
    {
        "name": "start page new file opens a plain untitled editor",
        "events": [click("welcome-new", 0.55)],
        "at": 1.3,
        "empty": True,
        "has": ['"key": "tab-0"', "untitled-1.md"],
        "lacks": ['"key": "welcome-panel"'],
    },
    {
        "name": "Ctrl+comma opens the settings modal",
        "events": [key(",", 0.25, cmd=True)],
        "at": 1.0,
        "has": ['"key": "settings"', '"key": "settings-search"'],
    },
    {
        "name": "save inserts a final newline when enabled",
        "extra": {"noeol.txt": "abc"},
        "cfg": 'lang = "en"\ninsert_final_newline = true\n',
        "events": [*open_by_palette("noeol"), key("s", 0.95, cmd=True)],
        "at": 1.3,
        "log_has": [("noeol.txt", "abc\n")],
    },
    {
        "name": "double-clicking a tab closes it",
        "events": [key("n", 0.2, cmd=True), double_click("tab-0", 0.7)],
        "at": 1.2,
        "zh": True,
        "count": [['"role": "tab"', 2]],
    },
    {
        # Same proven input pattern as the double-click case above, closing background
        # tab-0 (alpha.md) while untitled is active: active must remap 1 -> 0 and stay open.
        "name": "closing a background tab before the active tab keeps the same document active",
        "zh": True,
        "events": [key("n", 0.2, cmd=True), double_click("tab-0", 0.7)],
        "at": 1.5,
        "count": [['"role": "tab"', 2]],
        "matches": [r'"key": "tab-0",\s*"name": "untitled-[^"]+\.md"'],
        "value_lacks": ["# Alpha"],
        "lacks": ['"key": "tab-1"', '"key": "editor-empty"', '"key": "welcome-panel"'],
    },
    {
        "name": "close other tabs keeps the active tab and closes clean background tabs",
        "zh": True,
        "events": [
            *open_by_palette("be", 0.2),
            *open_by_palette("no", 1.4),
            key("p", 2.6, cmd=True, shift=True),
            typed("关闭其他标签页", 2.9),
            key("Enter", 3.3),
        ],
        "at": 4.2,
        "count": [['"role": "tab"', 2]],
        "has": ['"key": "tab-0"'],
        "lacks": ['"key": "tab-1"'],
        "value_has": ["rune appears twice"],
    },
    {
        "name": "close saved tabs also closes the active clean saved tab",
        "zh": True,
        "events": [
            *open_by_palette("be", 0.2),
            key("p", 1.4, cmd=True, shift=True),
            typed("关闭已保存的标签页", 1.7),
            key("Enter", 2.1),
        ],
        "at": 3.0,
        "count": [['"role": "tab"', 0]],
        "has": ['"key": "editor-empty"', '"key": "empty-new"'],
    },
    {
        # Winc layout: the sidebar toggle sits in the tab row, and collapsing leaves no left
        # chrome at all (no VS Code activity rail, no sidebar tabs).
        "name": "tab-row sidebar toggle hides the explorer with no rail left",
        "events": [click("sidebar-toggle", 0.3)],
        "at": 0.9,
        "lacks": ['"key": "tree-scroll"', '"key": "sidebar"', '"key": "activity-rail"', '"key": "rail-explorer"', '"key": "side-tab-explorer"'],
        "has": ['"key": "tab-bar"', '"key": "sidebar-toggle"', '"key": "tab-0"'],
    },
    {
        "name": "tab-row sidebar toggle reopens the explorer after it was collapsed",
        "events": [click("sidebar-toggle", 0.3), click("sidebar-toggle", 0.8)],
        "at": 1.3,
        "has": ['"key": "tab-bar"', '"key": "sidebar-toggle"', '"key": "sidebar"', '"key": "tree-scroll"', '"key": "side-tab-explorer"', '"key": "side-tab-outline"', '"key": "side-tab-scm"'],
        "lacks": ['"key": "activity-rail"', '"key": "rail-explorer"'],
    },
    {
        "name": "command palette shows bilingual command subtitles",
        "events": [key("p", 0.2, cmd=True, shift=True), typed("关闭标签", 0.45)],
        "at": 0.9,
        "zh": True,
        "has": ["关闭标签页", "Close Tab"],
    },
    {
        "name": "file tree sort and size details persist",
        "extra": {"data.json": '{"a": 1}\n'},
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("搜索设置", 0.45),
            key("Enter", 0.85),
            typed("文件树", 1.15),
            click("set-tree-details", 1.65),
            click("set-tree-sort", 2.05),
        ],
        "at": 2.8,
        "config_written": ['tree_details = "true"', 'tree_sort = "modified"'],
        "has": ['"key": "set-tree-details"', '"key": "set-tree-sort"', "9 B"],
    },
    {
        "name": "format on save runs the external formatter before writing",
        "extra": {"messy.rs": 'fn main(){let x=1;let y=2;println!("{}",x+y);}\n'},
        "cfg": 'lang = "en"\nformat_on_save = true\n',
        "events": [*open_by_palette("messy"), typed("\n", 0.8), key("s", 0.95, cmd=True)],
        "at": 1.4,
        "log_has": [("messy.rs", "let x = 1;")],
    },
    {
        "name": "trim on save leaves Markdown hard breaks intact",
        "extra": {"trail.md": "line one  \nline two\n"},
        "cfg": 'lang = "en"\ntrim_on_save = true\n',
        "events": [*open_by_palette("trail"), key("s", 0.95, cmd=True)],
        "at": 1.3,
        "log_has": [("trail.md", "line one  \n")],
    },
    {
        "name": "trim on save trims trailing spaces in regular files",
        "extra": {"trail.rs": "fn a() {  \n}\n"},
        "cfg": 'lang = "en"\ntrim_on_save = true\n',
        "events": [*open_by_palette("trail"), key("s", 0.95, cmd=True)],
        "at": 1.3,
        "log_has": [("trail.rs", "fn a() {\n}\n")],
    },
    {
        "name": "double-click opens an explorer file as a pinned tab",
        "events": [double_click("tree-file-beta.rs", 0.35), key(",", 1.0, cmd=True)],
        "at": 1.7,
        "zh": True,
        "matches": [r'"key": "tab-1",\s*"name": "beta\.rs"'],
        "has": ['"key": "settings"'],
    },
    {
        "name": "single-click explorer previews replace each other",
        "events": [click("tree-file-beta.rs", 0.3), click("tree-file-notes.txt", 0.65)],
        "at": 1.2,
        "zh": True,
        "matches": [r'"key": "tab-1",\s*"name": "notes\.txt"'],
        "count": [['"role": "tab"', 4]],
    },
    {
        "name": "split down opens a bottom pane",
        "events": [*open_by_palette("be"), click("split-down-btn", 0.8)],
        "at": 1.4,
        "has": ['"key": "pane-header"', '"key": "split-close"', '"key": "split-divider"'],
        "count": [["multiline-text-input", 2]],
    },
    {
        "name": "Ctrl+wheel zooms the editor and persists",
        "events": [
            {"t": 0.35, "type": "wheel", "key": "editor", "dy": -100, "cmd": True},
            key(",", 0.8, cmd=True),
        ],
        "at": 1.4,
        "zh": True,
        "config_written": ['zoom = "1.10"'],
        "has": ['"key": "set-zoom-reset"', "110%"],
    },
    {
        # Closing the last tab in an open workspace keeps the explorer and the tab row; only the
        # right editor pane shows an empty state (not the full-window start page).
        "name": "closing the last tab keeps the explorer and shows the editor empty state",
        "events": [*open_by_palette("beta", 0.2), key("w", 1.1, cmd=True), key("w", 1.6, cmd=True)],
        "at": 2.2,
        "zh": True,
        "lacks": ['"key": "tab-0"', '"key": "welcome-panel"'],
        "has": ['"key": "sidebar"', '"key": "tree-scroll"', '"key": "side-tab-explorer"', '"key": "tab-bar"', '"key": "sidebar-toggle"', '"key": "editor-empty"', '"key": "empty-new"', '"key": "empty-open-file"', '"key": "empty-goto-file"', "没有打开的文件"],
    },
    {
        "name": "new file from the empty editor pane opens an editor tab",
        "events": [*open_by_palette("beta", 0.2), key("w", 1.1, cmd=True), key("w", 1.6, cmd=True), click("empty-new", 2.2)],
        "at": 2.8,
        "has": ['"key": "tab-0"', '"key": "tab-bar"', '"key": "editor"'],
        "lacks": ['"key": "welcome-panel"', '"key": "editor-empty"'],
    },
    {
        # The minimap is a navigation control: clicking it jumps to the proportional line and
        # centres the editor on it (the file is 200 lines; the centre click lands near line 101).
        "name": "clicking the minimap jumps to the proportional line",
        "extra": {"big.rs": "".join(f"pub fn item_{i:03}(v: i32) -> i32 {{ v + {i} }}\n" for i in range(200))},
        "events": [*open_by_palette("big", 0.2), click("sidebar-toggle", 1.0), click("minimap", 1.45)],
        "at": 2.0,
        "zh": True,
        "has": ['"key": "minimap"'],
        "matches": [r"行 10[01]，列 1"],
    },
    {
        "name": "dragging the minimap scrolls the editor continuously",
        "extra": {"big.rs": "".join(f"pub fn item_{i:03}(v: i32) -> i32 {{ v + {i} }}\n" for i in range(200))},
        "events": [*open_by_palette("big", 0.2), click("sidebar-toggle", 1.0),
                   {"t": 1.35, "type": "drag", "key": "minimap", "dy": 80, "dur": 0.3}],
        "at": 2.1,
        "zh": True,
        "has": ['"key": "minimap"'],
        "matches": [r"行 1[45]\d，列 1"],
    },
    {
        "name": "C sources stay in the code editor even when Markdown mode is preview",
        "cfg": 'lang = "zh"\nmarkdown_mode = "preview"\n',
        "extra": {"led.c": "int main(void) {\n    return 0;\n}\n"},
        "events": [*open_by_palette("led.c", 0.2)],
        "at": 1.2,
        "has": ['"key": "editor"'],
        "value_has": ["int main(void)"],
        "lacks": ['"key": "md-view-group"', "preview-sec-0"],
    },
    {
        "name": "folded block keeps its unfold arrow below the first line",
        "extra": {"block.c": "// one\n// two\na = {\n    1,\n    2,\n};\n"},
        "events": [*open_by_palette("block", 0.2), click("fold-2", 1.2)],
        "at": 1.9,
        "value_has": ["a = { …"],
        "value_lacks": ["    1,"],
        "has": ['"key": "fold-2"', "已折叠"],
    },
    {
        "name": "folded block below the first line expands again",
        "extra": {"block.c": "// one\n// two\na = {\n    1,\n    2,\n};\n"},
        "events": [*open_by_palette("block", 0.2), click("fold-2", 1.2), click("fold-2", 1.9)],
        "at": 2.6,
        "value_has": ["1,"],
        "value_lacks": ["…"],
        "has": ["已展开"],
    },
    {
        "name": "status path chip opens the path popover with copy and quick open actions",
        "events": [*open_by_palette("beta", 0.2), click("status-path", 1.1)],
        "at": 1.7,
        "has": ['"key": "status-path"', '"key": "path-menu"', '"key": "path-crumb-0"', '"key": "path-copy"', '"key": "path-copy-rel"', '"key": "path-quick-open"'],
    },
    {
        "name": "Escape closes the status path popover",
        "events": [*open_by_palette("beta", 0.2), click("status-path", 1.1), key("Escape", 1.5)],
        "at": 2.0,
        "lacks": ['"key": "path-menu"'],
        "has": ['"key": "status-path"'],
    },
    {
        "name": "window acrylic backdrop toggle is searchable in settings and persists",
        "events": [key(",", 0.2, cmd=True), typed("亚克力", 0.55), click("set-window-backdrop", 1.1)],
        "at": 1.6,
        "zh": True,
        "config_written": ['window_backdrop = "false"'],
        "has": ['"key": "set-window-backdrop"'],
    },
    {
        "name": "vsync toggle is searchable in settings and persists",
        "events": [key(",", 0.2, cmd=True), click("settings-search", 0.5), typed("vsync", 0.7), click("set-vsync", 1.2)],
        "at": 1.7,
        "config_written": ['vsync = "false"'],
        "has": ['"key": "set-vsync"'],
    },
    {
        "name": "Git and LSP settings show repository status and configurable servers",
        "git": True,
        "zh": True,
        "events": [key(",", 0.2, cmd=True), click("set-cat-git", 0.75)],
        "at": 1.9,
        "has": [
            '"key": "set-git-refresh"', '"key": "git-open-config"', '"key": "git-program-input"',
            '"key": "set-git-blame"', '"key": "set-git-marks"', '"key": "set-lsp"',
            '"key": "lsp-lang-python"', '"key": "lsp-lang-c"', '"key": "lsp-lang-toml"',
            '"key": "lsp-key-input"', '"key": "lsp-cmd-input"', '"key": "lsp-add"', '"key": "lsp-retry"',
            '"key": "lsp-open-config"', "clangd", "pyright-langserver", "分支 main", "环境变量覆盖",
        ],
    },
    {
        "name": "Git settings refresh and persist git_program and marks toggle",
        "git": True,
        "zh": True,
        "events": [
            key(",", 0.2, cmd=True), click("set-cat-git", 0.75), click("set-git-refresh", 1.05),
            click("git-program-input", 1.3), typed("git", 1.45), click("set-git-marks", 1.8),
        ],
        "at": 2.5,
        "config_written": ['git_program = "git"', 'git_gutter_marks = "false"'],
        "has": ['"key": "set-git-refresh"', '"key": "git-program-input"', "已刷新 Git 状态"],
    },
    {
        "name": "LSP custom server form adds an entry and writes config",
        "events": [
            key(",", 0.2, cmd=True), click("settings-search", 0.55), typed("lsp", 0.75),
            {"t": 0.95, "type": "wheel", "key": "settings-scroll", "dy": -805.0, "precise": False},
            click("lsp-key-input", 1.35), typed("rust", 1.5),
            click("lsp-cmd-input", 1.7), typed("my-lsp --stdio", 1.85),
            click("lsp-add", 2.6),
        ],
        "at": 3.3,
        "config_written": ['[lsp]', 'rust = "my-lsp --stdio"'],
        "has": ['"key": "lsp-entry-0"', '"key": "lsp-remove-0"', "my-lsp --stdio"],
    },
    {
        "name": "LSP language switch disables a built-in server and persists off",
        "events": [
            key(",", 0.2, cmd=True), click("settings-search", 0.55), typed("lsp", 0.75),
            {"t": 0.95, "type": "wheel", "key": "settings-scroll", "dy": -264.5, "precise": False},
            click("lsp-lang-go", 1.35),
        ],
        "at": 2.1,
        "config_written": ['go = "off"'],
        "has": ['"key": "lsp-lang-go"', "已禁用"],
    },
    {
        "name": "LSP custom entry can be removed from settings",
        "cfg": '[lsp]\npython = "pyright-langserver --stdio"\n',
        "events": [
            key(",", 0.2, cmd=True), click("settings-search", 0.55), typed("lsp", 0.75),
            {"t": 0.95, "type": "wheel", "key": "settings-scroll", "dy": -747.5, "precise": False},
            click("lsp-remove-0", 1.35),
        ],
        "at": 2.1,
        "config_lacks": ['python = "pyright-langserver'],
        "has": ['"key": "lsp-key-input"', "还没有自定义条目"],
    },
    {
        # [lsp] TOML literal string holding double-quoted args with spaces and \" escapes.
        "name": "w2-config [lsp] quoted command line splits spaces and escaped quotes",
        "cfg": '[lsp]\nrust = \'"{py}" "{fake}" --tag=qsplit --log={root}/qsplit.log "--label=alpha beta" "say \\"hi\\""\'\n',
        "events": [*open_by_palette("beta")],
        "at": 5.0,
        "lsp": True,
        "log_has": [("qsplit.log", "recv\tinitialize"), ("qsplit.log", "--label=alpha beta"), ("qsplit.log", 'say "hi"')],
        "log_lacks": [("qsplit.log", '"--label'), ("qsplit.log", '\\"hi\\"')],
        "has": ["beta.rs"],
    },
    {
        # LIDITOR_LSP environment override also uses shell-like splitting, not split_whitespace.
        "name": "w2-config LIDITOR_LSP env quotes keep spaced script path and tag together",
        "extra": {"pkg dir/fake lsp copy.py": open(FAKE, encoding="utf-8").read()},
        "env": {"LIDITOR_LSP": '"{py}" "{root}/pkg dir/fake lsp copy.py" --tag="env quoted" --log={root}/envq.log'},
        "events": [*open_by_palette("beta"), key("m", 3.2, cmd=True, shift=True)],
        "at": 5.0,
        "lsp": True,
        "has": ["fakelsp:env quoted", "beta.rs"],
        "log_has": [("envq.log", "recv\tinitialize"), ("envq.log", "--tag=env quoted")],
        "log_lacks": [("envq.log", '"env quoted"')],
    },
    {
        # Recording a chord evicts BOTH the old action binding (even under a different key) and
        # any differently-cased/spaced combo holder, and round-trips cleanly across relaunch.
        "name": "w2-config [keys] override evicts conflicting combo and action then round-trips",
        "cfg": 'lang = "zh"\n[keys]\n"Ctrl+Alt+B" = "save as"\n"ctrl+alt+b" = "toggle sidebar"\n"F9" = "save"\n',
        "events": [
            key("p", 0.2, cmd=True, shift=True),
            typed("键位编辑器", 0.45),
            key("Enter", 0.85),
            click("keymap-record-4", 1.3),
            key("b", 1.8, ctrl=True, alt=True),
        ],
        "at": 2.5,
        "config_written": ['"Ctrl+Alt+B" = "save"'],
        "config_lacks": ['"save as"', '"toggle sidebar"', '"F9"', '"ctrl+alt+b" ='],
        "has": ["Ctrl+Alt+B", "keymap-reset-4"],
        "relaunch": True,
        "relaunch_events": [key("p", 0.4, cmd=True, shift=True), typed("键位编辑器", 0.65), key("Enter", 1.05)],
        "relaunch_at": 1.6,
    },
    {
        "name": "w3-replace dirty open buffer keeps unsaved edit and disk untouched",
        "events": [
            *open_by_palette("be"),
            click("editor", 1.0),
            key("a", 1.2, cmd=True),
            typed("kept rune here", 1.45),
            key("f", 2.4, cmd=True, shift=True),
            typed("rune", 2.75),
            key("Tab", 3.25),
            typed("*.rs", 3.5),
            click("search-toggle-replace", 4.1),
            typed("RUNE", 4.45),
            click("search-replace-all", 5.1),
            key("Escape", 5.7),
        ],
        "at": 6.4,
        "zh": True,
        "value_has": ["kept RUNE here"],
        "value_lacks": ["let RUNE = 1", "fn main()"],
        "has": ["已替换", "个文件已更新"],
        "file_has": [("beta.rs", "fn main() { let rune = 1; }")],
        "file_lacks": [("beta.rs", "RUNE")],
    },
    {
        "name": "w3-replace preview apply preserves UTF-8 BOM CRLF closed file and notes",
        "events": [
            key("f", 0.4, cmd=True, shift=True),
            typed("rune", 0.75),
            key("Tab", 1.25),
            typed("*.txt", 1.5),
            click("search-toggle-replace", 2.3),
            typed("RUNE", 2.65),
            click("search-preview-replace", 3.6),
            click("replace-preview-apply", 4.5),
            key("Escape", 5.0),
        ],
        "at": 5.6,
        "zh": True,
        "has": ["已替换", "个文件已更新"],
        "file_hex": [
            ("bom.txt", (b"\xef\xbb\xbf" + "head\r\nbom RUNE line\r\n".encode("utf-8")).hex()),
        ],
        "file_has": [("notes.txt", "RUNE appears twice: RUNE")],
        "extra_hex": {
            "bom.txt": (b"\xef\xbb\xbf" + "head\r\nbom rune line\r\n".encode("utf-8")).hex(),
        },
    },
    {
        "name": "w3-vim block insert groups replicated lines so one u undoes all copies",
        "events": [
            *open_by_palette("blk3", 0.2),
            key("v", 1.05, ctrl=True),
            typed("jjI", 1.4),
            typed("// ", 1.85),
            key("Escape", 2.3),
            typed("u", 2.75),
        ],
        "at": 3.3,
        "cfg": "vim = true\n",
        "extra": {"blk3.txt": "aa\nbb\ncc\n"},
        "value_has": ["// aa\nbb\ncc"],
        "value_lacks": ["// aa\n// bb\n// cc"],
        "has": ["NORMAL"],
    },
    {
        # Minimap draws syntax-coloured code outlines by default and shows a context preview when hovered.
        "name": "minimap hover previews nearby code and defaults to the coloured code shape",
        "extra": {"big.rs": "".join(f"pub fn item_{i:03}(v: i32) -> i32 {{ v + {i} }}\n" for i in range(200))},
        "events": [*open_by_palette("big", 0.2), click("sidebar-toggle", 1.0), move_key("minimap", 1.45)],
        "at": 1.9,
        "has": ['"key": "minimap"', '"key": "minimap-code"', '"key": "minimap-preview"', '"key": "minimap-hover-line"'],
        "lacks": ['"key": "minimap-bars"'],
        "matches": [r'"key": "minimap-preview-line-\d+"'],
    },
    {
        "name": "minimap bars mode draws coarse bars from config",
        "extra": {"big.rs": "".join(f"pub fn item_{i:03}(v: i32) -> i32 {{ v + {i} }}\n" for i in range(200))},
        "cfg": 'minimap_mode = "bars"\n',
        "events": [*open_by_palette("big", 0.2), click("sidebar-toggle", 1.0)],
        "at": 1.5,
        "has": ['"key": "minimap"', '"key": "minimap-bars"'],
        "lacks": ['"key": "minimap-code"'],
    },
    {
        "name": "minimap style switch in settings persists to config",
        "extra": {"big.rs": "".join(f"pub fn item_{i:03}(v: i32) -> i32 {{ v + {i} }}\n" for i in range(200))},
        "events": [
            *open_by_palette("big", 0.2),
            click("sidebar-toggle", 1.0),
            key(",", 1.4, cmd=True),
            click("settings-search", 1.7),
            typed("小地图", 1.95),
            click("set-minimap-bars", 2.35),
            click("settings-toggle", 2.75),
        ],
        "at": 3.2,
        "zh": True,
        "config_written": ['minimap_mode = "bars"'],
        "has": ['"key": "minimap-bars"'],
        "lacks": ['"key": "minimap-code"'],
    },
    {
        # Fenced # comments and #include never split Markdown sections; math and Mermaid stay intact.
        "name": "complex markdown keeps fences math and mermaid intact in preview",
        "cfg": 'markdown_mode = "preview"\n',
        "extra": {"complex.md": '# Complex\n\n```python\n# comment inside fence\ndef f():\n    pass\n```\n\n#include <x.h>\n#hashtag\n\n## Formulas\n\nInline $a^2 + b^2 = c^2$ and display:\n\n$$\n\\begin{aligned}\na &= b + c \\\\\nd &= e - f\n\\end{aligned}\n$$\n\n## Diagram\n\n```mermaid\ngraph LR\n  A[开始] --> B[结束]\n```\n'},
        "events": [*open_by_palette("complex", 0.2)],
        "at": 2.8,
        "has": ["preview-scroll", '"key": "math"', '"key": "diagram"'],
        "lacks": ['"key": "preview-sec-3"'],
        "count": [['"key": "preview-sec-', 6]],
    },
    {
        # Background math rendering wakes the UI when it finishes (no extra input needed).
        "name": "edited markdown re-renders newly typed LaTeX without another event",
        "cfg": 'markdown_mode = "live"\n',
        "extra": {"eq.md": "# Math\n\n"},
        "events": [
            *open_by_palette("eq", 0.2), click("editor", 0.95), key("End", 1.15, cmd=True),
            typed("$$", 1.4), key("Enter", 1.75), typed("x^2 + y^2", 2.05),
            key("Enter", 2.55), typed("$$", 2.85),
        ],
        # Past the 180 ms preview throttle tail; --settle then waits in wall time for the math
        # worker (cold wasm/font warmup + render) instead of guessing a fixed virtual frame count.
        "at": 3.6,
        "settle": True,
        "has": ["preview-scroll", '"key": "math"', '"timedOut": false'],
    },
    {
        # CLI: `liditor path:line:col` opens the file and jumps straight to that position.
        "name": "cli opens file at line and column",
        "events": [],
        "open_args": ["{root}/alpha.md:3:2"],
        "at": 1.2,
        "has": ["alpha.md"],
        "matches": [r"(Ln 3, Col 2|行 3，列 2)"],
    },
    {
        # CLI: `liditor -` reads standard input into an untitled buffer.
        "name": "cli stdin opens an untitled buffer",
        "events": [],
        "open_args": ["-"],
        "stdin": "fn main() {}\n// from stdin\n",
        "at": 1.2,
        "value_has": ["// from stdin"],
        "has": ["untitled-1.md"],
    },
    {
        # CLI: `--version` prints the crate version and exits without a window.
        "name": "cli version prints the crate version",
        "cli_version": True,
        "matches": [r"liditor \d+\.\d+\.\d+"],
    },
    {
        # CSV buffers get a read-only table preview toggled from the tab-bar buttons.
        "name": "csv table preview renders parsed cells",
        "extra": {"data.csv": "name,score,note\nAlice,95,\"hello, world\"\nBob,88,plain\n"},
        "events": [
            *open_by_palette("data", 0.2),
            click("table-view-table", 0.95),
        ],
        "at": 1.6,
        "has": ['"key": "csv-preview"', '"key": "csv-table"', '"key": "csv-cell-0-0"', '"key": "table-view-table"', "hello, world", "Alice"],
        "lacks": ['"key": "md-view-group"'],
    },
    {
        # Ctrl+E toggles the table preview for TSV files on and back to the source editor.
        "name": "tsv table preview toggles with Ctrl+E",
        "extra": {"data.tsv": "a\tb\n1\t2\n"},
        "events": [
            *open_by_palette("data", 0.2),
            key("e", 0.9, cmd=True),
            key("e", 1.35, cmd=True),
        ],
        "at": 1.9,
        "has": ['"key": "table-view-source"'],
        "lacks": ['"key": "csv-preview"'],
        "value_has": ["a\tb"],
    },
    {
        # SVG files open in the read-only image viewer with metadata and zoom controls.
        "name": "image preview renders SVG and supports 1:1 zoom",
        "extra": {"pic.svg": '<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" fill="#3366cc"/></svg>\n'},
        "events": [
            *open_by_palette("pic", 0.2),
            click("image-zoom-actual", 1.1),
        ],
        "at": 2.0,
        "has": ['"key": "image-preview"', '"key": "image-toolbar"', '"key": "image-preview-el"', '"key": "image-zoom-actual"', "160 × 90", "SVG", "100%"],
        "lacks": ['"key": "md-view-group"'],
    },
    {
        # Raster PNG files decode through the same viewer.
        "name": "image preview decodes PNG dimensions",
        "extra_hex": {"pix.png": "89504e470d0a1a0a0000000d49484452000000080000000508060000007891ad55000000254944415478da637ce331f3bfbb9c31c3ce476719b0d14cf824773e3acbc0844f923a260000c5903c6ed9650cad0000000049454e44ae426082"},
        "events": [*open_by_palette("pix", 0.2)],
        "at": 2.0,
        "has": ['"key": "image-preview"', '"key": "image-preview-el"', "8 × 5", "PNG"],
    },
    {
        # The explorer lists every file (hidden, unknown, binary) and distinguishes them by style.
        "name": "explorer lists hidden unknown and binary files",
        "extra": {"notes.xyz": "custom text\n", ".env": "KEY=value\n"},
        "extra_hex": {"blob.bin": "0001020304050607"},
        "events": [],
        "at": 1.4,
        "has": ['"key": "tree-file-blob.bin"', '"key": "tree-file-notes.xyz"', '"key": "tree-file-.env"'],
    },
    {
        # Binary files open in the read-only info pane instead of lossy text.
        "name": "binary file opens in the read-only info pane",
        "extra_hex": {"blob.bin": "0001020304050607"},
        "events": [*open_by_palette("blob", 0.2)],
        "at": 1.5,
        "has": ['"key": "binary-preview"', '"key": "binary-card"', '"key": "binary-message"', "blob.bin", "二进制文件，无法以文本方式显示"],
        "lacks": ['"key": "md-view-group"'],
    },
    {
        # Unknown-extension text files still open in the normal editor.
        "name": "unknown extension text file stays editable",
        "extra": {"custom.xyz": "custom text\n"},
        "events": [*open_by_palette("custom", 0.2)],
        "at": 1.4,
        "has": ["custom.xyz"],
        "value_has": ["custom text"],
    },

]


# Representative subset run against the release-profile binary during publishing. The full
# suite runs in CI on every push/PR; this gate only proves the packaged release tooling works.
RELEASE_GATE = [
    "cli opens file at line and column",
    "csv table preview renders parsed cells",
    "tsv table preview toggles",
    "image preview renders SVG",
    "image preview decodes PNG",
    "explorer lists hidden unknown",
    "binary file opens in the read-only",
    "unknown extension text file",
    "sticky scroll pins",
    "minimap hover previews",
    "markdown preview mode renders rich content",
    "status bar shows position",
    "save inserts a final newline",
    "source control stages a file and commits it",
    "f12 jumps to the definition",
]


def main():
    try:
        sys.stdout.reconfigure(line_buffering=True)
    except Exception:
        pass
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    fast = "--fast" in sys.argv  # skip the pyright cases, which take minutes each
    release_gate = "--release-gate" in sys.argv
    only = next((a.split("=", 1)[1] for a in sys.argv if a.startswith("--only=")), None)
    cases = [c for c in CASES if only is None or only.lower() in c["name"].lower()]
    if release_gate:
        cases = [c for c in cases if any(k in c["name"].lower() for k in RELEASE_GATE)]
        print(f"release gate: {len(cases)} representative cases")
    binary = args[0] if args else "target/debug/liditor"
    if not os.path.exists(binary):
        sys.exit(f"binary not found: {binary}\nbuild it first: cargo build -p liditor-app")

    server = shutil.which("pyright-langserver") or os.path.expanduser(
        "~/lsp/node_modules/.bin/pyright-langserver"
    )
    server = server if os.path.exists(server) else None

    root = tempfile.mkdtemp(prefix="editor-lite-smoke-")
    failed = 0
    skipped = 0
    started = time.time()
    try:
        for case in cases:
            # Every case starts from an empty workspace: a leftover .git from a git case would
            # otherwise track files (like new.txt or extras) that the next case expects untracked.
            shutil.rmtree(root, ignore_errors=True)
            os.makedirs(root, exist_ok=True)
            if not case.get("empty"):
                fixture(root)
            for name, body in case.get("extra", {}).items():
                dest = os.path.join(root, name)
                os.makedirs(os.path.dirname(dest), exist_ok=True)
                with open(dest, "w", encoding="utf-8") as f:
                    f.write(body)
            for name, hexbody in case.get("extra_hex", {}).items():
                dest = os.path.join(root, name)
                os.makedirs(os.path.dirname(dest), exist_ok=True)
                with open(dest, "wb") as f:
                    f.write(bytes.fromhex(hexbody))
            for name, body in case.get("theme_files", {}).items():
                dest = os.path.join(root, "themes", name)
                os.makedirs(os.path.dirname(dest), exist_ok=True)
                with open(dest, "w", encoding="utf-8") as f:
                    f.write(body)
            # Each case starts from a clean slate: a leftover session would reopen other tabs.
            for stale_name in ("session.json", "config.toml"):
                try:
                    os.remove(os.path.join(root, stale_name))
                except FileNotFoundError:
                    pass
            shutil.rmtree(os.path.join(root, "backups"), ignore_errors=True)
            shutil.rmtree(os.path.join(root, "history"), ignore_errors=True)
            if not case.get("git"):
                shutil.rmtree(os.path.join(root, ".git"), ignore_errors=True)
            if case.get("git"):
                genv = dict(os.environ, GIT_AUTHOR_NAME="Smoke", GIT_AUTHOR_EMAIL="smoke@example.com",
                            GIT_COMMITTER_NAME="Smoke", GIT_COMMITTER_EMAIL="smoke@example.com")
                subprocess.run(["git", "init", "-q", "-b", "main", root], check=True, env=genv)
                # Repo-local identity so commits made by the editor process (no env override) work.
                subprocess.run(["git", "-C", root, "config", "user.name", "Smoke"], check=True, env=genv)
                subprocess.run(["git", "-C", root, "config", "user.email", "smoke@example.com"], check=True, env=genv)
                subprocess.run(["git", "-C", root, "add", "-A"], check=True, env=genv)
                subprocess.run(["git", "-C", root, "commit", "-qm", "init"], check=True, env=genv)
                for branch in case.get("git_branches", []):
                    subprocess.run(["git", "-C", root, "branch", branch], check=True, env=genv)
                if case.get("git_modify_head"):
                    alpha = os.path.join(root, "alpha.md")
                    text = open(alpha, encoding="utf-8").read()
                    with open(alpha, "w", encoding="utf-8") as f:
                        f.write(text.replace("# Alpha", "# Alpha Changed", 1))
                if case.get("git_lines"):
                    alpha = os.path.join(root, "alpha.md")
                    text = open(alpha, encoding="utf-8").read()
                    with open(alpha, "w", encoding="utf-8") as f:
                        f.write(text.replace("# Alpha", "# Alpha\n# Zeta One\n# Zeta Two", 1))
                for rel, body in case.get("git_worktree_writes", {}).items():
                    with open(os.path.join(root, rel), "wb") as f:
                        f.write(body.encode("utf-8"))
                with open(os.path.join(root, "alpha.md"), "a", encoding="utf-8") as f:
                    f.write("\nchanged\n")
                with open(os.path.join(root, "new.txt"), "w", encoding="utf-8") as f:
                    f.write("untracked\n")
            # The fake language servers append to logs named by the case. Clear them here, or a
            # later case that asserts "no server started" sees a file an earlier case made.
            for stale in glob.glob(os.path.join(root, "*.log")):
                os.remove(stale)
            t0 = time.time()
            if case.get("pyright") and (fast or not server):
                skipped += 1
                why = "--fast" if fast else "no pyright installed"
                print(f"SKIP  {case['name']}  ({why})")
                continue
            try:
                if case.get("cli_version"):
                    proc = subprocess.run([binary, "--version"], capture_output=True, text=True, timeout=30)
                    assert proc.returncode == 0, f"--version exited {proc.returncode}"
                    tree = proc.stdout
                elif case.get("watch"):
                    tree = run_watch(binary, root, case["at"])
                elif case.get("session"):
                    tree = run_session(binary, root)
                elif case.get("hot"):
                    tree, session = run_hot_exit(binary, root)
                else:
                    empty_ws = None
                    if case.get("empty"):
                        empty_ws = os.path.join(root, "workspace")
                        os.makedirs(empty_ws, exist_ok=True)
                    tree = run(binary, root, case["events"], case["at"], lsp=case.get("lsp", False),
                               zh=case.get("zh", False), config=case.get("config", False),
                               config_text=case.get("cfg"), theme=case.get("theme", "dark"),
                               extra_env=case.get("env"),
                               workspace=empty_ws, settle=case.get("settle", False),
                               open_args=case.get("open_args"), stdin=case.get("stdin"))
                    if case.get("config_written") or case.get("config_lacks"):
                        cfg_text = open(os.path.join(root, "config.toml"), encoding="utf-8").read()
                        for needle in case.get("config_written", []):
                            assert needle in cfg_text, f"config.toml missing {needle!r}: {cfg_text!r}"
                        for needle in case.get("config_lacks", []):
                            assert needle not in cfg_text, f"config.toml still has {needle!r}: {cfg_text!r}"
                    if case.get("relaunch"):
                        # Second launch keeps the config/session the first run wrote.
                        tree = run(binary, root, case.get("relaunch_events", []), case.get("relaunch_at", 1.2),
                                   reset_config=False)
                for needle in case.get("has", []):
                    assert needle in tree, f"missing {needle!r}"
                for needle in case.get("lacks", []):
                    assert needle not in tree, f"unexpected {needle!r} left on screen"
                for pattern in case.get("matches", []):
                    assert re.search(pattern, tree), f"no match for {pattern!r}"
                for needle, want in case.get("count", []):
                    got = tree.count(needle)
                    assert got == want, f"{needle!r} found {got} times, expected {want}"
                for needle in case.get("value_has", []):
                    assert any(needle in text for text in editor_texts(tree)), \
                        f"no editor shows {needle!r}: {editor_texts(tree)}"
                for needle in case.get("value_lacks", []):
                    assert all(needle not in text for text in editor_texts(tree)), \
                        f"an editor still shows {needle!r}"
                for name, needle in case.get("log_has", []):
                    path = os.path.join(root, name)
                    assert os.path.exists(path), f"no {name} written"
                    text = open(path, encoding="utf-8").read()
                    assert needle in text, f"{needle!r} not in {name}: {text[:300]!r}"
                for name, needle in case.get("log_lacks", []):
                    path = os.path.join(root, name)
                    text = open(path, encoding="utf-8").read() if os.path.exists(path) else ""
                    assert needle not in text, f"unexpected {needle!r} in {name}:\n{text}"
                for name, needles in case.get("log_seq", []):
                    path = os.path.join(root, name)
                    assert os.path.exists(path), f"no {name} written"
                    lines = open(path, encoding="utf-8").read().splitlines()
                    pos = 0
                    for needle in needles:
                        found = next((i for i in range(pos, len(lines)) if needle in lines[i]), None)
                        assert found is not None, f"{needle!r} after line {pos} not found in {name}:\n" + "\n".join(lines[-20:])
                        pos = found + 1
                for name in case.get("log_absent", []):
                    assert not os.path.exists(os.path.join(root, name)), f"{name} should not have been started"
                for log_path in sorted(glob.glob(os.path.join(root, "*.log"))):
                    with open(log_path, encoding="utf-8") as lf:
                        bad = [line for line in lf.read().splitlines() if "proto-bug" in line]
                    assert not bad, f"LSP protocol violation in {os.path.basename(log_path)}: {bad}"
                for role, key_, name, value in case.get("nodes", []):
                    assert any(n[0] == role and (not key_ or n[1] == key_) and n[2] == name
                               and (value is None or n[3] == value) for n in nodes(tree)), \
                        f"no {role} node named {name!r}"
                for needle in case.get("git_index_has", []):
                    idx = subprocess.run(["git", "-C", root, "show", ":alpha.md"], capture_output=True, text=True).stdout
                    assert needle in idx, f"index missing {needle!r}: {idx!r}"
                for needle in case.get("git_index_lacks", []):
                    idx = subprocess.run(["git", "-C", root, "show", ":alpha.md"], capture_output=True, text=True).stdout
                    assert needle not in idx, f"index should not contain {needle!r}: {idx!r}"
                for idx_name, want_text in case.get("git_index_exact", []):
                    raw = subprocess.run(["git", "-C", root, "show", f":{idx_name}"], capture_output=True, check=True).stdout
                    want = want_text.encode("utf-8")
                    assert raw == want, f"index bytes for {idx_name} mismatch: {raw!r} != {want!r}"
                if "wrote" in case:
                    needle = case["wrote"]
                    assert any(
                        needle in open(os.path.join(root, n), encoding="utf-8").read()
                        for n in FILES
                    ), f"{needle!r} never reached disk"
                for rel, needle in case.get("file_has", []):
                    text = open(os.path.join(root, rel), encoding="utf-8").read()
                    assert needle in text, f"{rel} missing {needle!r}: {text!r}"
                for rel, needle in case.get("file_lacks", []):
                    path = os.path.join(root, rel)
                    text = open(path, encoding="utf-8").read() if os.path.exists(path) else ""
                    assert needle not in text, f"{rel} should not contain {needle!r}: {text!r}"
                for rel, hexbody in case.get("file_hex", []):
                    raw = open(os.path.join(root, rel), "rb").read()
                    assert raw.hex() == hexbody.lower(), f"{rel} bytes mismatch: {raw.hex()!r} != {hexbody!r}"
                if case.get("hot"):
                    disk = open(os.path.join(root, "beta.rs"), encoding="utf-8").read()
                    assert "//hot" not in disk, "the buffer was saved instead of left dirty"
                    assert "//hot" in "\n".join(editor_texts(tree)), "the unsaved text was not restored"
                    assert any(("modified" in n[2]) or ("已修改" in n[2]) for n in nodes(tree)), "the restored buffer is not marked modified"
                    dirty = [b for b in session["buffers"] if b.get("dirty")]
                    assert len(dirty) == 1, f"session lists {len(dirty)} dirty buffers, expected 1"
                    with open(dirty[0]["backup"], encoding="utf-8") as f:
                        assert "//hot" in f.read(), "the backup does not hold the unsaved text"
                print(f"PASS  {case['name']}  ({time.time() - t0:.1f}s)")
            except AssertionError as err:
                failed += 1
                print(f"FAIL  {case['name']}  ({time.time() - t0:.1f}s)\n      {err}")
    finally:
        shutil.rmtree(root, ignore_errors=True)

    total = time.time() - started
    ran = len(cases) - skipped
    print(f"\n{ran - failed}/{ran} passed in {total:.1f}s" + (f"  ({skipped} skipped)" if skipped else ""))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
