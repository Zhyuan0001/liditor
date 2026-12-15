#!/usr/bin/env bash
# Apply Liditor's Rune patches (patches/rune/*.patch) to the sibling Rune checkout.
# Idempotent: applied patch hashes are recorded in .liditor-rune-patches inside the Rune
# checkout, so a patch that later touches the same lines as an earlier one is still recognized.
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
touch "$MARKER"
for p in "${patches[@]}"; do
  name="$(basename "$p")"
  hash="$(sha256sum "$p" | awk '{print $1}')"
  if grep -qx "$hash" "$MARKER" 2>/dev/null; then
    echo "already applied: $name"
    continue
  fi
  if git -C "$RUNE_DIR" apply --check "$p" >/dev/null 2>&1; then
    git -C "$RUNE_DIR" apply "$p"
    echo "$hash" >> "$MARKER"
    echo "applied: $name"
  else
    echo "cannot apply $name — the Rune checkout at $RUNE_DIR does not match the pinned revision (re-run scripts/setup-rune.sh)" >&2
    exit 1
  fi
done
