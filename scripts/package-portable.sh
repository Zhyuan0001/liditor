#!/usr/bin/env bash
# Build a no-install Linux tarball from an already-built release binary:
#   cargo build --release && bash scripts/package-portable.sh
#
# The archive is a plain directory tree: binary, README.txt (English + 简体中文),
# LICENSE.txt and the no-sudo environment helper. Nothing is installed system-wide.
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
mkdir -p "$ROOT/data"
cat > "$ROOT/data/README.txt" <<'DATA'
Portable data for Liditor.

Keep this folder next to the binary. While it exists, config.toml, themes/ and
state/ (session, Hot Exit backups, local history, diag.log) are read and written
here and nothing goes to your home directory. Delete or rename this folder to
fall back to ~/.config/liditor and ~/.local/state/liditor.

Liditor 便携数据目录。

请保持此文件夹与可执行文件放在一起。只要它存在，config.toml、themes/ 与
state/（会话、Hot Exit 备份、本地历史、diag.log）都只在这里读写，不会写入你的
用户主目录。删除或重命名此文件夹即可恢复使用 ~/.config/liditor 与
~/.local/state/liditor。
DATA

cat > "$ROOT/README.txt" <<EOF
Liditor ${VERSION} - Linux ${ARCH} portable
English | 简体中文 (中文见下半部分)

[ English ]

No installer. Extract anywhere and run it from the folder you want to open
(Liditor opens the current directory, or LIDITOR_ROOT if set):

    cd /path/to/project
    /path/to/liditor

Or override the workspace directory with LIDITOR_ROOT:

    LIDITOR_ROOT=/path/to/project ./liditor

Inside the editor, use Ctrl+O to open a file, Ctrl+Shift+O to open a folder, or
Ctrl+P for fuzzy quick open.

Requirements: libxkbcommon plus a Vulkan loader (libvulkan1 and a driver). On a
machine without a GPU, run ./setup-env.sh once (no sudo), then run
". ~/rune-env/env.sh" before launching. The binary is built on Ubuntu 22.04 and
needs glibc 2.35 or newer. Frosted-glass blur pauses automatically under software
CPU rendering.

Keys:  Ctrl+P quick open        Ctrl+Shift+P / F1 command palette
       Ctrl+E markdown preview  Ctrl+F find      Ctrl+S save
       F12 go to definition     Ctrl+, settings  Ctrl+B toggle sidebar

Portable data: settings, themes and session live in the data/ folder beside this
binary (data/config.toml, data/themes/, data/state/). Nothing is written to your
home directory while data/ exists; delete or rename it to use ~/.config/liditor.

Docs and source (English / 简体中文):
  https://github.com/Zhyuan0001/liditor
  https://github.com/Zhyuan0001/liditor/blob/main/README.zh-CN.md
Licence: MITNC-1.0 (MIT + NO CLAUDE, source-available), see LICENSE.txt.
  Distributed under MITNC-1.0. Copies originally obtained under MIT keep their MIT terms.

------------------------------------------------------------------------

[ 简体中文 ]

无需安装，解压到任意目录即可运行。默认把工作区设为当前目录（若设置了
LIDITOR_ROOT 则优先用它），请进入你想打开的文件夹再启动：

    cd /path/to/project
    /path/to/liditor

也可以通过环境变量指定打开目录：

    LIDITOR_ROOT=/path/to/project ./liditor

在编辑器内按 Ctrl+O 打开文件、Ctrl+Shift+O 打开文件夹、Ctrl+P 快速查找文件。

运行环境：需要 libxkbcommon 与 Vulkan loader（libvulkan1 及驱动）。本程序在
Ubuntu 22.04 构建，需 glibc 2.35 或更新。无显卡机器先运行一次 ./setup-env.sh
（无需 sudo），再执行 ". ~/rune-env/env.sh" 后启动即可；软件渲染下磨砂模糊会
自动关闭以保证流畅。

默认快捷键：
  Ctrl+P 快速打开          Ctrl+Shift+P / F1 命令面板
  Ctrl+E Markdown 预览     Ctrl+F 查找        Ctrl+S 保存
  F12 跳转到定义           Ctrl+, 设置         Ctrl+B 开关侧栏

便携数据：可执行文件旁的 data/ 文件夹用于存放设置、主题和会话
（data/config.toml、data/themes/、data/state/）。只要 data/ 存在就不会写入
用户主目录；删除或重命名它即可改用 ~/.config/liditor。

文档与源码：
  https://github.com/Zhyuan0001/liditor/blob/main/README.zh-CN.md
许可证：MITNC-1.0（MIT + NO CLAUDE，源码可用），详见 LICENSE.txt。
  按 MITNC-1.0 分发；已按 MIT 获取的历史副本仍保持原 MIT 授权。
EOF

if command -v strip >/dev/null 2>&1; then
  strip -s "$ROOT/liditor" || true
fi

tar -C dist -czf "dist/$NAME.tar.gz" "$NAME"
echo "built dist/$NAME.tar.gz"
