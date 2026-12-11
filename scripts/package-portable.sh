#!/usr/bin/env bash
# Build a no-install Linux tarball from an already-built release binary:
#   cargo build --release && bash scripts/package-portable.sh
#
# The archive is a plain directory tree: binary, README.txt, LICENSE.txt and the
# no-sudo environment helper. Nothing is installed system-wide.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE/.."

BIN="${1:-target/release/editor-lite}"
[ -x "$BIN" ] || { echo "binary not found: $BIN (build it first: cargo build --release)"; exit 1; }

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ARCH="$(uname -m)"
NAME="editor-lite-${VERSION}-linux-${ARCH}-portable"
ROOT="dist/$NAME"

rm -rf "$ROOT"
mkdir -p "$ROOT"

install -m 0755 "$BIN" "$ROOT/editor-lite"
install -m 0644 LICENSE "$ROOT/LICENSE.txt"
install -m 0755 scripts/setup-env.sh "$ROOT/setup-env.sh"

cat > "$ROOT/README.txt" <<EOF
editor-lite ${VERSION} - Linux ${ARCH} portable

No installer. Extract anywhere and run:

    EDITOR_ROOT=/path/to/project ./editor-lite

Requirements: libxkbcommon plus a Vulkan loader (libvulkan1 and a driver). On a
machine without a GPU, run ./setup-env.sh once (no sudo), then
. ~/rune-env/env.sh before launching.

The binary is built on Ubuntu 22.04, so it needs glibc 2.35 or newer.

Keys:  Ctrl+P command palette   Ctrl+E markdown preview   Ctrl+F find
       Ctrl+S save              F12 go to definition      F1 all shortcuts
Config: ~/.config/editor-lite/config.toml (theme, language, keys, LSP)

Docs and source: https://github.com/Zhyuan0001/editor-lite
Licence: MIT, see LICENSE.txt
EOF

if command -v strip >/dev/null 2>&1; then
  strip -s "$ROOT/editor-lite" || true
fi

tar -C dist -czf "dist/$NAME.tar.gz" "$NAME"
echo "built dist/$NAME.tar.gz"
