#!/usr/bin/env bash
# 打一个可 `sudo dpkg -i` 的 .deb。给的是**已经构建好的二进制**，脚本不替你编译：
#   cargo build --release && bash scripts/package-deb.sh
#
# 只处理 Debian/Ubuntu amd64 这一种布局；Windows/macOS 需要各自的打包工具（未做）。
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE/.."

BIN="${1:-target/release/editor-lite}"
[ -x "$BIN" ] || { echo "binary not found: $BIN (build it first: cargo build --release)"; exit 1; }

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ARCH="${ARCH:-$(dpkg --print-architecture)}"
NAME="editor-lite_${VERSION}_${ARCH}"
ROOT="dist/$NAME"

rm -rf "$ROOT"
mkdir -p "$ROOT/DEBIAN" "$ROOT/usr/bin" \
         "$ROOT/usr/share/applications" \
         "$ROOT/usr/share/icons/hicolor/scalable/apps" \
         "$ROOT/usr/share/doc/editor-lite"

install -m 0755 "$BIN" "$ROOT/usr/bin/editor-lite"
# release 二进制带 debuginfo 时约 400 MB；装包前剥掉，最终 deb 约 16 MB。
command -v strip >/dev/null 2>&1 && strip -s "$ROOT/usr/bin/editor-lite" || true
install -m 0644 assets/icon.svg "$ROOT/usr/share/icons/hicolor/scalable/apps/editor-lite.svg"
install -m 0644 README.md "$ROOT/usr/share/doc/editor-lite/README.md"

cat > "$ROOT/usr/share/applications/editor-lite.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Rune Edit
GenericName=Text Editor
Comment=A native editor drawn by Rune; opens a folder from the command line
Exec=editor-lite %F
Icon=editor-lite
Terminal=false
Categories=TextEditor;Development;
MimeType=text/plain;text/markdown;text/x-rust;
EOF

SIZE="$(du -sk "$ROOT" | cut -f1)"
cat > "$ROOT/DEBIAN/control" <<EOF
Package: editor-lite
Version: $VERSION
Architecture: $ARCH
Maintainer: editor-lite maintainers <maintainers@editor-lite.invalid>
Installed-Size: $SIZE
Depends: libxkbcommon0, libvulkan1 | vulkan-loader
Section: editors
Priority: optional
Description: A lightweight native editor built on Rune
 One window, tabs, a file sidebar, find, project search, Markdown preview,
 four themes, zoom, mono font picks, pyright diagnostics, external-change
 reload and session restore. No web runtime, no DOM, no project model.
EOF

mkdir -p dist
dpkg-deb --root-owner-group --build "$ROOT" "dist/$NAME.deb" >/dev/null
echo "built dist/$NAME.deb"

