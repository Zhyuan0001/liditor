#!/usr/bin/env python3
"""Reproduce the startup and package-size numbers quoted in README.md / README.zh-CN.md.

Why this does NOT pass `--script` to the binary:
Rune's `tooling` feature is intentionally OFF in production release builds (only debug builds
enable it by default). A release binary built without `tooling` ignores Rune CLI flags like
`--script` / `--at` / `--tree` and opens a normal interactive window. Driving a release binary
with `--script` would therefore just spawn an idle GUI window and hang until timeout.

Instead this script measures real launches of the production binary directly:
  1. Launches `liditor` normally in an isolated workspace/config/state directory with
     `LIDITOR_DIAG=1` and `LIDITOR_LSP=off`, `stdout`/`stderr` sent to `DEVNULL`, in its own
     process group (`start_new_session=True`) so cleanup always reaps the whole group.
  2. Reads `diag.log` (flushed on every line by `diag::log`) for:
     - `init scan=... total=Xms files=N`: internal duration of `App::init` (scan + build).
     - `[ t s] startup root=...`: `App::init` completion timestamp since `diag::init` at top of `main()`.
     - Wall-clock `Popen` -> `startup root=` observed on disk (external launch overhead included).
  3. Stops the process group immediately afterwards (SIGTERM, 2 s grace, then SIGKILL).
  4. With `--tarball`, measures an existing portable `.tar.gz` and the `liditor` binary inside it
     (read via `tarfile` headers, never executed).

Usage:
  python3 scripts/bench-startup.py --runs 10 \
      --binary /path/to/liditor-0.6.3-linux-x86_64-portable/liditor \
      --tarball /path/to/liditor-0.6.3-linux-x86_64-portable.tar.gz
"""

from __future__ import annotations

import argparse
import hashlib
import os
import platform
import re
import signal
import statistics
import subprocess
import sys
import tarfile
import tempfile
import time
from pathlib import Path


def cpu_model() -> str:
    try:
        for line in Path("/proc/cpuinfo").read_text(encoding="utf-8").splitlines():
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or platform.machine()


def mem_gib() -> float:
    try:
        for line in Path("/proc/meminfo").read_text(encoding="utf-8").splitlines():
            if line.startswith("MemTotal:"):
                return int(line.split()[1]) / (1024.0 * 1024.0)
    except OSError:
        pass
    return 0.0


def run_once(binary: Path, work: Path) -> tuple[float, float, float, int]:
    ws = work / "ws"
    ws.mkdir(parents=True, exist_ok=True)
    # Deterministic fixture: 20 small Python files (30 lines each), independent of repo layout.
    for idx in range(20):
        body = "".join(f"value_{i} = {i} * 2 + {idx}\n" for i in range(30))
        (ws / f"mod_{idx:02d}.py").write_text(body, encoding="utf-8")
    cfg = work / "config.toml"
    cfg.write_text('lang = "en"\nmarkdown_mode = "source"\n', encoding="utf-8")
    diag_log = work / "diag.log"
    if diag_log.exists():
        diag_log.unlink()

    env = dict(
        os.environ,
        LIDITOR_ROOT=str(ws),
        LIDITOR_CONFIG=str(cfg),
        LIDITOR_STATE=str(work / "session.json"),
        LIDITOR_LSP="off",
        RUNE_PERF_WARN="0",
        LIDITOR_DIAG="1",
        LIDITOR_DIAG_FILE=str(diag_log),
    )
    started = time.perf_counter()
    proc = subprocess.Popen(
        [str(binary)],
        cwd=ws,
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    wall_ms = None
    deadline = started + 15.0
    try:
        while time.perf_counter() < deadline:
            if diag_log.exists():
                text = diag_log.read_text(encoding="utf-8", errors="replace")
                if "startup root=" in text:
                    wall_ms = (time.perf_counter() - started) * 1000.0
                    break
            if proc.poll() is not None:
                raise RuntimeError(f"liditor exited early with code {proc.returncode} before startup finished")
            time.sleep(0.001)
        if wall_ms is None:
            raise RuntimeError("timed out after 15 s waiting for 'startup root=' in diag.log")
    finally:
        # Always reap the entire process group, even on failure or timeout.
        try:
            pgid = os.getpgid(proc.pid)
        except ProcessLookupError:
            pgid = None
        if pgid is not None:
            for sig, grace in ((signal.SIGTERM, 2.0), (signal.SIGKILL, 2.0)):
                try:
                    os.killpg(pgid, sig)
                except ProcessLookupError:
                    pass
                try:
                    proc.wait(timeout=grace)
                    break
                except subprocess.TimeoutExpired:
                    continue
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)

    text = diag_log.read_text(encoding="utf-8", errors="replace") if diag_log.exists() else ""
    m_init = re.search(r"init scan=[\d.]+ms prep=[\d.]+ms build=[\d.]+ms total=([\d.]+)ms files=(\d+)", text)
    if not m_init:
        raise RuntimeError(f"missing 'init ... total=' line in {diag_log}:\n{text[-600:]}")
    init_total_ms = float(m_init.group(1))
    files = int(m_init.group(2))

    m_start = re.search(r"^\[\s*([\d.]+)s\]\s+startup root=", text, re.M)
    if not m_start:
        raise RuntimeError(f"missing 'startup root=' timestamp line in {diag_log}")
    startup_line_ms = float(m_start.group(1)) * 1000.0
    return init_total_ms, startup_line_ms, wall_ms, files


def tarball_stats(tb: Path) -> tuple[float, float]:
    mb = 1024.0 * 1024.0
    tb_mib = tb.stat().st_size / mb
    with tarfile.open(tb, "r:gz") as tf:
        bin_mib = 0.0
        for m in tf.getmembers():
            if m.isfile() and m.name.endswith("liditor") and not m.name.endswith(".txt"):
                bin_mib = m.size / mb
                break
    return tb_mib, bin_mib


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--binary", required=True, help="path to production liditor binary (release build)")
    ap.add_argument("--runs", type=int, default=10, help="measured runs after 1 warm-up run (default: 10)")
    ap.add_argument("--tarball", help="optional portable .tar.gz to measure archive and inner binary size")
    args = ap.parse_args()

    binary = Path(args.binary).resolve()
    if not binary.is_file():
        raise SystemExit(f"binary not found: {binary}")

    print(f"Benchmarking {binary}", file=sys.stderr)
    inits: list[float] = []
    startup_done: list[float] = []
    walls: list[float] = []
    files_seen: set[int] = set()

    total_runs = args.runs + 1
    with tempfile.TemporaryDirectory(prefix="liditor-bench-") as tmp:
        tmp_path = Path(tmp)
        for i in range(total_runs):
            run_dir = tmp_path / f"run-{i}"
            run_dir.mkdir(parents=True, exist_ok=True)
            r = run_once(binary, run_dir)
            tag = "warm-up (discarded)" if i == 0 else f"run {i}/{args.runs}"
            print(
                f"  [{tag}] init total={r[0]:.1f} ms, main->state init={r[1]:.1f} ms, "
                f"wall to state init={r[2]:.1f} ms, files={r[3]}",
                file=sys.stderr,
                flush=True,
            )
            files_seen.add(r[3])
            if i > 0:
                inits.append(r[0])
                startup_done.append(r[1])
                walls.append(r[2])

    sha = hashlib.sha256(binary.read_bytes()).hexdigest()[:12]
    rows: list[tuple[str, str]] = [
        (
            "Startup: `App::init` scan + state build (`--diag` `init total`)",
            f"median {statistics.median(inits):.1f} ms (range {min(inits):.1f}–{max(inits):.1f} ms, {len(inits)} runs)",
        ),
        (
            "Startup: `main()` entry to end of state init (`--diag` `startup root=` timestamp)",
            f"median {statistics.median(startup_done):.1f} ms (range {min(startup_done):.1f}–{max(startup_done):.1f} ms)",
        ),
        (
            "Wall clock: process spawn to `startup root=` flushed to disk (includes dynamic linking & arg parse)",
            f"median {statistics.median(walls):.1f} ms (range {min(walls):.1f}–{max(walls):.1f} ms)",
        ),
    ]

    if args.tarball:
        tb = Path(args.tarball).resolve()
        tb_mib, bin_mib = tarball_stats(tb)
        rows.append((
            "Portable Linux `.tar.gz` archive size (`tarfile` exact byte count)",
            f"{tb_mib:.2f} MiB ({tb.stat().st_size / 1e6:.2f} MB), `{tb.name}`",
        ))
        if bin_mib:
            rows.append((
                "Binary size inside the portable `.tar.gz`",
                f"{bin_mib:.2f} MiB ({bin_mib * 1024 * 1024 / 1e6:.2f} MB)",
            ))

    icd = os.environ.get("VK_ICD_FILENAMES") or "system Vulkan loader default ICD"
    print("\n### Measured environment")
    print(f"- CPU: {cpu_model()} ({os.cpu_count()} logical cores), RAM: {mem_gib():.1f} GiB")
    print(f"- OS: {platform.platform()}, DISPLAY: `{os.environ.get('DISPLAY', '(unset)')}`, Vulkan ICD: `{icd}`")
    print(f"- Binary: `{binary.name}` ({binary.stat().st_size / (1024*1024):.2f} MiB, sha256 `{sha}…`)")
    print(f"- Method: 1 warm-up launch (discarded, warms OS page cache) + {len(inits)} measured launches; "
          f"fresh 20-file workspace (`files={sorted(files_seen)}` per run); isolated `LIDITOR_CONFIG`/`LIDITOR_STATE`; "
          "`LIDITOR_LSP=off`; `LIDITOR_DIAG=1`; production binary launched without `--script` "
          "(Rune release builds keep `tooling` off).")
    print(f"- Note: these measure startup up to the end of `App::init` state initialization (`startup root=`), "
          "not the first composited pixel or interactive typing latency; typing/present latency depends on "
          "GPU/CPU renderer and frame rate and is intentionally not guessed here.")
    print("\n| Metric | Measured (`scripts/bench-startup.py`) |")
    print("| --- | --- |")
    for name, val in rows:
        print(f"| {name} | {val} |")
    return 0


if __name__ == "__main__":
    sys.exit(main())
