#!/usr/bin/env bash
# Fetch the Rune checkout Liditor builds against, at the pinned revision.
#
#   scripts/setup-rune.sh [target-dir]
#
# The default target is `../rune` next to this repository, which is the path every
# crate's `run` dependency and the root `[patch.crates-io]` entries expect.
# Override the revision with RUNE_REV=... if you are intentionally testing a bump.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEFAULT="$HERE/../../rune"
RUNE_DIR="${1:-$DEFAULT}"
RUNE_REV="${RUNE_REV:-f118ed6f0aa1920ee2f3f773f9ad4f600658bff9}"
RUNE_REPO="${RUNE_REPO:-https://github.com/anomalyco/rune.git}"

if [ -d "$RUNE_DIR/.git" ]; then
  have="$(git -C "$RUNE_DIR" rev-parse HEAD 2>/dev/null || true)"
  if [ "$have" = "$RUNE_REV" ]; then
    echo "Rune already at $RUNE_REV in $RUNE_DIR (verifying patches)"
  else
    echo "Checking out $RUNE_REV in $RUNE_DIR (was ${have:-unknown})"
    git -C "$RUNE_DIR" fetch --depth 1 origin "$RUNE_REV"
    git -C "$RUNE_DIR" checkout -f FETCH_HEAD
  fi
else
  mkdir -p "$(dirname "$RUNE_DIR")"
  git clone --filter=blob:none --no-checkout "$RUNE_REPO" "$RUNE_DIR"
  git -C "$RUNE_DIR" fetch --depth 1 origin "$RUNE_REV"
  git -C "$RUNE_DIR" checkout -f FETCH_HEAD
fi

if [ -x "$HERE/apply-rune-patches.sh" ]; then
  "$HERE/apply-rune-patches.sh" "$RUNE_DIR"
fi

echo "Rune ready: $RUNE_DIR @ $RUNE_REV"
echo "Next: cargo build -p liditor-app   (on a GPU-less Linux box run scripts/setup-env.sh first)"
