# editor-lite

一个「比记事本重、比 IDE 轻」的原生编辑器：单进程、单窗口，没有 web 壳，没有项目模型。界面全部由 [Rune](https://github.com/anomalyco/rune) 直接绘制——Taffy 做 flexbox 布局、自研 Windfoil 文字栈排版、每帧一次 draw call 的 uber-quad 合成，不经过 DOM，也没有 Chromium。

约 2700 行 Rust。为了绕开纯文本连接器的单文件上限，正文拆进 `src/parts/000.rs` … `009.rs`，`src/main.rs` 只保留 crate 文档和一行 `include!`，`build.rs` 在编译前按文件名排序拼回完整源码。功能与本地单文件版完全一致。

## 跑起来

`editor-lite/` 是一个独立 crate，通过 path 依赖吃 `../rune`（`rune`、`rune-kit`，外加 Rune 仓库 `[patch.crates-io]` 里那批 vendor）。Rune 不是 crates.io 上的发布包，必须有一份源码在旁边。

```bash
git clone https://github.com/anomalyco/rune ../rune     # 当前锁在 f118ed6
cd editor-lite
cargo build                                            # 2 核机器冷启动约 16 分钟
EDITOR_ROOT=/path/to/project cargo run
```

没有 GPU 的机器先跑 `bash scripts/setup-env.sh`，它会无 sudo 解包 lavapipe 并生成 `~/rune-env/env.sh`；有显卡的机器跳过。

## CI

`.github/workflows/build.yml` **先只跑 Linux**：一个 job 里 checkout、按固定提交浅克隆 Rune 到 `../rune`、装 `libxkbcommon-dev libx11-dev libxcb1-dev libwayland-dev libvulkan1 mesa-vulkan-drivers vulkan-tools` 和 pyright、`cargo build`，然后自动挑 `/usr/share/vulkan/icd.d/lvp_icd.json` 作为 `VK_ICD_FILENAMES` 跑整套无头回归。

- 已在 GitHub 托管 runner 上跑绿：Linux、无 GPU、lavapipe，**11/11 通过**，用时约 4 分钟（构建 + 回归）。
- `RUNE_REV` 与 `Cargo.lock` 必须成对升；纯文本镜像不提交锁文件，CI 现场解析。
- 常规 CI 只跑 Linux。Windows 只在 `release-portable.yml` 里构建：`windows-latest` 上真实链接通过，但还没在物理 Windows 机器上启动过，所以不把常规 CI 扩成双平台矩阵。

## 便携版（Windows / Linux）

免安装压缩包在 [v0.1.0 Release](https://github.com/Zhyuan0001/editor-lite/releases/tag/v0.1.0)：Windows x64 的 `.zip`（解压后直接跑 `editor-lite.exe`）和 Linux x86_64 的 `.tar.gz`（解压后 `EDITOR_ROOT=... ./editor-lite`）。没有 macOS 包。

- Windows 用静态 MSVC runtime 链接，不需要 VC++ 运行库；渲染走 Direct3D 12，没独显时可用 WARP。首个 0.1.0 的 exe 是 console 子系统，双击会附带一个命令行窗口，不影响编辑窗口。
- Linux 在 Ubuntu 22.04 上构建，要求 glibc 2.35+；需要 `libxkbcommon` 和 Vulkan loader。无 GPU 的机器先跑包内的 `setup-env.sh`，再 `. ~/rune-env/env.sh`。
- 两个包都只含二进制、README、LICENSE、SVG 图标和说明文本；版本号在 `Cargo.toml`，发新版时改 `.release-trigger` 触发 workflow。

## 本地打包（.deb）

```bash
cargo build --release
bash scripts/package-deb.sh
```

脚本只处理 Debian/Ubuntu amd64，产物含 `/usr/bin/editor-lite`、`.desktop`、SVG 矢量图标和 README；`Depends: libxkbcommon0, libvulkan1 | vulkan-loader`。没有 root 时可用 `dpkg-deb -x` 解开，直接运行包内二进制验证。Windows/macOS 安装器未做。

## 有什么

- **多标签**：脏点、关闭、新建；同一路径只开一个标签；脏标签第一次 `Ctrl+W` 只提示，第二次才丢弃
- **文件侧栏**：递归扫描，跳过 `target`/`node_modules`/隐藏目录，上限 160 个文件；`.m` 按文件头认 MATLAB 或 Objective-C
- **代码编辑**：行号、当前行高亮、括号匹配、自动缩进、括号/引号自动闭合
- **快速打开 / 查找 / 替换 / 项目搜索**：`Ctrl+P`、`Ctrl+F`、`Ctrl+H`（`Shift+Enter` 换全部，算一步撤销）、`Ctrl+Shift+F`
- **命令面板**：`Ctrl+Shift+P`，输入过滤、↑↓、回车执行
- **Vim 模式**：`Ctrl+Alt+V`，Normal / Insert / Visual；`h j k l w b 0 $ gg G`、数字计数、`i a I A o O`、`v`、`x`、`dd`/`yy`/`p`、`u`/`Ctrl+r`；`/` 搜索、`n`/`N`、`:` ex（`w`/`q`/`q!`/`wq`/行号）
- **外观**：`Ctrl+T` 四套（nocturne / daylight / sepia / ink）；`Ctrl+=/-/0` 缩放；`Ctrl+Alt+F` 五档等宽字体
- **抗锯齿**：默认 `auto` 跟随系统（macOS CoreText、Windows ClearType、Linux/X11 `xrdb`），读不到退回灰度；`Ctrl+Alt+A` 手动循环
- **LSP 诊断（实验）**：默认 `pyright-langserver --stdio`，只读 `publishDiagnostics`，红/黄下划线；`F8`/`Shift+F8` 跳诊断，`Ctrl+Shift+M` 开 PROBLEMS 面板
- **外部改动监听**：1 秒 mtime 轮询，干净标签重载并保留光标，脏标签只提示
- **会话恢复**：`~/.local/state/editor-lite/session.json`（`EDITOR_STATE` 可改）
- **Markdown 预览**：`Ctrl+E`，表格/任务列表/代码块；Mermaid 纯 Rust 绘制；LaTeX 走 wasm 沙箱

## 快捷键

| 键 | 动作 |
| --- | --- |
| `Ctrl+N` / `Ctrl+W` / `Ctrl+S` | 新建 / 关闭 / 保存 |
| `Ctrl+E` | Markdown 预览 |
| `Ctrl+P` / `Ctrl+F` / `Ctrl+H` | 快速打开 / 查找 / 替换 |
| `Ctrl+Shift+P` / `Ctrl+Shift+F` | 命令面板 / 项目搜索 |
| `Ctrl+T` | 外观循环 |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | 缩放 / 复位 |
| `Ctrl+Alt+F` / `Ctrl+Alt+A` / `Ctrl+Alt+V` | 字体 / 抗锯齿 / Vim |
| `Ctrl+G` | 跳行 |
| `F8` / `Shift+F8` | 上一条 / 下一条诊断 |
| `Ctrl+Shift+M` / `Ctrl+Shift+R` | PROBLEMS 面板 / 从磁盘重载 |
| `Alt+Z` / `Esc` | 自动换行 / 关浮层 |

## 回归

```bash
. ~/rune-env/env.sh
cargo build
python3 tests/smoke.py target/debug/editor-lite
```

11 个用例，不比较像素：用 `--script` 驱动真实二进制，断言 `--tree` 导出的文本、状态栏、面板标题、选区落点，以及保存用例真正写到磁盘的内容。本地软件渲染下约 8 分钟，CI 上约 41 秒；没有 pyright 时两条 LSP 用例 SKIP。

## 已知限制

- release 二进制的**无头** `--snap/--at` 路径会卡在 `do_epoll_wait`；窗口模式（Xvfb）正常，所以回归走 debug，分发包用 release
- 没有 release 帧时间；所有性能数字来自 debug + lavapipe 软件 Vulkan，不代表真实帧时间
- IME 未在真机验证；`rgb`/`clear-type` 未在真实 LCD 验彩边；`auto` 只在 X11 `xrdb` 回退分支验过
- Wayland/Windows/macOS 的 DPI、打包、构建都没有真机证据；Windows 版只在 runner 上完成编译和链接，没有在物理 Windows 上启动过
- 0.1.0 的 Windows exe 还是 console 子系统，双击会多一个命令行窗口；下个版本再用 `windows_subsystem` 属性收掉
- Vim 是子集：无系统剪贴板寄存器、无宏/标记/块选择；ex 只认少数命令
- 外部改动监听是轮询，不是 inotify/FSEvents；会话恢复只在同一 `EDITOR_ROOT` 下生效

## 设计取舍

- 浮层用真实 `TextEdit`，按键自己收：输入法、粘贴、撤销都是框架现成路径
- 编辑器用 `.plain()`：去掉 Kit 自带的填充、阴影和焦点环，像一块嵌进面板的画布
- 不做 Git、设置持久化、分屏、项目模型——超出「轻」的定位
- 预览整篇重排，没有增量解析

MIT。
