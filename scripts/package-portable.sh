#!/usr/bin/env bash
# Build a no-install Linux tarball from an already-built release binary:
#   cargo build --release && bash scripts/package-portable.sh
#
# The archive is a plain directory tree: binary, README.txt, LICENSE.txt and the
# no-sudo environment helper. Nothing is installed system-wide.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE/.."

BIN="${1:-target/release/liditor}"
[ -x "$BIN" ] || { echo "binary not found: $BIN (build it first: cargo build --release)"; exit 1; }

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ARCH="$(uname -m)"
NAME="liditor-${VERSION}-linux-${ARCH}-portable"
ROOT="dist/$NAME"

rm -rf "$ROOT"
mkdir -p "$ROOT"

install -m 0755 "$BIN" "$ROOT/liditor"
install -m 0644 LICENSE "$ROOT/LICENSE.txt"
install -m 0755 scripts/setup-env.sh "$ROOT/setup-env.sh"

cat > "$ROOT/README.txt" <<EOF
Liditor ${VERSION} - Linux ${ARCH} portable

No installer. Extract anywhere and run:

    LIDITOR_ROOT=/path/to/project ./liditor

Requirements: libxkbcommon plus a Vulkan loader (libvulkan1 and a driver). On a
machine without a GPU, run ./setup-env.sh once (no sudo), then
. ~/rune-env/env.sh before launching.

The binary is built on Ubuntu 22.04, so it needs glibc 2.35 or newer.

Keys:  Ctrl+P command palette   Ctrl+E markdown preview   Ctrl+F find
       Ctrl+S save              F12 go to definition      F1 command palette
Config: ~/.config/liditor/config.toml (theme, language, keys, LSP)

Docs and source: https://github.com/Zhyuan0001/liditor
Licence: MIT, see LICENSE.txt
EOF

if command -v strip >/dev/null 2>&1; then
  strip -s "$ROOT/liditor" || true
fi

tar -C dist -czf "dist/$NAME.tar.gz" "$NAME"
echo "built dist/$NAME.tar.gz"
