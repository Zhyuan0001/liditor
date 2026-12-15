# Liditor 开发笔记

## 这是什么

Rust + [Rune](https://github.com/anomalyco/rune) 写的原生轻量代码编辑器，介于记事本与 IDE 之间。
仓库 <https://github.com/Zhyuan0001/liditor>（2026-12-15 由 `editor-lite` 改名，旧链接自动重定向）。
产品信息与快捷键见 `README.md`。

## 2026-12-15：v0.3 全面重构（分支 `v0.3-refactor`）

### 结构

单 crate（`src/` 10 个模块、`use super::*`）拆为 Cargo workspace：

| crate | 依赖 Rune | 内容 |
|---|---|---|
| `liditor-core` | 否 | `text`（EOL/行索引/UTF-16 换算/diff/word）、`encoding`、`search`、`glob`、`fold`、`config`、`session`、`comment`；全部带单测 |
| `liditor-lsp` | 否 | `lang`（14 种语言表）、`protocol`（解析/能力探测/WorkspaceEdit/apply_text_edits）、`client`（JSON-RPC 帧、pending 表、反向请求应答、增量 didChange） |
| `liditor-editor` | 是 | `ops`（移动/复制/删除行、软 Tab、注释、修剪空白、多光标）、`folding`（折叠→TextEdit replacement）、`decorations`（诊断下划线、Vim 块光标、同词高亮） |
| `liditor-ui` | 是 | `i18n`（约 400 条 zh/en，命令 id 即 key）、`commands`（命令表+默认快捷键）、`theme`（4 主题 → Palette/Kit/SyntaxTheme/tok::Theme）、`widgets` |
| `liditor-app` | 是 | 二进制 `liditor`；`app`（状态/启动/poll/watch）、`commands`、`files`、`editor_ops`、`search_ops`、`lsp_ops`、`session_ops`、`vim_ops`、`keys`、`menu`、`views/{shell,sidebar,editor,overlays}` |

旧的 `src/` 只留在 `main` 分支（0.2.6 可回退）；重构分支上已删除。

### 品牌与数据路径

- 二进制/包名 `liditor`/`liditor-app`；窗口与关于页 `Liditor`；版本 `0.3.0`。
- 配置 `~/.config/liditor/config.toml`（缺失时读旧 `~/.config/editor-lite/config.toml`）；状态 `~/.local/state/liditor/session.json`（缺失时读旧路径）；本地历史 `~/.local/state/liditor/history/<hash>/<millis>.txt`。
- 环境变量 `LIDITOR_ROOT/STATE/CONFIG/LSP` 优先，旧 `EDITOR_*` 仍兼容（冒烟脚本已改用 `LIDITOR_*`）。
- 图标 B「折角书页 L」：`assets/icon.svg` → `assets/icons/liditor-*.png`（16–512）、`assets/icon.png`/`icon-256.png`、`assets/icon.ico`；Windows 嵌入脚本移到 `crates/liditor-app/build.rs`。

### 界面

- 默认简体中文（`lang = "zh"`），设置面板即时切英文并回写 config。
- 四主题：极夜 Night、白昼 Day、幻境 Mirage、暖棕 Gruvbox；旧名 nocturne/daylight/sepia/ink 读取时映射。
- 顶栏：`Liditor` 品牌 + 6 个菜单（文件/编辑/选择/视图/转到/帮助）+ 预览/设置芯片；活动标签顶部 2px 强调线。
- 侧栏三页签：资源管理器（懒加载树、目录优先、新建/重命名/删除、单击=预览标签）、大纲（Markdown 标题本地 / 其他语言 LSP documentSymbol）、`Git` 占位。
- 状态栏：行/列、已选、语言、行数、保存状态、换行、主题、字体、平滑、诊断计数+当前消息、多光标数、EOL/BOM/编码/只读芯片、冲突重载/覆盖芯片、提示消息。
- 覆盖层：查找替换栏、命令面板（`>` 命令 / `:` 行[:列] / `@` 文件符号 / `#` 工作区符号 / `?` 帮助）、项目搜索、转到行、Ex 命令、另存为、文件树提示、编码选择、重命名、代码操作、引用/定义列表、Peek、帮助（按分组自动从命令表生成）、设置（可滚动）。

### LSP

- 协议层改用 `lsp-types 0.95` 依赖 + 宽容的 JSON 解析（`protocol.rs`）；`client_capabilities()` 一次声明全部能力。
- 请求：definition/declaration/typeDefinition/implementation/references/documentHighlight/hover/completion(+resolve)/signatureHelp/documentSymbol/workspaceSymbol/foldingRange/selectionRange/rename(+prepare)/formatting/rangeFormatting/codeAction(+resolve)；同步 didOpen/didChange(增量)/didSave/didClose。
- 响应统一进 `responses: Vec<Response { kind, result, error }>`，由 `lsp_ops::handle_lsp_response` 分发；导航目标统一进列表面板（`locations`）或 Peek（`peek`）。
- initialize 响应后重发已打开文档的 `didOpen`，解决早到的 didOpen 被服务器丢弃的问题；`maybe_request_folding_ranges`/`maybe_request_outline_symbols` 在能力到位后按文档只请求一次。
- 同文件跳转（如 F12 到本文件定义）也会入 `nav_back`，`Alt+Left` 能回到原行。

### 已知坑 / 写冒烟用例时要知道的事

- 冒烟驱动**调试版**二进制（release 的 `--tree` 路径会阻塞）；每条约 15–110 秒（软件 Vulkan，帧耗时 ~200ms），一次只跑一个编辑器进程。
- 脚本按键名是键不是快捷键名：空格 `" "`；Ctrl 组合要 `cmd=True`；`type` 不产生换行（换行发 `Enter`）；括号/引号自动闭合，用未定义名字造语法错误。
- 新视图里 `multiline-text-input` 的 name 是文件名（`alpha.md`），正文在 value 里；旧测试的计数断言要按新树调整。
- `CodeEditor` 会吞掉部分组合键：Alt+Left/Right/Up/Down 在 `keys::editor_key` 里优先拦截；app 级 `on_key` 先于文本控件拿到快捷键。
- 全局快捷键在 `overlays` 输入框聚焦时仍会触发（如 Ctrl+S），但单字符/ Tab 不会；Vim 普通模式命令只在 `!typing_in_overlay` 时运行。
- `folds_dirty` → `refresh_folds()` 在 poll 里重算缩进/Markdown/region/LSP 折叠并调用 `apply_fold_display`（`TextEdit::set_replacements`）。折叠后行号由 Rune 按可见行编号，保持原始行号需 Rune 侧补丁。
- 编码：`encoding_rs` 没有 UTF-16 编码器（输出编码总是 UTF-8），UTF-16LE/BE 的 `encode` 是手写 code unit 循环；解码仍走 encoding_rs。
- `TextEdit::insert` 在多光标时走 `multi_insert`；`Ctrl+D` 先选词再加下一处，`Ctrl+U` 仅在有多光标时接管。
- `GlobSet` 不实现 `PartialEq`；`ignore::WalkBuilder` 默认要求 `.git`，需 `require_git(false)` 才能在非 git 目录读取 `.gitignore`。

### 本机构建与测试

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2
export CARGO_TARGET_DIR="$PWD/../rune-target"   # 任意缓存目录
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json
export VK_DRIVER_FILES=$VK_ICD_FILENAMES
cargo test -p liditor-core -p liditor-lsp -p liditor-editor -p liditor-ui
cargo build -p liditor-app          # 产物 $CARGO_TARGET_DIR/debug/liditor
python3 tests/smoke.py "$CARGO_TARGET_DIR/debug/liditor" --fast
python3 tests/smoke.py "$CARGO_TARGET_DIR/debug/liditor" --only="multi cursor"
```

### 下一步

1. 折叠 gutter 原行号/箭头与语法高亮映射：Rune `CodeEditor` 小补丁（`patches/rune/`）+ 验证。
2. 多光标指针手势/列选择（Rune `TextEdit` 已有底层 API，接通 `CodeEditor` 事件）。
3. 项目搜索后台线程 + 进度取消 + include/exclude + 替换预览；本地历史 UI；Compare Files。
4. Breadcrumbs、设置搜索、键位录制、标签拖拽与多分栏、文件树键盘/右键/过滤。
5. Git 集成（变更列表、diff、gutter、inline blame、暂存/提交）。
6. 文档：README/NOTES 随实现同步更新。
