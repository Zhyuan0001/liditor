#!/usr/bin/env python3
"""Headless regression harness for editor-lite.

Drives the already-built binary with `--script`, then asserts on the accessibility tree it dumps
(`--tree`): text content, status line, and — for the save case — the file on disk. Pixels are never
compared, so the suite runs on a GPU-less box in software Vulkan.

    python3 tests/smoke.py target/debug/editor-lite

Exit code 0 means every case passed.
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

FILES = {
    "alpha.md": "# Alpha\n\nRune is here.\n\n```mermaid\ngraph LR\n  A --> B\n```\n",
    "beta.rs": "fn main() { let rune = 1; }\n",
    "notes.txt": "rune appears twice: rune\n",
    "bad.py": 'def greet(name: str) -> str:\n    return 42\n\ncount: int = "three"\n',
}


def fixture(root):
    os.makedirs(root, exist_ok=True)
    for name, body in FILES.items():
        with open(os.path.join(root, name), "w", encoding="utf-8") as f:
            f.write(body)



def _env(root, state=None):
    env = dict(os.environ, EDITOR_ROOT=root, RUNE_PERF_WARN="0", EDITOR_LSP="off")
    if state:
        env["EDITOR_STATE"] = state
    return env


def _tree(binary, argv, env):
    proc = subprocess.run([binary, *argv], env=env, capture_output=True, text=True, timeout=300)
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
    proc.wait(timeout=300)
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

def run(binary, root, events, at, lsp=False, zh=False, config=False):
    script = os.path.join(root, "script.json")
    tree = os.path.join(root, "tree.json")
    with open(script, "w", encoding="utf-8") as f:
        json.dump(events, f)
    env = dict(
        os.environ,
        EDITOR_ROOT=root,
        RUNE_PERF_WARN="0",
        EDITOR_STATE=os.path.join(root, "session.json"),
    )
    if zh or config:
        cfg = os.path.join(root, "config.toml")
        with open(cfg, "w", encoding="utf-8") as f:
            f.write('lang = "zh"\n' if zh else 'lang = "en"\n')
        env["EDITOR_CONFIG"] = cfg
    if not lsp:
        env["EDITOR_LSP"] = "off"
    cmd = [binary, "--size", "600x420", "--script", script, "--at", str(at), "--tree", tree]
    proc = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=300)
    if proc.returncode != 0:
        raise AssertionError(f"exit {proc.returncode}\nstderr: {proc.stderr[-400:]}")
    with open(tree, encoding="utf-8") as f:
        return f.read()


def key(name, t, cmd=False, shift=False, alt=False):
    return {"t": t, "type": "key", "name": name, "cmd": cmd, "shift": shift, "alt": alt}


def typed(text, t):
    return {"t": t, "type": "type", "text": text}


def click(name, t):
    return {"t": t, "type": "click", "key": name}


CASES = [
    {
        "name": "opens the first markdown file",
        "events": [],
        "at": 0.35,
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
        "matches": [r"Ln 1, Col \d+"],
        "lacks": ["search project"],
    },
    {
        "name": "look cycles past dark and light into sepia",
        "events": [key("t", 0.2, cmd=True), key("t", 0.4, cmd=True)],
        "at": 0.9,
        "has": ["sepia", "# Alpha"],
        "lacks": ["nocturne"],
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
        "has": ["PROBLEMS", "Shift+F8 prev", "Ln 2"],
    },
    {
        "name": "lsp diagnostics land in the status bar and gutter",
        "events": [key("p", 0.2, cmd=True), typed("bad", 0.45), key("Enter", 0.75)],
        "at": 8.0,
        "lsp": True,
        "has": ["python", "2E"],
        "matches": [r"Literal"],
    },
    {
        "name": "external edit reloads a clean buffer",
        "watch": True,
        "at": 8.0,
        "has": ["after-watch", "reloaded alpha.md", "# Alpha"],
    },
    {
        "name": "session restore reopens tabs and the look",
        "session": True,
        "has": ["beta.rs", "sepia", "rust"],
    },
    {
        "name": "light theme and wrap switch without losing the file",
        "events": [key("t", 0.2, cmd=True), click("editor", 0.45), key("z", 0.6, alt=True)],
        "at": 0.95,
        "has": ["wrap", "# Alpha"],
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
]


def main():
    binary = sys.argv[1] if len(sys.argv) > 1 else "target/debug/editor-lite"
    if not os.path.exists(binary):
        sys.exit(f"binary not found: {binary}\nbuild it first: cargo build -p editor-lite")

    server = shutil.which("pyright-langserver") or os.path.expanduser(
        "~/lsp/node_modules/.bin/pyright-langserver"
    )
    server = server if os.path.exists(server) else None

    root = tempfile.mkdtemp(prefix="editor-lite-smoke-")
    failed = 0
    skipped = 0
    started = time.time()
    try:
        for case in CASES:
            fixture(root)
            # Each case starts from a clean slate: a leftover session would reopen other tabs.
            try:
                os.remove(os.path.join(root, "session.json"))
            except FileNotFoundError:
                pass
            t0 = time.time()
            if case.get("lsp") and not server:
                skipped += 1
                print(f"SKIP  {case['name']}  (no language server installed)")
                continue
            try:
                if case.get("watch"):
                    tree = run_watch(binary, root, case["at"])
                elif case.get("session"):
                    tree = run_session(binary, root)
                else:
                    tree = run(binary, root, case["events"], case["at"], lsp=case.get("lsp", False),
                               zh=case.get("zh", False), config=case.get("config", False))
                for needle in case.get("has", []):
                    assert needle in tree, f"missing {needle!r}"
                for needle in case.get("lacks", []):
                    assert needle not in tree, f"unexpected {needle!r} left on screen"
                for pattern in case.get("matches", []):
                    assert re.search(pattern, tree), f"no match for {pattern!r}"
                if "wrote" in case:
                    needle = case["wrote"]
                    assert any(
                        needle in open(os.path.join(root, n), encoding="utf-8").read()
                        for n in FILES
                    ), f"{needle!r} never reached disk"
                print(f"PASS  {case['name']}  ({time.time() - t0:.1f}s)")
            except AssertionError as err:
                failed += 1
                print(f"FAIL  {case['name']}  ({time.time() - t0:.1f}s)\n      {err}")
    finally:
        shutil.rmtree(root, ignore_errors=True)

    total = time.time() - started
    ran = len(CASES) - skipped
    print(f"\n{ran - failed}/{ran} passed in {total:.1f}s" + (f"  ({skipped} skipped)" if skipped else ""))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
