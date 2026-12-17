#!/usr/bin/env python3
"""Layout-stability checks from Rune's headless `--trace` rect stream.

    python3 tests/layout.py target/debug/liditor [--only=topbar] [--out report.json]

`--trace` writes one JSON line per frame: newly seen elements (`m`: id -> path, role) and the
rect (`e`: [id, x, y, w, h, ...], in viewport points) of every element whose geometry changed
on that frame. Unchanged elements are carried forward, so an anchor's rect must have exactly
one distinct value across the run; a control that reappears with a new rect fails the case.
That is the automated form of "buttons must not jump": toggling preview, typing the first dirty
character, opening find or the settings drawer must not move the top bar or tabs, and every
anchor stays inside the viewport at larger window sizes.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

ALPHA_MD = "# Alpha\n\nRune is here.\n\n```mermaid\ngraph LR\n  A --> B\n```\n"
BETA_RS = "fn main() { let rune = 1; }\n"
CONFIG = 'lang = "zh"\nmarkdown_mode = "source"\nglass_effects = false\nlsp_enabled = false\n'


def key(name, t, cmd=False, shift=False, ctrl=False):
    return {"t": t, "type": "key", "name": name, "cmd": cmd, "shift": shift, "alt": False, "ctrl": ctrl}


def typed(text, t):
    return {"t": t, "type": "type", "text": text}


def click(name, t):
    return {"t": t, "type": "click", "key": name}


CASES = [
    {
        "name": "top bar and tabs hold still while preview toggles",
        "size": "600x420",
        "events": [key("e", 0.2, cmd=True), key("e", 0.5, cmd=True), key("e", 0.8, cmd=True)],
        "at": 1.05,
        "anchors": ["menu-file", "sidebar-toggle", "settings-toggle", "tab-0", "new-tab"],
        "present": [],
    },
    {
        "name": "typing keeps the dirty dot slot and tab width fixed",
        "size": "600x420",
        "events": [click("editor", 0.08), typed("x", 0.2), typed("y", 0.3)],
        "at": 0.55,
        "anchors": ["sidebar-toggle", "settings-toggle", "tab-0", "close-0", "new-tab"],
        "present": ["xy"],
    },
    {
        "name": "find overlay opens without shifting the top bar",
        "size": "600x420",
        "events": [key("f", 0.2, cmd=True), typed("Rune", 0.35)],
        "at": 0.6,
        "anchors": ["menu-file", "sidebar-toggle", "settings-toggle", "tab-0", "new-tab", "find-panel"],
        "present": ["find-panel"],
    },
    {
        "name": "settings drawer opens without shifting the top bar",
        "size": "600x420",
        "events": [click("settings-toggle", 0.2)],
        "at": 0.6,
        "anchors": ["menu-file", "sidebar-toggle", "settings-toggle", "new-tab", "settings", "set-cat-all", "settings-close"],
        "present": ["settings"],
    },
    {
        "name": "top bar and settings fit a 900x600 window",
        "size": "900x600",
        "events": [click("settings-toggle", 0.2)],
        "at": 0.6,
        "anchors": ["menu-file", "sidebar-toggle", "settings-toggle", "new-tab", "set-cat-all", "settings-close", "minimap"],
        "same_bottom": [["editor/scroll-scroll-area", "editor"], ["editor/scroll-scroll-area", "sidebar"]],
        "present": ["settings"],
    },
    {
        "name": "top bar and settings fit a 1320x880 window",
        "size": "1320x880",
        "events": [click("settings-toggle", 0.2)],
        "at": 0.6,
        "anchors": ["menu-file", "sidebar-toggle", "settings-toggle", "new-tab", "set-cat-all", "settings-close", "minimap"],
        "same_bottom": [["editor/scroll-scroll-area", "editor"], ["editor/scroll-scroll-area", "sidebar"]],
        "present": ["settings"],
    },
]


def parse_trace(path):
    header, frames = {}, []
    with open(path, encoding="utf-8") as f:
        for line in f:
            row = json.loads(line)
            if row.get("type") == "header":
                header = row
            else:
                frames.append(row)
    names, rects = {}, {}
    for fr in frames:
        for m in fr.get("m", []):
            names[m["id"]] = m["nm"]
        for e in fr.get("e", []):
            eid, x, y, w, h = e[0], e[1], e[2], e[3], e[4]
            rects.setdefault(eid, [])
            rect = (round(x, 2), round(y, 2), round(w, 2), round(h, 2))
            if rect not in rects[eid]:
                rects[eid].append(rect)
    return header, names, rects


def anchors_of(names, rects, anchors):
    """Every observed rect for elements whose path ends with `/anchor`, keyed by anchor."""
    out = {a: [] for a in anchors}
    for eid, path in names.items():
        for a in anchors:
            if path.endswith("/" + a):
                for rect in rects.get(eid, []):
                    if rect not in out[a]:
                        out[a].append(rect)
    return out


def run_case(binary, work, case):
    root = os.path.join(work, "root")
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    with open(os.path.join(root, "alpha.md"), "w", encoding="utf-8") as f:
        f.write(ALPHA_MD)
    with open(os.path.join(root, "beta.rs"), "w", encoding="utf-8") as f:
        f.write(BETA_RS)
    config = os.path.join(work, "config.toml")
    with open(config, "w", encoding="utf-8") as f:
        f.write(CONFIG)
    script = os.path.join(work, "script.json")
    tree = os.path.join(work, "tree.json")
    trace = os.path.join(work, "trace.jsonl")
    state = os.path.join(work, "session.json")
    for p in (tree, trace, state):
        if os.path.exists(p):
            os.remove(p)
    with open(script, "w", encoding="utf-8") as f:
        json.dump(case["events"], f)
    env = dict(
        os.environ,
        LIDITOR_ROOT=root,
        LIDITOR_CONFIG=config,
        LIDITOR_STATE=state,
        LIDITOR_LSP="off",
        RUNE_PERF_WARN="0",
    )
    proc = subprocess.run(
        [binary, "--size", case["size"], "--script", script, "--at", str(case["at"]), "--tree", tree, "--trace", trace],
        env=env,
        capture_output=True,
        text=True,
        timeout=600,
    )
    if proc.returncode != 0:
        raise AssertionError(f"exit {proc.returncode}\nstderr: {proc.stderr[-500:]}")
    if not os.path.exists(trace) or os.path.getsize(trace) == 0:
        raise AssertionError("Rune wrote no --trace file")
    header, names, rects = parse_trace(trace)
    raw = ""
    if os.path.exists(tree):
        with open(tree, encoding="utf-8") as f:
            raw = f.read()
    return header, names, rects, raw


def check(case, header, names, rects, raw):
    fails = []
    width, height = header.get("width", 0.0), header.get("height", 0.0)
    found = anchors_of(names, rects, case["anchors"])
    for a in case["anchors"]:
        observed = found[a]
        if not observed:
            fails.append(f"{a}: never observed in trace")
            continue
        if len(observed) > 1:
            fails.append(f"{a}: moved/changed rect {observed}")
        x, y, w, h = observed[0]
        if w <= 0 or h <= 0:
            fails.append(f"{a}: empty rect {observed[0]}")
        if x < -0.01 or y < -0.01 or x + w > width + 0.01 or y + h > height + 0.01:
            fails.append(f"{a}: rect {observed[0]} outside {width:.0f}x{height:.0f}")
    def last_rect(anchor):
        # The final geometry (the settings drawer animates widths; bottoms stay put).
        last = None
        for eid, path in names.items():
            if path.endswith("/" + anchor) and rects.get(eid):
                last = rects[eid][-1]
        return last

    for a, b in case.get("same_bottom", []):
        ra, rb = last_rect(a), last_rect(b)
        if ra and rb:
            ba, bb = ra[1] + ra[3], rb[1] + rb[3]
            if abs(ba - bb) > 0.5:
                fails.append(f"{a} bottom {ba} != {b} bottom {bb} (blank band below the editor)")
        else:
            fails.append(f"cannot compare bottoms of {a} ({ra}) and {b} ({rb})")
    for needle in case.get("present", []):
        if needle not in raw:
            fails.append(f"tree is missing {needle!r}")
    return fails, found


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("binary")
    ap.add_argument("--only", default="")
    ap.add_argument("--out", default="")
    args = ap.parse_args()
    binary = os.path.abspath(args.binary)
    if not os.path.exists(binary):
        sys.exit(f"no such binary: {binary}")
    cases = [c for c in CASES if args.only in c["name"]]
    if not cases:
        sys.exit(f"no case matches --only={args.only!r}")
    work = tempfile.mkdtemp(prefix="liditor-layout-")
    reports, failures = {}, []
    try:
        for case in cases:
            header, names, rects, raw = run_case(binary, work, case)
            fails, found = check(case, header, names, rects, raw)
            reports[case["name"]] = {"size": case["size"], "anchors": found, "fails": fails}
            status = "PASS" if not fails else "FAIL"
            print(f"[{status}] {case['name']} ({case['size']})")
            for a in case["anchors"]:
                obs = found.get(a, [])
                print(f"       {a}: {obs[0] if len(obs) == 1 else obs}")
            for fail in fails:
                print(f"       {fail}")
                failures.append(f"{case['name']}: {fail}")
    finally:
        shutil.rmtree(work, ignore_errors=True)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(reports, f, indent=2)
    if failures:
        print(f"{len(failures)} layout failure(s)")
        sys.exit(1)
    print(f"{len(cases)} layout cases passed")


if __name__ == "__main__":
    main()
