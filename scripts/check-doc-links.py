#!/usr/bin/env python3
"""Verify (and optionally fix) line-number links and relative file links in docs.

By default checks `docs/CODE_WALKTHROUGH.md` and `docs/CODE_WALKTHROUGH.en.md` plus READMEs:
  python3 scripts/check-doc-links.py            # check, exit 1 if stale/broken (CI friendly)
  python3 scripts/check-doc-links.py --fix      # rewrite stale `#L<line>` anchors in place

How symbols are resolved: each link label like `[`poll`](../crates/liditor-app/src/app.rs#L2342)`
is matched by exact Rust definition syntax (`fn poll`, `struct Doc`, `enum ...`, `type ...`,
`const ...`, `static ...`, `trait ...`, `macro_rules! ...`), skipping `//` comment lines so a
mention inside a doc comment is never mistaken for the definition. Labels that are not plain
identifiers (e.g. `foo.rs`, `views/`, `a.rs / b.rs`) are file anchors and point to line 1.
If a symbol has zero or multiple distinct definitions in the target file, the script refuses
to guess and reports it for manual review.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path
from urllib.parse import unquote

REPO_ROOT = Path(__file__).resolve().parent.parent

LINE_LINK_RE = re.compile(r"\[([^\]]+)\]\(([^)\s]+)#L(\d+)(?:-L(\d+))?\)")
MD_LINK_RE = re.compile(r"\[[^\]]*\]\(([^)\s]+)\)")
IDENT_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


def symbol_defs(lines: list[str], name: str) -> list[int]:
    fn_pat = re.compile(
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:default\s+)?(?:const\s+)?(?:async\s+)?"
        r"(?:unsafe\s+)?(?:extern\s+\"[^\"]*\"\s+)?fn\s+" + re.escape(name) + r"\b"
    )
    item_pat = re.compile(
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum|trait|union|type|const|static)\s+"
        + re.escape(name)
        + r"\b"
    )
    macro_pat = re.compile(r"^\s*macro_rules!\s+" + re.escape(name) + r"\b")
    found = []
    for lineno, line in enumerate(lines, 1):
        if line.lstrip().startswith("//"):
            continue
        if fn_pat.search(line) or item_pat.search(line) or macro_pat.search(line):
            found.append(lineno)
    return found


def expected_line(label: str, target: Path, cache: dict[Path, list[str]]) -> tuple[int | None, str]:
    inner = label.strip("`").strip()
    if not IDENT_RE.match(inner):
        return 1, "file"
    if target not in cache:
        cache[target] = target.read_text(encoding="utf-8").splitlines()
    defs = symbol_defs(cache[target], inner)
    if len(defs) == 1:
        return defs[0], "symbol"
    if not defs:
        return None, "no definition found"
    return None, f"{len(defs)} definitions at lines {defs[:5]}"


def check_file_links(doc_path: Path, text: str) -> list[str]:
    problems: list[str] = []
    for m in MD_LINK_RE.finditer(text):
        url = m.group(1).strip()
        if url.startswith(("http://", "https://", "mailto:", "#")):
            continue
        rel = unquote(url.split("#", 1)[0])
        if not rel:
            continue
        target = (doc_path.parent / rel).resolve()
        if not target.exists():
            problems.append(f"broken file link `{url}` -> missing {target}")
    return problems


def process_doc(doc_path: Path, fix: bool, check_files: bool) -> tuple[int, int]:
    text = doc_path.read_text(encoding="utf-8")
    cache: dict[Path, list[str]] = {}
    stale = 0
    errors = 0
    fixes: list[tuple[str, int, int]] = []

    def repl(m: re.Match[str]) -> str:
        nonlocal stale, errors
        lbl, relpath, a_s, b_s = m.group(1), m.group(2), m.group(3), m.group(4)
        a = int(a_s)
        target = (doc_path.parent / relpath).resolve()
        if not target.is_file():
            errors += 1
            print(f"  ERROR {doc_path.name}: target file missing for {m.group(0)}", file=sys.stderr)
            return m.group(0)
        exp, kind = expected_line(lbl, target, cache)
        if exp is None:
            errors += 1
            print(
                f"  ERROR {doc_path.name}: cannot uniquely resolve {lbl} in {relpath} ({kind})",
                file=sys.stderr,
            )
            return m.group(0)
        if exp == a:
            return m.group(0)
        stale += 1
        if fix:
            fixes.append((lbl, a, exp))
            tail = f"-L{b_s}" if b_s else ""
            if b_s:
                tail = f"-L{int(b_s) + (exp - a)}"
            return f"[{lbl}]({relpath}#L{exp}{tail})"
        print(f"  STALE {doc_path.name}: [{lbl}]({relpath}#L{a}) -> expected #L{exp}")
        return m.group(0)

    new_text = LINE_LINK_RE.sub(repl, text)
    if fix and new_text != text:
        doc_path.write_text(new_text, encoding="utf-8")

    file_problems = check_file_links(doc_path, new_text) if check_files else []
    for p in file_problems:
        print(f"  BROKEN-FILE {doc_path.name}: {p}")
    errors += len(file_problems)
    return stale, errors


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("docs", nargs="*", help="Markdown files to check (default: walkthrough pair + READMEs)")
    ap.add_argument("--fix", action="store_true", help="rewrite stale #L anchors in place")
    ap.add_argument("--no-file-links", action="store_true", help="skip relative file-existence checks")
    args = ap.parse_args()

    if args.docs:
        docs = [Path(p) if Path(p).is_absolute() else REPO_ROOT / p for p in args.docs]
    else:
        docs = [
            REPO_ROOT / "docs/CODE_WALKTHROUGH.md",
            REPO_ROOT / "docs/CODE_WALKTHROUGH.en.md",
            REPO_ROOT / "README.md",
            REPO_ROOT / "README.zh-CN.md",
        ]

    total_stale = 0
    total_errors = 0
    for d in docs:
        if not d.is_file():
            print(f"ERROR missing markdown file: {d}", file=sys.stderr)
            total_errors += 1
            continue
        s, e = process_doc(d, args.fix, not args.no_file_links)
        total_stale += s
        total_errors += e

    mode = "fixed" if args.fix else "stale"
    print(
        f"doc-link check: {len(docs)} files, {total_stale} line links {mode}, "
        f"{total_errors} errors (broken files / unresolved symbols)."
    )
    if total_errors:
        return 1
    if total_stale and not args.fix:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
