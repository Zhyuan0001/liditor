# Liditor 代码导读与演示答辩手册（简体中文）

> [English](./CODE_WALKTHROUGH.en.md) · [简体中文](./CODE_WALKTHROUGH.md)

本手册专为**现场演示与代码讲解（答辩）**准备：帮你建立整体结构感、知道演示时每个功能对应哪个源文件和哪一行、能按故事线把代码讲明白。
它与仓库里其他文档的分工是：`README` 讲「怎么用/怎么装」，`docs/ARCHITECTURE.md` 讲「为什么这么分层与设计权衡」，而**本手册讲「上台点哪里、演示怎么讲、老师指着屏幕问代码怎么答」**。

源码注释已全部写好并可直接在 GitHub 点击跳转：本手册里所有形如 `crates/.../foo.rs#L123` 的链接都指向**带中文注释版本对应函数的精确行号**。

## 1. 30 秒电梯陈述与五分钟总览

**30 秒电梯陈述（可以直接背）：**
> Liditor 是一个用 Rust 写的原生轻量级代码编辑器，介于记事本与完整 IDE 之间。它没有 Electron、没有 WebView、没有插件市场和遥测，单二进制状态初始化（`App::init`）在实测虚拟机上 `main()` 后中位约 60 ms 完成（进程启动到 `startup root=` 落盘墙钟约 86 ms；口径与复现脚本见 README 性能表）。界面用 Rune 声明式 UI 绘制，所有应用状态收敛在一个 `App` 结构体里，由事件驱动的 `poll` 心跳统一调度语言服务器（LSP）、Git 后台线程、自动保存与文件监听。核心设计原则是「**开箱即用、永不丢数据**」：没装语言服务器时有本地兜底，保存和跨文件编辑全程保护编码、注释与用户未保存的内存文本。

**记忆整个项目的三条故事线（被问到任何模块都往这三条线上挂）：**
1. **一个按键的旅程**：键盘事件 → `keys::on_key` 优先级分发（浮层输入框优先、其次补全弹窗、再是用户自定义键位与 Vim）→ 修改 `Doc.edit`（Rune 的 `TextEdit` 缓冲区）→ `after_editor_change` 标记脏状态 → 下一帧 `views::view(&App)` 重画屏幕，同时 `poll` 把最新文本增量同步给 LSP。
2. **一次异步 LSP 请求的往返**：`ensure_lsp` 按需拉起服务器（只试一次）→ `sync_doc_lsp` 保证服务器看到最新文本 → `request_*` 发 JSON-RPC 请求并把 `(客户端名, 请求id)` 登记进 `pending_*` → 后台读线程收包唤醒主线程 → `pump_lsp` → `handle_lsp_response` 做三重防串台检查后更新 UI。服务器主动发来的 `workspace/applyEdit` 也会在这里被接住并回执。
3. **一次写盘的保护链**：改文本只在内存 `TextEdit` 里发生（`undo_group` 合并撤销）→ 保存时处理 format-on-save（3 秒超时兜底）→ 按原编码/EOL/BOM `encode`（有损解码的 `lossy` 文件拒绝写入）→ `write_bytes_atomic` 临时文件 + `sync_all` + `rename` 原子替换 → 更新 `stamp`/`saved`/`dirty`、清 Hot Exit 备份、记本地历史、通知 LSP `didSave`。即使程序中途崩溃，Hot Exit `.bak` 备份也能在下次启动恢复未保存修改。

## 2. 架构地图：5 个 crate 与目录职责

### 依赖分层图（箭头表示「依赖谁」，下层不依赖上层 UI）

```
                    ┌─────────────────────────────────┐
                    │  liditor-app（二进制 exe，主控） │  App 状态、poll、lsp_ops、git、views/*
                    └───────┬─────────┬─────────┬─────┘
                            │         │         │
              ┌─────────────▼──┐  ┌───▼───────┐ │  ┌──────────────────┐
              │ liditor-editor │  │liditor-lsp│ │  │ liditor-ui       │
              │ 文本操作/折叠  │  │LSP客户端  │ │  │ 主题/命令/i18n   │
              └───────┬────────┘  └─────┬─────┘ │  └────────┬─────────┘
                      │                 │       │           │
                      └────────────┐    └───────┼───────────┘
                                   ▼            ▼
                        ┌─────────────────────────────────┐
                        │ liditor-core（纯逻辑工具库）     │
                        │ text / encoding / config / 搜索  │
                        └─────────────────────────────────┘

       外部依赖：Rune（GUI 框架与 TextEdit 文本控件）与 rune-kit（高亮、代码编辑器组件、Markdown、diff）
```

### 5 个 crate 对比表

| Crate | 核心职责 | 关键文件入口 | 安全性约束 | 演示讲解优先级 |
| --- | --- | --- | --- | --- |
| `liditor-core` | 纯逻辑底层积木，不依赖 GUI：文本偏移/最小 diff、编码嗅探与原子写、保注释 TOML 配置、搜索/模糊匹配、折叠计算、glob 遍历、防死锁子进程执行器、CSV/TSV 解析 | [`lib.rs`](../crates/liditor-core/src/lib.rs#L1)、[`encoding.rs`](../crates/liditor-core/src/encoding.rs#L1)、[`config.rs`](../crates/liditor-core/src/config.rs#L1)、[`process.rs`](../crates/liditor-core/src/process.rs#L1) | 纯安全 Rust | ★★★★★（UTF-8/UTF-16、编码与原子写必讲） |
| `liditor-editor` | 编辑器纯操作层：`TextEdit` 上的行移动/多光标/缩进/注释操作、折叠到显示模型的映射、装饰 span 计算 | [`lib.rs`](../crates/liditor-editor/src/lib.rs#L1)、[`ops.rs`](../crates/liditor-editor/src/ops.rs#L1)、[`folding.rs`](../crates/liditor-editor/src/folding.rs#L1) | `#![forbid(unsafe_code)]` | ★★★（说明 `TextEdit` 怎么被操作即可） |
| `liditor-lsp` | LSP 客户端库：JSON-RPC `Content-Length` 分帧、双后台读写线程与 channel 通信、`SyncTracker` 握手状态、LSP 协议类型与 `WorkspaceEdit` 应用、语言服务器默认表 | [`client.rs`](../crates/liditor-lsp/src/client.rs#L1)、[`protocol.rs`](../crates/liditor-lsp/src/protocol.rs#L1)、[`lang.rs`](../crates/liditor-lsp/src/lang.rs#L1) | `#![forbid(unsafe_code)]` | ★★★★★（协议分帧与同步握手很出彩） |
| `liditor-ui` | 主题色板与毛玻璃材质参数、命令定义总表 `COMMANDS`、中英双语词条表与 `tr`、通用小控件与矢量图标 | [`lib.rs`](../crates/liditor-ui/src/lib.rs#L1)、[`theme.rs`](../crates/liditor-ui/src/theme.rs#L1)、[`commands.rs`](../crates/liditor-ui/src/commands.rs#L1) | `#![forbid(unsafe_code)]` | ★★★（讲主题令牌与双语切换很直观） |
| `liditor-app` | 二进制主程序（无 `lib.rs`，入口 `src/main.rs`）：全局 `App` 状态与 `poll` 主循环、LSP 应用层胶水、Git worker、文件/会话/Vim/搜索/按键与全部 `views/` 视图 | [`main.rs`](../crates/liditor-app/src/main.rs#L1)、[`app.rs`](../crates/liditor-app/src/app.rs#L1)、[`lsp_ops.rs`](../crates/liditor-app/src/lsp_ops.rs#L1) | 主控与应用编排 | ★★★★★（答辩主战场，重点熟悉） |

### `liditor-app/src` 源码文件速查（每个链接都跳到该文件顶部的「中文模块导读」）

在每个 `.rs` 文件第一屏，我们都写了 `//! 中文模块导读`，告诉你这个文件管什么、按什么顺序读哪几个函数。下表按功能分组帮你定位：

| 文件 | 直达链接 | 里面有什么 |
| --- | --- | --- |
| `main.rs` | [`main.rs`](../crates/liditor-app/src/main.rs#L1) | mod 清单、AppSpec 组装与主入口 main |
| `app.rs` | [`app.rs`](../crates/liditor-app/src/app.rs#L1) | Doc / App 结构体、init/setup/open/save/poll 生命周期 |
| `commands.rs` | [`commands.rs`](../crates/liditor-app/src/commands.rs#L1) | run_command：菜单/面板/快捷键共用的命令分发 |
| `keys.rs` | [`keys.rs`](../crates/liditor-app/src/keys.rs#L1) | on_key 与 editor_overlay_key：按键优先级与弹窗抢键 |
| `lsp_ops.rs` | [`lsp_ops.rs`](../crates/liditor-app/src/lsp_ops.rs#L1) | LSP 拉起/同步/防串台响应分发/补全落笔/WorkspaceEdit |
| `fallback.rs` | [`fallback.rs`](../crates/liditor-app/src/fallback.rs#L1) | 无 LSP 本地定义兜底与外部命令行格式化器 |
| `editor_ops.rs` | [`editor_ops.rs`](../crates/liditor-app/src/editor_ops.rs#L1) | 行/多光标编辑适配、折叠切换、大纲与面包屑 |
| `snippets.rs` | [`snippets.rs`](../crates/liditor-app/src/snippets.rs#L1) | 离线代码片段库与光标落点计算 |
| `search_ops.rs` | [`search_ops.rs`](../crates/liditor-app/src/search_ops.rs#L1) | Palette 模糊面板、Find 与项目搜索线程、跨文件安全替换 |
| `vim_ops.rs` | [`vim_ops.rs`](../crates/liditor-app/src/vim_ops.rs#L1) | Vim 状态机、文本对象、块插入单次撤销、Ex 命令 |
| `git.rs` | [`git.rs`](../crates/liditor-app/src/git.rs#L1) | porcelain v2 解析、LCS 部分暂存补丁、空树与提交拓扑图 |
| `git_worker.rs` | [`git_worker.rs`](../crates/liditor-app/src/git_worker.rs#L1) | Git 后台专用线程与请求/事件通道 |
| `files.rs` | [`files.rs`](../crates/liditor-app/src/files.rs#L1) | 文件分类（文本/图片/其他）与二进制嗅探、扫描、字体探测、文件树安全重命名/删除 |
| `cli.rs` | [`cli.rs`](../crates/liditor-app/src/cli.rs#L1) | 命令行 `path[:line[:col]]` / `-` / `--version` 解析与工作区根推断 |
| `session_ops.rs` | [`session_ops.rs`](../crates/liditor-app/src/session_ops.rs#L1) | 会话恢复、Hot Exit 备份、本地历史与磁盘重载 |
| `menu.rs / diag.rs / brand.rs / icon_rgba.rs` | [`menu.rs / diag.rs / brand.rs / icon_rgba.rs`](../crates/liditor-app/src/menu.rs#L1) | 菜单声明与动态文案 / 诊断日志 / 内嵌 Logo |
| `views/` | [`views/`](../crates/liditor-app/src/views/mod.rs#L1) | 全部 UI 视图：根装配、编辑器、外壳、侧栏、overlays/ 弹窗 |
| `views/table.rs / image.rs / binary.rs` | [`table.rs`](../crates/liditor-app/src/views/table.rs#L1)、[`image.rs`](../crates/liditor-app/src/views/image.rs#L1)、[`binary.rs`](../crates/liditor-app/src/views/binary.rs#L1) | CSV/TSV 表格预览、图片/SVG 查看器、二进制只读信息页 |
## 3. 核心数据结构速查表（上场前看这一节就够了）

### 先分清三个最容易混淆的「Text/Edit/Position」概念（老师最爱问！）

| 概念 | 来自哪里 | 长什么样 / 管什么 | 一句话区分 |
| --- | --- | --- | --- |
| `rune::TextEdit` | 外部 UI 框架 Rune | 内存里的文本编辑器缓冲区：`.text` 当前全文、`.focus` 字节光标、`.selected()` 选区、`insert` / `set_selection` / `undo_group` 撤销栈 | **「用户正在编辑的活文档」**，改它就是在打字 |
| `TextEditItem`（见 [`TextEditItem`](../crates/liditor-lsp/src/protocol.rs#L69)） | `liditor-lsp` 自定义 DTO | 一条替换指令：`{ range, new_text }`（把 range 换成 new_text） | **「LSP 发来的修改纸条」**，不是一段文本本身 |
| `lsp_types::{Position, Range}` | 官方 `lsp-types` crate | `Position { line: u32, character: u32 }`：0 起行号 + **0 起 UTF-16 码元列**；`Range` 是一对起止 Position | **「协议里的坐标尺」**，要用 `pos_byte` / `byte_line_col` 换算成字节偏移才能切片文本 |

另外记住一个下标约定：`App` 里的 `active`、`split`、`split_extra` 存的都是 **`self.docs: Vec<Doc>` 的下标**，不是独立的新文本！所以关闭标签时 `remove_doc_indices` 要用映射表同步修正它们。

### 关键结构体一览

| 类型 | 源码直达 | 关键字段 | 一句话记住它 |
| --- | --- | --- | --- |
| `App` | [`App`](../crates/liditor-app/src/app.rs#L293) | `docs`、`active`/`split`、`config`、`lsp: Vec<LspClient>`、`pending_*` 挂起请求表、`git*`、`vim_*`、弹层开关字段 | 全局唯一状态大总管（Single Source of Truth），所有界面都读它 |
| `Doc` | [`Doc`](../crates/liditor-app/src/app.rs#L102) | `edit: TextEdit`、`path`、`name`、`lang`、`dirty`、`saved`、`stamp`、`eol`/`bom`/`encoding`、`read_only`/`conflict`、`folds`/`fold_state`、`preview`/`pinned` | 一个打开的标签页：包着 Rune 文本框 + 磁盘元数据 + 折叠与标签状态 |
| `CompletionState` | [`CompletionState`](../crates/liditor-app/src/app.rs#L221) | `items`、`index`、`uri`、`popup_gen` | 补全弹窗状态；`uri` + `popup_gen` 是防旧响应串台的护身符 |
| `PendingFormat` | [`PendingFormat`](../crates/liditor-app/src/app.rs#L236) | `uri`、`save_after`、`since` | 挂起格式化请求：记录是给哪个文件存的（`save_after`）以及等了多久（超时兜底） |
| `Loc` | [`Loc`](../crates/liditor-app/src/app.rs#L57) | `path`、`line`、`col` | 跳转位置三元组（前进后退栈 `nav_back`/`nav_forward` 和位置列表里存的就是它） |
| `LspClient` | [`LspClient`](../crates/liditor-lsp/src/client.rs#L225) | 子进程句柄、stdin writer 线程与 JSON-RPC 读取线程、`SyncTracker` 文档版本跟踪、mpsc channel 与 `wake` 唤醒器 | 一个运行中的语言服务器进程：与编辑器通过管道收发 JSON-RPC |
| `SyncTracker` | [`SyncTracker`](../crates/liditor-lsp/src/client.rs#L104) | 每个文档的 LSP 版本号 `version`、已发送长度/已同步标记、`didOpen` 是否已发 | 精确决定何时发 `didOpen`、何时发增量 `didChange`、关闭时发 `didClose`，握手完成前绝不抢跑 |
| `WorkspaceEdit` / `GitFile` | [`apply_workspace_edit_inner`](../crates/liditor-app/src/lsp_ops.rs#L1110) | WorkspaceEdit 含 `Text`/`Create`/`Rename`/`Delete` 保序变更；`GitFile` 含 `index`/`work` 两列状态 | 一个管跨文件安全编辑，一个区分暂存区与工作区两列状态 |
| `GitWorker` 与消息枚举 | [`GitWorker`](../crates/liditor-app/src/git_worker.rs#L58) | `tx: Sender<GitRequest>`、`rx: Receiver<GitEvent>`；枚举见 [`GitRequest`](../crates/liditor-app/src/git_worker.rs#L20) / [`GitEvent`](../crates/liditor-app/src/git_worker.rs#L41) | 主线程与 Git 后台线程之间的「任务投递口」和「结果收件箱」 |
| `VimMode` / `BlockInsert` | [`VimMode`](../crates/liditor-app/src/vim_ops.rs#L29) / [`BlockInsert`](../crates/liditor-app/src/vim_ops.rs#L40) | 四种模式枚举；块插入记录起止行、列与第一行插入起点 `ins_at` | Vim 模式的灵魂：模式状态 + 退出插入时批量铺文本的数据 |
| `Palette` / `Surface` | [`Palette`](../crates/liditor-ui/src/theme.rs#L27) / [`Surface`](../crates/liditor-ui/src/theme.rs#L65) | 界面框架色、状态色、9 个语法色；圆角半径、毛玻璃模糊参数 `glass`/`blur` | `Palette` 管「什么颜色」，`Surface` 管「什么材质（圆角/毛玻璃）」 |
| `CommandDef` | [`CommandDef`](../crates/liditor-ui/src/commands.rs#L14) | `id`、`keys`、`group` | 一条命令的名片；`id` 同时是分发键与 i18n 翻译键 |

## 4. 源码注释使用指南（3 秒钟在 IDE 里找到讲解点）

本版在 **53 个 `.rs` 文件**里新增了 **约 1,000 行中文注释**（纯注释说明，不改变原代码语义；功能修复与边界加固另行配有回归测试），所有生产源码文件第一屏都有中文 `//!` 模块/入口导读。注释分三级，各有用处：

1. **`//!` 中文模块导读**（每个文件最顶部）：一句话讲清文件职责、模块在整体架构中的位置、推荐阅读顺序，以及答辩可讲的亮点坑点。
2. **`///` 函数/类型说明**：挂在核心结构体、枚举和几乎所有生产函数上方（`app.rs`、`lsp_ops.rs` 等核心文件生产函数已基本 100% 覆盖），用「说人话」的方式解释做什么、为什么这么做、参数返回值含义。
3. **行内 `//` 逻辑讲解**：插在大函数里最关键的算法/安全分支上方（如逆序替换防偏移失效、`undo_group` 单次撤销、`fs::rename` 前预收集 `moves`、`lossy` 拒绝写盘、LCS 动态规划填表等）。

**在 VS Code / Liditor / GitHub 里怎么快速跳着看？**
- 全局搜索 `中文模块导读`：可以把所有写过导读的文件按架构顺序过一遍。
- 本地用 Rust 工具链生成文档看：`cargo doc --no-deps -p liditor-core -p liditor-lsp -p liditor-editor -p liditor-ui` 后打开 `target/doc/` 下的 HTML，就能看到所有 `///` 注释渲染成的美观接口文档（已确认 `Doc-tests` 均为 0，不会把注释当测试跑）。
- 直接用下面第 5 节的调用链链接点进 GitHub 对应行号看，每段代码上方就是讲解它的中文注释。

## 5. 六条端到端调用链（每条含精确源码行号链接）

讲代码最忌东一榔头西一棒子。下面 6 条链路覆盖了 Liditor 最核心、最能体现工程能力的功能，每条都可以按「第 1 步 → 第 2 步……」点着代码讲。

### 5.1 启动到首帧与会话恢复（Startup & Session Restore）
| 步骤 | 发生什么（数据流/状态变化） | 源码位置（点行号直达） |
| --- | --- | --- |
| 1 | 程序入口：声明所有子模块，组装 Rune 的 `AppSpec`（标题、尺寸、各回调函数指针），`rune::run` 启动事件循环 | [`main`](../crates/liditor-app/src/main.rs#L48) |
| 2 | 构建初始 `App`：读 `LIDITOR_ROOT`/当前目录当工作区，扫描文件列表、加载 `Config` 配置与主题，填默认字段，然后调 `restore_session` | [`init`](../crates/liditor-app/src/app.rs#L1281) → [`restore_session`](../crates/liditor-app/src/session_ops.rs#L106) |
| 3 | 会话恢复：读 `session.json`，若工作区根一致则恢复主题/字体/语言/标签列表；若存在 `.bak` 热退出备份（上次未保存就退出了），用备份全文覆盖内存文本并恢复光标位置 | [`restore_session`](../crates/liditor-app/src/session_ops.rs#L106)、[`save_session`](../crates/liditor-app/src/session_ops.rs#L50) |
| 4 | 窗口就绪后的 `setup`：后台 spawn 线程扫描系统字体（不卡首屏），创建图片缓存与 `Waker`，并立即为初始文档调 `ensure_lsp` | [`setup`](../crates/liditor-app/src/app.rs#L1578) → [`ensure_lsp`](../crates/liditor-app/src/lsp_ops.rs#L75) |
| 5 | 每帧心跳 `poll` 驱动各子系统：处理 `pending_command`、文件外部变更监听 `watch_disk`、自动保存、Markdown 预览尾部防抖刷新（节流窗口内的最终改动用定时唤醒确保落进预览）、`pump_lsp`、Git 轮询、折叠刷新与超时兜底 | [`poll`](../crates/liditor-app/src/app.rs#L2436) |
| 6 | Rune 调用根视图函数画出整棵 UI 树：先同步缩放与毛玻璃状态，再拼顶栏、编辑/预览区、侧栏、底栏与最上层的浮层/Toast | [`view`](../crates/liditor-app/src/views/mod.rs#L29) |

> **讲解提示：** 讲这条链时强调「状态先建好、首屏不被字体扫描卡住、未保存文件靠 .bak 起死回生」三个点即可。

### 5.2 敲一个字符到 LSP 增量同步与诊断回显（Typing → LSP Sync → Diagnostics）
| 步骤 | 发生什么（数据流/状态变化） | 源码位置（点行号直达） |
| --- | --- | --- |
| 1 | 视图层 `editor_doc` 构造代码编辑器控件并通过 `.on_edit` 绑定 `&mut docs[idx].edit`，每次文本改变触发 `.on_change` 调 `after_editor_change` | [`editor_doc`](../crates/liditor-app/src/views/editor.rs#L26) → [`after_editor_change`](../crates/liditor-app/src/editor_ops.rs#L28) |
| 2 | `after_editor_change` 调 `mark_edited`：置脏标记（与 `saved` 对比文本精确计算）、标记预览/折叠需刷新，编辑过的预览标签转正 | [`mark_edited`](../crates/liditor-app/src/editor_ops.rs#L17) |
| 3 | 下一帧 `poll` 调 `pump_lsp`：先 `ensure_lsp` 确保服务器在跑，再调 `sync_doc_lsp` / `sync_active_document` 把文档最新文本同步给服务器 | [`pump_lsp`](../crates/liditor-app/src/lsp_ops.rs#L199) → [`sync_doc_lsp`](../crates/liditor-app/src/lsp_ops.rs#L186) |
| 4 | `liditor-lsp` 的 `SyncTracker` 跟踪文档版本号与已同步状态：握手未完成前只排队；首次发 `didOpen`，之后按服务器能力发全文或增量 `didChange` | [`SyncTracker`](../crates/liditor-lsp/src/client.rs#L104)（协议类型见 [`LspClient`](../crates/liditor-lsp/src/client.rs#L225)） |
| 5 | 客户端 `writer` 后台线程把 JSON-RPC 消息编码成 `Content-Length: 字节数\r\n\r\n` + JSON 字节写入子进程 stdin；`reader` 后台线程按字节数 `read_exact` 读回响应放进收件箱并调 `wake()` 唤醒主线程 | [`LspClient`](../crates/liditor-lsp/src/client.rs#L225) |
| 6 | 回到主线程 `pump_clients` 收集所有响应与服务器主动请求，交给 `handle_lsp_response` 分发；`publishDiagnostics` 更新文档诊断表 | [`pump_clients`](../crates/liditor-app/src/lsp_ops.rs#L143) → [`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262) |
| 7 | 重绘时 `diagnostic_spans` 把诊断转成错误红/警告黄的波浪线底色区间叠在文本上，状态栏 `problems_counts` 显示计数，点击展开 Problems 面板 | [`diagnostic_spans`](../crates/liditor-editor/src/decorations.rs#L27)、[`problems_panel`](../crates/liditor-app/src/views/overlays/modals.rs#L768) |

> **讲解提示：** 可现场把光标移进函数里故意少打一个括号：行内波浪线、状态栏错误计数 +1、Problems 面板三条同步变化，再敲回括号全部消失。

### 5.3 补全 + 懒加载 resolve + 自动 import 安全落笔（答辩最出彩链路）
| 步骤 | 发生什么（数据流/状态变化） | 源码位置（点行号直达） |
| --- | --- | --- |
| 1 | 触发补全 `request_completion`：先同步文档最新内容给 LSP，再发 `textDocument/completion`，把 `(client_key, request_id)` 存进 `pending_completion_req` | [`request_completion`](../crates/liditor-app/src/lsp_ops.rs#L693) |
| 2 | 响应回来进 `handle_lsp_response`：先检查挂起请求是否匹配该 `client_key` 和 `id`，再检查 `origin_uri_matches_active`（发起文件仍是当前激活文件吗？）——不满足直接丢弃，通过则自增 `popup_gen` 建 `CompletionState` 弹窗并预请求第 0 项详情 | [`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262)、[`origin_uri_matches_active`](../crates/liditor-app/src/lsp_ops.rs#L572) |
| 3 | 按需发 `completionItem/resolve` 拉取完整详情和 `additionalTextEdits`（自动 import 常藏在这里），记入 `pending_completion_resolves` 为 `(popup_gen, idx, label)` | [`request_completion_resolve`](../crates/liditor-app/src/lsp_ops.rs#L1525) |
| 4 | resolve 响应回来时三重比对（当前弹窗 `popup_gen`、下标处元素 `label` 都与挂起记录一致）才更新该项并标记 `resolved = true`，杜绝上下键狂按时详情串位 | [`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262)（`PendingKind::CompletionResolve` 分支） |
| 5 | 用户按 Enter 调 `accept_completion`：校验弹窗属于当前文档；若该项支持 resolve 但还没 resolve 完，先把这次按键暂存进 `pending_accept_completion` 并发 resolve（而不是直接漏掉 import 插入） | [`accept_completion`](../crates/liditor-app/src/lsp_ops.rs#L1395) |
| 6 | `flush_pending_completion_accept`（由 resolve 回调和 `poll` 每帧调用）核对弹窗代际、URI、label 和**光标位置没移动**，在 resolve 完成或等待超 800ms 时执行落笔 | [`flush_pending_completion_accept`](../crates/liditor-app/src/lsp_ops.rs#L1423) |
| 7 | `apply_completion_entry` 处理 snippet 片段展开出光标停点（`strip_snippet` 去掉 `$1`/`${1:默认值}` 占位），调 `plan_completion_edit` 把主插入与 `additional_edits` 合并成不重叠的逆序替换列表 | [`apply_completion_entry`](../crates/liditor-app/src/lsp_ops.rs#L1453) → [`plan_completion_edit`](../crates/liditor-app/src/lsp_ops.rs#L2151)、[`strip_snippet`](../crates/liditor-app/src/lsp_ops.rs#L2238) |
| 8 | 放进 `d.edit.undo_group` 闭包执行所有替换并设定最终光标：用户按一次 Ctrl+Z 就能同时撤回补全代码与自动 import！若计划因重叠失败，自动降级为不带附加编辑重试保证主补全可用 | [`apply_completion_entry`](../crates/liditor-app/src/lsp_ops.rs#L1453)（`undo_group` 闭包处） |

> **讲解提示：** 现场演示时输一个需要 import 的符号（例如 Rust 里输 `HashMap` 接受补全），敲完后按 Ctrl+Z：补全的 `HashMap` 和顶部自动加的 `use std::collections::HashMap;` 一步全部消失。再讲三重防串台 + 800ms 超时兜底，老师一定会觉得考虑得细。

### 5.4 Ctrl+S 保存与 Format-on-Save 超时兜底（Saving & Atomic Write）
| 步骤 | 发生什么（数据流/状态变化） | 源码位置（点行号直达） |
| --- | --- | --- |
| 1 | 用户按 Ctrl+S 触发命令 `save`（经 `run_command` 分发）进入 `save` → `save_path`：新文件无路径先弹另存为输入框 | [`save`](../crates/liditor-app/src/app.rs#L1724) → [`save_path`](../crates/liditor-app/src/app.rs#L1772)（分发见 [`run_command`](../crates/liditor-app/src/commands.rs#L26)） |
| 2 | 若开启 `format_on_save` 且文件为脏：`try_lsp_format_for_save` 向 LSP 发格式化请求，把 `(client_key, id)` 和 `PendingFormat { uri, save_after: true, since }` 记入挂起表，本次保存**先挂起等格式化结果** | [`try_lsp_format_for_save`](../crates/liditor-app/src/app.rs#L1787) → [`format_document`](../crates/liditor-app/src/lsp_ops.rs#L779) |
| 3 | 正常路径：格式化响应 `handle_formatting_response` 按 `req.uri`（而非当前 `active`）找目标文档，用 `apply_text_edits_at` 在单次撤销里应用编辑，随后调 `save_doc_at` 写盘；若格式化报错或无结果也照常写盘 | [`handle_formatting_response`](../crates/liditor-app/src/lsp_ops.rs#L1035) → [`apply_text_edits_at`](../crates/liditor-app/src/lsp_ops.rs#L1012) |
| 4 | 异常兜底：`poll` 每帧调用 `handle_pending_format_timeouts`，挂起超过 3 秒则强制走 `save_doc_at(..., allow_external_format=true)`（尝试外部格式化器 `external_format_doc`，失败则存原稿），并用 `wake_after` 精确唤醒 | [`handle_pending_format_timeouts`](../crates/liditor-app/src/app.rs#L1812)（外部格式化兜底见 [`external_format_doc`](../crates/liditor-app/src/fallback.rs#L133)） |
| 5 | `save_doc_at` 核心落盘前处理：检查 `read_only`（`lossy` 文件拒写）→ Markdown 跳过 `trim_on_save` 保留行尾两空格硬换行 → `insert_final_newline` → `encoding::write_file` 按原编码/EOL/BOM 编码并原子写 | [`save_doc_at`](../crates/liditor-app/src/app.rs#L1855) → [`write_file`](../crates/liditor-core/src/encoding.rs#L260) → [`write_bytes_atomic`](../crates/liditor-core/src/encoding.rs#L211) |
| 6 | 写盘成功后状态收尾：更新 `saved`/`dirty=false`/`stamp`（防误判外部修改）、预览标签转正、删 Hot Exit `.bak` 备份、写本地历史快照、存会话、`notify_saved` 发 LSP `didSave`；若保存的是 `config.toml` 或主题文件则热重载生效 | [`save_doc_at`](../crates/liditor-app/src/app.rs#L1855)、[`notify_saved`](../crates/liditor-app/src/lsp_ops.rs#L123)、[`save_local_history`](../crates/liditor-app/src/session_ops.rs#L296) |

> **讲解提示：** 重点演示「编辑 config.toml 加注释后 Ctrl+S → 界面配置立刻变 + 注释还在」，然后指着 `save_doc_at` 末尾讲热重载钩子，非常直观。

### 5.5 跳转/前进后退导航与跨文件 WorkspaceEdit 安全应用（Navigation & WorkspaceEdit）
| 步骤 | 发生什么（数据流/状态变化） | 源码位置（点行号直达） |
| --- | --- | --- |
| 1 | 按 F12 调 `request_definition`：先同步文档，向就绪 LSP 发 `definition` 请求并在 `pending_definition_reqs` 记录 `(client_key, id) -> (origin_uri, is_peek)`；无 LSP 时走本地文本启发 `lightweight_definition` 兜底 | [`request_definition`](../crates/liditor-app/src/lsp_ops.rs#L604)、[`lightweight_definition`](../crates/liditor-app/src/fallback.rs#L75) |
| 2 | 响应回来核对 `(client_key, id)` 与来源 URI 后：单结果直接 `open_location`，多结果 `open_locations` 弹位置列表选择，Peek 请求则 `open_peek` 弹 24 行上下文内联预览 | [`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262) → [`open_location`](../crates/liditor-app/src/lsp_ops.rs#L1551) / [`open_locations`](../crates/liditor-app/src/lsp_ops.rs#L1572) / [`open_peek`](../crates/liditor-app/src/lsp_ops.rs#L1596) |
| 3 | `open_location` 维护浏览器式双栈历史：跳转前把当前位置压入 `nav_back`、清空 `nav_forward`；打开目标文件后先 `unfold_for_line` 展开遮挡目标行的折叠再设光标 | [`open_location`](../crates/liditor-app/src/lsp_ops.rs#L1551)、[`unfold_for_line`](../crates/liditor-app/src/editor_ops.rs#L358) |
| 4 | Alt+← / Alt+→ 分别调 `nav_back` / `nav_forward`：两个栈互相弹栈压栈恢复位置，前进后退都不会乱 | [`nav_back`](../crates/liditor-app/src/lsp_ops.rs#L1614) / [`nav_forward`](../crates/liditor-app/src/lsp_ops.rs#L1630) |
| 5 | F2 重命名或代码操作拿到 `WorkspaceEdit` 后走 `apply_workspace_edit` → `apply_workspace_edit_inner`：严格按 `documentChanges` 原始顺序处理 `Text` / `Create` / `Rename` / `Delete` | [`submit_rename`](../crates/liditor-app/src/lsp_ops.rs#L763) → [`apply_workspace_edit`](../crates/liditor-app/src/lsp_ops.rs#L1087) → [`apply_workspace_edit_inner`](../crates/liditor-app/src/lsp_ops.rs#L1110) |
| 6 | `Text` 改文件调 `apply_file_edits_checked`：已打开文件校验 `version` 后基于**内存最新文本**改缓冲区（保护未保存内容）；未打开文件读盘解码，`lossy` 拒写、正常按原编码原子写回 | [`apply_file_edits_checked`](../crates/liditor-app/src/lsp_ops.rs#L1320) |
| 7 | `Rename` 在 `fs::rename` **之前**预计算受影响打开缓冲区的路径/URI 映射 `moves`（含目录内子文件与 Windows 8.3 路径规避），成功后关旧 URI 更新路径重开 LSP；`Delete` 后把残留打开标签强制 `dirty=true` 让用户可 Ctrl+S 找回 | [`apply_workspace_edit_inner`](../crates/liditor-app/src/lsp_ops.rs#L1110)（`Rename` / `Delete` 分支） |

> **讲解提示：** 演示跨文件重命名时（比如改一个被多处调用的函数名），重命名完打开 Git Diff 面板，指着一堆同时变红的文件名说：一次 F2，磁盘上多个未打开文件和编辑器里开着的文件都一起安全改好了。

### 5.6 后台线程双范本：项目搜索替换与 Git 工作流（Background Workers）
| 步骤 | 发生什么（数据流/状态变化） | 源码位置（点行号直达） |
| --- | --- | --- |
| 1 | 搜索框每敲一个字符 `on_input_change` 触发 `start_project_search`：把旧任务的原子取消标志 `Arc<AtomicBool>` 置 true 协作取消旧线程，创建新 channel 与新后台线程遍历文件 | [`start_project_search`](../crates/liditor-app/src/search_ops.rs#L576)（视图入口 [`search_view`](../crates/liditor-app/src/views/overlays/search.rs#L20)） |
| 2 | 后台线程尊重 glob include/exclude、跳过 >2MB 和二进制/非 UTF-8 文件、定期发 `Progress` 进度、命中达上限或收到取消标志提前退出并发 `Done` | [`start_project_search`](../crates/liditor-app/src/search_ops.rs#L576)（`std::thread::spawn` 闭包内） |
| 3 | 主线程 `poll` 里调 `poll_search` 用 `try_recv()` 非阻塞收取进度和最终结果，更新列表，主线程全程不卡 | [`poll_search`](../crates/liditor-app/src/search_ops.rs#L655)（[`poll`](../crates/liditor-app/src/app.rs#L2436) 内调用） |
| 4 | 跨文件替换「预览」与「执行」共用同一数据源函数 `replace_source_text`，保证所见即所得；`build_replace_preview` 生成改前红/改后绿对照列表供确认 | [`replace_source_text`](../crates/liditor-app/src/search_ops.rs#L808) → [`build_replace_preview`](../crates/liditor-app/src/search_ops.rs#L821)（UI 见 [`replace_preview_view`](../crates/liditor-app/src/views/overlays/search.rs#L310)） |
| 5 | 确认后 `replace_in_project` 执行：已打开文件在内存里 `undo_group` 一次替换并保持 `dirty` 不自动写盘、同步 LSP；未打开文件 `lossy` 跳过 + 原编码原子写盘 | [`replace_in_project`](../crates/liditor-app/src/search_ops.rs#L704) |
| 6 | Git 侧：`poll_git` 每 2 秒（非仓库每 10 秒）向 `git_worker` 后台线程发请求，`--no-optional-locks` 读 porcelain v2 `-z` 状态，主线程收 `GitEvent` 先核对 `ev_root == self.root` 再更新 | [`poll_git`](../crates/liditor-app/src/git.rs#L1465) → [`worker`](../crates/liditor-app/src/git_worker.rs#L75) → [`read_status`](../crates/liditor-app/src/git.rs#L120) / [`parse_porcelain_v2`](../crates/liditor-app/src/git.rs#L135) → [`apply_git_event`](../crates/liditor-app/src/git.rs#L1503) |
| 7 | Diff 视图勾选某几行代码（`git_toggle_hunk_line`）后点暂存：`partial_hunk_patch` 用 LCS 动态规划生成只含所选改动的合法补丁，`apply_cached_patch` 经 stdin 执行 `git apply --cached` 只改暂存区 | [`git_toggle_hunk_line`](../crates/liditor-app/src/git.rs#L1827) → [`partial_hunk_patch`](../crates/liditor-app/src/git.rs#L471) → [`apply_cached_patch`](../crates/liditor-app/src/git.rs#L605)（勾选 UI 见 [`diff_view`](../crates/liditor-app/src/views/overlays/modals.rs#L485)） |

> **讲解提示：** 这两条链一起讲「我们如何把阻塞的外部进程/IO 移出 UI 主线程」：搜索用协作式原子取消标志，Git 用专用串行 worker 线程 + 事件携带 root 防跨工作区迟到污染。

## 6. 15 分钟现场演示剧本（照着点、照着讲）

### 演示前 5 分钟准备清单（必看！少走弯路）

1. **可以直接用命令行打开目标**：`liditor 项目目录`（作为工作区）、`liditor src/main.rs:42:8`（打开并跳到行列）、`liditor -`（读标准输入）或 `--version`；也可以先 `cd` 到演示项目目录再启动 `./liditor`（或设 `LIDITOR_ROOT=/path/to/demo`），然后用 **`Ctrl+O` 开文件、`Ctrl+Shift+O` 开文件夹、`Ctrl+P` 模糊搜文件**。
2. **提前准备好演示工作区**：在一个干净的 Git 仓库里预先制造「已暂存一部分 + 工作区再改几行」的文件（方便演示 Staged / Changes 分组和按行暂存）；准备两个以上打开的标签（方便演示分栏、前进后退、切换标签后的 LSP 防串台）；再放一份 `data.csv`、`pic.svg`/`shot.png`、一个二进制文件与 `.env`（演示表格预览、图片查看器、资源管理器全文件与二进制只读页）。
3. **LSP 提前热身**：如果演示 Python/Rust/C++ 的 F12 和补全，提前打开对应语言文件等 2~3 秒让 `pyright`/`rust-analyzer`/`clangd` 完成 `initialize` 握手（握手完成前请求按钮不会空发）。如果现场没装 LSP 也没关系，直接演示内置语法高亮、本地 `lightweight_definition` 兜底跳转、离线代码片段（`fn` + Tab）和 Vim/搜索/Git。
4. **字体与缩放**：演示大屏建议 `Ctrl+,` 在设置里把界面缩放调到 125%~150% 或代码字号调大，确保后排老师看得清；想知道某次操作耗时可以带 `--diag` 启动看性能日志。
5. **两个顺手测试**：`Ctrl+Shift+P` 命令面板里输入 `>` 后能看到**中英双语并列**的命令名（解释 i18n 表共用同一 key）；按 `Ctrl+Z` 前故意多做一步可撤回的块插入，现场展示撤销粒度。

### 15 分钟逐段流程表

| 时间段 | 屏幕上做什么操作 | 切去打开的代码位置（点击直达） | 口述要点（可以直接照着说） |
| --- | --- | --- | --- |
| 0:00–1:30 | 启动 Liditor（当前目录作为工作区），打开一个项目源文件；展示启动快、界面干净、左上角中英文可切 | [`main`](../crates/liditor-app/src/main.rs#L48)、[`init`](../crates/liditor-app/src/app.rs#L1281)、[`set_language`](../crates/liditor-app/src/app.rs#L1165)、[`tr`](../crates/liditor-ui/src/i18n.rs#L846) | 「Liditor 是介于记事本和 IDE 之间的原生 Rust 编辑器，基于 Rune 渲染，无 Electron/无遥测，单文件便携运行。整个程序只有一个 `App` 状态源，`view` 根据它画界面。」 |
| 1:30–4:00 | 在 `config.toml` 里手加一行中文注释，通过设置面板（Ctrl+,）改主题/字体大小，再按 Ctrl+S 保存 `config.toml`：注释没丢且配置热重载；演示 GBK/编码菜单或另存 | [`save_value`](../crates/liditor-core/src/config.rs#L1214)、[`set_top_level`](../crates/liditor-core/src/config.rs#L1169)、[`persist`](../crates/liditor-app/src/app.rs#L692)、[`save_doc_at`](../crates/liditor-app/src/app.rs#L1855)、[`write_bytes_atomic`](../crates/liditor-core/src/encoding.rs#L211) | 「配置不是暴力序列化覆盖，而是行级替换保住用户注释；写盘按原编码/EOL/BOM 编码并做原子写，乱码风险文件直接只读保护。」 |
| 4:00–7:00 | LSP 联动演示：输入触发补全（展示自动 import），F12 跳定义，Alt+← 跳回，F2 重命名跨文件符号，故意打错代码看 Problems 面板实时报错；若现场没装 LSP 就展示本地轻量跳转兜底并说明 | [`ensure_lsp`](../crates/liditor-app/src/lsp_ops.rs#L75)、[`request_completion`](../crates/liditor-app/src/lsp_ops.rs#L693)、[`handle_lsp_response`](../crates/liditor-app/src/lsp_ops.rs#L262)、[`accept_completion`](../crates/liditor-app/src/lsp_ops.rs#L1395)、[`plan_completion_edit`](../crates/liditor-app/src/lsp_ops.rs#L2151)、[`open_location`](../crates/liditor-app/src/lsp_ops.rs#L1551)、[`apply_workspace_edit_inner`](../crates/liditor-app/src/lsp_ops.rs#L1110)、[`lightweight_definition`](../crates/liditor-app/src/fallback.rs#L75) | 「最麻烦的不是把请求发出去，而是异步响应别串台：我们用 `(client_key, id)`、来源 URI 核对和弹窗代际号 `popup_gen` 三重隔离，再用 `undo_group` 把补全和自动 import 合成一步撤销。」 |
| 7:00–9:30 | Ctrl+Shift+F 全局搜索某函数名（看实时进度），输入替换词点「预览替换」看红绿对照再确认；Ctrl+P 快速打开，Ctrl+\ 分栏，Markdown 文件按 Ctrl+E 切分屏预览 | [`start_project_search`](../crates/liditor-app/src/search_ops.rs#L576)、[`poll_search`](../crates/liditor-app/src/search_ops.rs#L655)、[`build_replace_preview`](../crates/liditor-app/src/search_ops.rs#L821)、[`replace_in_project`](../crates/liditor-app/src/search_ops.rs#L704)、[`palette_command_hits`](../crates/liditor-app/src/search_ops.rs#L216)、[`open_split`](../crates/liditor-app/src/app.rs#L2327)、[`preview_pane`](../crates/liditor-app/src/views/editor.rs#L1050) | 「跨文件替换预览和执行共用同一数据源；打开的脏缓冲区在内存替换保 dirty 可一次撤销，磁盘文件保护编码原子写。分栏存的是文档下标引用而非复制文件。」 |
| 9:30–12:30 | 切到 Source Control 侧栏：展示改动文件、点 Diff 视图、**勾选某几行点部分暂存**、提交框写消息提交；切分支弹窗看彩色提交分支拓扑图 | [`source_control`](../crates/liditor-app/src/views/sidebar.rs#L731)、[`diff_view`](../crates/liditor-app/src/views/overlays/modals.rs#L485)、[`git_toggle_hunk_line`](../crates/liditor-app/src/git.rs#L1827)、[`partial_hunk_patch`](../crates/liditor-app/src/git.rs#L471)、[`apply_cached_patch`](../crates/liditor-app/src/git.rs#L605)、[`parse_log`](../crates/liditor-app/src/git.rs#L701)、[`poll_git`](../crates/liditor-app/src/git.rs#L1465) | 「所有 git 命令都在 `liditor-git` 后台线程跑，状态查询加 `--no-optional-locks` 绝不锁用户的 git。按行暂存用 LCS 动态规划重新拼合法补丁喂给 `git apply --cached`。」 |
| 12:30–14:00 | 开启 Vim（Ctrl+Alt+V）：`ci"` 改引号内容、`3dd` 删三行、Ctrl+V 选列块按 `I` 插 `//` 按 Esc 后按 `u` 一次撤回整块；点状态栏 Vim 模式徽标或主题切换看毛玻璃外观 | [`vim_cmd`](../crates/liditor-app/src/vim_ops.rs#L484)、[`vim_object_range`](../crates/liditor-app/src/vim_ops.rs#L1114)、[`vim_apply_op`](../crates/liditor-app/src/vim_ops.rs#L1236)、[`vim_block_insert_finish`](../crates/liditor-app/src/vim_ops.rs#L188)、[`glass_card`](../crates/liditor-app/src/views/mod.rs#L697) | 「Vim 用操作符 × 动作/文本对象正交拆解；块插入收进单个 `undo_group` 一次撤销。毛玻璃是背景模糊、半透明填充、渐变高光描边和多层阴影实时合成的。」 |
| 14:00–15:00 | 收尾总结架构并回答提问；若老师要求现场看结构，打开 `docs/CODE_WALKTHROUGH.md` 第 2 节的 crate 依赖图与本文件第 5 节调用链 | [`App`](../crates/liditor-app/src/app.rs#L293)、[`poll`](../crates/liditor-app/src/app.rs#L2436)、[`view`](../crates/liditor-app/src/views/mod.rs#L29) | 「一句话总结架构：底层纯逻辑拆在 `liditor-core` 方便单测，协议在 `liditor-lsp`，文本操作在 `liditor-editor`，UI 配色和文案在 `liditor-ui`，所有组装和异步编排收敛在 `liditor-app` 的 `App` 与 `poll`。」 |
## 7. 老师高频追问 Q&A（26 题，附一句话回答与代码链接）

回答技巧：**先用一句话给结论，再用一个类比或关键函数名佐证，需要时再点开代码行指给老师看**。下面每题都配好了直达代码链接。

### Q1. 为什么不用 Electron 或 WebView，而选 Rust + Rune？

Electron/WebView 启动慢、内存大（动辄几百 MB）、依赖浏览器运行时；Liditor 用 Rust + 原生渲染框架 Rune 做原生窗口渲染：在 2 逻辑核、软件 Vulkan 的 Linux 虚拟机上实测 `App::init` 状态初始化在 `main()` 后中位约 60 ms 完成（进程启动到 `startup root=` 落盘墙钟约 86 ms，口径与复现脚本见 README 性能表），单个免安装二进制、零遥测，代码逻辑与 UI 状态清晰分离。代价是没有现成的 HTML 布局，界面要用 Rune 的组件树（见 views/）搭。

### Q2. Rust 所有权/借用检查这么严，编辑器全局状态怎么管？

核心状态集中在 `App` 一个结构体里，由 UI 主线程独占 `&mut App` 串行修改：视图函数 `view(&App)` 只拿只读引用画界面，事件闭包才拿 `&mut App` 改数据，天然不需要到处加锁；少数缓存用 `RefCell`/`Cell` 做内部可变性。真正跨线程的后台任务（LSP、Git、字体扫描）一律通过 mpsc channel 传消息和 `Arc<AtomicBool>` 传取消标志，不在线程间共享 `&mut App`。

### Q3. 内部光标偏移和 LSP 的 Position 有什么区别？emoji 怎么算？

内存里光标用 UTF-8 字节偏移（方便直接切 `&str[a..b]` 切片），而 LSP 协议的列是 0 起 UTF-16 码元数（UTF-16 code units）。比如 `😀` 占 4 个 UTF-8 字节、2 个 UTF-16 码元（代理对）。所以协议收发边界统一过 text.rs 的换算函数互转，且改完光标后用 `clamp_char_boundary` 保证落在合法 UTF-8 字符起始字节上，杜绝切片 panic。

### Q4. JSON-RPC 怎么解决 TCP 粘包/拆包？Content-Length 为什么按字节算？

Stream 是字节流，一次 `read` 可能读到半条或多条 JSON。协议规定每个消息以 `Content-Length: N\r\n\r\n` 开头：客户端先逐字节读头部解析出 N（字节数），再 `read_exact` 循环精确读满 N 字节才解析 JSON。N 必须写 UTF-8 字节长度 `body.len()` 而不是字符数，否则遇到中文会错位、整条流废掉。

### Q5. 用户切换了标签页，旧服务器晚到的补全/悬停结果怎么防止弹到新文件上？

响应处理做了三重隔离：① 挂起请求键是 `(client_key, request_id)`，因为 rust-analyzer 和 pyright 各自从 1 递增请求号会撞号；② 发起请求时记录来源 URI `origin_uri`，响应回来时检查 `origin_uri_matches_active` 仍是当前激活文件；③ 补全弹窗有自增代际号 `popup_gen`，resolve 详情回来时还要同时核对 `popup_gen`、下标和 `label` 三者一致才回填。

### Q6. LSP 返回多个文本编辑时，为什么不能从前往后按顺序替换字符串？

文本编辑（如插入 import 和改函数体）的位置都是基于「修改前原文」的绝对坐标。如果先把前面的短文本换成一长串，后面所有编辑的位置就整体偏移失效了。所以标准做法是先把所有 Range 转成字节区间并检查重叠/版本号，再**按起点降序（从后往前）替换**——后面的改动不改变前面区间的偏移。另外，内存缓冲约定只存 LF（`\n`），但 Windows 上的语言服务器常在 `newText` 里返回 `\r\n`，因此 [`apply_text_edits`](../crates/liditor-lsp/src/protocol.rs#L930) 在替换前统一把编辑文本里的 `\r\n` 和孤立 `\r` 归一为 `\n`，避免后续按 CRLF 保存时翻倍成 `\r\r\n`。

### Q7. 补全时的「自动 import」是怎么实现的？按 Enter 为什么要等 resolve？

很多语言服务器（如 rust-analyzer）把「自动补 `use` 语句」放在 `completionItem/resolve` 接口返回的 `additionalTextEdits` 里，初次补全列表里只有名字。所以 `accept_completion` 遇到没 resolve 过的项会先暂存到 `pending_accept_completion` 并发 resolve；`flush_pending_completion_accept` 在 resolve 完成**或 800ms 超时**时（并确认光标没动过）调 `apply_completion_entry`，用 `plan_completion_edit` 把主插入与附加 import 合并进同一个 `undo_group`——按一次 Ctrl+Z 能一起撤回代码和 import。

### Q8. 用户打开 GBK 编码或带特殊字节的文件，你们怎么保证不毁文件？

防线有两层：打开时 `encoding::decode` 若不能无损解码会返回 `lossy = true`，文档直接设 `read_only = true` 禁止写入，逼用户显式「按指定编码重新打开」；跨文件替换或 LSP WorkspaceEdit 碰到未打开的磁盘文件时，若 `decode` 出来 `dec.lossy` 为真**直接跳过不写盘**。正常文件保存/替换都按原 `encoding`/`eol`/`bom` 编码回去并原子写盘。

### Q9. 什么叫原子写盘（Atomic Write）？为什么不能直接 File::create(path) 覆盖写？

直接 `File::create` 会先截断原文件，如果写到一半程序崩溃或断电，用户得到的是一个半截损坏文件。`write_bytes_atomic` 的做法是：在**同目录**先创建一个带 `create_new` 排他标志的临时文件 → 写入字节并 `sync_all()` 强制刷入物理磁盘 → 继承原文件权限 → 用 `fs::rename` 原子替换目标文件（同文件系统内 rename 是文件系统原子操作），替换失败时清理临时文件。

### Q10. 为什么保存设置后 config.toml 里用户手写的注释不会丢？

没用「解析成结构体再整体 `to_string` 序列化」那种粗暴做法（那会把所有注释、空行、键顺序全抹掉）。`liditor_core::config::save_value` 走**文本行级编辑**：找到顶层键（或指定表里的键）那一行原位替换，找不到就插入——新顶层键必须插在**第一个 `[table]` 段头之前**，否则会落进上面那张表里！这样其他行和所有注释分毫不动。

### Q11. 开启 format_on_save 后，如果格式化服务器卡死，文件还能存上吗？

能，有双保险：① `handle_formatting_response` 处理响应时按发起时的 `req.uri` 找文档（切了标签也不会改错文件），即使格式化报错也照常调用 `save_doc_at` 保存用户原稿；② `poll` 每帧检查 `handle_pending_format_timeouts`，等满 **3 秒**没收到响应就把挂起请求移除，回退外部格式化器或原稿直接写盘。等待期间靠 `wake_after` 定时唤醒，不占 CPU 忙等。

### Q12. Git 操作为什么不会卡 UI，也不会锁住用户在终端里的 git add？

两件事：① 所有跑外部 `git` 命令的活儿都放在专用后台线程 `liditor-git`（`git_worker.rs`）串行执行，主线程只通过 mpsc channel 发请求、在 `poll_git` 里 `try_recv()` 非阻塞收结果；② 只读状态查询 `git status` 带 `--no-optional-locks` 参数，不会在后台刷新时抢 `.git/index.lock` 阻塞用户手动 git 操作。切工作区后迟到的旧结果用 `ev_root != self.root` 直接丢弃。

### Q13. 「只暂存某几行代码」底层是怎么做到的？

Git 本身有 `git apply --cached` 能把补丁只写进暂存区（index）而不动工作区。难点是勾选了部分改动后，原 hunk 补丁内容已经不匹配了。`partial_hunk_patch` 会把 hunk 的上下文行、未勾选的删除行、勾选的新增行还原成目标序列，对「原序列 → 目标序列」跑 **LCS（最长公共子序列）动态规划**重新生成标准加减行脚本并算准 `@@` 行数头，再喂给 `git apply --cached` 通过 stdin 应用。

### Q14. 全新 git init、还没任何 commit 的仓库，行号旁的改动条怎么显示？

正常 `git diff HEAD` 在 unborn HEAD（分支还没有第一个提交）下会直接报错退出码 128，改动条就没了。`diff_line_marks` 先用 `git rev-parse --verify --quiet HEAD` 检测 HEAD 是否存在；不存在时调用 `git mktree` 算一个空树对象哈希（让 git 自己按当前仓库哈希算法算，天然兼容 SHA-1 和 SHA-256），拿空树哈希做对比基准去 diff，所有文件就都显示为新增行。

### Q15. LSP 跨文件重命名（Rename）在 Windows 上踩过什么坑？

典型坑是顺序问题：如果先执行 `fs::rename` 移动磁盘文件，之后再拿旧路径算 URI 时 canonicalize 找不到旧文件了；而且在 Windows 上移动后解析路径有时返回 `RUNNER~1` 这类 8.3 短文件名，导致和编辑器里已有 URI 字符串匹配不上。修复方法是：**在 `fs::rename` 之前**先按路径前缀收集好所有受影响打开缓冲区的 `(旧URI, 新路径)` 映射 `moves`（目录重命名时子文件也一起映射），rename 成功后再统一关旧 URI、更新 path 重开 LSP。

### Q16. 删除一个指向外部文件夹的符号链接（symlink），会把外部真文件夹一起删掉吗？

不会。`delete_fs_entry` 用 `std::fs::symlink_metadata`（不跟随链接本身）检查：只有 `is_dir() && !is_symlink()` 才是真目录才用 `remove_dir_all`，否则（包括指向目录的软链接）一律用 `remove_file` 只删链接本身。另外删除目录时，编辑器里**有未保存修改（dirty）的已打开标签会保留不关闭**，保证用户内存里的内容不丢。

### Q17. UI 框架的数据流是什么？点了按钮怎么触发界面变化？

声明式「单一状态源 + 纯函数式视图」模式：`App` 是唯一事实来源，`views::view(&App)` 根据当前状态拼出一棵 `El` 元素树。按钮 `.on_press` 闭包里只改 `App` 字段或塞一个 `pending_command` 命令 ID，Rune 下一帧重新执行 `view` 画出新样子。`poll` 是事件驱动的心跳：由按键/鼠标、后台线程 `wake()` 或 `wake_after` 定时器唤醒，不空转刷 CPU。

### Q18. 毛玻璃（Frosted Glass）效果是怎么画出来的？低配电脑会不会卡？

在 `glass_card` 里四层叠加出来的：背景高斯模糊 `.backdrop_blur()`、半透明填充色、上下明暗渐变边框模拟玻璃边缘反光，再加内外双层阴影和连续圆角 `continuous_corners`。至于性能：启动/视图同步时会检查渲染器类型，若检测到是 CPU 软件渲染（如 lavapipe/llvmpipe）会自动降级关掉毛玻璃，除非用 `LIDITOR_GLASS=on` 强制开启。

### Q19. Vim 的 dw、ci"、3dd 和 Ctrl+V 块插入是怎么组织的？

把命令拆成「计数 count × 操作符 operator（d/c/y）× 后缀（动作 Motion 或文本对象 Text Object）」三个正交维度：`vim_cmd` 状态机负责把按键累积进 `vim_count`/`vim_op`/`vim_obj_prefix`，然后调 `vim_motion_range` 或 `vim_object_range` 算出目标字节区间，交给 `vim_apply_op` 执行。Visual Block 按 `I` 插入时先记 `BlockInsert` 让用户在第一行打字，按 Esc 时 `vim_block_insert_finish` 在**一个 `undo_group`** 里把文本铺到所有行，按一次 `u` 就整块撤回。

### Q20. 你们怎么证明改动没有破坏功能？测试体系是什么样的？

三层质量门：① Rust 单元测试（5 个 crate 共 **约 200** 个 `#[test]`，覆盖编码/BOM/EOL、TOML 注释保留、字节↔UTF-16 换算、LSP URI/编辑顺序、Vim 区间、LCS 补丁，以及大文件双管道防死锁、子进程超时强杀、格式化 CRLF/光标保护、UTF-8 字符边界夹紧等回归用例）；② `tests/smoke.py` 无头 UI 冒烟测试（模拟按键/点击验证真实窗口状态）；③ CI 跑 Linux + Windows 双平台（`build.yml`），Linux 上还专门跑一条真实 pyright 服务器的 F12 跳定义 live 测试。CI 在推送到 `main`、发起 PR 或手动触发时，会在 Linux 与 Windows 双平台执行上述单元测试与冒烟门禁。


### Q21. 外部格式化器处理大文件时为什么会「管道死锁」冻住界面？你是怎么解决的？

操作系统管道（pipe）是固定容量的环形缓冲区（Linux 通常 64KB）。如果父进程按「先 `stdin.write_all` 写完全部输入，再 `wait_with_output` 读 stdout」的顺序同步执行：一旦源码超过 64KB，且格式化器在读完所有 stdin 之前就写出超过 64KB 的结果，子进程会因为 **stdout 管道塞满**而阻塞、不再读取 stdin；父进程则因为 **stdin 管道塞满**而卡在 `write_all`、永远不去读 stdout——两边互相等待，UI 主线程永久冻死！

Liditor 在 [`run_command_with_timeout`](../crates/liditor-core/src/process.rs#L72) 里用**三条独立线程分别写 stdin、读 stdout、读 stderr**（stderr 也必须并发排空，否则错误输出超过 64KB 同样会卡死子进程），主线程只做 `try_wait` 轮询和超时计时：超过预算就 `kill` + `wait` 强杀收尸防僵尸进程，且超时时**只 `drop` 不 `join`** 读取线程（防止格式化器派生的孙进程继承管道句柄不退出导致 `join` 又卡死主线程）。外部格式化调用入口见 [`external_format_doc`](../crates/liditor-app/src/fallback.rs#L133)。

### Q22. 格式化之后光标为什么不会飞到文件末尾？Windows 下为什么保存后不会出现双回车 `\r\r\n`？

早期朴素做法是「全选 `0..len` + `insert` 替换全文」：光标会落在插入文本末尾（整个文件底部）；而 Windows 格式化器/LSP 返回的 `\r\n` 若原样进入内存缓冲，保存按 `Eol::Crlf` 把每个 `\n` 替换成 `\r\n` 时，原来的 `\r\n` 就会翻倍成 `\r\r\n`。

现在的做法是：① 入口处统一把 `\r\n` 和孤立 `\r` 归一为 `\n`（LSP 侧在 [`apply_text_edits`](../crates/liditor-lsp/src/protocol.rs#L930)，外部格式化在 [`apply_external_format_result`](../crates/liditor-app/src/fallback.rs#L186)（由 `run_external_format_cmd` 在收到子进程结果后调用），同时用 `String::from_utf8` 严格校验拒绝非 UTF-8 字节流、保留空输出护栏防把代码清成空白）；② 用 [`text_diff`](../crates/liditor-core/src/text.rs#L231)（公共前后缀剥离）只替换**最小差异区间**，一次撤销完整还原；③ 用 [`map_caret_after_replace`](../crates/liditor-core/src/text.rs#L268) 按「编辑前不动、编辑后按长度差平移、区间内部落到插入末尾」映射光标并 `clamp_char_boundary` 对齐 UTF-8 边界。LSP 格式化应用入口见 [`apply_text_edits_at`](../crates/liditor-app/src/lsp_ops.rs#L1012)。

### Q23. `liditor path:line:col`、`liditor -` 和 `--version` 是怎么实现的？工作区根目录怎么推断？

`main.rs` 在启动最早直接处理 `--version`/`-V` 与正式构建的 `--help`/`-h`（避免拉起窗口）；其余位置参数从 `rune::extra_args()` 读取——Rune 的工具参数（`--script`/`--tree` 等）先被剥离，单测构建下 `app_args()` 恒为空，避免 `cargo test` 的过滤词被当成文件名。`cli.rs` 的 [`parse_open_args`](../crates/liditor-app/src/cli.rs#L31) 跳过 `--` 选项；[`split_line_col`](../crates/liditor-app/src/cli.rs#L48) 从右侧最多剥掉两段数字（保留 Windows 盘符 `C:\...`）；[`resolve_root`](../crates/liditor-app/src/cli.rs#L67) 在未设 `LIDITOR_ROOT` 时按目标推断工作区（目录→该目录、cwd 外文件→父目录、cwd 内→cwd）；[`open_cli_targets`](../crates/liditor-app/src/cli.rs#L90) 依次打开文件或把 `-` 的标准输入读入未命名缓冲区，再通过 `goto_line_col` 跳行并设置 `cli_scroll`，让 `poll` 用 `scroll_to_y` 把目标行滚到视口顶部。

### Q24. 粘性滚动与滚动时刷新是怎么做到不滞后、不错位的？小地图悬停预览怎么着色？

吸顶作用域头由 [`sticky_scope_lines`](../crates/liditor-app/src/editor_ops.rs#L476) 计算：滚动偏移先经 [`top_display_line`](../crates/liditor-app/src/editor_ops.rs#L521) 扣掉 CodeEditor 顶部 8pt 内边距再按行高取整（避免真实标题还露在顶端就被提前吸顶重复），再经 `model_line_at_display` 跨过折叠区映射模型行，沿折叠作用域链取最多 3 层标题。`on_vertical_scroll` 回调更新共享偏移并唤醒一帧，滚动动画停止后 `poll` 按最终偏移重算 `sticky_headers`。渲染层 [`sticky_scroll`](../crates/liditor-app/src/views/editor.rs#L241) 用与编辑区相同的等宽字体、按 gutter+代码列对齐，并复用 `minimap::preview_lines` 给标题做语法着色。小地图悬停卡片 [`minimap_preview`](../crates/liditor-app/src/views/editor.rs#L798) 复用 [`preview_lines`](../crates/liditor-editor/src/minimap.rs#L119) 取上下文窗口、保留跨行注释/字符串高亮，目标行加强调条、底色与强调色行号。

### Q25. CSV/TSV 表格预览怎么解析？为什么不会把大文件拖垮？

`liditor-core::delimited` 的 [`parse_table`](../crates/liditor-core/src/delimited.rs#L25) 用状态机解析：双引号字段可含分隔符、换行与 `""` 转义，兼容 `\n`/`\r\n`/`\r`，达到行/列预算立即停止并置 `truncated_*` 标志；`views/table.rs` 的 [`table_preview`](../crates/liditor-app/src/views/table.rs#L19) 最多渲染 200 行 × 24 列网格（首行表头高亮、行号列、隔行底色、格线、双向滚动），截断时顶部给出提示；`Ctrl+E` 或标签栏按钮在源代码与表格间切换（`toggle_preview` 按 Markdown / CSV / TSV 分发）。

### Q26. 图片/SVG 预览与二进制文件、资源管理器全文件显示是怎么配合的？

资源管理器 [`collect_entries`](../crates/liditor-app/src/views/sidebar.rs#L455) 不再按扩展名白名单过滤，除 `.git` 外列出全部文件/目录；[`file_kind`](../crates/liditor-app/src/files.rs#L275) 只按名称/扩展名区分 Text/Image/Other，分别显示语言徽标、图片图标、淡色通用图标。打开图片（[`is_image_file`](../crates/liditor-app/src/files.rs#L258)）进入 [`image_preview`](../crates/liditor-app/src/views/image.rs#L14)：`ImageCache::file_scaled` 后台解码（SVG 矢量光栅化），工具条显示原始尺寸与格式，支持缩放/适应/1:1 与双向滚动；解码句柄由 `App.image_handles` 强持有，避免视图重建时句柄释放导致任务取消。其它文件先用 [`file_looks_binary`](../crates/liditor-app/src/files.rs#L305) 嗅探前 8 KiB（NUL 或控制字符比例），二进制进入只读 [`binary_preview`](../crates/liditor-app/src/views/binary.rs#L11) 信息页，未知扩展名的文本仍正常在编辑器打开。

## 8. 测试与质量保障速览

讲代码最后可以提一句工程质量（证明这不是只能跑一次的玩具项目）：

| 质量维度 | 本仓库做法与规模 | 验证命令 / 位置 |
| --- | --- | --- |
| Rust 单元测试 | workspace 5 个 crate 共 **218 个 `#[test]`**（可用 `cargo test --workspace` 完整复现）：覆盖编码/EOL/BOM 往返、TOML 注释保留、UTF-8/UTF-16 换算、LSP URI 与编辑顺序、Vim 块插入撤销、LCS 部分暂存补丁，以及外部进程通信/超时、格式化 EOL 与光标、UTF-8 边界安全 | `cargo test --workspace` |
| 纯函数单元测试可测性 | 把易错的字符串/编码/偏移/补丁计算抽成不依赖 `App` 的纯函数放在 `liditor-core` 和 `git.rs`/`lsp_ops.rs` 自由函数里，秒级无窗口跑测试 | [`decode`](../crates/liditor-core/src/encoding.rs#L117)、[`partial_hunk_patch`](../crates/liditor-app/src/git.rs#L471)、[`plan_completion_edit`](../crates/liditor-app/src/lsp_ops.rs#L2151) |
| 无头 UI 冒烟测试 | `tests/smoke.py` 启动真实二进制窗口，在无显示环境下模拟按键/鼠标/菜单点击验证行为（含真实 LSP 集成冒烟与假 LSP 脚本 `fake_lsp.py`） | `python3 tests/smoke.py target/debug/liditor --fast`（脚本在仓库 `tests/` 目录） |
| 跨平台 CI | GitHub Actions `build.yml` 在 Linux（含真实 `pyright` F12 跳定义 live 测试）和 Windows（`cargo test --workspace`）双平台跑测试 | `.github/workflows/build.yml`（仓库内直接查看） |
| 安全代码约束 | `liditor-lsp`、`liditor-editor`、`liditor-ui` 三个库 crate 均声明 `#![forbid(unsafe_code)]`；主 crate 文件写盘与编码转换也全部走安全 Rust 标准库/成熟依赖 | [`liditor-editor/src/lib.rs`](../crates/liditor-editor/src/lib.rs#L1)、[`liditor-ui/src/lib.rs`](../crates/liditor-ui/src/lib.rs#L1) |
| 演示防翻车与边界安全 | 本版对核心流程追加演示防翻车加固：外部格式化与 LSP 编辑 LF 不变量、防管道死锁/超时、字符边界夹紧（[`recompute_find`](../crates/liditor-app/src/search_ops.rs#L400)、[`open_hit`](../crates/liditor-app/src/search_ops.rs#L889)、[`move_line`](../crates/liditor-editor/src/ops.rs#L34)）、跳行末行对齐与跨文件替换安全化，全部配回归测试 | [`process.rs`](../crates/liditor-core/src/process.rs)、[`fallback.rs`](../crates/liditor-app/src/fallback.rs)、[`search_ops.rs`](../crates/liditor-app/src/search_ops.rs) |
| 跨平台子进程测试桩（零 unsafe） | 测试桩直接以子进程方式启动**测试二进制自身**，靠命令行过滤参数 + 环境变量开关进入 mock 模式（不依赖 Unix `sh` 或 Windows `cmd`，也不调用 `set_var` 改全局环境，兼容 Rust 2024 与 `#![forbid(unsafe_code)]`）。进阶细节：libtest 会往子进程 OS stdout 打印 `running 1 test` 横幅，因此对 stdout 要求逐字节精确的格式化测试用**唯一哨兵剥离横幅**或直接向回填层构造 `CapturedOutput`，测真实管道的死锁/超时用例则直接跑全链路 `run_command_with_timeout` | [`process_child_helper`](../crates/liditor-core/src/process.rs#L137)、[`mock_formatter_helper`](../crates/liditor-app/src/fallback.rs#L268)、[`apply_external_format_result`](../crates/liditor-app/src/fallback.rs#L186) |

---

> 手册到此结束。祝你演示顺利、答辩拿下喵！如果讲代码时想快速找某个函数，回到第 5 节「六条端到端调用链」点对应链接即可直达带中文注释的源码行。
