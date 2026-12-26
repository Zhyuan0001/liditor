<p align="center">
  <img src="./assets/icons/liditor-256.png" alt="Liditor" width="128" />
</p>

<h1 align="center">Liditor</h1>

<p align="center">
  介于记事本与完整 IDE 之间的原生轻量代码编辑器。<br />
  Rust + Rune · 单二进制 · 无 Electron、无 WebView、无插件、零遥测。
</p>

<p align="center">
  <a href="./README.md">English</a> | 简体中文
</p>

<p align="center">
  <a href="https://github.com/Zhyuan0001/liditor/releases"><img alt="Release" src="https://img.shields.io/github/v/release/Zhyuan0001/liditor?label=release" /></a>
  <a href="https://github.com/Zhyuan0001/liditor/actions/workflows/build.yml"><img alt="CI" src="https://github.com/Zhyuan0001/liditor/actions/workflows/build.yml/badge.svg?branch=main" /></a>
  <a href="https://github.com/anomalyco/rune"><img alt="Built with Rune" src="https://img.shields.io/badge/Built%20with-Rune-6e40c9" /></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.99.1-b7410e" />
  <img alt="Platforms" src="https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux-555" />
  <a href="./LICENSE"><img alt="License" src="https://img.shields.io/badge/License-MITNC--1.0-red" /></a>
</p>

<p align="center">
  <a href="https://github.com/Zhyuan0001/liditor/releases/latest"><img alt="下载 Liditor" src="https://img.shields.io/badge/%E4%B8%8B%E8%BD%BD%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC-2ea043?style=for-the-badge" /></a>
</p>

## 概述

Liditor 是用 Rust 编写、由 [Rune](https://github.com/anomalyco/rune) 原生绘制的桌面代码编辑器：原生布局（Taffy）、原生文字排版（Windfoil），默认采用 CPU-first 渲染器并在有硬件 GPU 时启用 GPU 加速。没有 Chromium、没有 DOM、没有 JavaScript 桥接——下载一个可执行文件（外加一个便携 `data/` 目录）就能直接运行。

它适合觉得记事本太单薄、完整 IDE 又太重的用户：标签页、模糊快速打开、项目搜索、LSP 智能提示、Git 暂存与差异对比、Vim 模式、四视图 Markdown 预览、小地图、粘性滚动（Sticky Scroll）和磨砂玻璃主题一应俱全——但没有插件市场、没有内置 AI，也不在后台收集遥测数据。

Liditor 默认界面为简体中文，可实时切换为英文（`lang = "en"`，或 **设置 → 外观**）。菜单、设置、命令面板和状态栏都完整支持中英双语。

| 指标 | 实测值（官方 `v0.6.3` 正式版） |
| --- | --- |
| 启动：`App::init` 扫描与状态构建（`--diag` `init total`） | 中位数 2.1 ms（区间 1.8–2.4 ms，10 轮实测） |
| 启动：`main()` 入口到状态初始化结束（`--diag` `startup root=` 时间戳） | 中位数 60.0 ms（区间 58.0–65.0 ms） |
| 外部墙钟：进程启动到 `startup root=` 日志落盘 | 中位数 85.8 ms（区间 82.8–90.9 ms） |
| Linux 便携包 `.tar.gz` 体积（`tarfile` 精确字节数） | 21.90 MiB（22.96 MB），`liditor-0.6.3-linux-x86_64-portable.tar.gz` |
| 便携包内可执行文件体积 | 51.77 MiB（54.28 MB） |
实测环境为 2 逻辑核（AMD EPYC 9Y24）/ 3.9 GiB 内存的 Linux 虚拟机，使用软件 Vulkan（`lavapipe`）与 X11（`DISPLAY`），直接启动官方 [`v0.6.3` 便携包](https://github.com/Zhyuan0001/liditor/releases/tag/v0.6.3)（丢弃 1 轮预热 + 10 轮实测，每次全新 20 文件工作区，`LIDITOR_LSP=off`，`LIDITOR_DIAG=1`）。以上测量到 `App::init` 状态初始化完成（`startup root=`）为止，不等同于首像素呈现或按键输入延迟——后两者取决于 GPU/CPU 渲染器与帧率，没有可复现数据前不在这里给估算数字。可用 [`scripts/bench-startup.py`](./scripts/bench-startup.py) 复现（`python3 scripts/bench-startup.py --binary <bin> --tarball <tar.gz> --runs 10`）；官方发布物为 `.tar.gz`（Linux）和 `.zip`（Windows），不发布 `.deb`。

Liditor 对产品边界有明确的取舍：

| 内置提供 | 明确不做 |
| --- | --- |
| 代码编辑、多光标、搜索、分屏、标签页、小地图 | 扩展 / 插件市场 |
| LSP 客户端（14 种内置语言配置 + 自定义服务器） | 内置 AI / 编程智能体 |
| Git 工作区状态、差异、按行/按块暂存、提交图谱 | 集成终端、调试器、任务运行器 |
| Vim 子集、Markdown 实时/预览、自定义 TOML 主题 | Git 网络操作界面（fetch / pull / push / merge，交给终端 Git） |
| 中英双语界面、便携 `data/` 模式、零遥测 | 远程 SSH / 容器开发 |

## 功能一览

| 方面 | 能力 |
| --- | --- |
| 编辑 | 多光标（键盘及 `Alt+Click`）、列选择（`Shift+Alt+拖动`）、行操作、软 Tab、注释切换、代码片段、智能扩选/缩选（`Shift+Alt+→` / `←`）、Hot Exit 备份、会话恢复、外部修改冲突检测、编码 / 换行符 / BOM 切换（UTF-8、UTF-16、GBK） |
| 语法与导航 | 内置语法高亮（无需语言服务器即可用）、跳过字符串/注释/正则的彩虹括号、17 类 token 主题映射、行号栏可点击折叠箭头（保留原始行号）、缩进参考线、括号匹配、作用域**粘性滚动**、可点击/拖动的语法彩色小地图（代码轮廓/粗横条两种样式，悬停可预览附近代码）、面包屑与路径弹层 |
| LSP | 诊断与问题面板（`Ctrl+Shift+M`）、悬停提示、自动补全（含自动导入）、参数提示、定义 / 声明 / 类型 / 实现跳转、引用查找与 Peek、重命名、代码操作、格式化（以及 `format_on_save`，优先 LSP、回退外部格式化器）。每种语言独立服务器进程，只在打开对应语言文件时启动 |
| 项目与搜索 | 模糊快速打开与命令面板（`Ctrl+P` / `Ctrl+Shift+P`）、后台项目搜索（支持包含/排除 glob 与**预览确认后替换**）、文件树（列出全部文件与目录，仅隐藏 `.git`；用语言徽标 / 图片图标 / 淡色通用图标区分文本、图片与其他二进制文件，支持过滤、排序、键盘导航、右键菜单）、本地文件历史、与磁盘版本对比 |
| Git | 后台非阻塞 Git 工作线程、gutter 变更标记、行内 blame、带词级高亮的差异视图、**按行与按块暂存**（经 `git apply --cached`）、彩色提交分支图谱、历史筛选与分页、侧栏切换分支、提交与修补提交（amend） |
| Vim | 可选模态编辑：Normal / Insert / Visual / **块可视模式**（`Ctrl+V`，支持 `I` / `A` 块插入）、操作符、文本对象、`.` 重复、命名寄存器（`"a`–`"z`）、宏录制回放（`q` / `@`）、`:` Ex 命令与 `:s` 替换、可选同步系统剪贴板 |
| Markdown | 四种模式：**源代码 / 上下双栏 / 左右双栏 / 预览**（`Ctrl+E` 切换预览；视图按钮仅对 Markdown 文件显示）：`上下双栏`（`Live Stack`）是上方编辑、下方实时预览的双栏布局（不是 Typora 式原位所见即所得），`左右双栏`（`Split`）为左右对照；支持 GFM 表格、任务列表、Mermaid 图、LaTeX 公式、防抖实时刷新与滚动同步 |
| 表格预览 | CSV / TSV 只读表格预览（`Ctrl+E` 或标签栏「源代码 / 表格」按钮切换）：首行作表头高亮、行号列、引号字段（含分隔符、换行与 `""` 转义）解析、隔行底色与双向滚动；最多预览 200 行 × 24 列并提示截断，源代码模式编辑不受影响 |
| 图片预览 | PNG / JPEG / GIF / WebP / BMP / ICO / AVIF / JXL / SVG 只读图片查看器（SVG 由矢量光栅化）：工具条显示原始尺寸与格式，支持缩小 / 放大 / 适应窗口 / 1:1（`Ctrl+滚轮` 也可缩放）、双向滚动平移，状态栏显示「图片」与只读标记 |
| 外观与玻璃 | 10 套内置主题（Night、Day、Mirage、Gruvbox、Nord、Tokyo、Mocha、Latte、Solarized、OneLight），跟随系统深浅色并分别记忆主题，自定义 TOML 主题及 VS Code 主题 JSON 导入，7 种强调色，现代磨砂玻璃与经典平面两种风格，模糊/着色/高光可调，Windows 11 桌面亚克力背景，极光 / 日落 / 海洋 / 自定义壁纸背景 |
| 界面体验 | 中英文实时切换，自绘标题栏（Windows、Wayland、X11），居中的两栏可搜索设置弹窗，带冲突提示的可视化快捷键编辑器，底部玻璃胶囊 Toast 通知，Modern/Classic 界面密度与 70%–200% 缩放 |
| 隐私与轻量 | 本地优先、零遥测，单个原生可执行文件，不留后台守护进程；便携 `data/` 模式把所有设置与备份放在程序旁边 |

语法高亮由 Rune 内置语法表直接提供，开箱支持常见语言。**语言服务器是可选的外部程序**：Liditor 自动在 `PATH`（以及 `~/lsp/node_modules/.bin`、`~/.local/bin`）里探测已安装的服务器，按语言各起一个进程，只启动你真正打开的编程语言。JSON/YAML/TOML 语言服务器仅用于编辑这些格式本身，不参与 C++/Rust 工程语义分析。

## 平台与下载

| 平台 | 运行要求 | 安装包 |
| --- | --- | --- |
| Windows x64 | 64 位 Windows 10 或 11；Direct3D 12（无显卡时可用 WARP）。静态链接 MSVC 运行时，无需安装 Visual C++ 运行库 | 便携 `.zip`（`liditor.exe`） |
| Linux x86_64 | glibc 2.35+（在 Ubuntu 22.04 构建）、`libxkbcommon` 和 Vulkan loader（`libvulkan1` 及驱动；无显卡机器可用软件 Vulkan） | 便携 `.tar.gz`（`liditor`），或用脚本本地打包 `.deb` |

目前**不提供 macOS 安装包**。官方便携压缩包和 `SHA256SUMS.txt` 请从 [GitHub Releases](https://github.com/Zhyuan0001/liditor/releases) 下载（0.2.6 及更早的旧版本文件名为 `editor-lite`）。

Windows 便携 `.zip` 未做代码签名，首次运行可能触发 SmartScreen 提示，点 **“更多信息 → 仍要运行”** 即可。Linux 上：

- **有显卡 / 正常桌面环境：** 安装 `libxkbcommon0` 和 `libvulkan1` 以及显卡对应的 Vulkan 驱动，解压后直接运行 `./liditor`。
- **无显卡（无头服务器 / 虚拟机）：** 先运行一次 `./setup-env.sh`（无需 `sudo`，会把软件 Vulkan `lavapipe` 解包到 `~/rune-env`），再执行 `. ~/rune-env/env.sh && ./liditor`。Liditor 会自动使用 Rune 的 CPU-first 光栅器渲染，并自动关闭磨砂模糊以保证流畅。
- **本地打包 `.deb`（Debian / Ubuntu amd64）：** 先 `cargo build --release`，再运行 `bash scripts/package-deb.sh`，然后用 `sudo dpkg -i` 安装 `dist/` 下生成的包。

**便携 `data/` 模式：** 每个便携压缩包都在可执行文件旁附带一个空的 `data/` 目录。只要 `data/` 存在，Liditor 就只在其中读写 `data/config.toml`、`data/themes/` 和 `data/state/`（会话、Hot Exit 备份、本地历史、`diag.log`），**完全不写 `%USERPROFILE%` 或 `$HOME`**。重命名或删除 `data/` 即恢复标准的用户目录布局。

可用 `SHA256SUMS.txt` 校验下载文件完整性：

```bash
# Linux
sha256sum -c SHA256SUMS.txt
```

```powershell
# Windows PowerShell
Get-FileHash .\liditor-0.6.3-windows-x64-portable.zip -Algorithm SHA256
```

## 命令行

启动时 Liditor 先确定工作区目录：**`LIDITOR_ROOT`**（兼容旧变量 `EDITOR_ROOT`）优先；否则按命令行目标推断（文件夹参数直接作为工作区；当前目录之外的文件取所在文件夹；其余用当前目录），然后打开命令行给出的文件或读取标准输入，并恢复上次会话打开的标签页与未保存备份。在软件内部可以用 **`Ctrl+O`** 打开文件、**`Ctrl+Shift+O`** 打开文件夹，或用 **`Ctrl+P`** 快速跳转到工作区里的任意文件。

```powershell
# Windows PowerShell
cd C:\path\to\project
.\liditor.exe

# 打开指定文件并跳到第 42 行第 8 列，或从标准输入新建缓冲区：
.\liditor.exe src\main.rs:42:8
Get-Content notes.md | .\liditor.exe -

# 或者不改当前目录，直接指定要打开的文件夹：
$env:LIDITOR_ROOT = "D:\code\other-project"
.\liditor.exe
```

```bash
# Linux / shell
cd /path/to/project
./liditor                              # 打开当前目录（并恢复上次会话）
./liditor src/main.rs:42:8             # 打开文件并跳到第 42 行第 8 列
./liditor /path/to/project             # 把该文件夹作为工作区打开
cat notes.md | ./liditor -             # 从标准输入新建未命名缓冲区（Ctrl+S 另存）
./liditor --version                    # 打印版本后退出

# 用环境变量指定打开的文件夹，同时开启诊断日志：
LIDITOR_ROOT=/path/to/project ./liditor --diag
```

`--version` / `-V` 打印版本并退出；未启用 Rune 工具参数的正式构建中，`--help` / `-h` 打印简短用法。加上 `--diag`（或设置 `LIDITOR_DIAG=1`）会把启动各阶段耗时、当前渲染后端、慢事件循环阶段以及玻璃降级原因记录到 `state/diag.log`（便携模式下为 `data/state/diag.log`），反馈问题时附上这份日志能大幅减少排查来回。

| 环境变量 | 作用 |
| --- | --- |
| `LIDITOR_ROOT` | 初始工作区目录（默认：按命令行目标推断，否则当前工作目录） |
| `LIDITOR_CONFIG` | 显式指定 `config.toml` 路径（优先级高于便携和用户目录路径） |
| `LIDITOR_DATA` | 显式指定便携数据目录（优先级高于可执行文件旁的 `data/`） |
| `LIDITOR_STATE` | 显式指定 `session.json` 路径（默认：数据/状态目录下的 `state/session.json`） |
| `LIDITOR_LSP` | 为所有语言强制指定语言服务器命令；`LIDITOR_LSP=off` 可一键关闭 LSP |
| `LIDITOR_GLASS` | 强制开启（`on` / `force` / `1`）或关闭（`off`）玻璃特效，用于截图或检查 |
| `LIDITOR_WINDOW_BACKDROP` | 设为 `off` 可关闭 Windows 11 桌面亚克力背景，改用界面内磨砂玻璃 |
| `LIDITOR_DIAG` / `LIDITOR_DIAG_FILE` | 开启诊断日志（`1`），或指定诊断日志文件路径 |

当对应的 `LIDITOR_*` 变量未设置时，旧的 `EDITOR_*` 环境变量（如 `EDITOR_ROOT`、`EDITOR_CONFIG`、`EDITOR_DATA`、`EDITOR_LSP`）仍会被兼容读取。

## 配置

- **文件位置：** Linux 为 `~/.config/liditor/config.toml`（Windows 为 `%USERPROFILE%\.config\liditor\config.toml`），便携模式下为 `<可执行文件目录>/data/config.toml`，若设置了 `LIDITOR_CONFIG` 则以它为准。非便携模式下若尚无 Liditor 配置文件，会回退读取旧的 `~/.config/editor-lite/config.toml`。
- **保留注释的安全写回：** 在设置面板里修改选项会更新 `config.toml`，并**保留原有注释和无关配置表**。可通过命令面板中的「打开配置文件」（或用 `Ctrl+O`）打开它，保存后主题、风格、语言、字体、Vim、Markdown 模式、快捷键与 LSP 设置即时重新加载。
- **自定义快捷键：** `[keys]` 表下左边是按键组合，右边是命令 id（如 `"save"`、`"toggle theme"`）。也可以直接在软件内的快捷键编辑器里按键录制。

下面这段示例会被 `liditor-core` 单元测试实际解析校验，确保可直接复制使用：

```toml
# 界面语言："zh"（简体中文，默认）或 "en"
lang = "zh"

# 主题：night, day, mirage, gruvbox, nord, tokyo, mocha, latte, solarized, onelight
color_mode = "auto"          # "auto"（跟随系统）、"light" 或 "dark"
theme_light = "day"
theme_dark = "night"
style = "modern"             # "modern"（圆角磨砂）或 "classic"（方角平面）
glass_effects = true         # 软件 CPU 渲染下会自动暂停磨砂
window_backdrop = true       # Windows 11 桌面亚克力背景
background = "aurora"        # "aurora" | "sunset" | "ocean" | "solid" | "image"
sidebar_opacity = 0.82       # 越低侧栏越通透（0.35–1.0）

# 编辑体验
tab_width = 4
wrap = false
vim = false
vim_system_clipboard = true
auto_save = "off"            # "off" | "afterDelay" | "onFocusChange"
format_on_save = false       # 优先 LSP 格式化，缺失时回退外部格式化器
show_minimap = true
minimap_mode = "code"        # "code" 语法着色轮廓 | "bars" 粗横条；悬停小地图可预览附近代码
git_blame = true
git_gutter_marks = true

[keys]
"Ctrl+Alt+S" = "save as"

[lsp]
python = "pyright-langserver --stdio"
c = "clangd --compile-commands-dir=build"
rust = "rust-analyzer"
lua = "off"
```

几点实用说明：

- **`[lsp]` 键名与优先级：** 键名可以写语言名或扩展名（`python` 或 `py`）；设为 `"off"` 即停用该语言服务器，不写则使用内置候选列表（pyright/basedpyright/pylsp、clangd、rust-analyzer、typescript-language-server、gopls、lua-language-server、bash-language-server、solargraph，以及 JSON/YAML/TOML 服务器）。优先级为 `LIDITOR_LSP` > `[lsp]` > 内置默认。修改保存后无需重启即可重新加载。
- **C/C++ 工程：** 有 `compile_commands.json` 时 `clangd` 会直接读取；若没有，Liditor 会自动探测 `build/`、`cmake-build-debug/`、`cmake-build-release/`、`out/` 等目录并追加 `--compile-commands-dir`。若项目只有 `.vscode/c_cpp_properties.json`（如 VS Code / MPLAB 工程），Liditor 会把其中的 `includePath`、`defines`、`forcedInclude`、C/C++ 标准和编译器路径转换为状态目录下的一份私有 `compile_commands.json` 传给 clangd，**不改动你的工程文件**。
- **自定义主题：** 在配置同级目录的 `themes/` 下（便携模式为 `data/themes/`）放入 `*.toml` 主题文件（含 `name`、`dark`、`[colors]`、`[syntax]`），在设置里选中或通过 `custom_theme = "文件id"` 指定。设置面板还提供「新建主题模板」和「导入 VS Code 主题…」（将 `*-color-theme.json` 尽力转换为 TOML）。`themes/` 下保存修改会自动重载。

## 默认快捷键

下表为默认快捷键，均可在 `[keys]` 表或软件内的快捷键编辑器里重新绑定。

| 功能 | 快捷键 | 功能 | 快捷键 |
| --- | --- | --- | --- |
| 快速打开文件 | `Ctrl+P` | 命令面板 | `Ctrl+Shift+P` / `F1` |
| 新建文件 | `Ctrl+N` | 打开文件 | `Ctrl+O` |
| 打开文件夹 | `Ctrl+Shift+O` | 保存 | `Ctrl+S` |
| 关闭标签页 | `Ctrl+W` | 重新打开已关闭标签 | `Ctrl+Shift+T` |
| 文件内查找 / 替换 | `Ctrl+F` / `Ctrl+H` | 项目内搜索 / 替换 | `Ctrl+Shift+F` / `Ctrl+Shift+H` |
| 跳转到行 | `Ctrl+G` | 切换侧栏 | `Ctrl+B` |
| 切换分屏 | `Ctrl+\` | 切换 Markdown 预览 | `Ctrl+E` |
| 切换主题 | `Ctrl+T` | 打开设置 | `Ctrl+,` |
| 跳转到定义 | `F12` | 查找引用 | `Shift+F12` |
| 重命名符号 | `F2` | 格式化文档 | `Shift+Alt+F` |
| 代码补全 | `Ctrl+Space` | 代码操作 | `Ctrl+.` |
| 切换 Vim 模式 | `Ctrl+Alt+V` | 扩选 / 缩选 | `Shift+Alt+→` / `Shift+Alt+←` |

`Ctrl+P` 默认进入文件快速打开；在输入框开头输入以下前缀即可不离开面板直接切换模式：`>` 命令、 `:` 跳转行、 `@` 当前文件符号、 `#` 工作区符号、 `?` 快捷键帮助。

## 从源码构建

Liditor 使用 Rust **1.99.1** 构建（与 CI 一致）。Rune 作为路径依赖从同级目录 `../rune` 读取，固定版本为 `f118ed6f0aa1920ee2f3f773f9ad4f600658bff9`，并在其上应用 `patches/rune/` 目录中的补丁。

在 Debian/Ubuntu 上先安装构建依赖与软件 Vulkan：

```bash
sudo apt-get update
sudo apt-get install -y libxkbcommon-dev libx11-dev libxcb1-dev libwayland-dev \
  libvulkan1 mesa-vulkan-drivers vulkan-tools
```

然后拉取 Rune、打补丁、编译并测试：

```bash
git clone https://github.com/Zhyuan0001/liditor.git
cd liditor

# 在 ../rune 克隆固定版本（或复用已有检出）并应用 patches/ 补丁
bash scripts/setup-rune.sh

# 仅限无 GPU 的 Linux 机器（无 root / 无显卡）：把 lavapipe 解包到 ~/rune-env
bash scripts/setup-env.sh
. ~/rune-env/env.sh

cargo build -p liditor-app

# Release 构建（日常自用建议去掉调试符号，大幅减小体积）：
# CARGO_PROFILE_RELEASE_DEBUG=0 cargo build --release -p liditor-app
```

Windows 上请先安装 [rustup](https://rustup.rs)（MSVC 工具链）、带 C++ 工作负载的 Visual Studio Build Tools 以及 Git for Windows，在 Git Bash 中运行 `bash scripts/setup-rune.sh`，再执行 `cargo build -p liditor-app` 即可。

## 开发

```bash
# 单元测试（整个 Cargo workspace；Linux 与 Windows CI 均运行 cargo test --workspace）
cargo test --workspace

# 在软件 Vulkan 下对真实二进制跑无头回归冒烟（--fast 跳过需要 pyright 的用例；
# 如需运行完整用例请先 npm i -g pyright）
python3 tests/smoke.py target/debug/liditor --fast

# 用已编译好的 release 二进制打便携包：
bash scripts/package-portable.sh        # Linux -> dist/liditor-<版本>-linux-<架构>-portable.tar.gz
pwsh scripts/package-portable.ps1       # Windows -> dist/liditor-<版本>-windows-x64-portable.zip

# 校验导读手册的行号链接与文档相对链接（加 --fix 可自动刷新行号）：
python3 scripts/check-doc-links.py

# 复现概览页性能表中的实测数据（正式二进制；--tarball 可选，用于同时测包体积）：
python3 scripts/bench-startup.py --binary /path/to/liditor --tarball /path/to/liditor.tar.gz --runs 10
```

单元测试会自动校验 `README.md` 中的所有 ````toml` 代码块能正常解析。冒烟测试通过 `--script` / `--tree` 驱动真实二进制，断言其无障碍树文本与磁盘文件结果，不做像素比对，因此在没有 GPU 的 CI runner 上也能稳定运行。

代码按职责划分为五个 crate，依赖方向严格单向：

| Crate | 职责 |
| --- | --- |
| `liditor-core` | 不依赖界面的纯逻辑：文本/UTF-16/换行符、编码、搜索、折叠、glob、注释规则、保留注释的 TOML 配置改写、会话与备份、平台辅助函数 |
| `liditor-lsp` | 语言表、LSP 协议类型、JSON-RPC 帧封装与各语言客户端进程生命周期（不依赖界面） |
| `liditor-editor` | 编辑操作、折叠到 `TextEdit` 显示模型的转换、装饰 span 计算（诊断下划线、Vim 块光标、同词高亮） |
| `liditor-ui` | 主题 token 与配色、中英文 i18n 文案、命令表与默认快捷键、可复用控件 |
| `liditor-app` | `liditor` 二进制本体：`App` 状态机、事件循环 `poll`、Git 工作线程、LSP 编排、文件/会话/Vim/按键分发与全部界面视图 |

想了解为什么这样分层、新功能应该写在哪里，请阅读 `docs/ARCHITECTURE.md`（中文）或 `docs/ARCHITECTURE.en.md`（English）。

## 文档

| 文档 | 语言 | 内容 |
| --- | --- | --- |
| [`README.md`](./README.md) / [`README.zh-CN.md`](./README.zh-CN.md) | English · 简体中文 | 产品介绍、安装下载、配置、快捷键、构建与开发 |
| [`CHANGELOG.md`](./CHANGELOG.md) | English · 简体中文（逐版本双语） | 每个已发布版本的精选亮点与下载说明 |
| [`release-notes/`](./release-notes/) | English · 简体中文 | 供发布工作流直接读取的单版本发布说明文件 |
| [`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md) / [`docs/ARCHITECTURE.en.md`](./docs/ARCHITECTURE.en.md) | 中文 · English | Crate 边界、运行时模型、主题与玻璃内部实现、跨平台踩坑记录 |
| [`docs/CODE_WALKTHROUGH.md`](./docs/CODE_WALKTHROUGH.md) / [`docs/CODE_WALKTHROUGH.en.md`](./docs/CODE_WALKTHROUGH.en.md) | 中文 · English | 课程演示与代码答辩导读：架构地图、核心结构体、6 条端到端调用链（精确行号）、15 分钟演示剧本与 22 题答辩 Q&A |
| [`docs/windows-verification.md`](./docs/windows-verification.md) / [`docs/windows-verification.zh-CN.md`](./docs/windows-verification.zh-CN.md) | English · 简体中文 | Windows 实机手动验证清单（CI 负责编译与单测，真机界面体验按此清单过一遍） |
| [`patches/rune/README.md`](./patches/rune/README.md) / [`patches/rune/README.en.md`](./patches/rune/README.en.md) | 中文 · English | Rune 厂商补丁说明与固定版本号 |
| [`NOTES.md`](./NOTES.md) | 中文（维护者历史开发笔记） | 维护者按时间记录的开发与决策日志，保留在根目录原位置（仅供了解历史演进；当前架构约定以 `docs/ARCHITECTURE.md` 为准） |

## 版本与发布说明

- **下载可执行版本：** 前往 [GitHub Releases](https://github.com/Zhyuan0001/liditor/releases)。Liditor 目前不提供安装器，也暂未上架 Homebrew / winget / Scoop 等包管理器；每个版本提供 Windows x64 与 Linux x86_64 免安装便携压缩包及 `SHA256SUMS.txt`。
- **双语发布说明政策（Release 双语化）：** 每次新发布到 GitHub Releases 的正文都采用**英文 + 简体中文双语**，只写当前版本的核心亮点、下载与运行方式以及许可证说明，干净利落。发布工作流直接读取 `release-notes/v<版本号>.md`（缺省回退到 `release-notes/_template.md`），不再把历史旧版本的更新日志堆进正文。
- **更早的历史版本（`v0.1.0`–`v0.6.0`）：** 这些版本早于双语政策，当初的 GitHub 页面正文为纯英文，原发布页面与附件保持不动；每个版本整理好的**英文 + 简体中文**说明已按版本清晰整理在 [`CHANGELOG.md`](./CHANGELOG.md) 中，查中文说明不必翻阅长篇英文日志。
- **如何发新版本（维护者）：** 修改 `Cargo.toml` 中的 `[workspace.package] version`，写好对应的 `release-notes/v<版本号>.md`（并同步 `CHANGELOG.md` 条目），然后在 **`main` 分支**上更新 `.release-trigger`（或在 Actions 页面手动运行 `release-portable` 工作流）。标签名、Release 标题与压缩包版本号自动从 `Cargo.toml` 读取。发布工作流锁定触发时的 commit SHA 并用 `concurrency` 串行排队；`publish` 任务**只在 `main` 分支执行**，且必须先通过 **Linux 与 Windows 的全量 `cargo test --workspace` 单元测试门禁**以及 **Linux release 二进制的无头冒烟测试门禁**才会发布。普通 CI 则在推送到 `main`、发起 PR 或手动触发时运行（同一分支的新提交会自动取消过时的运行）。详见 `.github/workflows/` 与 `release-notes/`。

## 参与贡献

欢迎在 [github.com/Zhyuan0001/liditor](https://github.com/Zhyuan0001/liditor) 提交 Issue 或 Pull Request：

1. 改动保持聚焦：逻辑改动补单元测试（`liditor-core`、`liditor-lsp` 等单测无需图形环境，几秒内跑完），界面与行为改动补冒烟用例。
2. 提交 PR 前请跑通 `cargo test --workspace`（Linux 下同时跑 `python3 tests/smoke.py target/debug/liditor --fast`）；若改动了导读手册引用的函数/结构体位置，请运行 `python3 scripts/check-doc-links.py --fix` 并检查差异。
3. **在同一个 PR 里保持中英文文件同步平衡：** 改 `README.md` 时请同步改 `README.zh-CN.md`；改动 `docs/` 下的配对文档或面向用户的发布说明时，也一并更新两种语言的版本。不要把原始构建/排障日志贴进 README——版本亮点写进 `release-notes/` 和 `CHANGELOG.md`，按日期推进的历史开发记录保留在维护者历史日志 `NOTES.md`（根目录原位置不动，仅供回溯）；`README.zh-CN.md` 保持产品说明的定位。

## 许可证

Liditor 采用 **MIT + NO CLAUDE License**（`MITNC-1.0`，SPDX 标识 `LicenseRef-MITNC-1.0`）授权，许可证全文见 [`LICENSE`](./LICENSE)。

- **核心条款：** 对除 **Anthropic, PBC** 以外的所有主体授予类 MIT 的使用权限；明确排除 Anthropic 及其关联方、代表其行事的员工/承包商/代理，以及其爬虫、训练/评测管线、产品和内部研究模型使用本项目。同时明确保留文本与数据挖掘权利（包括欧盟 DSM 指令第 4 条第 3 款下的相关权利）。
- **源码可用，非 OSI 开源：** `MITNC-1.0` 属于 source-available（源码可用）许可证，不是 OSI 认证的开源许可证，也不是 FSF 自由软件许可证。许可证维护方：[`the-shop/mitnc`](https://github.com/the-shop/mitnc)。
- **当前版本与历史 MIT 副本的关系：** 当前源码与新发布的版本按 `MITNC-1.0` 授权与分发；此前已经按 MIT 许可证获取的副本和发布压缩包，仍按其原本获得的 MIT 条款继续有效——已授予给既有副本的 MIT 许可是不可撤销的，修改本仓库的许可证文件不能追溯撤回。
- **第三方组件：** [Rune](https://github.com/anomalyco/rune) 以及所有 Rust 依赖 crate 保留各自原有许可证；Liditor 对 Rune 的本地补丁集中保存在 `patches/rune/`。
