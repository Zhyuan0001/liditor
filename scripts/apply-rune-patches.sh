#!/usr/bin/env bash
# Apply Liditor's Rune patches (patches/rune/*.patch) to the sibling Rune checkout.
# Idempotent: a patch already present (reverse-applies cleanly) is skipped.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUNE_DIR="${1:-$HERE/../../rune}"
PATCH_DIR="$HERE/../patches/rune"

[ -d "$RUNE_DIR/.git" ] || { echo "not a Rune git checkout: $RUNE_DIR" >&2; exit 1; }
shopt -s nullglob
patches=("$PATCH_DIR"/*.patch)
if [ ${#patches[@]} -eq 0 ]; then
  echo "no patches in $PATCH_DIR"
  exit 0
fi
for p in "${patches[@]}"; do
  name="$(basename "$p")"
  if git -C "$RUNE_DIR" apply --reverse --check "$p" >/dev/null 2>&1; then
    echo "already applied: $name"
  elif git -C "$RUNE_DIR" apply --check "$p" >/dev/null 2>&1; then
    git -C "$RUNE_DIR" apply "$p"
    echo "applied: $name"
  else
    echo "cannot apply $name — the Rune checkout at $RUNE_DIR does not match the pinned revision" >&2
    exit 1
  fi
done
