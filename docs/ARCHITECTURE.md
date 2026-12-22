# Liditor 架构与平台复盘

> 语言 / Language：[简体中文](./ARCHITECTURE.md)（当前） | [English](./ARCHITECTURE.en.md)

> 面向后续维护者：模块边界、运行时模型、跨平台踩坑记录与扩展指引。与 `README.md` 的功能说明互补，
> 重点回答“代码为什么这样分层”和“改一个功能应该落在哪里”。

## 1. Crate 分层

```text
liditor-core ── 纯逻辑，无 Rune / 无窗口系统依赖
liditor-lsp  ── LSP 协议与进程客户端，无 Rune 依赖（依赖 liditor-core）
liditor-ui   ── 主题 token、i18n 文案、命令表、可复用控件（依赖 core + Rune）
liditor-editor ── CodeEditor/TextEdit 之上的编辑操作、折叠显示与 Span 装饰
liditor-app  ── 二进制 `liditor`：状态、服务编排、视图、按键分发（依赖以上全部）
```

依赖方向严格单向：`core`/`lsp` 的单元测试不启动图形环境，`cargo test --workspace` 在 Linux 与
Windows 上都只需秒级；所有与渲染相关的验证走无头冒烟（`tests/smoke.py`）。

### 各 crate 职责

| Crate | 关键模块 | 说明 |
| --- | --- | --- |
| `liditor-core` | `text` `encoding` `search` `fold` `glob` `config` `session` `comment` `process` | 文本/UTF-16/编码、查找与折叠算法、配置读写（保留注释的 TOML 编辑）、会话与备份、跨平台 `hidden_command` |
| `liditor-lsp` | `lang` `protocol` `client` | 14 语言默认服务器表与 `resolve()` 可执行文件探测、URI 归一化、JSON-RPC 帧与异步客户端（`pump` 由 UI poll 驱动） |
| `liditor-editor` | `ops` `folding` `decorations` | 行操作、缩进/注释、多光标辅助、折叠模型、装饰 span 计算 |
| `liditor-ui` | `theme` `i18n` `commands` `widgets` | `StyleChoice`/`Surface` 设计 token、`density_scale` 密度、主题/强调色配色、中英文案表、命令定义、chip/toggle 等控件 |
| `liditor-app` | `app` `commands` `editor_ops` `files` `search_ops` `lsp_ops` `git` `git_worker` `session_ops` `vim_ops` `keys` `menu` `fallback` `diag` `views/*` | 应用状态机、事件循环、后台任务、全部界面 |

## 2. 应用运行时

`liditor-app` 是单线程事件循环（Rune 驱动）：

1. **启动**（`app.rs::init`）：解析 CLI 参数、加载 `config.toml`/会话/最近列表、扫描工作区（有上限）、
   恢复 Hot Exit 备份，构造 `App` 状态；`main.rs` 创建带自绘 `Titlebar` 的 Rune 窗口。
2. **每帧轮询**（`App::poll`，由 Rune 每帧调用）：处理文件监听事件 → 磁盘变更检查 → 提交界面帧 →
   Markdown 预览同步 → LSP `pump` → Git 事件回收 → 其余维护；`diag` 会对超过 16ms 的阶段记录耗时。
3. **视图**（`views::view`）：纯函数式地从 `&App` 生成 `El` 树；`cx.zoom(zoom * density)` 统一处理缩放，
   布局使用逻辑坐标（600pt 作为密度 1.0 基准）。

### 后台任务模型

- **Git**：全部 `git` 命令经 `git_worker` 单线程 worker 执行（请求/事件两个 `mpsc` 通道）。UI 线程只
  `queue_git(...)` 与在 poll 中 `poll_git_events()`，并使用 inflight 标志去重；非仓库 10s 退避。
- **LSP**：每个服务器一个客户端进程，读写线程 + 通道；UI poll 中非阻塞 `pump` 消化通知与响应。
- **项目搜索**：后台线程扫描、可取消，结果通过通道回传。
- **外部格式化回退**：按需启动短命子进程（`fallback.rs`），带工具探测与失败提示。

### 视图模块地图（`crates/liditor-app/src/views/`）

| 文件 | 内容 |
| --- | --- |
| `mod.rs` | 根布局：顶栏/侧栏（含 5pt 拖宽手柄）/编辑区列（标签栏 + 编辑列 + 小地图）/状态栏/模态层（设置弹窗 + 遮罩）；`modal_card`；逻辑视口（`view_scale` 还原真实窗口点尺寸）与密度缩放；编辑区 `Ctrl+滚轮` 缩放；字段右键菜单浮层 |
| `shell.rs` | 顶栏（侧栏切换图标 + 品牌 + 菜单 + 设置齿轮）、无弹簧延迟的菜单按钮/菜单项、菜单浮层与遮罩、编辑区列内的标签栏（斜体预览标签、脏点、关闭、向右/向下拆分、新建）、VS Code 风格状态栏（问题计数/分支/行列/缩进/编码/EOL/BOM/只读/语言/Vim/多光标） |
| `sidebar.rs` | 可调宽侧栏（玻璃/纯色表面）：资源管理器/大纲/Git 三页签；资源管理器头部 6 个 SVG 图标按钮、默认隐藏的过滤框、空工作区动作；平铺 22pt 行高的文件树（`TreeEntry`、chevron/文件夹/彩色文件类型 SVG 图标、单击预览/双击固定）、SCM 行与提交历史 |
| `editor.rs` | 编辑区容器（`on_vertical_scroll` 回传滚动偏移驱动小地图）、面包屑、Markdown 预览面板与分割条、欢迎页、LSP 浮层、大文档装饰降载守卫、分栏头 `pane_header` 与分隔条 `split_divider`（右/下双轴）、代码小地图 `minimap` |
| `overlays/mod.rs` | 浮层模块声明与 `pub(crate)` 重导出（调用方仍写 `overlays::xxx`） |
| `overlays/find.rs` | 编辑器内查找/替换条 |
| `overlays/palette.rs` | 命令面板 / 快速打开 / 行跳转 / 符号搜索 / 帮助模式 |
| `overlays/search.rs` | 项目搜索与跨文件替换面板 |
| `overlays/modals.rs` | 居中模态与列表：转到行、Ex 命令、另存为、文件系统提示、编码选择、LSP 位置/Peek/代码操作、diff、历史、问题面板、帮助、Git 放弃/提交确认、键位编辑器 |
| `overlays/settings.rs` | 两栏居中设置模态（`settings_panel(s,t,view_w,view_h)`）：左栏品牌+搜索+分类导航，右栏按分类渲染 VS Code/Winc 风格行式偏好（`row_toggle` 胶囊开关、`row_with`、`block`、`segmented`、`choice`、带细分隔线的 `section`）；动态分区/行使用稳定 `.key(...)`；外观/主题/玻璃与背景/字体/编辑器/Markdown/Git 与 LSP/键位分页（玻璃区含滑块 `glass_slider_row`、背景预设卡、`set-background-image` 输入与恢复默认），其中 Git 页可看仓库状态/刷新/切换 blame 与 marks/填写 `git_program`，LSP 页可开关内置语言服务器、增删改自定义 `[lsp]` 条目并打开 config.toml |

浮层拆分的依据是“功能内聚 + 调用关系”：`modals.rs` 内的 `centered_panel` 只服务同一文件的提示框，
`palette.rs` 的 `palette_row`/`no_match_row` 只服务命令面板；跨模块仅通过 `mod.rs` 暴露的入口函数交互。

## 3. 主题、风格与可调体感

- `StyleChoice::{Modern,Classic}` 决定 `theme::surface(style)` 的圆角/模糊/阴影 token；视图读取
  `s.surface_style()` / `s.glass_on()` / `s.palette_colors()` 而不直接判断主题枚举。
- 磨砂默认开启（0.4.3 起全平台默认 `glass_effects = true`），并受每帧渲染后端门控；每帧在 `view()` 开头用 `Cx::renderer_kind()` 同步
  `App.renderer_cpu`，CPU 渲染（未接管 GPU 的 CPU-first 阶段或软件适配器）时 `glass_on()` 返回
  false，避免带淡入层的 `backdrop_blur` 触发 `NeedsGpu::BackdropBlur` 把窗口交给 lavapipe/WARP；
  硬件 GPU 接管后自动恢复。`LIDITOR_GLASS=on/off` 可强制覆盖（`on` 时即使 CPU 渲染也绘制磨砂，供截图/检查）。
- 可调体感均写入 `config.toml`：`theme` `accent` `file_icons` `font_smoothing` `ui_density`
  `style` `glass_effects` `window_backdrop` `glass_blur` `glass_tint` `glass_highlight` `glass_ambient` `background` `background_image` `background_dim` `sidebar_opacity` `font` `font_primary` `font_fallback` `zoom` `git_blame` `git_gutter_marks` `git_program` `lsp_enabled` 以及 `[lsp]` 表（`liditor_core::config::set_lsp_entry` 负责 upsert/remove 并保留其它表与注释）。
  - 玻璃渲染集中在 `views/mod.rs`：`glass_card`（模糊+着色+渐变描边+内/外阴影+强调色光晕+`glass_sheen` 液态高光层，含径向高光、斜向光带、conic 光波焦散与底部强调色焦散）用于菜单、路径弹层、设置/查找/模态卡片；侧栏用 `App::sidebar_alpha`（`sidebar_opacity`）保持高对比、低磨砂；瞬时提示为底部居中玻璃 toast（`note_toast`，`poll` 检测 `note` 变化并用 `tx.wake_after` 3.5s 自动清除）；资源管理器支持 `tree_key` 键盘导航、`expand_tree_to` 嵌套揭示与 `tree_menu_overlay` 右键菜单；项目替换有 `build_replace_preview`/`replace_preview_view` 预览确认；`save_path` 在 `format_on_save` 下先尝试 LSP `textDocument/formatting`（`pending_format_save` + 3s 超时回退 `save_path_inner`/外部格式化器）；Git 日志一次取 60 条并由 `git_log_filter`/`git_log_limit` 过滤分页；Vim 增加 `Y` 与修正行级粘贴；`background_layers` 按 `background` 渲染极光/日落/海洋色块、`bg_image`（`rune::ImageCache::file_scaled` 异步加载）与压暗层；所有表面通过 `App::glass_fill_alpha` / `glass_sigma` 统一应用参数，`os_glass` 激活时降低着色调并以 `tx.set_window_backdrop` 即时切换亚克力。
- 字体：`mono_stack(preset, primary, fallback)` 组合主字体/回退字体的逗号列表；本机字体通过
  `fc-list`（Unix）或注册表（Windows）发现；`pending_font` 保证启动首帧后应用自定义字体栈。
- 自定义主题：`liditor-core::theme_file` 读取 config 同级 `themes/*.toml`（`name`/`dark`/`[colors]`/`[syntax]`），
  也负责把 VS Code `*-color-theme.json` 映射为 TOML。`App` 选中 `custom_theme` 时用
  `theme::palette_from_custom` 覆盖内置 palette，并把派生出的 `Kit` 与 `SyntaxTheme` 缓存在 App 上；
  保存 `themes/` 下的文件会自动重载列表与缓存。

## 4. 跨平台复盘（Linux 绿 ≠ Windows 绿）

Linux CI 一直通过后，Windows 作业首次运行仍暴露了四类问题；记录在此避免重复踩坑：

| 现象 | 根因 | 修复策略 |
| --- | --- | --- |
| 每帧弹出控制台窗口 | Windows 子系统下 `Command::new` 会创建控制台 | `liditor-core::process::hidden_command` 统一加 `CREATE_NO_WINDOW`（保持 `forbid(unsafe_code)`） |
| Git 状态卡住 UI | 同步 `Command::output()` 在慢盘/大仓库阻塞事件循环 | `git_worker` 后台线程 + inflight 去重 + 非仓库退避 |
| 真实仓库单测失败 | Git for Windows 默认 `core.autocrlf=true` 改写行尾 | 测试夹具显式 `core.autocrlf=false`；路径比较用归一化后的 POSIX 相对路径 |
| URI 往返测试失败 / 重命名后打不开缓冲区对应关系 | 回退分支把路径中的字面 `%20` 当转义解码；Windows 8.3 短路径（`RUNNER~1`）或符号链接/junction 别名使原始路径与规范 URI 不一致，且文件移走后无法再 canonicalize | `encode_uri_path` 回退只编码不解码；`normalize_uri_key` 统一盘符/`%3A`/`\\?\`；在移动/删除**前**先算好规范 URI 键并通过 `doc_index_for_uri` 匹配 |
| 配置/状态写到启动目录 | Windows 不设 `HOME` | 路径解析回退 `USERPROFILE`；便携策略后续以可执行文件旁 `data/` 为准 |
| 平台相关单测结论不同 | 默认值本身按平台区分（磨砂、字体栈） | 测试断言与平台策略一致（`!cfg!(windows)`），或仅断言不变量 |
| README 单测在 Windows 检出失败 | Windows `core.autocrlf=true` 把 `README.md` 换成 CRLF 换行，按 LF 匹配 TOML 代码块围栏时扫描得到 0 个代码块 | 扫描代码块前先 `.replace("\r\n", "\n")` 统一换行 |

经验：

1. **把可测逻辑推进无 Rune crate**：路径、URI、CRLF、配置解析在 `core`/`lsp` 中单测，问题能在秒级暴露。
2. **CI 矩阵要真的运行目标平台**：Windows job 至少 `cargo test --workspace`；界面冒烟在 Linux 无头跑。
3. **黑匣子诊断**：`--diag` / `LIDITOR_DIAG=1` / `LIDITOR_DIAG_FILE` 记录启动环境、慢 poll 阶段、
   慢帧与降级事件；真机问题先看日志而非猜测。

## 5. 测试与质量门

| 层 | 位置 | 说明 |
| --- | --- | --- |
| 单元 | 各 crate `#[cfg(test)]` | `liditor-core`/`lsp` 纯逻辑；`theme`/`config`/`git` 解析与临时仓库用例 |
| 无头冒烟 | `tests/smoke.py` | 真实二进制 + lavapipe 软件 Vulkan；每个用例清空独立工作区；`--fast` 跳过 pyright 用例 |
| 替身 LSP | `tests/fake_lsp.py` | 记录 `didOpen` 的语言与 URI，验证 LSP 生命周期与路由 |
| 核心基准 | `crates/liditor-core/examples/bench.rs` | 10 万行文本/折叠/查找与 1 万文件遍历/搜索的墙钟耗时 |

修改界面文案时 `liditor-ui` 的 i18n 测试会校验 key 唯一与非空；新增设置需同时覆盖解析往返与冒烟点击。

## 6. 扩展指引

- **新增命令**：`liditor-ui/src/commands.rs` 加定义与快捷键 → `liditor-app/src/commands.rs` 分发 →
  `liditor-ui/src/i18n.rs` 中英文案 → 视需要加菜单项/键位默认值。
- **新增设置项**：`liditor-core/src/config.rs` 字段 + 解析/写回 + 单测 → `App` 应用逻辑与写回 →
  `overlays/settings.rs` 卡片与搜索关键词 → 冒烟。
- **新增浮层**：若为独立面板，在 `overlays/` 下新建模块并在 `mod.rs` 重导出；`views/mod.rs` 的优先级链
  增加分支；共享的居中卡片用 `modal_card` / `centered_panel`。
- **新增语言 LSP**：`liditor-lsp/src/lang.rs` 的 `LANGS`/默认服务器表 + 探测路径 → `lsp_ops.rs` 共享服务器逻辑
  （如 C/C++ 头文件复用）→ 单测与 fake LSP 冒烟。

## 7. 已知债务

- `app.rs`（约 1500 行）仍是最大状态文件，后续可按“编辑会话 / 设置 / Git 展示”继续拆分。
- `overlays/modals.rs` 约 860 行，若继续增长可再拆为 prompts 与 lists。
- 10 万行文件的编辑打开性能受 Rune 文本布局成本限制，当前仅做了装饰降载（>300KB）与核心层 O(n) 优化，
  视口级虚拟化待评估。
