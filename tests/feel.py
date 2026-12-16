#!/usr/bin/env python3
"""Interaction/work baseline from Rune's headless frame log (`RUNE_FRAME_LOG`).

Build a binary with the `perf` feature first (adds Rune's `frame-profile` feature). Use an
optimized build for meaningful budgets; debug builds spend 3-10x more CPU in `view`/`layout`:

    CARGO_PROFILE_RELEASE_DEBUG=0 cargo build --release -p liditor-app --features perf
    python3 tests/feel.py target/release/liditor [--only=typing] [--out report.json]

Each scenario drives the real runtime headlessly with `--script`, writes `--tree` for a
sanity check that the input actually landed, and parses one JSON line per frame: wall
`update_ms` (view/commit/layout/text/paint/apply) and `encode_ms`, thread-CPU time per phase,
commit count and CommitWhy, allocations and shaped runs. `update_ms` is the app-controlled
budget; GPU encode/submit time is reported but not gated (software Vulkan inflates it).

Budgets (warm frames, after the first two): update p95 <= 16.7 ms, update max <= 60 ms, and
warm commits <= max(4, 2 * events) so a scenario cannot commit on every idle frame. The cold
first frame is reported separately. Exit code 0 means every scenario passed.
"""

import argparse
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile

SIZE = "600x420"

BETA_RS = "".join(
    f"pub fn item_{i:02}(value: i32) -> i32 {{\n"
    f"    let base = value.wrapping_mul({i + 1});\n"
    f"    base.wrapping_add({i * 3})\n"
    f"}}\n\n"
    for i in range(28)
)

CONFIG = 'lang = "zh"\nmarkdown_mode = "source"\nglass_effects = false\nlsp_enabled = false\n'


def key(name, t, cmd=False, shift=False, alt=False, ctrl=False):
    return {"t": t, "type": "key", "name": name, "cmd": cmd, "shift": shift, "alt": alt, "ctrl": ctrl}


def typed(text, t):
    return {"t": t, "type": "type", "text": text}


def click(name, t):
    return {"t": t, "type": "click", "key": name}


def scenario(name, events, at, expect=None):
    return {"name": name, "events": events, "at": at, "expect": expect}


SCENARIOS = [
    # Cold start, then idle frames.
    scenario("startup", [], 0.35),
    # Twelve single-character insertions, one every 50 ms (three 60 Hz frames apart).
    scenario(
        "typing",
        [click("editor", 0.06), *[typed("x", 0.20 + 0.05 * i) for i in range(12)]],
        0.95,
        expect="xxxx",
    ),
    # Caret movement across a 112-line Rust file.
    scenario(
        "navigation",
        [click("editor", 0.06), *[key("Down", 0.15 + 0.04 * i) for i in range(16)]],
        0.95,
    ),
    # Floating find card, command palette and the settings drawer, opened and closed.
    scenario(
        "overlays",
        [
            key("f", 0.12, cmd=True),
            typed("r", 0.30),
            typed("u", 0.35),
            typed("n", 0.40),
            typed("e", 0.45),
            key("Escape", 0.62),
            key("p", 0.76, cmd=True, shift=True),
            typed("t", 0.92),
            typed("h", 0.97),
            key("Escape", 1.14),
            click("settings-toggle", 1.28),
            click("settings-toggle", 1.48),
        ],
        1.70,
    ),
]


def pct(values, p):
    if not values:
        return 0.0
    ordered = sorted(values)
    idx = min(len(ordered) - 1, max(0, math.ceil(p / 100.0 * len(ordered)) - 1))
    return ordered[idx]


def stats(values):
    return {"p50": round(pct(values, 50), 2), "p95": round(pct(values, 95), 2), "max": round(max(values, default=0.0), 2)}


def run_scenario(binary, work, sc):
    root = os.path.join(work, "root")
    if os.path.exists(root):
        shutil.rmtree(root)
    os.makedirs(root)
    with open(os.path.join(root, "beta.rs"), "w", encoding="utf-8") as f:
        f.write(BETA_RS)
    config = os.path.join(work, "config.toml")
    with open(config, "w", encoding="utf-8") as f:
        f.write(CONFIG)
    script = os.path.join(work, "script.json")
    tree = os.path.join(work, "tree.json")
    log = os.path.join(work, "frames.jsonl")
    for path in (tree, log):
        if os.path.exists(path):
            os.remove(path)
    with open(script, "w", encoding="utf-8") as f:
        json.dump(sc["events"], f)
    env = dict(
        os.environ,
        LIDITOR_ROOT=root,
        LIDITOR_CONFIG=config,
        LIDITOR_STATE=os.path.join(work, "session.json"),
        LIDITOR_LSP="off",
        RUNE_PERF_WARN="0",
        RUNE_FRAME_LOG=log,
    )
    if os.path.exists(os.path.join(work, "session.json")):
        os.remove(os.path.join(work, "session.json"))
    proc = subprocess.run(
        [binary, "--size", SIZE, "--script", script, "--at", str(sc["at"]), "--tree", tree],
        env=env,
        capture_output=True,
        text=True,
        timeout=600,
    )
    if proc.returncode != 0:
        raise AssertionError(f"{sc['name']}: exit {proc.returncode}\nstderr: {proc.stderr[-600:]}")
    if not os.path.exists(log) or os.path.getsize(log) == 0:
        raise AssertionError(
            f"{sc['name']}: Rune wrote no frame log ({log}). Build the binary with `--features perf`."
        )
    rows = []
    with open(log, encoding="utf-8") as f:
        for line in f:
            row = json.loads(line)
            if row.get("end"):
                break
            rows.append(row)
    if len(rows) < 4:
        raise AssertionError(f"{sc['name']}: frame log has only {len(rows)} frames")
    if sc["expect"] and os.path.exists(tree):
        with open(tree, encoding="utf-8") as f:
            raw = f.read()
        if sc["expect"] not in raw:
            raise AssertionError(f"{sc['name']}: typed text {sc['expect']!r} is missing from the tree")
    cold, warm = rows[0], rows[2:]
    updates = [r["update_ms"] for r in warm]
    worst = max(warm, key=lambda r: r["update_ms"])
    report = {
        "frames": len(rows),
        "cold_update_ms": round(cold["update_ms"], 2),
        "update_ms": stats(updates),
        "ms": stats([r["ms"] for r in warm]),
        "encode_ms": stats([r["encode_ms"] for r in warm]),
        "phases_cpu_ms": {
            phase: stats([r.get(phase, 0.0) for r in warm])
            for phase in ("view_cpu", "commit_cpu", "layout_cpu", "text_cpu", "paint_cpu", "apply_cpu")
        },
        "commits": sum(r.get("commits", 0) for r in rows),
        "warm_commits": sum(r.get("commits", 0) for r in warm),
        "commits_per_frame_max": max(r.get("commits", 0) for r in warm),
        "worst_update_ms": round(worst["update_ms"], 2),
        "worst_why": ",".join(worst.get("why", [])),
        "memory": None,
    }
    events = len(sc["events"])
    report["budget"] = {
        "update_p95_ms": 16.7,
        "update_max_ms": 60.0,
        "warm_commits": max(4, 2 * events),
    }
    fails = []
    if report["update_ms"]["p95"] > report["budget"]["update_p95_ms"]:
        fails.append(f"warm update p95 {report['update_ms']['p95']} > {report['budget']['update_p95_ms']} ms")
    if report["update_ms"]["max"] > report["budget"]["update_max_ms"]:
        fails.append(f"warm update max {report['update_ms']['max']} > {report['budget']['update_max_ms']} ms")
    if report["warm_commits"] > report["budget"]["warm_commits"]:
        fails.append(f"warm commits {report['warm_commits']} > {report['budget']['warm_commits']}")
    return report, fails


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("binary", help="Liditor binary built with `--features perf`")
    ap.add_argument("--only", default="", help="run scenarios whose name contains this")
    ap.add_argument("--out", default="", help="write the JSON report here")
    args = ap.parse_args()
    binary = os.path.abspath(args.binary)
    if not os.path.exists(binary):
        sys.exit(f"no such binary: {binary}")
    scenarios = [s for s in SCENARIOS if args.only in s["name"]]
    if not scenarios:
        sys.exit(f"no scenario matches --only={args.only!r}")
    work = tempfile.mkdtemp(prefix="liditor-feel-")
    reports, failures = {}, []
    try:
        for sc in scenarios:
            log = os.path.join(work, "frames.jsonl")
            report, fails = run_scenario(binary, work, sc)
            if os.path.exists(log):
                with open(log, encoding="utf-8") as f:
                    for line in f:
                        row = json.loads(line)
                        if row.get("end"):
                            report["memory"] = {
                                "frames": row.get("frames"),
                                "footprint_mb": round(row["footprint"] / 1048576, 1) if row.get("footprint") else None,
                            }
            reports[sc["name"]] = report
            u, cpu = report["update_ms"], report["phases_cpu_ms"]
            status = "PASS" if not fails else "FAIL"
            print(
                f"[{status}] {sc['name']}: frames={report['frames']} cold={report['cold_update_ms']}ms "
                f"update p50/p95/max={u['p50']}/{u['p95']}/{u['max']}ms "
                f"(view p95 {cpu['view_cpu']['p95']}, layout {cpu['layout_cpu']['p95']}, text {cpu['text_cpu']['p95']}, "
                f"paint {cpu['paint_cpu']['p95']}, apply {cpu['apply_cpu']['p95']} CPU ms) "
                f"warm_commits={report['warm_commits']} worst={report['worst_update_ms']}ms [{report['worst_why'] or '-'}]"
            )
            for fail in fails:
                print(f"       budget: {fail}")
                failures.append(f"{sc['name']}: {fail}")
    finally:
        shutil.rmtree(work, ignore_errors=True)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(reports, f, indent=2)
        print(f"report: {args.out}")
    if failures:
        print(f"{len(failures)} budget failure(s)")
        sys.exit(1)
    print("all feel scenarios within budget")


if __name__ == "__main__":
    main()
