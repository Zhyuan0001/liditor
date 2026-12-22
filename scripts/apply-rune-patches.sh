#!/usr/bin/env bash
# Apply Liditor's Rune patches (patches/rune/*.patch) to the sibling Rune checkout.
#
# Safe to run repeatedly, including from scripts/setup-rune.sh when Rune is already at RUNE_REV:
#   * clean checkout (even with a stale `.liditor-rune-patches` left behind by `git checkout -f`
#     or `git reset --hard`) -> applies all patches in order and writes fresh marker hashes;
#   * already-patched checkout -> verified via a scratch git index (not the real index or worktree)
#     that reversing all patches in reverse order reproduces HEAD exactly, then exits 0. This works
#     for stacked patches whose hunks overlap, where per-patch `apply --reverse --check` would fail;
#   * dirty / partially-patched checkout that matches neither state -> fails loudly instead of
#     half-applying patches and leaving a broken tree.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUNE_DIR="${1:-$HERE/../../rune}"
PATCH_DIR="$HERE/../patches/rune"
MARKER="$RUNE_DIR/.liditor-rune-patches"

[ -d "$RUNE_DIR/.git" ] || { echo "not a Rune git checkout: $RUNE_DIR" >&2; exit 1; }
shopt -s nullglob
patches=("$PATCH_DIR"/*.patch)
if [ ${#patches[@]} -eq 0 ]; then
  echo "no patches in $PATCH_DIR"
  exit 0
fi

write_marker() {
  : > "$MARKER"
  local p
  for p in "${patches[@]}"; do
    sha256sum "$p" | awk '{print $1}' >> "$MARKER"
  done
}

tmp_index="$(mktemp "${TMPDIR:-/tmp}/liditor-rune-index.XXXXXX")"
trap 'rm -f "$tmp_index"' EXIT

# Seed the scratch index from HEAD, overlay tracked worktree contents (`git add -u` never touches
# worktree files and GIT_INDEX_FILE keeps the real index untouched), then reverse 000N..0001.
if (
  export GIT_INDEX_FILE="$tmp_index"
  git -C "$RUNE_DIR" read-tree HEAD >/dev/null 2>&1 || exit 1
  git -C "$RUNE_DIR" add -u >/dev/null 2>&1 || exit 1
  for ((i = ${#patches[@]} - 1; i >= 0; i--)); do
    git -C "$RUNE_DIR" apply --cached --reverse "${patches[$i]}" >/dev/null 2>&1 || exit 1
  done
  git -C "$RUNE_DIR" diff --cached --quiet HEAD || exit 1
); then
  echo "all ${#patches[@]} Rune patches already applied and verified"
  write_marker
  exit 0
fi

if git -C "$RUNE_DIR" diff --quiet HEAD && git -C "$RUNE_DIR" diff --cached --quiet HEAD; then
  for p in "${patches[@]}"; do
    if ! git -C "$RUNE_DIR" apply --check "$p" >/dev/null 2>&1; then
      echo "cannot apply $(basename "$p") — the Rune checkout at $RUNE_DIR does not match the pinned revision (re-run scripts/setup-rune.sh)" >&2
      exit 1
    fi
    git -C "$RUNE_DIR" apply "$p"
    echo "applied: $(basename "$p")"
  done
  write_marker
  exit 0
fi

echo "Rune worktree at $RUNE_DIR has unexpected local changes (neither clean HEAD nor the full patch stack)." >&2
echo "Clean it with 'git -C \"$RUNE_DIR\" reset --hard' and re-run scripts/setup-rune.sh." >&2
exit 1

