#!/usr/bin/env bash
# 在一台**没有 sudo / 没有 GPU** 的 Debian-ish 机器上，把 Rune 跑起来所需的东西备齐。
#
# 背景：Rune 只用 Vulkan；容器或云主机常常既没有 GPU 也没有 root。
# 这里刻意不碰 /、不用 sudo、不用 apt：
#   * 软件 Vulkan（lavapipe）从 .deb 解包到 ~/rune-env/root，ICD 清单指向解包后的绝对路径
#   * 链接期缺的 libxkbcommon.so 用 ~/rune-env/lib 的软链 + LIBRARY_PATH 解决
#   * 全部通过 ~/rune-env/env.sh 导出，source 一下即可
# 幂等，可重复执行；有显卡的机器不需要它。
#
#   bash scripts/setup-env.sh          # 然后 . ~/rune-env/env.sh 再 cargo run
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="${REPO:-$HERE/../../rune}"
ENV_DIR="${ENV_DIR:-$HOME/rune-env}"
TOOLCHAIN="${TOOLCHAIN:-1.99.1}"   # 与 rust-toolchain.toml / rune 保持一致
DEB_URL="${DEB_URL:-http://mirrors.aliyun.com/ubuntu/pool/main/m/mesa/mesa-vulkan-drivers_23.2.1-1ubuntu3.1~22.04.4_amd64.deb}"

log() { printf '\n== %s ==\n' "$*"; }

mkdir -p "$ENV_DIR/debs" "$ENV_DIR/root" "$ENV_DIR/lib"

log "Rust 工具链"
if [ ! -x "$HOME/.cargo/bin/cargo" ]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --default-toolchain "$TOOLCHAIN" --profile minimal --no-modify-path
fi
export PATH="$HOME/.cargo/bin:$PATH"
rustc --version

log "lavapipe（软件 Vulkan）"
DEB="$ENV_DIR/debs/$(basename "$DEB_URL")"
if [ ! -f "$ENV_DIR/root/usr/lib/x86_64-linux-gnu/libvulkan_lvp.so" ]; then
  [ -f "$DEB" ] || curl -fsSL -o "$DEB" "$DEB_URL"
  dpkg -x "$DEB" "$ENV_DIR/root"
else
  echo "已存在"
fi

python3 - "$ENV_DIR" <<'EOF'
import json, os, sys
env = sys.argv[1]
src = os.path.join(env, "root/usr/share/vulkan/icd.d/lvp_icd.x86_64.json")
lib = os.path.join(env, "root/usr/lib/x86_64-linux-gnu/libvulkan_lvp.so")
d = json.load(open(src))
d["ICD"]["library_path"] = lib
json.dump(d, open(os.path.join(env, "lvp_icd.json"), "w"), indent=2)
assert os.path.exists(lib), lib
print("ICD ->", os.path.join(env, "lvp_icd.json"))
EOF

log "libxkbcommon.so"
if [ ! -e "$ENV_DIR/lib/libxkbcommon.so" ]; then
  ln -sf /usr/lib/x86_64-linux-gnu/libxkbcommon.so.0 "$ENV_DIR/lib/libxkbcommon.so"
fi

log "env.sh"
cat > "$ENV_DIR/env.sh" <<EOF
export RUNE_ENV="$ENV_DIR"
export PATH="\$HOME/.cargo/bin:\$PATH"
export VK_ICD_FILENAMES="$ENV_DIR/lvp_icd.json"
export VK_DRIVER_FILES="$ENV_DIR/lvp_icd.json"
export LD_LIBRARY_PATH="$ENV_DIR/root/usr/lib/x86_64-linux-gnu\${LD_LIBRARY_PATH:+:\$LD_LIBRARY_PATH}"
export LIBRARY_PATH="$ENV_DIR/lib\${LIBRARY_PATH:+:\$LIBRARY_PATH}"
EOF
for rc in "$HOME/.bashrc" "$HOME/.profile"; do
  [ -f "$rc" ] || continue
  grep -q 'rune-env/env.sh' "$rc" || printf '\n. "$HOME/rune-env/env.sh"\n' >> "$rc"
done

log "自检"
. "$ENV_DIR/env.sh"
if [ -x "$REPO/target/debug/editor-lite" ]; then
  ( cd "$REPO" && EDITOR_ROOT=. EDITOR_LSP=off ./target/debug/editor-lite --size 600x420 --at 0.6 --snap /tmp/editor-lite-env.png )
  ls -lh /tmp/editor-lite-env.png && echo "OK：无 sudo / 无 GPU 也能出图"
else
  echo "还没构建 editor-lite，构建后再跑：cargo build && ./target/debug/editor-lite --snap /tmp/x.png"
fi

