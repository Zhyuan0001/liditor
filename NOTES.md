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

### 后续批次（已落地）

- **Rune 补丁 0002**：`CodeEditor` 新增 `FoldMarker`/`folds()`/`on_fold_toggle()`，gutter 显示可点击的 ▾/▸ 折叠箭头并用 `model_index` 保持原行号；`selection/click.rs` 支持 `Alt+Click`（`add_selection`）与 `Shift+Alt+拖动` 列选择（`column_carets` + `set_carets`，`InputClick.column` 跨拖动保持）。`patches/rune/README.md` 与 `scripts/apply-rune-patches.sh` 的标记文件哈希已包含 0002。
- **渲染**：`liditor-editor::decorations` 新增 `indent_guide_spans`、`bracket_color_spans`、`matching_bracket`；编辑器文档挂载缩进参考线 Span、彩虹括号 Span、同词/查找高亮与折叠标记；命令“转到匹配括号”。
- **Git 工作流 MVP**：`liditor-app/src/git.rs` 调 CLI `git`：`stage_paths`/`unstage_paths`/`stage_all`/`unstage_all`/`commit --amend`/`diff_versions`/`blame_line`；侧栏 SCM 提供提交输入框、暂存/取消暂存、全部暂存/取消暂存、diff 视图（复用 `rune_kit::diff::DiffView`，标题可切换）、状态栏内联 blame；真实仓库单测覆盖暂存/提交/差异/blame。
- **设置与工作区打磨**：`liditor_core::config::{set_top_level, save_value, set_key_override, remove_key_override, save_key_override}` 行级保留注释地写回 config；主题/语言/字体/缩放/换行/Vim/自动保存/修剪/参考线/空白/制表符宽度改动即时持久化；键位编辑器覆盖层（录制下一组合键写入 `[keys]`，Esc 取消，冲突标记，重置）；文件树路径过滤框（命令“过滤文件”聚焦）；标签固定（`◆`，`close_clean_tabs` 跳过固定标签）。
- **冒烟**：新增 Git 3 条、补丁 0002 交互 4 条、设置持久化/键位录制/文件树过滤/标签固定 4 条，总计 70 条（`--fast` 跳过 pyright 两条）。

### 后续批次（第五批，进行中）

- **Rune 补丁 0003**：`CodeEditor` 新增 `ChangeMark { line, color }` 与 `.change_marks()`，gutter 左缘绘制 3pt 变更条（`role("image")` 装饰元素），沿用 `numbers` 模型行映射并适配折叠；`patches/rune/README.md` 与 apply 脚本沿用哈希标记机制（已验证 0001+0002+0003 在干净 worktree 可依次应用）。
- **Git 打磨**：`discard_paths`（`git restore --worktree` + 删除未跟踪文件）+ SCM 行内“放弃”/“全部放弃”按钮 → 确认浮层（列出路径与未跟踪提示，Esc/取消/确认）；确认后重载对应已打开缓冲、清理备份并立即刷新状态；`diff_line_marks` 解析 `git diff --unified=0 HEAD` 生成 (0 基行, 修改/新增/删除) 标记，活动文档 0.8s 节流刷新，未跟踪文件全部行视为新增；编辑器无障碍 description 暴露 “N change mark(s)”。
- **标签重排**：`App::move_tab(from,to)` 同时修正 `active`/`split`/`preview_doc`；命令“标签左移/标签右移”（`Ctrl+Shift+PageUp/PageDown`，`key_matches`/`combo_of` 支持 PageUp/PageDown）；标签 `.on_drag` 指针拖拽重排（88pt 步进累积 `d.dx`，取消时还原原位置）。
- **注意**：SCM 行按钮较多，行中心可能落在“差异”按钮上（真实点击名称区域可打开文件）；冒烟用例改用命令面板打开文件验证变更条。冒烟新增 4 条（放弃确认、放弃取消、标签左移、Git 变更条）。

### 后续批次（第六批：界面风格、设置中心、Markdown 四种视图，0.4.0-dev）

- **配置**：`Config` 新增 `style`（`StyleChoice::{Modern,Classic}`，默认 Modern）、`markdown_mode`（`MarkdownMode::{Source,Split,Preview,Live}`，默认 Source）、`git_blame`、`git_gutter_marks`、`lsp_enabled`；`refresh_blame`/`refresh_git_marks`/`ensure_lsp` 按开关键控。
- **主题/风格 token**：`liditor_ui::theme` 新增 `Surface { modern, radius, radius_sm, radius_xs, glass, blur, shadow }`、`surface(style)`、`style_label`、`md_mode_label`；现代模式使用 Rune `backdrop_blur`、`continuous_corners`、`shadow`、`radial_gradient`、`border_sides`。
- **顶栏与框架**：`BRAND_W=96`，左上角嵌入 32×32 RGBA 像素图标（`icon_rgba.rs`/`brand.rs` 线程本地缓存 `Pixels`）+ 蓝色 Liditor 字标；现代模式顶栏/标签栏/侧栏/状态栏/菜单/预览面板均为半透明磨砂填充 + 环境极光径向渐变层（`ambient-a`/`ambient-b`，经典模式不渲染）。
- **设置中心**：面板宽 344，分类 `SettingsCat::{All,Appearance,Editor,Markdown,Git,Keys}` 胶囊（搜索时全局搜索）；外观卡分块过滤（语言优先、主题单行 4 色卡、双风格说明卡、字体/缩放/平滑）；编辑器、Markdown 四模式、Git/LSP 开关、键位入口。踩坑：搜索输入框在 col 中不能用 `.grow(1.0)`（会吃掉垂直空间），改 `.w_full()`；600×420 下滚动视口仅约 230px，卡片去掉副标题并压缩内边距后 `set-lang-en`/`set-theme-*`/`set-style-classic` 均在首屏可点。
- **Markdown 四模式**：`views/mod.rs` 按 `s.md_mode` 渲染 Preview（整栏预览）、Live（上编辑器下预览）、Split（左右+可拖分隔条）、Source（原有/分屏文档）；`toggle_md_preview` 记住上次预览布局；`sync_preview`/轮询滚动同步用 `md_mode.previews()`。
- **验证**：单元测试 86 条全过（core 新增 style/markdown_mode 往返测试）；冒烟 78 条（新增 4 条：富文本预览含 Mermaid/LaTeX/任务/表格、Live 编辑同屏、Markdown 源设置卡切换并持久化、圆角/方正风格卡切换并持久化）。富文本预览在测试中确认 `diagram`/`math`/`preview-scroll` 节点与中文内容、任务勾选、表格单元格均渲染。
- **已知限制**：`预览编辑` 为上下实时预览而非 Typora 式块级 WYSIWYG；Markdown 预览较大文档在软件 Vulkan 下较慢；经典模式仅样式差异（非独立布局）；Git/LSP/Vim 深化仍待下一批。

### 第七批：特效开关与软件渲染自动降级

- 背景：开发机为 VMware Ubuntu 22.04 虚拟机，`glxinfo` 显示 OpenGL 为 SVGA3D 4.3（3D 加速生效），但虚拟显卡没有 Vulkan ICD，Rune/wgpu 只能落到 lavapipe 软件 Vulkan；磨砂 `backdrop_blur` 在 CPU 上单帧 1–2 秒。
- 配置：新增 `glass_effects: bool`（默认 true）；`App::glass_on()` = 现代风格 && `glass_effects` && `!glass_degraded`。
- 手动开关：设置“外观”新增 `set-glass`（“磨砂玻璃与氛围特效：开/关”），`toggle_glass_effects()` 写回 `config.toml`；再次开启会清除自动降级标记。搜索“磨砂/玻璃/特效/性能”可过滤到该开关。
- 自动降级：启动时 `software_render_hint()` 检查 `VK_ICD_FILENAMES`/`VK_DRIVER_FILES` 是否指向 lvp/lavapipe/llvmpipe（`LIDITOR_GLASS=on|off` 可强制覆盖，截图/测试用 `on` 保留玻璃）；另外在 poll 中统计前 5 帧实际耗时，累计 >420ms 时置 `glass_degraded=true` 并提示 `msg.glass_degraded`，不修改配置文件。
- 视图门控：顶栏、标签栏、侧栏、状态栏、菜单、模态卡、设置面板、预览面板与根极光背景在 `glass_on()` 为假时改用不透明填充、跳过 `backdrop_blur` 与 ambient 层；圆角/阴影/卡片仍保留；编辑列与预览在无玻璃时用不透明背景保证可读性。
- 测试：新增冒烟 `glass effects toggle filters settings and persists off`（搜索“磨砂”→ 点击 `set-glass` → 配置写入 `glass_effects = "false"`，标签显示“关”）；本地在 lavapipe 环境变量下自动降级生效，`surface style chips` 用例从 41.3s 降到 21.9s。单测 86 条、冒烟 79 条（71 条 fast + 8 条 pyright 标记）。

### 第八批：Vim 常用命令补齐、SCM 行交互修复与虚拟机磁盘清理

- **Vim 细化**：`vim_ops.rs` 增加 `^`（首个非空字符）、`e`（词尾，新增 `vim_word_end`）、带计数的 `G`/`gg`、`J`（合并下一行，智能补空格）、`~`（切换大小写并前进）、`X`/`D`/`C`/`s`/`S`（删除/修改到行尾/整行）、`r<char>`（待定字符替换，支持计数）、`f`/`t`/`F`/`T`（行内字符查找，待定键与 `ri_ops` 共用 `vim_pending` 但只拦截 r/f/t/F/T 以免破坏 `gg` 与操作符文本对象）、`*`/`#`（按当前词搜索）、`>>`/`<<`（按 `tab_width` 缩进/反缩进）。
- **SCM 行交互修复**：`git_row` 不再让整行 `on_press` 与按钮重叠；徽标+文件名包成独立 `git-open-{i}` 按钮，`git-file-{i}` 改为 group 容器；点击“差异/暂存/放弃”不会再顺带打开文件，自动化按元素中心点击与真实点击一致。
- **测试**：新增冒烟 `vim join toggle indent delete and replace commands`（`~J>>GDk0fArZ` 验证切换大小写、合并行、缩进、删除到行尾、查找字符并替换）；既有 4 条 Vim 用例与 SCM 差异/放弃用例回归通过。单测 86 条（config 测试追加）、冒烟 80 条（72 fast + 8 pyright 标记）。
- **开发机磁盘**：`/` 63G 用满 100%（可用 424M）。定位：`~/.config/com.qodercn.app.stable/remote-control.sqlite` 12G（Qoder 自身数据，未动）；`rune-target` 16G（debug 13G + release 3G）。已清理 `rune-target/release`（3G）、`rune-target/debug/incremental`（6.1G）与 /tmp 临时目录/截图，释放约 9.1G（可用约 9.5G，85%）；后续构建用 `CARGO_INCREMENTAL=0` 防止 incremental 再膨胀；发布构建只在 CI 做。

### 第九批：Git 提交历史、配置文件内编辑即时重载、LSP/JSON/TOML 测试

- **Git 提交历史**：`git.rs` 新增 `parse_log`/`log_entries`（最近 8 条 `%h%x1f%an%x1f%s`）与 `commit_patch`（`git show --stat --patch --format` 提交头/stat/补丁）；poll 每 2s 刷新日志并与缓存比较；SCM 列表底部“提交历史”`git-log-{i}` 点击由 `open_commit_patch` 在只读 `.patch` 标签（语言 `diff`，`dirty=false`）打开，同一 hash 复用标签。
- **Git 范围明确**：做本地编辑器工作流（状态/暂存/提交/amend/差异/放弃/blame/历史/变更条，后续 hunk 暂存与本地分支切换）；不做远程 fetch/pull/push/clone、合并/变基/冲突 UI、cherry-pick/revert/stash 栈、branch graph、submodule/worktree/LFS。
- **配置编辑**：命令面板新增“打开配置文件”（`open config file`），缺失时创建带注释模板（含 `[lsp]` 示例）；`save_path` 保存 `config.toml` 后调用 `reload_config_from_disk()` 即时应用主题/风格/语言/缩放/换行/Vim/字体（`pending_font` 在 poll 中用 tx 应用）/Git 开关/LSP 开关与服务器/键位/Markdown 模式。
- **LSP/语法**：`liditor-lsp::lang` 测试新增 JSON/YAML/TOML 扩展名、`languageId` 与默认服务器断言；`liditor-app::language_tests` 确认 `doc_language` 对 `.json/.toml/.yaml/.rs/.md/.m` 的映射（Rune 内建语法含 TOML/JSON/YAML）；`tests/fake_lsp.py` 记录 `didOpen<TAB>languageId uri`；新增冒烟 3 条：提交历史打开 patch、JSON 文件以 `languageId=json` 启动 fake server、`打开配置文件` 按 toml 语言编辑 `config.toml`。
- **测试**：单测 89 条全部通过（core 47、lsp 14、editor 14、ui 8、app 6）；冒烟 83 条（75 fast + 8 pyright 标记）。CI 首轮发现新增 `open config file` 命令使 `save as` 在命令表中后移一位，键位录制冒烟原固定点击 `keymap-record-4` 记到了 `save`；改为 `keymap-record-5`（更稳妥的做法后续可按命令 id 定位）并复测通过。

### 第十批：大型工程 LSP 细化 + 个性化（强调色/字体/文件图标）

- **C/C++ 工程体验**：`lsp_for`/`lsp_for_path_mut` 在 `.h` 等映射到 c 的头文件上复用已运行的 C/C++ 服务器，并从当前服务器已发布诊断的 URI 反查归属（`all_diags` 已把各服务器 `publishDiagnostics` 全部 URI 汇总进问题面板，含未打开头文件）；`ensure_lsp` 对 c/cpp 共享服务器，不再为 `.h` 单独拉起 clangd；新增 `clangd_args`：根目录无 `compile_commands.json` 时自动探测 `build`、`cmake-build-debug`、`cmake-build-release`、`cmake-build-relwithdebinfo`、`out` 并追加 `--compile-commands-dir`（用户显式参数优先，非 clangd 不变）。单测 `clangd_gets_build_compile_commands_automatically`；冒烟 `C++ headers reuse the running C++ language server`（main.cpp 拉起 cpp fake server，打开 util.h 复用且 `c.log` 不存在）。
- **澄清**：JSON/TOML/YAML LSP 只服务这些格式本身的编辑；大型工程的跨文件语义由 clangd/rust-analyzer/pyright/ts-server 负责（C++ 通过 compile_commands / include，Rust 通过 Cargo.toml，TS 通过 tsconfig）。
- **个性化第一批**：`accent` 配置（`palette_with_accent` 覆盖强调色与深色选中色，7 个预设色 + 默认，设置里色点按钮 `set-accent-*`）；等宽字体栈从 5 扩到 9（新增 JetBrains Mono/Fira Code/Cascadia Code/SF Mono 栈，缺失回退 DejaVu）；文件类型彩色图标 `file_badge`（资源管理器树、过滤列表、标签页，`file_icons` 开关可关）；设置“外观”新增强调色与文件图标开关，搜索“强调色/图标”可过滤。
- **测试**：单测 91 条全部通过（core 47、lsp 14、editor 14、ui 9、app 7）；冒烟 86 条（新增 accent、file icons、C++ headers 三条，均单独通过）。后续主题扩展（更多内置主题、自定义主题文件）、Git hunk/分支切换，见下一步。

### 第十一批：竞品 Winc 对标与“抗锯齿选择”一等化

- **竞品调研（2026-12-15）**：DEEIX-AI/Winc（GPL-3.0-or-later）——Rust + 自研 CPUI（窗口 winit，渲染层 CPUI 为 CPU 光栅化）；宣称冷启动 95ms、100MB 文件 35MB 内存、3.9GB/4100 万行 154ms 打开、按键到画面 1.0ms；功能覆盖多光标/查找替换/拆分窗格/系统 IME、内建语法高亮与不依赖 LSP 的轻量定义/用法查找、外部格式化（rustfmt/Prettier/Black/Ruff/gofmt）、Markdown(公式/Mermaid)/图片/SVG/PDF/Word/xlsx/csv 预览、Git 并排词级差异/按块暂存/按行勾选/提交图/推送、文件树/快速打开/.gitignore 搜索、内置终端与 venv、实验性 SSH/WSL、16 套内置主题 + JSON 自定义主题、完整中英文界面、模块可关闭与首次启动设置页、`--wait`/`-` 标准输入等 CLI、`.winc/config.json` 项目级 LSP 选择；主要在 macOS 开发测试。
- **边界**：GPL 代码不可复制进 MITNC-1.0 的 Liditor；只借鉴交互/功能思路并记录出处。底层路线不同：Winc 为 CPU 渲染追求极限启动/内存；Liditor 为 Rune GPU 渲染 + 磨砂/圆角现代体感、中文优先、轻量无终端/SSH/AI/插件市场。
- **可借鉴清单（优先级）**：① 性能预算与大文件（视口虚拟化、GB 级文件、启动/内存基准）；② 无 LSP 时的轻量定义/用法查找回退与外部格式化器回退；③ Git 词级并排差异、全部更改单标签、hunk/行暂存、提交图（推送不做）；④ 主题/自定义主题与首次启动设置页、模块开关、便携版旁 `data` 目录；⑤ CLI `file:line:col`、`-`、`--wait`；⑥ 项目级 LSP 选择（venv/node_modules）。
- **抗锯齿一等化**：`config.toml` 新增 `font_smoothing`（auto/gray/dilated/rgb/off/slug，默认 auto），`App::aa_from_name/aa_name` 映射；`cycle_aa` 写回配置并可被 `reload_config_from_disk` 即时应用；设置搜索“抗锯齿/antialias/aa”可过滤到“字体抗锯齿与平滑”按钮；新增冒烟 `font antialiasing choice filters settings and persists`（点击后写入 `font_smoothing = "gray"`）。
- **测试**：单测 91 条；冒烟 87 条（79 fast + 8 pyright 标记）。竞品调研私有笔记：`docs/竞品-Winc-对标与借鉴-2026-12-15.md`。

### 第十二批：无 LSP 回退（轻量定义/用法 + 外部格式化器）

- **核心**：`liditor-core::search` 新增 `find_definition(text, word)`（定义关键字 `/fn/def/class/struct/enum/trait/function/func/const/static/let/var/type/interface/module/namespace/typedef/record/object/#define`、C++ `Type::name(`、C 风格 `int/void/... name(`、`Type* name(`、首字母大写的 `Type name(`）与 `find_usages(text, word, limit)`（整词匹配转 UTF-16 行列）；单测覆盖 Rust/Python/C。
- **回退模块** `liditor-app::fallback`：`lightweight_definition` 用当前词扫描工作区文本文件（已打开缓冲用内存文本，其他文件 ≤512KB 且跳过二进制），打开首个命中并提示“轻量跳转到定义（无 LSP）”；`lightweight_references` 汇总整词引用为 `locations` 列表（标题复用 `lsp.references`，上限 200 条）；`external_format_document` 按语言调用 rustfmt（`--emit stdout --edition 2021`）、ruff/black（`-`）、gofmt、prettier（`--stdin-filepath`）、clang-format（`--assume-filename`），通过 stdin/stdout 整文件格式化后替换缓冲（单步可撤销）、置脏并提示工具名；缺工具时提示缺失列表。`resolve_tool` 查 PATH、`~/.cargo/bin`、`~/.local/bin`、`~/lsp/node_modules/.bin`。
- **接线**：`request_definition`/`request_references` 在无 LSP 时调用回退；`format_document` 在无服务器或不支持 `documentFormatting` 时调用外部格式化器；CI 构建工作流为工具链添加 `components: rustfmt` 以保证外部格式化冒烟用例可用。
- **测试**：单测 92 条（core 48、lsp 14、editor 14、ui 9、app 7）；冒烟 90 条（82 fast + 8 pyright）。新增 3 条冒烟（均通过）：`lightweight definition jumps across files without LSP`、`lightweight references lists usages without LSP`、`external rustfmt formats when no language server is running`。

### 第十三批：全部未提交差异单标签 + 大文档装饰降载

- **Git 全部更改**：`git.rs` 新增 `open_all_git_diffs()`：遍历状态（未跟踪 → 空到工作区；未暂存 → 索引到工作区；仅暂存 → HEAD 到索引），为有差异的文件构建 `FileDiff` 一次 `set_files`，标题“全部更改 (N)”；SCM 提交行新增 `git-diff-all`“全部差异”按钮；冒烟 `source control opens all uncommitted changes in one diff view` 通过（diff 视图同时含 alpha.md 与 new.txt）。
- **大文档保护**：`views/editor.rs` 对 >300KB 缓冲跳过每帧的括号彩虹着色、缩进参考线与同词高亮全量扫描（查找/诊断/语法高亮/折叠保留），减少大文件每帧 CPU 装饰成本。
- **文档**：README 说明软件 Vulkan 可运行但慢、自动降级磨砂、Windows WARP 回退与 Winc 不同路线；补充 >300KB 装饰降载说明。
- **测试**：单测 92 条；冒烟 91 条（83 fast + 8 pyright 标记）。后续：v0.4.0 发布收口、更多主题/自定义主题、性能基准与 Windows 真机验证。

### 第十四批：保存全部

- 命令面板新增“保存全部”（`save all`）：遍历脏缓冲中已有路径的文件依次 `activate` + `save_path`（跳过未命名/只读/干净缓冲），提示“已保存全部修改: N”。新增冒烟 `save all persists dirty buffers`（编辑 alpha.md 后命令面板执行保存全部，状态提示与值断言通过）。
- 测试：单测 92 条；冒烟 92 条（84 fast + 8 pyright 标记）。本轮所有改动已推送存档。

### 第十五批：Windows 平台源码级整改（批次 A + 大部分批次 B）

来源：外部《Liditor Windows 平台源码级拷打与整改清单》（2026-12-15）。逐条核实后修复：

- **#1 Git 异步化**：新增 `git_worker.rs` 单后台线程 + mpsc；请求覆盖 Status/Blame/Marks/Stage/Unstage/StageAll/UnstageAll/Commit/Discard/Diff/DiffAll/CommitPatch；App 用 inflight 标志去重，`poll_git(t)` 只投递/收取事件；`poll()` 与全部 Git App 方法 UI 线程零 `Command`；非仓库状态刷新退避 10s。冒烟 SCM 7 条全过（含 commit/history/discard）。
- **#2 CREATE_NO_WINDOW**：`liditor-core::process::hidden_command`（Windows `creation_flags(0x0800_0000)`），替换 git.rs（生产路径）、liditor-lsp/client.rs（cmd/prog 及 .cmd 垫片）、fallback.rs 外部格式化器与 app.rs xrdb；剩余 `Command::new` 仅在单测。
- **#3 磨砂与降级**：`Config::default` 在 Windows 默认 `glass_effects=false`（可设置开启）；慢帧守卫改为 12 帧滑窗（≥5 帧 >60ms 降级，`LIDITOR_GLASS=on` 固定开启且不自动降级）；诊断日志记录降级事件。
- **#4 自绘标题栏**：main.rs 改用 `App::new(spec).titlebar(Titlebar::new(TOP_H)).chrome(Chrome{ full_size_content: true, traffic_lights: Some((15,9)), drag_regions: true }).run()`；`TOP_H` 40→32；`views::view` 读取 `cx.chrome_insets()`，顶栏按 leading/trailing 留白并 `.window_drag()`；菜单定位同步 leading。Rune 在 Windows/macOS/Wayland 接管框架，X11 保留原生标题栏（Rune 设计）；图标由 SVG 重新导出透明圆角 PNG/ICO（`icon_rgba.rs` 更新）。
- **#4b 图标**：`assets/icon.svg` 经 ImageMagick 转透明 512 再生成 16–256 PNG/ICO，四角 alpha=0。
- **#5 Git 路径/二进制**：`resolve_git_binary`（Windows 优先 `Git\cmd|bin`，避开 msys64，缓存 `OnceLock`）+ `git_program()`；`clean_root` 剥离 `\\?\`；`rel_posix` 统一 `/` 比较未跟踪文件；单测 `prefers_git_for_windows_over_msys`。
- **#6 LSP Windows**：`protocol::normalize_uri_key`（解码 `%XX`、`\?\`、盘符小写、去尾斜杠、重编码）+ `path_to_uri` 去 verbatim；client.rs 的 docs/diagnostics 全部走归一化键；`diagnostics_for` 供 lsp_ops 查询；lang::resolve 增加 `~/.cargo/bin`、`%APPDATA%/npm`、`%LOCALAPPDATA%/Programs`、Python `Scripts`；单测 `normalizes_windows_and_encoded_uris`。
- **#7 字体**：`SANS_FONTS`/`system` 等宽栈按 Windows 用 Segoe UI / Microsoft YaHei UI / Cascadia Mono / Consolas。
- **#8 CI**：`build.yml` 新增 `windows` job：检出 Rune + 应用补丁 + `cargo test --workspace`（Windows 路径/URI/Git 辅助单测）；overlays.rs 拆分与 ARCHITECTURE.md 列为后续批次 C。
- **诊断黑匣子**：新增 `diag.rs`（`LIDITOR_DIAG=1`/`--diag`/`LIDITOR_DIAG_FILE`），记录启动信息（系统/样式/glass/ git 路径）、>16ms poll 阶段明细、慢帧与最大帧、磨砂降级；本地验证输出正常。
- **测试**：单测 **94 条**（core 48、lsp 15、editor 14、ui 9、app 8）；冒烟 92 条（新增无；坐标测试随 TOP_H 32 调整 y 115→107；SCM 7 条、菜单 4 条、折叠/Alt+Click/列选择/保存全部均回归通过）。

### 第十六批：自适应界面尺寸（整体放大/协调）+ 玻璃交互实测

- 背景：用户反馈整体偏小；Winc 截图中代码行高约 18.7 canvas px，而 Liditor 约 14 canvas px。
- **UiDensity**：`config.ui_density` = auto（默认）/compact/comfortable/large；`theme::density_scale(density, window_w)`：Auto 在 <760→1.0、<1100→1.08、<1500→1.16、<1900→1.24、≥1900→1.32；`views::view` 用 `scale = zoom * density` 调 `cx.zoom(scale)` 并按 scale 算逻辑视口；600pt 冒烟基线保持 1.0（所有坐标/布局测试不变）；默认窗口改为 1320×880。
- **设置**：外观→缩放块新增“界面尺寸”4 个胶囊（自动/紧凑/舒适/大，`set-density-*`）+ 说明；搜索“界面尺寸/密度/大小/scale”可定位；`App::set_ui_density` 写回 `config.toml`。
- **测试**：新增冒烟 `ui density chips apply and persist`；单测 core config 48、ui 10（新增 `density_grows_with_window_and_presets`）；全量单测 96。
- **玻璃交互实测（`LIDITOR_GLASS=on`，强制不降级）**：
  - 1200×800 离屏截图约 177s（p99 4425ms），确认 1.16× 密度下顶栏/侧栏/文件图标/字号明显更舒展；
  - 真实窗口 + computer-use：`--diag` 显示 `glass_on=true forced=true`；点击“预览”切换分栏、点击“设置”打开抽屉。17s 后截屏确认预览排版正确、设置抽屉（分类胶囊/主题色卡/风格卡/磨砂开关/强调色/图标开关/字体 3×3/缩放/界面尺寸）完整清晰；早先 4s 截图看到的文字重叠是 Rune Markdown 入场动画在 1.7s/帧下仅过了 2–3 帧，属于虚拟机软件渲染慢导致的中间态，非渲染缺陷（真 GPU 60fps 下 <0.5s 收敛）。
- **说明**：玻璃/现代风格的所有交互需 `LIDITOR_GLASS=on` 固定开启并等待数帧后截图，避免自动降级或动画中间态误判。

### 第十七批：自定义字体列表（主字体 + 中文回退 + 本机字体列表）

- 配置：`font_primary` / `font_fallback`（逗号分隔字符串；空或 `default` 视为未设置）。`files::mono_stack(preset, primary, fallback)`：无自定义返回预设栈；有自定义时主字体（或预设去掉 `monospace`）+ 回退（缺省追加平台 CJK：Windows `Microsoft YaHei UI/YaHei`，其他 `Noto Sans CJK SC/TC`）+ `monospace`。`files::discover_local_fonts()`：Unix 用 `fc-list : family`、Windows 用 `reg query ...Fonts` 解析字体名，去重排序截断 160，空时回退常用字体清单。
- 界面：设置外观“等宽字体预设”下新增两个输入框 `font-primary-input`（主字体）/`font-fallback-input`（中文/回退字体）和一个可滚动“本机字体 (N)”列表（每行“主/回退”按钮 `font-local-primary-{i}` / `font-local-fallback-{i}`），以及“使用预设字体（清除自定义）”按钮；输入变化即持久化并 `tx.set_font_families` 即时应用；预设芯片/循环字体会清除自定义；搜索“字体列表/本机字体/font_primary”可定位。
- 启动/重载：`pending_font` 初始为 `Some(config.font)`，首次 poll 应用自定义字体栈；`reload_config_from_disk` 同步更新两个输入框。修复了此前启动时仅设置 `mono` 预设但未应用字体族的问题。
- 测试：单测 **96 条**（app 9 含 `mono_stack_composes_primary_fallback_and_preset`、core 48、lsp 15、editor 14、ui 10）；冒烟 **94 条**（新增 `font settings show custom primary fallback and local fonts` 通过）。

### 批次 C：overlays 拆分 + 架构复盘（纯重构）

- `views/overlays.rs`（2247 行）拆为 `views/overlays/{mod,find,palette,search,modals,settings}.rs`，`mod.rs` 以 `pub(crate) use` 重导出，外部 `overlays::*` 调用点不变。各文件：`find.rs` 202（查找替换条）、`palette.rs` 213（命令面板/快速打开）、`search.rs` 273（项目搜索）、`modals.rs` 863（居中提示/列表/问题/帮助/键位/Git 确认）、`settings.rs` 732（设置抽屉）。
- 新增公开文档 `docs/ARCHITECTURE.md`：crate 分层与职责、单线程事件循环与后台任务（Git worker、LSP pump、搜索线程）、视图模块地图、跨平台复盘（Linux 绿 ≠ Windows 绿的根因与修复策略、`--diag` 黑匣子）、测试门与扩展指引、已知债务。`.gitignore` 增补 `!/docs/ARCHITECTURE.md`。
- 验证：`cargo check -p liditor-app` 无新增警告；`cargo test --workspace` 全部通过（单测 96 条）；冒烟 `default Chinese interface switches to English in settings` PASS（19.7s）。纯重构无行为变化。

### 第十八批：外观 P0（Markdown 视图图标组 / 主题缩略卡 + 10 主题 / 命令面板命中与路径）

- **Markdown 视图图标组**：Markdown 文档的面包屑栏右端新增 `md-view-group`（源代码 `≡`、预览编辑 `▤`、左右分栏 `◫`、预览 `◉` 四个 24×20 图标按钮，`md-view-{source|live|split|preview}`），当前模式高亮，点击调用 `set_md_mode` 并立即写回 `markdown_mode`；未命名 Markdown 缓冲也显示面包屑/图标行（`views/mod.rs` 的 `crumbs_h` 条件同步）。
- **主题扩展至 10 套（6 深 4 浅）**：`ThemeChoice` 新增 `Nord`(北境)、`Tokyo`(东京夜)、`Mocha`(摩卡 Catppuccin Mocha)、`Latte`(拿铁 Catppuccin Latte)、`Solarized`(日光 Solarized Light)、`OneLight`(素白 One Light)；`next()` 循环顺序保持 Night→Day→Mirage→Gruvbox→…；`palette()` 补齐 10 套语义色（全部满足正文对比度 ≥4.5），`kit`/`syntax_theme` 缓存改为按 `ThemeChoice::ALL.len()` 增长的 `Vec`，`theme_label`/i18n 增加 6 对名称与深浅标签；单测覆盖 10 套背景互异、6 深 4 浅计数、中英标签唯一与对比度。
- **主题缩略预览卡**：设置外观的主题区改为 2 列卡片网格（`set-theme-{name}`），每卡含迷你编辑器缩略图（主题背景 + 关键词/字符串/函数三条语法色条 + 强调色点）与“名称 + 深色/浅色”标签；外观顺序调整为 语言→风格→主题，保证 600×420 下可点。
- **命令面板/快速打开**：标题行改为左右布局（`palette-head`），右侧 `palette-count` 显示“N 个结果”（`palette.results`）；快速打开结果右侧以弱化色显示完整工作区相对路径（如 `pkg/util.rs`）。
- 测试：新增冒烟 `markdown view icons switch layout and persist`、`quick open shows a hit count and relative paths`、`theme preview cards include new themes and persist`；回归 `settings theme chips apply instantly`、`settings search filters sections live`、`surface style chips switch to classic and persist` 全部通过。`tests/smoke.py` 的 `extra` 夹具现在会自动创建子目录。

### 第十九批：自定义主题文件 + 新建模板 + 导入 VS Code 主题

- 核心 `liditor-core/src/theme_file.rs`：`CustomTheme { id, name, dark, colors, syntax }`、TOML 解析/序列化（`[colors]` 14 项、`[syntax]` 9 项，缺失回退内置深浅基础色）、`themes_dir()`（config 同级 `themes/`）、`load_custom_themes[_in]`（忽略无效文件、按名称排序）、`create_theme_template[_in]`（`custom-N.toml` 夜空色模板）、`save_theme_file[_in]`（不覆盖已有 id）、`import_vscode_theme[_file]`（`editor.background/foreground` + workbench 键映射 + `tokenColors` scope 匹配，缺失角色补夜/昼默认；文件名由主题名安全化）。配置新增 `custom_theme: Option<String>`（非空覆盖 `theme`）。
- 主题层 `liditor-ui/theme.rs`：`palette_from_custom`（逐角色覆盖 + 强调色覆盖）、`tokens_from_palette`、`kit_from_palette`、`syntax_from_palette`；内置 `tokens/kit/syntax_theme` 复用同一路径。
- 应用：`App.custom_themes/custom_theme/custom_kit/custom_syntax` 与 `selected_custom_theme`、`refresh_theme_cache`、`reload_custom_themes`、`set_theme`（清除自定义）、`set_custom_theme`（持久化 `custom_theme`）、`create_theme_file`、`import_theme_file`、`theme_display_name`；保存 `themes/` 下的 TOML 自动重载；状态栏显示自定义主题名；`toggle theme` 命令经 `set_theme` 清除自定义覆盖；编辑器语法主题改用 `s.syntax_theme()`。
- 设置外观主题区：标题行新增“新建主题”（`theme-new`）与“导入 VS Code 主题…”（`theme-import`）；自定义主题卡片（`set-custom-theme-{id}`，缩略预览 + 深浅标记）排在内置 10 卡之前；设置搜索可匹配自定义主题名/id。`files::pick_theme_import` 用系统文件选择框，导入后自动选中新主题。
- 测试：core **52**（新增 4：TOML 往返/目录扫描与不覆盖/VS Code 映射/浅色与 id 清洗）、ui **11**（新增自定义配色覆盖）；冒烟新增 3 条并通过：自定义主题加载并持久化（47.4s）、新建主题模板打开（26.2s）、自定义主题重启保持（15.9s）；主题回归 5 条全过。冒烟总数 **100**（92 fast + 8 pyright）。
- 说明：导入对话框依赖系统文件选择器，无头冒烟不覆盖；映射写入与解析由 core 单测覆盖。

### 第二十批：模块总览 + 状态栏字数 + 制表符数字步进器

- **状态栏字数**：`liditor-core::text::text_stats(text) -> (chars, words)`（CJK 汉字/假名/谚文逐字计词，其余字母数字/下划线连续段计 1 词）；状态栏在语言/行数/保存态/换行后、主题名前显示 `N 字符 · M 词`，文档 >300KB 时跳过以免每帧扫描；新增 `status.chars`/`status.words` 文案。
- **设置“模块”总览**：全部页底部（或搜索“模块/module/总览”）显示模块卡片，集中开关 Git blame（`mod-git-blame`）、Gutter 变更条（`mod-git-marks`）、LSP 自动启动（`mod-lsp`）、文件图标（`mod-file-icons`）、磨砂玻璃（`mod-glass`），复用既有持久化与副作用逻辑（清 blame 缓存、清 lsp_tried 等）。
- **数字步进器**：编辑器分类的制表符宽度由 2/4/8 芯片改为 `− / 数值 / +` 步进器（`set-tab-dec`/`set-tab-value`/`set-tab-inc`，范围 1–8，写回 `tab_width`），并上移到换行/Vim 行之后便于找到；缩放仍为既有 −/百分比/+/重置步进器。
- 测试：core **53**（新增 `text_stats_counts_chars_and_mixed_words`）、ui 11、app 9、lsp 15、editor 14，共 **102** 单测；冒烟新增 3 条并通过：状态栏字数（13.2s）、模块总览开关持久化（42.3s）、制表符步进器持久化（42.7s）；回归设置搜索与磨砂开关通过。冒烟总数 **103**（95 fast + 8 pyright）。

### 第二十一批：Git 按 hunk 暂存 + 本地分支切换

- **按 hunk 暂存**：`git.rs` 新增 `DiffHunk`、`parse_file_hunks`（按 `@@` 切分单文件 diff，保留文件头并拼成独立 patch，统计 +/− 行）、`file_hunks`（`git diff --no-color --unified=3 -- rel`）、`apply_cached_patch`（`git apply --cached --whitespace=nowarn -`，stdin 写补丁）；worker 新增 `StageHunk` 请求/事件；单文件 Diff 事件附带 hunks。差异视图顶部列出 hunk（`hunk-row-{i}`、`#N @@ ... +a -d`）与“暂存此块”按钮（`hunk-stage-{i}`）；成功后提示“已暂存所选块”，刷新 git 状态/变更条并重新请求同一文件的 unstaged diff（最后一块暂存后 diff 自动关闭）。暂存态 diff 不显示 hunk 按钮。
- **本地分支切换**：`GitBranch`、`parse_branches`、`list_branches`（current 置顶 + 按名称排序，读 upstream）、`switch_branch`（`git switch`，旧版回退 `git checkout`）；worker `Branches`/`SwitchBranch`；SCM 头部当前分支变为 `branch-switch` 按钮，打开 `branches_view` 浮层（`branch-row-{i}`、当前标记 ●、upstream），点击切换后关闭并提示“已切换到分支: name”，刷新 git 状态/blame/marks；点击当前分支仅关闭浮层。
- 测试：app 单测 **11**（新增 `parses_file_hunks_and_branches`、真实仓库 `stages_one_hunk_and_switches_branches_in_a_real_repo`：两个 hunk 暂存第一个后索引只含第一处、剩余 1 个 hunk，随后再暂存第二个；分支列表当前置顶、切换到 aaa-feature 再切回）；全量单测 **104**。冒烟新增 2 条通过：`diff view stages one hunk at a time`（48.3s，含索引断言 `# Alpha Changed`、刷新后仅剩 1 个 hunk）、`branch picker switches to another local branch`（40.0s）；`source control` 回归 7 条全过。冒烟总数 **105**（97 fast + 8 pyright）。
- 未做（后续）：按行勾选暂存、反向按 hunk 取消暂存、提交历史图线/分页/搜索。

### 第二十二批：Winc 二轮体验 + X11 自绘标题栏 + 编辑器右键菜单

- **Winc 二轮实测**（computer-use，AppImage 0.3.601，打开本仓库）：确认其 Linux 顶部为自绘标题栏（左侧圆形侧栏切换、文件标签+新建、右侧细线 − □ × 窗口按钮，无原生系统标题栏）；设置是独立窗口（左搜索+图标分类：通用/外观/编辑器/文件/Markdown/格式化/AI/模块/快捷键/关于，右侧行式说明 + 开关/下拉/数字步进器；外观含 4 列主题缩略卡与导入/新建主题）；F1 命令面板顶部居中含数量（184 个命令）与“中文 + 英文”双语行；Ctrl+F 为编辑器右上角浮动圆角查找条（Aa/ab/.*/上下/筛选/关闭）；右键菜单含转到定义/查找引用/重命名符号/格式化文档/比较 + 剪切复制粘贴；侧栏底部“大纲”可折叠展开。差异点与后续借鉴写入 `docs/Winc借鉴-改进清单-2026-12-15.md` §6。
- **Rune 补丁 0004（X11 自绘标题栏）**：`linux.rs::choose()` 在 X11（Xlib/Xcb）下默认返回 true（`RUNE_LINUX_FRAME=0` 可关），使带 `App::titlebar` 的窗口在 X11 也 `with_decorations(false)` 并由 Rune 绘制标题栏按钮与边缘缩放带；实测 X11 无原生标题栏，拖动窗口（54,27→154,107）、拖动右边缘缩放（1000→1072px）、双击最大化/还原、标题栏按钮显示均正常。补丁链 `patches/rune/0001..0004` 保持固定 rev 可应用。
- **编辑器右键菜单**：`CodeEditor::field_menu` 提供自定义 `PopupMenu`（转到定义 F12 / 查找引用 Shift+F12 / 重命名符号 F2 / 格式化文档 Shift+Alt+F / 与已保存内容比较 / 命令面板 Ctrl+Shift+P + 剪切/复制/粘贴/全选，按选区/只读启用，中文标签），`App::on_field_menu` 保存 `FieldMenuRequest`，`views::field_menu_overlay` 在无原生菜单平台用 `rune_kit::Menu` 渲染（坐标按 zoom 缩放、快捷键显示大写规范化），选中项 `Tx::resolve_field_menu` 转交 `run_command`，内置剪切/复制/粘贴/全选由 Rune 处理。
- 测试：新增冒烟 `editor context menu shows navigation edit and command items`（31.2s）、`editor context menu runs command palette`（46.0s，点击“命令面板”后弹出 palette）通过；冒烟总数 **107**（99 fast + 8 pyright）。单测仍 104。

### 第二十三批：跟随系统深浅色 + 开始页/页面统一 + 性能定位

- **颜色模式**：`Config.color_mode = auto|light|dark`（默认 auto 跟随系统）+ `theme_light`/`theme_dark` 两套主题槽；`Cx::system_dark()` 在每帧 view 开头同步到 `App`（`Cell`），`active_theme()` 统一解析，`palette_colors/tokens/kit/syntax_theme/status` 全部使用解析结果；设置外观新增「跟随系统/浅色/深色」分段（`set-mode-*`），切换会清自定义主题覆盖并即时持久化；旧配置仅含 `theme` 时迁移为对应固定浅/深模式。`Ctrl+,` 打开设置；新增冒烟 `auto color mode follows light/dark system appearance`、`color mode chips switch to light and persist`、`Ctrl+comma opens the settings drawer`。
- **开始页**：空工作区启动时创建欢迎标签（`Doc.welcome`），隐藏侧栏与标签栏，参考 Winc 的单列布局：`Liditor` + 版本、开始动作行（设置/新建/打开文件/打开文件夹/转到文件/转行/在文件中查找/命令面板，右侧快捷键胶囊）、最近工作区（含清空）；`Ctrl+N` 等新建进入普通空白编辑器，不再把开始页塞进每个新文件。
- **页面渲染统一**：
  - Rune 补丁 `0005`：CodeEditor gutter 去掉 `layer_01` 底色与右分隔线，行号与编辑区无缝同底色。
  - 遮罩/阴影改为主题感知（`theme::scrim/shadow`），浅色主题不再用 0.4 黑遮罩，弹层更柔和。
  - 设置抽屉仅在 `glass_on()` 时使用半透明+backdrop_blur；关闭磨砂时改为不透明 surface，避免“磨砂关了还在模糊”的割裂与 GPU 开销。
  - 顶栏「预览」固定宽度 + 小圆点状态指示，切换预览不再挤动「设置」；标签脏标记预留 6px 槽，输入首字不再让标签左右跳。
  - 设置分类 6 个胶囊改为两行（`SettingsCat::ALL` 3×2），不再超宽裁切；文件树操作由文字按钮改为 22px 图标按钮（新/夹/改/删，均保留可访问名称）。
  - 查找栏改为**编辑器右上角浮动卡片**（圆角、阴影、可滚动编辑器不再被压缩；输入、Aa/ab/.*/选区、上下、关闭与替换行保持原有键位）。
- **性能定位与优化**：本机（VMware Ubuntu + lavapipe 软件 Vulkan）实测 debug 构建在点击/光标闪烁时每帧约 **600ms**（view 首帧 123–169ms，lavapipe 光栅化占大头；空闲 CPU 仅 0–1%，不是空转）；Winc 使用 CPU 光栅化所以顺。已做：编辑器装饰（括号彩虹/缩进线/同词高亮）按文本/光标/配色缓存，不再每帧全量扫描；磨砂关闭后设置面板不再触发 backdrop blur。**release（debug=0）初步实测**：启动首帧 68ms，但 1320×880 窗口（`WINIT_X11_SCALE_FACTOR=1`）在 lavapipe 下紧接着出现 1.9s/0.8s 的长帧（疑似管线/首帧成本），尚未取得稳定的交互帧耗时——性能仍是当前第一待办，下一步需在 1100×720 下测 `RUNE_CPU_FIRST=only` / 软件渲染自动低特效（必要时软件渲染下默认经典轻量表面），并修正窗口默认尺寸在 2× 缩放屏上的放大问题。
- **待办交接**：最新 UI/性能批次已提交；未完成：release 交互帧实测与低特效/CPU-first 策略、完整冒烟回归、Windows 真机 `--diag`、v0.4.0 发布。详见 `docs/交接-2026-12-16-晚.md`。

### 下一步

1. Git 余项：提交历史图线/分页/搜索、按行暂存与反向取消 hunk。
2. 性能：基准脚本（启动首帧/RSS/大文件）、启动异步扫描、大文件视口评估；Windows 真机 `--diag` 30 秒验证。
3. CLI `file:line:col` / `-` / `--wait`、项目 `.liditor/config.toml`、便携 `data/` 目录。
4. P2 预览（CSV 表格/图片 SVG）、Vim 余项；v0.4.0 发布与文档收口。

### 第二十四批：运行时渲染后端门控（P0）+ 诊断口径修正 + 手感基线 `tests/feel.py`

- **磨砂/特效按真实渲染后端门控**：`App.renderer_cpu: Cell<bool>` 在 `views::view()` 开头由 `s.sync_renderer(cx.renderer_kind())` 同步；`glass_effective(style, glass_effects, forced, degraded, renderer_cpu)` 纯函数决定 `glass_on()`——CPU 渲染（CPU-first 阶段/软件适配器未接管时）自动停用磨砂/氛围特效，避免淡入/弹层里的 `backdrop_blur` 命中 `NeedsGpu::BackdropBlur` 把窗口交给 lavapipe/WARP；硬件 GPU 接管后自动恢复；`LIDITOR_GLASS=on` 仍可强制。设置外观在 `glass_degraded || renderer_cpu` 时显示「已自动降级」与新的 CPU 渲染说明文案（移除 `msg.glass_degraded`）。单测 `glass_pauses_on_cpu_renderer_and_forced_overrides_it`（app 单测 12 条）。
- **诊断口径修正**：删除 `diag::frame()` 与 `poll` 里的 12 帧滑窗降级（其依据的 poll 间隔包含空闲/光标闪烁周期，会误判且旧「600ms/帧」结论即源于此）；`--diag` 只记录启动信息、`renderer cpu=` 切换与慢 `poll` 阶段；启动行不再打印尚未同步渲染器时的 `glass_on`。
- **实测（release 0.4.0-dev，1320×880，本 VM）**：`RUNE_CPU_FIRST=only`/CPU 渲染档编辑区打字 5.0ms p50 / 7.7ms p98；find-input p98 22ms、palette-input p98 26ms（均 `cause=queued`）。仅开玻璃（`LIDITOR_GLASS=on`）时 `Ctrl+F` 后加载 `libvulkan_lvp.so` 并接管：首键 817ms（queue_wait 407 + encode 408）、后续 62/56ms encode。门控后默认配置（`glass_effects=true`、无 `LIDITOR_GLASS`、无 VK 环境变量、`RUNE_CPU_FIRST=auto`）：diag 显示 `renderer cpu=true` 且无切回 GPU；编辑区打字 p50 7.6ms / p98 11.1ms，find-input p98 23.2ms、palette-input p98 24.9ms（encode 1.4–12ms，无接管）。
- **手感基线 `tests/feel.py` + `perf` feature**：`liditor-app` 新增 `perf = ["rune/frame-profile"]`；feel.py 用无头 `--script` 跑 `startup / typing / navigation / overlays` 四场景，解析 `RUNE_FRAME_LOG` 的逐帧 `update_ms`、六相位 CPU、commits/CommitWhy，门槛：暖帧 update p95 ≤16.7ms、max ≤60ms、暖帧 commits ≤ max(4, 2×事件数)。release+perf 实测：startup 冷 43.9ms / 暖 p95 0.79ms；typing 冷 45.7ms / 暖 p50 0.48 / p95 10.3 / max 17.2ms（13 commits）；navigation p95 7.1 / max 11.4ms；overlays p95 6.4 / max 27.7ms，四场景全过。
- **回归**：`glass effects toggle filters settings and persists off`、`surface style chips switch to classic and persist`、`settings modules overview toggles modules and persists` 冒烟全过；单测全量见提交；README/ARCHITECTURE 同步（移除 12 帧滑窗描述，补 `--features perf` + `tests/feel.py` 用法）。
- **说明**：`rune-target/release/liditor-perf` 为 perf 构建（含 tooling/frame-profile），供 feel.py 使用；`rune-target/release/liditor` 仍为无 perf 的便携构建。后续 P1：`memo` 静态 chrome、异步 `scan_files`、大工作区/树虚拟化、`--trace` 无位移断言与多尺寸矩阵。

### 第二十五批：启动字体后台发现 + 控件的无位移/多尺寸契约 + 大文档实测

- **启动**：`discover_local_fonts()`（`fc-list`/`reg query` 子进程）移出 `init` 关键路径——`setup` 里起后台线程发现并通过 `local_fonts_rx` + `Waker` 回传，`poll` 收到后填充 `local_fonts` 并触发重绘；`init` 末尾新增 `--diag` 阶段日志 `init scan/prep/build/total ... fonts=deferred`。本机 release 实测 `init scan=0.5ms prep=0.5ms build=0.7ms total=0.9ms`（字体发现约 10ms 已移出；启动仍受事件循环/首帧主导，`renderer cpu=true` 在 ~0.06s）。冒烟 `font settings show custom primary fallback and local fonts` 通过（32.9s）。
- **控件无位移 / 多尺寸契约 `tests/layout.py`**：解析 Rune `--trace`（`m` 新元素路径、`e` 每帧几何变更 rect，单位 pt）。6 条用例全过：切预览三次时顶栏 `menu-file/toggle-preview/settings-toggle` 与 `tab-0/new-tab` 矩形唯一不变；输入首字变脏时 `tab-0/close-0/new-tab` 宽度不动（脏点槽预留生效）；打开查找（`find-panel`）与设置抽屉（`settings`/`set-cat-all`/`settings-close`）不移动顶栏；900×600 与 1320×880 下上述锚点均在视口内。可在改 UI 后直接重跑防"按钮乱跳"。
- **实测结论（调整原 P1 计划）**：
  - 暖帧键入 commit 仅约 **2ms**（`RUNE_COMMIT_BUDGET_MS=1.5`：view 0.7–0.9、layout 0.7–0.8、text 0.6、apply 0.1），静态 chrome 用 `memo` 的收益不足 1ms 且需维护易漏的版本哈希，暂不引入；后续如工作区很大再针对侧栏做。
  - `scan_files` 本机 0.5ms，不值得改异步；真正占启动的是 Rune 事件循环/首帧初始化（~40ms）。
  - **大文档已知限制**：500KB/5200 行 `.rs` 键入 commit 约 200–247ms（`text_cpu` ~73ms/键、layout ~67–75ms），视图 CPU 7–10ms；根因是 Rune `TextSystem::layout_blocks` 以整段文本为缓存键，任何编辑重排整个 `TextEdit`（Rune `research/27-long-note-editing.md` 已记录，200KB 在 M4 Pro 约 46ms）。需上游按段复合布局或 Liditor 大文件模式，已写入研究文档待跟进。
- 测试：`tests/layout.py` 6/6 PASS；单测沿用 106 条；触达文件 `app.rs`（init/setup/poll/字段）、README、NOTES、私有测试文档/研究文档。

### 验证记录（2026-12-17 凌晨）：CI + 全量冒烟 + 最新代码基线复测

- **CI**：`d2d1ce0`（P0）与 `43ea37f`（P1）在 `main` 与 `v0.3-refactor` 的 Linux+Windows CI 均 success。
- **全量冒烟**：`python3 tests/smoke.py <debug/liditor> --fast` → **105/105 通过**（3729.7s，8 条 pyright 用例因环境未安装 pyright-langserver 跳过）；0 失败。
- **最新代码（`43ea37f`）release+perf 复测**：
  - `tests/feel.py` 四场景全过：startup 冷 44.55ms / 暖 p95 0.52ms；typing 冷 40.41 / 暖 p50 0.45 / p95 5.98 / max 6.56ms（13 commits）；navigation p95 5.48 / max 9.17ms；overlays p95 4.84 / max 12.89ms。
  - `tests/layout.py` 6/6 PASS。
- 单测 106 全过；`rune-target/release/liditor` 为最新无 perf 构建，`rune-target/release/liditor-perf` 为最新 perf 构建（供 feel.py；`cargo build --release -p liditor-app --features perf`）。

### 第二十六批：保存末尾换行 + 标签双击关闭 + 命令面板双语副标题 + 文件树排序/大小

- **保存时末尾补换行**：`Config.insert_final_newline`（默认 false）；`liditor-core::text::ensure_final_newline`（空文本/已有换行返回 None，否则追加 `\n`）；`App::save_path` 在 trim 之后应用并同步缓冲（`replace_active_text`）；设置编辑器「保存时末尾补换行」`set-final-newline`（持久化 `insert_final_newline`）。单测断言（config 解析 + text helper）。
- **标签双击关闭**：`views/shell.rs` 的标签元素新增 `.on_double_press(|s| s.close(i))`（与单击激活/拖拽排序并存）；冒烟 `double-clicking a tab closes it`：Ctrl+N 新开标签后双击 `tab-0` 关闭 alpha.md，剩 1 个标签（树中 `"role": "tab"` 4→2，每个标签两处）。
- **命令面板双语副标题**：`palette_row` 改为 `(label, alt, sub)` 布局——中文界面在中文命令名后以弱化色显示英文名（英文界面反之），右侧仍是分组·快捷键；文件/符号/行模式 alt 为空保持原样；冒烟 `command palette shows bilingual command subtitles`（搜“关闭标签”显示“关闭标签页 / Close Tab”）。
- **文件树排序与大小**：`Config.tree_sort: TreeSort::{Name,Modified}`（默认 name）与 `tree_details: bool`；`files::sort_tree_entries`（目录优先，名称升序或 mtime 降序+名称兜底）、`files::size_label`（B/KB/MB）；`tree_dir` 使用并可选在文件名右侧显示大小；设置编辑器顶部新增 `set-tree-sort`（名称/修改时间切换）与 `set-tree-details` 开关，持久化 `tree_sort`/`tree_details`。冒烟 `file tree sort and size details persist`（data.json 显示 `9 B`，配置写入 `tree_details = "true"`、`tree_sort = "modified"`）。
- 回归：`settings search filters sections live`、`tab width stepper increments and persists`、`move tab left reorders open tabs`、`pin tab marks the tab in the strip`、`reopen closed tab restores it with Ctrl+Shift+T`、`quick open shows a hit count and relative paths`、`editor context menu runs command palette` 均 PASS；`tests/layout.py` 6/6 PASS；全量单测 106 全过。
- 说明：设置编辑器卡片行顺序调整为 `换行/Vim → 文件树排序/大小 → 制表符 → 自动保存 → 清空行尾/末尾换行 → 参考线/空白`，保证 600×420 首屏可点。Winc 清单对应项已更新（自动格式化、标签上限、完整文件名等仍待做）。

### 第二十七批：v0.4.0 发布准备 + 截图联系表复核

- 版本：workspace `Cargo.toml` 0.4.0-dev → **0.4.0**（`Cargo.lock` 同步）；README 当前状态/功能/已知限制标题改为 0.4.0。
- 发布工作流 `.github/workflows/release-portable.yml`：`VERSION: "0.4.0"`、名称 `Liditor 0.4.0 — portable`、`prerelease: false`、发布说明重写为 0.3.0-alpha 以来全部亮点（界面/跟随系统/开始页/渲染与 CPU-first/编辑/Markdown 四视图/Git hunk 与分支/LSP/设置/测试与已知限制）；`.release-trigger` 同步为 0.4.0 说明。推送触发 Linux+Windows 便携包构建与 GitHub Release `v0.4.0`。
- 截图联系表复核（`liditor-perf --size 800x520 --scale 1 --script --at 1.45 --out --every 3 --cols 6 --strip`，约 16s）：命令面板双语副标题行排版正常（`关闭标签页 Close Tab … 文件 · Ctrl+W`，6 个结果/高亮行清晰）；设置「编辑器」分类 600/800 宽下新行全部首屏可见（行为/Vim、文件树排序/大小、制表符步进、自动保存、清空行尾/末尾换行、参考线与空白），无裁切；顶栏/标签/侧栏/面包屑/状态栏对齐正常。`tests/layout.py` 6/6 已过。
- 重建 `rune-target/release/liditor` 与 `liditor-perf` 为 0.4.0 版本；单测 106 全过；新增 4 条冒烟与 7 条回归 PASS。

### v0.4.0 发布记录（2026-12-17）

- GitHub Release **v0.4.0** 已发布（非 prerelease）：`Liditor 0.4.0 — portable`，资产 `liditor-0.4.0-windows-x64-portable.zip`（17.5MB）、`liditor-0.4.0-linux-x86_64-portable.tar.gz`（22.3MB）、`SHA256SUMS.txt`；由 `release-portable` 工作流（main 9m25s、v0.3-refactor 12m7s）成功发布；`chore: release v0.4.0 portable builds`（`e107cff`）双分支 CI 绿。
- 资产校验：`sha256sum -c SHA256SUMS.txt` Linux 包通过；解压后在本机 X11 启动便携二进制，`diag.log` 显示 `Liditor 0.4.0`、`init total=0.5ms`、`renderer cpu=true`（发布构建不带 `--tree/--script` 工具，交互用，无头测试请用 debug/perf 构建）。
- 手感审计：生成深/浅两套 800×520 交互联系表（palette 双语副标题 + 设置编辑器分类），逐帧复核通过，记录见私有 `docs/手感审计-2026-12-17.md`（图在 `docs/images/`，均不入库）；`docs/windows-verification.md` 新增「9. 0.4.0 quick pass」10 分钟真机清单（`--diag`、WARP 玻璃门控、跟随系统、开始页、按钮无位移、标题栏、新保存/文件树选项、palette 双语/标签双击、Git hunk/分支）。
- 待用户真机执行：Windows 便携包实机 10 分钟清单 + 30 秒 `--diag` 黑匣子；后续功能项（保存时自动格式化、标签上限/完整文件名、Git 行级暂存、提交历史图线/分页、大文件策略）。

### 第二十八批：便携版 `data/` 数据目录（v0.4.1）

- **核心路径解析**（`liditor-core/src/config.rs`）：新增 `portable_data_dir()`——`LIDITOR_DATA`/`EDITOR_DATA` 优先，否则检查可执行文件旁的 `data/` 目录是否存在；`config_path()` → `<data>/config.toml`、`state_file()` → `<data>/state/session.json`（主题目录、backups、history、默认 `diag.log` 均由这两个根派生，自动落在 `data/` 内）。便携模式下 `Config::load` 与 `restore_session` 不再回退读取 0.2.x 用户目录文件（`legacy_fallback_allowed()`）；`LIDITOR_CONFIG`/`LIDITOR_STATE` 仍可单独覆盖。无 `data/` 时行为不变（用户目录模式）。
- **打包**：`scripts/package-portable.ps1` / `.sh` 生成 `data/README.txt` 说明目录并放在可执行文件旁；归档内 README 更新「Portable data」行为说明。Linux 0.4.1 本地打包校验含 `data/README.txt`。
- **测试**：`config::tests::portable_data_dir_paths_and_overrides`（core 55）；全量单测 107 全过。临时目录集成验证：
  - 便携模式（exe 旁 `data/`、伪造 `HOME`、无 `LIDITOR_*` 环境变量）→ `data/config.toml`（设置切换写入 `style = "classic"`）、`data/state/session.json`、`data/state/diag.log` 全部生成，伪造 HOME 内 0 个文件；
  - 无 `data/` 对照组 → 文件落在 `HOME/.config/liditor/config.toml`、`HOME/.local/state/liditor/{session.json,diag.log}`，exe 旁无数据。
- 发布：`Cargo.toml`/README 0.4.1、release 工作流 `VERSION 0.4.1` 与说明（New in 0.4.1 便携数据目录）、`.release-trigger` 更新；`docs/windows-verification.md` §9 第 1 条改为「Launch + portable data + diag」核对 `data\` 内文件与用户目录无写入。推送触发 `v0.4.1` 便携包发布。

### 验证记录（2026-12-17 上午）：pyright 安装 + 8 条 LSP 冒烟 + v0.4.1 发布

- **pyright**：`npm install --prefix ~/lsp pyright`（pyright 1.1.414，`~/lsp/node_modules/.bin/pyright-langserver`，无需 sudo）；README 补充安装方式（脚本自动查找 PATH 或 `~/lsp/node_modules/.bin`，去掉 `--fast` 即连同 8 条 LSP 用例运行）。
- **8 条 pyright 冒烟**：7 条直接通过（problems panel/F8 130.1s、状态栏与 gutter 诊断 124.5s、F12 115.4s、Alt+Left 105.0s、Ctrl+K 悬停 111.3s、lsp off 55.6s、增量 didChange 123.3s）；`Ctrl+Space lists the file's names as completions` 首次失败——完成条目名称现在带类型后缀（`__name__ v`，函数为 `greet ƒ`），测试仍按精确 `__name__` 断言（旧用例在 pyright 缺席期间未更新）。改为正则匹配 `"key": "completion-0",\s*"name": "__name__` 后通过（123.3s）。**8/8 通过**。
- **v0.4.1 发布**：`1b4cc82` 双分支 CI 绿；`release-portable` 双分支成功（main 12m27s、v0.3-refactor 11m28s）→ GitHub Release **v0.4.1**（`Liditor 0.4.1 — portable`）已发布，资产 `liditor-0.4.1-linux-x86_64-portable.tar.gz`（22.3MB）、`liditor-0.4.1-windows-x64-portable.zip`（17.5MB）、`SHA256SUMS.txt`；本地下载 Linux 包校验和通过，归档含 `data/README.txt` 与更新后的便携说明。

### 第二十九批：保存时自动格式化（外部格式化器）+ Markdown 保留行尾空格

- **保存时自动格式化**：`Config.format_on_save`（默认 false）；`App::save_path` 在写入前若开启且缓冲已有路径，调用 `external_format_document()`（rustfmt / ruff / black / gofmt / prettier / clang-format）；格式化成功则写入格式化后的文本，缺失/不支持/失败时仅更新提示并照常保存（不阻塞）；随后仍按顺序应用 `trim_on_save` 与 `insert_final_newline`。设置编辑器「保存时自动格式化（外部格式化器）」`set-format-save`（与自动保存在同一行两列，持久化 `format_on_save`）。
- **Markdown 行尾**：`trim_on_save` 对 Markdown（`lang == "markdown"` 或 `.md/.markdown`）跳过，保留两空格硬换行；普通文件仍修剪。
- **测试**：新增冒烟 3 条均 PASS——`format on save runs the external formatter before writing`（messy.rs 保存后磁盘为 `let x = 1;`，27.7s）、`trim on save leaves Markdown hard breaks intact`（28.8s）、`trim on save trims trailing spaces in regular files`（27.2s）；回归 `file tree sort and size details persist` PASS（46.2s）、`layout.py` 6/6 PASS、单测 107 全过（core 55）。冒烟总数 112 fast + 8 pyright = 120。
- 说明：LSP 的 `textDocument/formatting` 异步保存路径未接入 `format_on_save`（当前按 Winc 清单先用外部格式化器；后续如需可基于 `pending_format_save` 扩展）。

### 第三十批：编辑区 Ctrl+滚轮缩放

- `views/mod.rs` 的 `editor_col` 增加 `on_wheel`：仅当 `ev.mods.primary()`（Linux/Windows 为 Ctrl，macOS 为 ⌘）时消费滚轮并按 `dy` 方向调整 `s.zoom`（±0.1，范围 0.7–2.0，写入 `config.toml` 的 `zoom`）；未按主修饰键返回 `false`，普通滚动/平移照旧交给 Rune 滚动视图。
- 冒烟新增 `Ctrl+wheel zooms the editor and persists`（20.9s，PASS）：向 `editor` 元素发送 `wheel dy=-100 cmd=true`，随后 `Ctrl+,` 打开设置，校验 `zoom = "1.10"` 与界面 `110%`。单测 107 仍全过（本轮未改核心逻辑）。

### 修补（第三十批后）：format_on_save 仅对已修改缓冲生效

- `save_path` 的 `format_on_save` 增加 `doc.dirty` 条件：对干净文件按 Ctrl+S 不再触发外部格式化器（避免无意义重写/耗时；保持保存无变更行为）。冒烟 `format on save runs the external formatter before writing` 改为先键入换行使缓冲变脏再保存，仍 PASS（28.4s）。

### 第三十一批（关键修复）：ui_density / zoom 下编辑区底部空白带

- **根因**：`Cx::window_size()` 返回的是「窗口尺寸 ÷ 上一次提交的 zoom」（首帧才是未缩放值），`views::view` 又除以 `scale`，导致视图把可用高度/宽度多缩了一次：`pane_h` 按 `1/scale` 变小，CodeEditor 内部滚动视口比编辑列矮一大截（在 1320×880、密度 1.16 下滚动态 533.98 vs 编辑区 644.62 视图点；Windows 密度 1.32 + 125% DPI 下就是截图里约 190px 的编辑区底部空白），`view_w` 也被低估（查找条/分栏宽度偏差）。首帧无缩放所以 600×420 冒烟从未暴露。
- **修复**：`App` 新增 `view_scale: Cell<f32>`（初始 1.0）记录上一帧应用的 `zoom*density`；`views::view` 开头用 `cx.window_size() * prev` 恢复真实窗口点尺寸，再用真实宽度算 `density_scale` 与新 `scale`、写回 `view_scale` 并 `cx.zoom(scale)`；`pane_h = view_h - chrome`（去掉多余的 `-6.0`），编辑视口恰好铺到状态栏。
- **回归**：`tests/layout.py` 的 900×600 与 1320×880 用例新增 `same_bottom`：`editor/scroll-scroll-area` 底边必须等于 `editor` 与 `sidebar` 底边（取动画结束后的最终矩形，不把设置抽屉滑入时的宽度动画算作位移）；旧代码在 1320×880 下滚动视口底边比编辑区短 110.6pt，会被直接判失败。修复后 trace 中 scroll-scroll-area 高度 = 644.62 = editor 高度，`layout.py` 6/6 PASS。

### 第三十二批（UI 重构）：VSCode/Winc 式页面结构 + 玻璃设置弹窗 + 小地图（Rune 补丁 0006）

- **页面结构**：标签栏从「全窗口横贯」移入编辑区列顶部（侧栏右侧），侧栏从顶栏下方贯通到状态栏；顶栏左侧新增侧栏切换图标，右侧仅保留一个低对比度设置齿轮（移除旧「预览 / 设置」大胶囊按钮；预览仍可用 `Ctrl+E`、视图菜单、Markdown 视图图标组）。侧栏宽度可拖动（`sidebar-resize` 手柄，`sidebar_width` 持久化，170–460pt），`Ctrl+B`/图标可折叠。
- **侧栏与文件树重做**：平铺可见行（统一 22px 行高、每级 12pt 缩进、无嵌套 col 缝隙），SVG 图标：折叠箭头 + 文件夹（收起/展开）+ 文件类型（FILE_CODE/FILE_TEXT/FILE_IMAGE 按语言配色，替换字母方块）；头部为工作区名/计数 + 6 个图标按钮（新建文件/新建文件夹/重命名/删除/全部折叠/过滤切换，均有可访问名称）；过滤输入框默认隐藏、由按钮/「过滤文件」命令打开；空工作区直接给出「打开文件夹 / 打开文件 / 新建文件」按钮；单击文件预览（斜体标签、再次单击替换），双击固定为普通标签。
- **标签与分栏**：预览标签为斜体，去掉了 ◌/◆ 前缀；标签条右侧新增「向右拆分 `split-right-btn` / 向下拆分 `split-down-btn`」与新建标签图标；`SplitAxis::{Right,Down}` + `split_frac` 支持左右/上下分栏，第二分栏带文件头（点击切换焦点/× 关闭）、可拖拽分隔条 `split-divider`；命令与视图菜单新增「向右拆分编辑器 / 向下拆分编辑器 / 关闭分屏」。
- **设置弹窗**：移除右侧 344px 抽屉，改为居中模态对话框（`settings` 绝对定位、自适应 420–760×340–640、背景 `settings-scrim` 点击关闭）；现代+磨砂时使用半透明 + `backdrop_blur` + 连续圆角 + 柔影；保留全部既有键位。
- **状态栏精简（VSCode 风格）**：左侧问题计数（`N 错误 M 警告`，点击切换问题面板）+ 分支 + 提示；右侧行列（含选区数）、空格缩进（点击进设置编辑器页）、编码、EOL、BOM、只读、语言；移除主题名/字符词数/长错误消息与 LSP 杂项（错误改由计数+问题面板承载）。
- **顶栏菜单/弹窗**：菜单按钮 hover/打开、菜单项、标签、按钮统一 `.motion(Spring::NONE)`，菜单面板 `instant_changes()`，切换更迅速；菜单/模态/设置/查找的毛玻璃保持一致。
- **代码小地图**：Rune 补丁 `0006-code-editor-scroll-offset-callback.patch`（CodeEditor 新增 `on_vertical_scroll(offset,max,viewport)`，内部滚动 `on_scroll_offset` 上报，不触发 view 重建）+ `editor::minimap`（右侧 74pt，自适应采样横条、当前行强调色、Live 绑定视口指示器同帧跟随滚动；`show_minimap` 默认开，>512KB 文档或编辑区 <520pt 隐藏；设置编辑器分类可关）。
- **测试**：新增冒烟 `double-click opens an explorer file as a pinned tab`、`single-click explorer previews replace each other`、`split down opens a bottom pane`、`sidebar toggle icon hides and shows the explorer`；更新受影响断言（状态栏文案/主题名改用 `session.json` 校验、标签固定去掉 ◆、过滤命令自动展开过滤框）；`layout.py` 锚点更新为 `sidebar-toggle` 并新增 `minimap` 锚点，6/6 PASS；回归子集（菜单、查找、快速打开、Markdown 图标组、移动/重开/双击关闭标签、右键菜单、分屏左右/上下、设置各分类、主题/颜色模式、文件树过滤/排序/大小、保存格式化/换行、Ctrl+滚轮）全部 PASS；单测 107 全过；liditor-app 编译零警告。

### 修补（第三十二批后）：CI 冒烟适配精简状态栏

- 恢复两处必要状态信息：Vim 模式标签（仅 `vim` 开启时显示 `NORMAL/INSERT/VISUAL`）与多光标计数（>1 时显示 `N 光标`）；标签脏点增加无障碍标签 `已修改/modified`；`Alt+Z` 切换换行时持久化 `wrap`。
- 更新冒烟断言以适配新状态栏/布局：主题名改用 `session.json` 校验、Rust 诊断打开问题面板校验 `fakelsp:rs` 与 `1 错误 0 警告`、C++/JSON LSP 打开问题面板校验 `fakelsp:*`、配置文件用例改为校验状态语言 `toml`、SCM 历史用真实文案 `init — Smoke`、列选择拖拽坐标随侧栏加宽右移 27px。
- 本地复跑 12 条原失败用例全部 PASS。

### 第三十三批：v0.4.2 版本与发布准备

- CI 确认：`54a4279` 的 main（50035807032）与 v0.3-refactor（50035807339）双绿，Linux 作业含无 pyright 回归 + pyright LSP 用例，Windows 单元测试通过（Rune 补丁 0006 在 Windows 构建无问题）。
- 版本递增到 `0.4.2`：`Cargo.toml` 工作区版本、`Cargo.lock` 五个 liditor crate、`.github/workflows/release-portable.yml` 的 `VERSION` 与发布说明（New in 0.4.2：页面外壳、文件树、标签/分栏、玻璃设置弹窗、小地图、状态栏、空白带修复、保存格式化/Markdown 行尾/Ctrl+滚轮缩放；补丁 0001–0006）、`.release-trigger`。
- 文档同步：README（当前状态 0.4.2、功能、标签与分栏、小地图、状态栏、设置中心改成模态、已知限制）、`docs/ARCHITECTURE.md`（视图模块地图）、`docs/windows-verification.md`（§10 0.4.2 十分钟清单、diag 版本）；私有文档 `docs/测试文档.md` §37、`docs/升级计划-Liditor-v0.3-v1.0.md` §22。

### v0.4.2 发布与核验（2026-12-17 下午）

- 推送 `bc83b8f`（`chore: release v0.4.2 portable builds`，两分支）：`ci` 两分支绿（main 50037997904 / v0.3-refactor 50037998770）；`release-portable` 两分支成功（main 50037997965 8m25s / v0.3-refactor 50037998789 11m8s）→ GitHub Release **v0.4.2**（`Liditor 0.4.2 — portable`，非预发布）已发布：`liditor-0.4.2-linux-x86_64-portable.tar.gz`（22.3MB）、`liditor-0.4.2-windows-x64-portable.zip`（17.5MB）、`SHA256SUMS.txt`。
- Linux 包本地核验：SHA256 与 `SHA256SUMS.txt` 一致（`51c8c568…`）；归档含 `liditor`、`README.txt`、`LICENSE.txt`、`setup-env.sh`、`data/README.txt`；解包后以 `LIDITOR_DATA=$PWD/data LIDITOR_DIAG=1` 启动，`diag.log` 首行 `=== Liditor 0.4.2 diag session`、`startup … style=Modern glass_effects=true glass_degraded=true`、`renderer cpu=true`，配置/会话仅写入包内 `data/state/`。
- 本地冒烟：在软件 Vulkan 虚拟机上完整 `smoke.py --fast` 单条耗时大（20 余条已跑均为 PASS，0 FAIL，含 8 条 pyright SKIP），未跑完即停止；完整 109 条 fast 回归由 CI 承担（`bc83b8f` 与 `54a4279` 均绿）。
- 待办：等用户在 Windows 上按 `docs/windows-verification.md` §10 复验 v0.4.2（新 UI、空白带、玻璃设置弹窗、小地图、分栏、预览/固定标签、状态栏）并继续收集细节反馈。

### 第三十四批：Windows 0.4.2 反馈整改（手感/布局/折叠/玻璃/弹层）

- **折叠展开修复（根因）**：`liditor-editor/src/folding.rs` 的 `fold_replacements` 把 header 行算成 `partition_point - 2`（应 −1），首行折叠靠 `saturating_sub` 掩盖，任何非首行折叠都会吞掉 header 行、把「 …」挪到上一行并让折叠箭头（`fold-<line>`）消失，导致“收起后展不开”。改为 −1 并新增单测 `fold_starting_after_the_first_line_keeps_its_header`；冒烟新增 `folded block keeps its unfold arrow below the first line`、`folded block below the first line expands again`。
- **标签与空状态**：允许关闭最后一个标签（去掉 `docs.len() <= 1` 拦截）；无文档时显示 Liditor 开始/空状态页（大 logo、版本、`所有标签页已关闭` 提示、设置/新建/打开文件/打开文件夹/转到文件/转到行/查找/命令面板、最近工作区），`Ctrl+N` 回到编辑器。冒烟：`closing the last tab shows the empty Liditor surface`、`new file from the empty surface opens an editor tab`。
- **标签栏去割裂**：标签改为满高贴边（无圆角胶囊与左/上空隙），激活标签用编辑器底色 + 顶部 2pt 强调条，标签列 0 间距，标签栏右侧承载 Markdown 视图图标组（仅 Markdown 文件显示）、新建标签、向右/向下拆分。
- **Markdown 模式串文件修复**：`views::view` 仅在当前文档是 Markdown 时应用 `Preview/Live/Split`，源码文件始终走 `Source` 编辑器；冒烟 `C sources stay in the code editor even when Markdown mode is preview`。
- **侧栏开关移位**：顶栏移除侧栏按钮（左上角只留 logo + 菜单）；新增最左 36pt 活动栏（`activity-rail`：资源管理器/大纲/Git，`rail-explorer`/`rail-outline`/`rail-scm`），侧栏头部右端加 `sidebar-toggle` 收起按钮；侧栏关闭后由活动栏重新打开。顶栏 `menu_x`/布局去掉 `SIDEBAR_BTN_W`；烟测更新/新增 2 条（收起后仅剩活动栏；活动栏重开侧栏）。
- **设置弹窗重做**：两栏偏好设置窗口——左栏（品牌 + 搜索框 + 6 个分类导航 `set-cat-*` 带图标/强调条 + config.toml 提示），右栏（当前分类标题 + 关闭 + 卡片滚动区）；宽 520–880 / 高 360–680；`Ctrl+,` 或齿轮打开时聚焦搜索框。外观分类新增 `set-vsync`（`vsync` 配置，ON=跟随显示器 60/120Hz，OFF=不限帧率；`main.rs` 启动读取 `Config::load().vsync` 传给 `App::vsync`；提示重启生效）。冒烟 `vsync toggle is searchable in settings and persists`。
- **状态栏精简与稳定**：语言、编码、EOL、BOM、缩进、行列、只读、多光标等改成定宽槽（语言槽 88pt，不再因 `C`/`markdown`/`纯文本` 长度左右弹动）；移除面包屑行，文件路径改为状态栏左侧可点击 `status-path`（`工作区 › 路径 › 符号`），点开 `path-menu` 弹层：可点击的路径段 `path-crumb-*`（文件夹/工作区 → 在资源管理器中展开显示；文件 → 显示）、符号 `path-sym-*`（跳到 Outline 行）、`path-copy`/`path-copy-rel`（`Tx::copy` 复制并提示）、`path-reveal`、`path-quick-open`；Esc/点空白关闭。冒烟 2 条（打开弹层与 Esc 关闭）。
- **浮动玻璃弹层**：`locations`（查找引用）、`peek`、`code_actions`、`palette`、项目搜索、goto/ex/save-as/fs/rename/encoding、Git 提交/放弃、分支、历史、键位页全部改为浮在编辑器之上的卡片（`floating_layer`：`scrim_soft` 浅遮罩 + 居中靠上玻璃卡片，编辑器在背后仍可见；点遮罩或 Esc 关闭），不再整页替换；列表高度随窗口与条目数自适应；`modal_card`/菜单面板/路径弹层/设置弹窗玻璃化加强（alpha 0.68–0.74 + `backdrop_blur ×1.3–1.45` + 高光描边 + 顶部 `glass_sheen` 渐变）。
- **玻璃默认与可见度**：`glass_effects` 默认全平台 `true`（CPU 渲染仍由 `glass_on()` 每帧门控自动停用，硬件 GPU 接管即恢复）；极光氛围三层径向渐变加强（accent 0.42/control 0.30/success 0.16 暗色）；菜单项 hover 改为 `accent.alpha(0.14)`，顶栏/菜单面板/标签栏在玻璃模式下半透明 + 模糊。
- **文件图标**：`file_badge` 改为 16px 彩色字符徽章（C 蓝 / H 青 / C+ 品红 / H+ 紫 / Py 绿 / Rs 橙 / Js 黄 / Ts 蓝 / Go 青 / Ja 红 / C# 紫 / Sh 绿 / Md 蓝 / {} 琥珀 / Tm 橙 / Ym 红 / CM 青 / Tx 灰 / 图片 SVG 等约 35 类，未知用灰色 Fl），颜色用 `oklcha` 按深浅主题调亮度。
- **悬停提示**：为图标按钮全面加 Rune `El::help(...)`（侧栏 6 工具按钮、活动栏、收起侧栏、设置齿轮 `设置 (Ctrl+,)`、新建/拆分标签、标签关闭、Markdown 视图、分栏关闭、查找上/下/关闭、路径按钮等），悬停约 0.5s 由 Rune 自绘 tooltip。
- **查找/导航交互**：浮动列表行加 hover 反馈；`dismiss_overlay()` 统一关闭瞬时弹层；Esc 关闭路径弹层/设置/分支；设置打开聚焦搜索。
- 测试：单测 108（core 55 + lsp 15 + editor 15 + ui 11 + app 12；新增 folding 回归 1）；`layout.py` 6/6；新增冒烟 8 条 + 更新 3 条（侧栏 2 条、坐标 2 条、设置命名 1 条）；定向回归 35+ 条全部 PASS；截图复核（main/settings/path/empty/glass-settings/locations）。

### 修补（第三十四批后）：CI 两处冒烟失败 + v0.4.3 发布准备

- CI `95b8240` 失败 2 条（Linux fast 回归）：`LSP references list jumps to the chosen site`、`source control stages a file and commits it`；根因与修复：
  - 浮动列表（locations/code_actions/branches/history/peek）悬在仍挂载的编辑器上时，焦点仍在编辑框 `input`，Down/Enter 被编辑框吃掉（Enter 往缓冲写入换行）。`poll` 中当上述列表打开且 `tx.focus_within("editor")` 时调用 `tx.blur()`，让按键回到窗口 `on_key`；本地复跑通过（并用 lightweight references 回归验证）。
  - 状态栏定宽槽在 600pt 窄窗把左侧提示挤没：槽宽收窄为 行列 92 / 缩进 60 / 编码 62 / EOL 36 / BOM 50 / 语言 72，左侧 `note` 不再截断，路径芯片 `grow(1)+min_w(0)+truncate` 让位。
  - 侧栏 SCM 提交框与浮动提交弹窗共用 `s.git_commit` 且 key 重名（`git-commit-input`），两个 text_input 同时挂载导致输入丢失/焦点丢失：侧栏 key 改 `scm-commit-input`，`git_prompt` 打开时侧栏输入框改为只读占位（不挂载第二个编辑框）；本地复跑通过。
- 本地验证：单测 95+K (core 55 / lsp 15 / editor 15 / ui 11 / app 12 = 108) 全过；`layout.py` 6/6；三条受影响冒烟全部 PASS。
- v0.4.3 发布准备：`Cargo.toml`/`Cargo.lock` 0.4.3、release 工作流 `VERSION 0.4.3` 与 New in 0.4.3 说明（折叠修复、空状态页、贴边标签、活动栏、两栏设置+vsync、状态栏路径弹层、浮动玻璃弹层、文件徽章、tooltip、玻璃默认开启等，测试数 108 单测/122 冒烟）、`.release-trigger`、README（当前状态/功能/配置示例 `vsync`/已知限制）、`docs/windows-verification.md` §11 0.4.3 八分钟清单。

### v0.4.3 发布与核验（2026-12-17 晚）

- `1de7a8a`（`chore: release v0.4.3 portable builds`）推送两分支：`ci` 两分支绿（main 50061347679 11m19s / v0.3-refactor 50061345838 7m40s），`release-portable` 两分支成功（main 50061347803 7m59s / v0.3-refactor 50061346011 9m39s）→ GitHub Release **v0.4.3**（`Liditor 0.4.3 — portable`）已发布。
- 资产：`liditor-0.4.3-windows-x64-portable.zip`（17.6MB）、`liditor-0.4.3-linux-x86_64-portable.tar.gz`（22.4MB）、`SHA256SUMS.txt`；Linux 包下载后 SHA256 校验通过，归档含 `data/README.txt`、`README.txt`、`LICENSE.txt`、`setup-env.sh`。
- 本轮内容：折叠展开根因修复、关闭最后标签空状态页、贴边标签栏、C 文件不再进 Markdown 模式、活动栏+侧栏头收起、两栏设置+vsync、状态栏定宽与可点击路径弹层、浮动玻璃弹层（引用/Peek/面板/搜索/提示）、35+ 彩色语言徽章、图标按钮 tooltip、玻璃默认开启与加强；CI 修复（浮动列表打开时 blur 编辑器焦点、侧栏提交框条件渲染）。
- 待办：等用户在 Windows 按 `docs/windows-verification.md` §11 复验 v0.4.3 并继续反馈（Vim 子集待后续细化）；`feel.py` 基线在 0.4.3 release 上重测；课程交付物同步。

### 第三十五批：让玻璃可见（v0.4.4，Windows 11 Desktop Acrylic + 界面内玻璃大改）

- **Windows 11 系统亚克力背景**：`main.rs` 在 Windows + 现代风格 + `glass_effects` + `window_backdrop`（新配置默认 true）时请求 `WindowOptions { transparent: true }` + `WindowBackdrop::Acrylic`（Rune 内置透明 DirectComposition 窗口 + `DWMWA_SYSTEMBACKDROP_TYPE`）；DWM 接受时 `Cx::window_backdrop().is_active()` 为真，`views::view` 设置 `App.os_glass`（并 diag `window backdrop os_glass=...`），否则（Win10/WARP/X11/无头）自动回退到不透明界面内玻璃；`LIDITOR_WINDOW_BACKDROP=off` 可临时关闭请求；设置外观新增 `set-window-backdrop` 开关与 `窗口亚克力背景：已生效` 状态行（i18n 三键）。
- **界面内玻璃加强**：所有表面大幅降低不透明度并区分 `os_glass`（有系统亚克力时更透）：顶栏 0.42/0.24、侧栏 0.42/0.28、活动栏 0.40/0.22、标签栏 0.42/0.20、编辑器 0.66/0.58、状态栏 0.72/0.34、菜单与路径弹层 0.64/0.54、`modal_card` 0.66/0.56、设置面板 0.60/0.46、设置左栏 0.26/0.20、查找条 0.62/0.50；`backdrop_blur` 提高到 30–37σ（×1.35–1.7）；`glass_sheen` 顶部高光提高（暗 0.18/亮 0.32）；极光改为四层（accent/control/success/warning，亮暗分别加强，`os_glass` 时 ambient-a 基底透明让亚克力透出）；`views/mod.rs` 新增 `LIDITOR_PREVIEW_OS_GLASS=1` 仅用于无头截图预览。
- 截图复核：强制玻璃 1000×700 主窗口与设置弹窗（`LIDITOR_GLASS=on LIDITOR_PREVIEW_OS_GLASS=1`）明显可见：顶栏/侧栏/标签栏/活动栏透出极光色，设置弹窗左栏与卡片半透明可见背后侧栏，路径弹层半透明。
- 测试：config 单测新增 `window_backdrop` 解析断言；冒烟新增 `window acrylic backdrop toggle is searchable in settings and persists`（38.5s PASS）；`vsync toggle`、`settings search filters` 回归 PASS；单测 108（core 55 等）。发布准备：版本 0.4.4、workflow 说明、`.release-trigger`、README、`docs/windows-verification.md` §12（3 分钟玻璃核对 + diag 检查 + 回退说明）。

### 修补（第三十五批后）：高清品牌 logo（256px RGBA）

- 欢迎/空状态页 46pt logo 之前由 32×32 `icon_rgba.rs` 放大，HiDPI/缩放后发糊。改为从 `assets/icon.svg` 渲染的 `assets/icons/liditor-256.png` 生成 `assets/icons/liditor-256.rgba`（262144 字节），`icon_rgba.rs` 改 `include_bytes!` + `WIDTH/HEIGHT=256`；顶栏 20pt、设置头部 20pt、空白页 46pt 共用同一高清底图。无头 1000×700 2× 截图确认空白页 logo 清晰。Rune `icon()` 为 `currentColor` 单色路径，多色渐变品牌标用 256px 光栅（源仍是 SVG）最稳。

### 第三十六批：设置页重写为 Winc/VS Code 风格行式偏好设置

- 用户反馈 0.4.4 设置页仍“廉价、狭长按键”：每个开关都是整行蓝色大按钮。重写 `views/overlays/settings.rs` 控件与排版：
  - 新增紧凑胶囊开关 `switch`（36×20 轨道 + 14 圆点，开=accent/关=text alpha，无弹簧）、`row_toggle`（整行可点，左标题+说明、右开关，无障碍 label 保留 “标题: 开/关”）、`row_with`、`block`、`section`（分段标题 + 细分隔线的扁平行列表，去掉盒套盒卡片与蓝色卡片标题）、紧凑分段控件 `segmented`（凹槽轨道 + 激活 accent 胶囊）、`ghost_button`、带单选圆点的 `choice` 卡片、重做主题卡片（迷你两行代码预览 + 单选圆点 + 浅描边）。
  - 分类结构：外观与主题（界面语言 | English/中文 分段、界面风格 双卡片、缩放 −/100%/+ /重置、界面尺寸分段、抗锯齿按钮、文件图标开关）；主题与颜色（颜色模式分段 + 主题网格 + 强调色色板）；玻璃与性能（磨砂、窗口亚克力、垂直同步三个开关行 + 说明，状态文案保留 已自动降级/窗口亚克力背景：已生效）；字体（3×3 预设按钮 + 主/回退字体输入 + 本机字体列表 + 清除按钮）；编辑器拆分 文件树/编辑/保存/显示 子段；“新建主题/导入 VS Code 主题…”移到右栏头部（始终可见）。
  - 600×420 小窗下 `theme-new`、`set-style-classic`、搜索命中的控件仍在首屏可点；modal 宽度 560–920、高度 380–720；i18n 新增设置项标题/说明 ~25 条（word_wrap/vim_mode/theme_colors/glass_section/save_section/display_section/tree_section/各类 desc）。
  - 验证：21 条设置相关冒烟全部 PASS（surface style、theme-new、theme 搜索/卡片/持久化、color mode、density、accent、file icons、glass、modules、tab width、tree sort、markdown cards、window backdrop、vsync、font aa/fonts、light theme wrap、Ctrl+wheel 等）；`layout.py` 6/6；无头浅色 1100×760 截图复核新布局。单测通过。
- 另确认 v0.4.4（玻璃可见 + 256px 高清 logo + Windows 11 Acrylic 背景）CI 与 release-portable 双绿，Release v0.4.4 已发布（Linux/Windows 包 + SHA256SUMS）。

### 第三十七批：Git 与 LSP 设置页可配置化（v0.4.5）

- 用户反馈 0.4.4 设置“Git 与 LSP”只有几个大开关和“运行中的服务器: 0”，看不懂有哪些配置项、怎么配置。
- **配置层（liditor-core）**：`Config` 新增 `git_program: Option<String>`（空/`auto`/`default` 视为自动探测）；新增纯函数 `set_lsp_entry(raw, key, command)` / `save_lsp_entry`，在 `[lsp]` 表内按去前导点/大小写匹配替换或删除条目，无表时自动追加，保留其它表与注释并做 TOML 引号/转义；单测新增 `lsp_table_entries_upsert_and_remove_preserving_rest`、`git_program_parses_and_clears`（core 57 全过）。
- **Git 可执行文件覆盖（liditor-app/git.rs）**：`set_git_program` 更新全局覆盖（Mutex<Option<PathBuf>>），`git_program()` 优先用覆盖值否则回退一次性缓存的自动探测结果；`App::init` 与 `reload_config_from_disk` 同步应用并刷新状态。
- **设置页 Git 分类**：仓库状态行（分支/已暂存/未暂存或“不是 Git 仓库”）+ `set-git-refresh` 刷新 + `git-open-config` 打开 config.toml；`set-git-blame`/`set-git-marks` 胶囊开关写回 `git_blame`/`git_gutter_marks`；`git-program-input` 输入框（`git-program-input`）即时写回 `git_program`、更新全局覆盖并 `force_git_refresh()`；新增“Git 配置说明”块（不内嵌 Git，说明 git 用哪个可执行文件、用户名/邮箱在 ~/.gitconfig、三项 Liditor 配置与源代码管理入口）。
- **设置页 LSP 分类**：`set-lsp` 总开关（`lsp_enabled`）；检测到 `LIDITOR_LSP`/`EDITOR_LSP` 时显示环境变量覆盖说明；遍历 `liditor_lsp::lang::LANGS` 渲染 14 种内置语言行（语言名+扩展名、默认/自定义命令、已安装/未安装/运行中/已禁用状态与胶囊开关，点击写 `off` 或删除覆盖并清 `lsp_tried`）；自定义 `[lsp]` 条目列表 `lsp-entry-{i}`（`lsp-edit-{i}` 回填表单、`lsp-remove-{i}` 删除并写回）；`lsp-form` 表单（`lsp-key-input`、`lsp-cmd-input`、`lsp-add`，校验键仅 ASCII 字母数字/`-`/`_` 与命令非空，错误显示在 `lsp-form-error`，成功写回配置并清空）；`lsp-actions`（`lsp-retry` 清 `lsp_tried`、`lsp-open-config`）；“怎么配置 LSP”块说明优先级、键（语言名或扩展名）、`off`、clangd `compile_commands.json` 自动探测与 `--compile-commands-dir`。i18n 新增/更新约 50 条键并去重。
- **稳定性**：`section` 为每个分区、行与分隔线加稳定 `.key(...)`（`settings-sec-*`/`settings-row-*`/`settings-sep-*`），消除 debug 构建 Rune `unkeyed sibling shift` 警告；帮助说明块等非交互内容用 keyed 容器避免身份重排。
- **命令面板样例配置**：`open config file` 的 template 增加 `git_blame`/`git_gutter_marks`/`git_program`、`lsp_enabled` 注释、`clangd --compile-commands-dir` 与 `lua = "off"` 示例。
- **测试**：冒烟新增 5 条——Git/LSP 设置展示（仓库状态/内置服务器/表单/环境变量说明）、Git 刷新与 `git_program`/`git_gutter_marks` 写回、LSP 自定义服务器表单新增写 `[lsp]`、内置语言开关写 `go = "off"`、删除自定义条目；5 条全部 PASS（脚本中设置滚动区用负 `dy` 的 `wheel` 事件滚到表单/列表；`lsp-cmd-input` 输入完成后再点击添加）。`tests/layout.py` 6/6 PASS；core 57 单测 PASS；无头复核设置页无 unkeyed 警告。
- 发布准备：版本 0.4.5（Cargo.toml/Cargo.lock 五个 liditor crate）、release-portable workflow `VERSION 0.4.5` 与 0.4.5 说明（Git/LSP 设置、行式设置重写、`git_program`、`[lsp]` 安全写回；测试数 110 单测 / 140 冒烟）、`.release-trigger`、README（当前状态/功能/配置示例/设置中心/Git 配置说明/已知限制/测试数）、`docs/ARCHITECTURE.md`（settings.rs 与 config 键说明）、`docs/windows-verification.md` §13（0.4.5 五分钟 Git/LSP 设置清单）。

### 第三十八批：对外磨砂 + 对内液态玻璃 + 背景/参数设置（待发布）

- 用户反馈（附浅色主题菜单截图）：希望软件对外（桌面/其他窗口）是磨砂玻璃、透出背景颜色，内部菜单/弹窗是类似 macOS 的液态玻璃，并且打开/关闭、背景、各种参数都要能在设置里调。
- **配置层**：`Config` 新增 `glass_blur`（默认 28，4–56）、`glass_tint`（0.50，0.22–0.92）、`glass_highlight`（0.65，0–1.2）、`glass_ambient`（1.0，0–1.5）、`background`（`BackgroundStyle`: aurora/sunset/ocean/solid/image）、`background_image: Option<String>`、`background_dim`（0.18，0–0.8）及相关范围常量；`parse_f32` 支持 `%`；`set_top_level` 改用 `quote_toml_value` 避免 Windows 路径反斜杠/引号破坏 TOML；新增单测 `glass_tuning_and_background_parse_and_clamp`（core 58）。
- **液态玻璃渲染（views/mod.rs）**：新增 `glass_card`（`backdrop_blur` + 可调着色 + 上亮下淡 `border_gradient` + 内缩 `outline` + 顶部高光/底部内阴影 `box_shadow` 内阴影 + 双层投影含强调色光晕 + 连续圆角）与重写 `glass_sheen`（左上镜面径向高光、135° 斜向光带、底部强调色焦散，全部乘以 `glass_highlight`）；统一替换菜单、路径弹层、设置面板、查找条、模态卡片；编辑器预览、侧栏、活动栏、顶栏、标签栏、状态栏、小地图全部改用 `glass_fill_alpha` / `glass_sigma`；`App` 新增 `glass_alpha` / `glass_fill_alpha`（OS 亚克力生效时自动再降 22% 着色）/ `glass_sigma(factor)` / `glass_highlight_k` / `editor_glass_alpha`。
- **背景与个性化**：`background_layers` 按 `background` 生成极光/日落/海洋三套四色色块 + 斜向光洗、纯色（无层）或自定义图片（`App.bg_cache: ImageCache` 在 setup 创建，`reload_background_image` 用 `file_scaled(path, 2560, 1)` 异步解码 PNG/JPG/WebP/SVG 等，`bg_image_input` 改动即时重载并自动切到 image 模式）；`background_dim` 压暗层向主题底色过渡保证可读；OS 亚克力生效时默认背景色块强度降到 22%，把桌面颜色让出来；欢迎页透明化以露出背景；`reload_config_from_disk` 同步图片输入框并重载。
- **窗口对外磨砂**：Windows 现代玻璃开启时始终使用透明窗口（`WindowOptions { transparent: true }`），启动时按 `window_backdrop` 决定是否附 `WindowBackdrop::Acrylic`；设置里的窗口亚克力开关改为 `on_press_tx` 调 `tx.set_window_backdrop(Acrylic/None)` 即时切换，不再需要重启；根视图在 `os_glass` 下几乎全透明（0.10）并降低各面板着色，让桌面模糊色透出。
- **设置页（外观 → 玻璃与背景）**：新增可拖动滑块 `glass_slider_row`（`role=slider`，`on_drag` 实时写回 `config.toml`；修复 `pin(left, top, right, bottom)` 参数顺序导致的滑块圆点错位）、背景样式五卡片（极光/日落/海洋/纯色/图片）、`set-background-image` 路径输入（带 fill/border/focus_border 可见边框）、背景压暗/光晕滑块、`set-glass-reset` 一键恢复默认（`reset_glass_defaults`）；搜索关键词覆盖“玻璃/磨砂/液态/模糊/高光/背景/壁纸/恢复”等；`row_label` 描述加 `.wrap()` 避免长说明被右侧开关截断。i18n 新增约 24 条中英文键。
- **样例配置**：`open config file` 模板补充 `window_backdrop`、`glass_blur`、`glass_tint`、`glass_highlight`、`glass_ambient`、`background`、`background_image`、`background_dim` 注释示例。
- **测试与截图**：新增冒烟（背景卡片/控件展示与 ocean 切换并校验 `set-window-backdrop`、强制玻璃下拖动模糊/着色滑块并写回、恢复默认清空图片、背景图片路径输入切 image 模式）全部 PASS；单测 111 条（core 58 + app 12 + lsp 15 + editor 15 + ui 11）全过；`tests/layout.py` 6/6 PASS。无头 release+perf 截图复核：浅色/深色主题 + 自定义彩色 SVG 背景下的菜单、设置页（滑块、五张背景卡、路径输入与高光描边）与背景透出效果正常。
- 说明：本批未改版本号/未发布，等待用户后续反馈统一打包。

### 第三十九批：命令面板（及浮动玻璃层）打开卡顿/淡入透字修复

- 用户反馈（命令面板打开瞬间截图）：`Ctrl+Shift+P` 打开命令面板时会卡一下，截图可见面板半透明、背后欢迎页文字穿透且没有模糊。
- **根因**：Rune 每个后挂载元素默认带 0.3s 淡入（`Transition::opacity()`）；命令面板经 `views::floating_layer` 挂到 `overlay-layer` 包裹层，包裹层自身做淡入会让整层成为 backdrop root——淡入期间 `backdrop_blur` 采样不到页面背景（只看到半透明填色 → 背后文字透出），且 18 帧淡入每帧都对整张大玻璃卡重做模糊/图层合成，慢机器/软件渲染下表现为明显卡顿。`overlay-layer` 未被设为无过渡，`palette-panel`/`modal_card` 自身也仍淡入；此外根视图条件插入 `overlay-layer` 时把 4 个未加 key 的零尺寸 scrim/占位节点挤动，Rune 会留下一个 0.3s 退场动画的零尺寸幽灵节点继续驱动重绘。
- **修复**：`glass_card` 末尾统一 `.transition(Transition::none()).instant_entrances()`（菜单/路径弹层/设置/查找/模态卡片挂载即完整显示）；`floating_layer` 包裹层及 `overlay-layer` 同样无过渡 + 整棵子树无入场效果；`settings-scrim` 无过渡；`path_menu_scrim/overlay`、`menu_scrim/overlay` 的关闭态改为带 key 的零尺寸 idle 节点并 `transition(none)`；`find-overlay` 改为常驻同 key 槽位（关闭时 0×0）+ `transition(none).instant_changes().instant_entrances()`（布局即时落位，不播位置动画，layout.py 6/6 保持通过）。
- **首帧减负**：命令面板 `VISIBLE` 由 40 行降为 24 行（视口约显示 13 行，仍可滚动选择），首帧排版/字形 shaping/绘制量明显下降（无头 release+perf 实测玻璃强制下打开帧 update 从 ~27ms 降到 ~7ms；打开后 `animating=False`，不再有连续动画帧，树里无 `moving` 节点/警告）。
- **验证**：新增冒烟 `command palette mounts whole without an enter fade`（打开后 0.34s 树内 `palette-panel` 立即完整、无 `"moving": true`）；`command palette` 相关 4 条、quick open 4 条、view menu、status path chip、settings search、find reports、regex find 全部 PASS；`tests/layout.py` 6/6；core 58 + app 12 单测 PASS；无头浅色主题欢迎页/编辑器背景截图复核：命令面板首帧即为完整的模糊液态玻璃，不再透字。

### 第四十批：Winc 式侧栏布局（去活动栏 + 标签行侧栏开关）

- 用户反馈（侧栏截图）：左边是抄 VS Code 的竖排活动栏，文件区上面又有三个大按键（资源管理器/大纲/Git），功能重复、“四不像”；希望把拉出/收起放到右边编辑区文件名那一行，收起时完全隐藏左文件菜单等区域，类似 Winc。
- **移除活动栏**：删除 `sidebar::activity_rail` 与 `RAIL_W`（视图常量及 `body_row` 中的活动栏子节点）；`editor_origin_x` 不再含 36pt 轨道，侧栏关闭时左侧宽度为 0，编辑区占满整窗；移除 `rail.*` i18n 键。
- **标签行侧栏开关**：`shell::tab_bar` 最左侧新增 `sidebar-toggle`（26pt，图标 `SIDEBAR`，打开时强调色高亮，工具提示按状态显示“收起侧栏（Ctrl+B）”/“展开侧栏（Ctrl+B）”），后接细分隔线与文件标签；新增 i18n `sidebar.expand` / `sidebar.expand_tip`。原侧栏头部的收起按钮删除。
- **侧栏头部紧凑化**：`tab_button` 由三个等宽大填充按钮改为左对齐下划线小标签（`h30`、`px7`、`pt5`、激活=强调色文字+2pt 强调色下划线，悬停浅底），保留键 `side-tab-explorer/outline/scm`；`sidebar()` 头部去掉 collapse，改为 `sidebar-tabs` 行 + grow 占位。
- **切换即时无残影**：`body_row`、侧栏面板、`sidebar-resize` 加 `instant_changes`/`transition(none)`，`main_col` 加稳定 key `main-col` + `instant_changes()`——否则侧栏消失时未加 key 的编辑列会被 Rune 当成新节点，旧编辑列与旧侧栏以 0.24s 淡出残留成半透明残影（截图复核发现并修复）。侧栏展开/收起即时落位，无淡入透字/滑动。
- **测试**：冒烟更新/新增 3 条侧栏用例（`Ctrl+B` 开关、tab 行按钮收起后无 rail/sidebar/tree-scroll、再点恢复），并更新 `side-tab-*` 相关用例；冒烟侧栏 3/3、outline、Git 状态/暂存提交等 PASS；`tests/layout.py` 6/6；`cargo test` 全过。截图复核浅色主题侧栏展开（无竖栏、紧凑标签、tab 行按钮）与收起（左侧完全隐藏、编辑区满宽、无残影）正常。
- 文档同步：README 当前状态/界面布局/特效描述、`docs/windows-verification.md` §11.5/§12/新增 §15、NOTES 本批。

### 第四十一批：状态栏瞬时提示改为浮动玻璃胶囊 toast

- 用户反馈：状态栏里塞“Liditor 0.3.0 — MITNC-1.0 许可，本地优先，无遥测”等提示性文字很丑，希望用浮动横幅/小胶囊/对话框等正式交互方式。
- **实现**：移除 `status_bar` 中内联的 `s.note` 文本；新增 `views::note_toast`——底部居中（状态栏上方 14pt）的玻璃胶囊（`note-toast`，role=status，强调色圆点 + 截断文本 + 悬停完整提示 + 点击关闭），使用 `backdrop_blur` + 液态高光描边，挂载/消失无过渡（`transition(none)+instant_entrances`），并在根视图最上层渲染。
- **自动消失**：`App` 新增 `note_seen`/`note_until`；`poll` 末尾检测 `s.note` 变化即记录到期时间并 `tx.wake_after(3.5s)` 安排一次空闲唤醒，到期清空 `note`；无需逐处改 80+ 个赋值点；旧测试中捕获时间点均在 3.5s 内，行为兼容。
- **关于版本号**：`msg.about` 去掉硬编码 `Liditor 0.3.0`，改为“MITNC-1.0 许可，本地优先，无遥测”/“MITNC-1.0 licensed, local-first, no telemetry”，命令 `about` 动态拼 `env!("CARGO_PKG_VERSION")`。
- **测试**：冒烟新增 3 条——关于提示以 toast 浮出（`note-toast`、role status、文案）、点击 toast 立即消失、4.7s 后自动消失；并回归保存全部/格式化/折叠/Git 刷新/玻璃恢复默认等依赖 note 文案的用例全部 PASS。

### 第四十二批：左侧对比度/可调磨砂、菜单液态光波、小地图跳转、关闭最后标签空状态、嵌套文件揭示

- 用户反馈：左侧文件管理器/控件磨砂偏多、对比度不足且希望可调；内部菜单液体玻璃可加波形效果并兼顾美观与可见性；小地图不能点击/拖动；关闭最后标签时不应整页回欢迎页而应保留左文件管理器、右侧显示无文件空状态；另要求盘点前期高级功能继续打磨。
- **侧栏可读性与可调**：`Config` 新增 `sidebar_opacity`（默认 0.82，范围 0.35–1.0，支持 `%`，`glass_tuning` 单测扩展）；`App::sidebar_alpha`（OS 亚克力生效时 ×0.90）；侧栏表面改用该不透明度 + 轻量模糊（≥0.985 时不模糊），设置外观新增“侧栏不透明度”滑块 `set-sidebar-opacity`（关键词含侧栏/对比度/不透明度/透明度）并纳入恢复默认与样例配置。
- **菜单液态玻璃光波与对比度**：`glass_sheen` 新增 `conic_gradient` 旋涡状光波焦散层（与左上径向高光、斜向光带、底部强调色焦散叠加），浅色主题高光系数 ×0.72 避免过曝/压字；菜单/路径弹层/模态/设置/查找卡片底色不透明度略升（0.70/0.72/0.66/0.68）提升文字对比度。
- **小地图点击/拖动**：`minimap` 增加 `on_drag`（Down/Move 均响应）；`minimap_seek` 按比例求目标行（1:1 与 200 行文件对应 0..199 行），`unfold_for_line` + 移动光标到行首，按 `k.ty.mono.line_px()` 计算居中滚动偏移并 `tx.scroll_to_y("editor/scroll-scroll-area/scroll", off)`、聚焦编辑器、清空 note；冒烟新增点击跳转（行 101）与拖动（行 1[45]x）两条，并核对 gutter `active-line` 位于视口内确认真正滚动。
- **关闭最后标签空状态**：`views/mod.rs` 将 `welcome` 拆为仅初始 `welcome_blank()` 的 `start_page`；当 `docs.is_empty()` 且非开始页时保留侧栏（若 sidebar_open）与标签行（含侧栏开关/新建/分栏按钮），右侧编辑器区显示 `editor::empty_editor`（`editor-empty`：文件图标徽章、“没有打开的文件”、提示与 `empty-new`/`empty-open-file`/`empty-goto-file` 三个按钮；i18n `empty.*` 各 3 条）。冒烟更新关闭最后标签与空状态新建两条，开始页空工作区用例保持通过。
- **高级功能盘点与顺手修复**：按 README 已知限制/历史交接梳理后续项（>2 分屏、文件树键盘导航与右键菜单、代码片段、Sticky Scroll、跨文件替换 diff 预览、Vim 细化、Git 提交图/历史分页、LSP 保存格式化等）。本批先修一个入口缺口：`App::expand_tree_to` 在 `open`/`open_preview`/`reveal_in_explorer` 自动展开目标文件所有父目录并高亮，修复快速打开/跳转深层嵌套文件时资源管理器看不到选中项；新增冒烟 `quick opening a nested file expands and reveals it in the explorer` PASS。
- **验证**：core 58/app 12/ui 11 单测 PASS；新增/更新冒烟（空状态 2、小地图 2、toast 3、嵌套揭示 1、恢复默认含 sidebar_opacity）全部通过；`tests/layout.py` 6/6；截图复核浅色主题侧栏（高对比、低磨砂）、菜单光波高光与空状态布局正常。文档同步 README/ARCHITECTURE/windows-verification §16/NOTES。

### 第四十三批：进阶功能补齐（文件树键盘/右键、LSP 保存格式化、替换预览、Git 历史过滤分页、Vim Y）

- 用户要求按盘点计划继续“全部升级”，逐项补前面已知限制中的高阶能力。
- **资源管理器键盘导航与右键菜单**：`tree-scroll` 滚动容器 `focusable(true).focus_within_flat().on_key(tree_key)`；`visible_tree_rows` 复用 `collect_entries`/过滤结果，↑/↓ 移动 `tree_sel` 并 `tx.scroll_into_view("tree-{dir|file}-{rel}")`，←/→ 折叠/展开或回父目录，Enter 打开文件并固定/切换目录，Space 预览；`tree_row` 与过滤列表行加 `on_secondary_press` 记录 `App.tree_menu: Option<TreeMenu{path,x,y,is_dir}>`，`tree_menu_overlay` 用 `rune_kit::Menu` 在指针位置弹出：文件=打开/在资源管理器中显示/重命名/删除/复制路径，目录=新建文件/新建文件夹/重命名/删除/复制路径/刷新；i18n `tree.*` 5 条；`dismiss_overlay` 清理。冒烟 3 条（右键菜单项、复制路径 toast、键盘 Down+Enter 打开 notes）PASS。
- **保存时优先 LSP 格式化**：重构 `App::save_path` → `try_lsp_format_for_save`（有支持 `documentFormattingProvider` 的活动服务器时发 `textDocument/formatting`，置 `pending_format_save`/`pending_format_since` 并延后写盘）→ `save_path_inner(path, allow_external_format)`；`lsp_ops` 格式化响应处理在应用文本编辑后若 `pending_format_save` 则调用 `save_path_inner(path, false)` 并 toast “已格式化并保存”；`poll` 若 3 秒未收到响应则 `fallback_pending_format_save` 走外部格式化/普通保存并用 `tx.wake_after` 定时；删除无用的旧 `pending_format_save` 分支；i18n `msg.formatted_saved`、更新设置描述。冒烟：fake LSP 下 `format on save defers to the language server before writing`（beta.rs 磁盘含 `// formatted`）PASS；外部 rustfmt 回退用例保持 PASS。
- **跨文件替换预览**：`search_ops` 新增 `ReplacePreviewRow/ReplacePreview` 与 `build_replace_preview`（按文件读取、`find_all_replacements` 后按行分组求 `before/after`，上限 120 行/40 文件，统计全部匹配）；`search_view` 替换行新增“预览”按钮 `search-preview-replace`；`replace_preview_view` 浮层展示按文件分组 `- 旧行` / `+ 新行`、汇总数量，提供 `replace-preview-apply`（调用 `replace_in_project`）与 `replace-preview-cancel`；`floating_layer` 优先级、`dismiss_overlay` 与 Esc 关闭；i18n 5 条。冒烟 2 条（应用后文件更新并关闭预览、取消后文件不变）待/已 PASS。
- **Git 提交历史过滤与分页**：worker 一次取 60 条（原 8）；`App.git_log_filter: TextEdit`、`git_log_limit: usize`（初始 8）；侧栏历史头部显示 `shown/total`、过滤输入框 `git-log-filter`、无匹配提示、“显示更多”按钮 `git-log-more`（每次 +20）；i18n `git.log_*` 3 条。冒烟 `git commit history filter narrows the log` PASS。
- **Vim 细节**：新增 `Y`（复制整行，等价 `yy`，写剪贴板/寄存器并记 repeat）；修复行级 `p` 粘贴位置——在行尾换行之后插入（文件末尾无换行时自动补前导换行），更新光标到粘贴行首；冒烟新增 `vim Y yanks the current line and p pastes it below`，原有 5 条 Vim 冒烟全过。
- **设置页性能**：本机字体列表（本机 250+ 字体，此前在“全部”分类一次性构建 120 行×3 控件）改为默认折叠（`App.fonts_expanded`，`font-local-toggle` 展开后最多 80 条），修复 `feel.py overlays` 打开设置时 update 峰值 61–110ms 超预算的问题（折叠后峰值 22.4ms，四项 feel 场景全过）。
- **仍未做（记录在 README 已知限制）**：多于两栏分屏、代码片段、Sticky Scroll、Git 按行暂存/提交图、Vim 宏/寄存器/块可视化、LSP 更多能力细化。
- **最终验证**：单测 111 条全过；`layout.py` 6/6；`feel.py` 4/4 达标；本轮新增冒烟（右键菜单、复制路径、树键盘、LSP 保存格式化、外部格式化回退、替换预览应用/取消/原替换、Git 历史过滤、Vim Y、toast 3、空状态 2、小地图 2、嵌套揭示、字体设置、恢复默认）均 PASS；无头截图复核侧栏/菜单/空状态/波浪高光效果。

### 第四十四批：内置代码片段、三窗格分屏与 v0.5.0 发布准备

- **代码片段（snippets.rs）**：新增模块内置 Rust/Python/JS/TS/C/C++/Go/Shell/Markdown 常用模板（fn/main/for/if/match/test/def/class/log/table/todo/code 等），`\u{1}` 标记最终光标位置、续行继承当前行缩进；`App::expand_snippet_at_caret` 在 `keys::editor_key` 中拦截无修饰 Tab（非 Vim 或 Vim Insert 且 `snippets = true`），未命中时返回 false 保持普通缩进；Config 新增 `snippets`（默认 true）；设置编辑器行为新增 `set-snippets` 开关；单测 2 条 + 冒烟 `typing a snippet prefix and Tab expands a template` PASS。
- **三窗格分屏**：`App.split_extra: Option<usize>`；`open_split` 在两窗格时再拆一次添加第三窗格（active 的下一未显示标签）；`close`/`move_tab` 同步维护索引；`pane_header_slot` 为第三窗格提供 `pane-header-2`/`split-close-2`，`split_divider_named` 提供 `split-divider-2`，`editor_doc` 第三窗格键 `editor-3`；左右/上下布局均支持三窗格；冒烟 `splitting twice opens a third pane with its own header`（3 个编辑器、双标题/分隔条）与既有 3 条分屏用例全 PASS。
- **CI 回归修复**：① 顶部菜单在悬停切换后紧接着点击会立刻关闭（`menu_hover` 记录悬停切换，点击时保持打开；`pressing another label swaps the open menu` 通过）；② 列选择拖拽用例因去掉 36pt 活动栏后编辑器左移 36px，更新拖拽坐标 356→320；③ 外部修改重载用例不再断言状态栏常驻“已重新加载”（提示已改为 3.5s 自动消失 toast），保留 `after-watch` 内容断言。
- **版本**：Cargo.toml/Cargo.lock 升至 **0.5.0**；`.release-trigger`、`release-portable.yml`（VERSION 0.5.0、发布说明新增 0.5.0 全部特性并更新测试数为 113 单测 / 171 冒烟）、README 状态与已知限制同步。

### 第四十五批：Vim 命名寄存器与宏（v0.5.1）

- **命名寄存器**：`App.vim_regs: HashMap<char,(String,bool)>`、`vim_reg`/`vim_pending_reg`；Normal 模式 `"a`–`"z` 选择寄存器，`y`/`d`/`c`/`yy`/`Y` 写入寄存器，`p`/`P` 从寄存器粘贴（保留行级标记）；冒烟 `vim named register yank and paste` PASS。
- **宏录制与回放**：`vim_recording`/`vim_macro_buf`/`vim_macros`/`vim_q_pending`/`vim_at_pending`；`q{reg}` 开始录制（toast 提示 recording @x），再次 `q` 保存；`@{reg}` 将记录的 `Key` 序列通过 `tx.send_key` 回放；冒烟 `vim macro records dd and replays with at` PASS。
- **版本**：Cargo.toml/Cargo.lock/README/`release-portable.yml`/ `.release-trigger` 升至 0.5.1（冒烟数 173）；文档注明剩余大项：Sticky Scroll、Git 按行暂存/提交图、Vim 块可视化、LSP 深层细化。

### 第四十六批：clangd 自动读取 VS Code / MPLAB 的 `.vscode/c_cpp_properties.json`（v0.5.2）

- 用户反馈：VS Code 内的 MPLAB C 工程在 Liditor 里 clangd 能启动但大量“头文件互相包含”报错；原因是 cpptools 读 `.vscode/c_cpp_properties.json`，而 clangd 只认 compile_commands/compile_flags。
- **实现（lsp_ops.rs）**：`clangd_args` 在根目录与常见 build 目录均无 `compile_commands.json`、且根目录无 `compile_flags.txt` 时调用 `generate_vscode_clangd_db`：读取 `.vscode/c_cpp_properties.json`（`strip_jsonc` 去 `//`、`/* */` 注释与尾逗号，UTF-8 安全），按当前 OS 选择 configuration；展开 `${workspaceFolder}`/`${workspaceRoot}`/`${env:NAME}`；`includePath` 支持 `/**` 递归目录（`collect_header_dirs` 仅收集含 `.h/.hpp/.hh/.hxx/.inc/.s` 的子目录，深度 8、上限 220 个目录）；转换 `defines`→`-D`、`forcedInclude`→`-include`、`cStandard`/`cppStandard`→`-std`；`compilerPath` 名称含 gcc/g++/clang/xx-cc 时追加 `--query-driver=<compilerPath>`；扫描工程 C/C++ 源与头文件（`walk_files` 上限 4000）生成每文件一条 entry 的 `compile_commands.json`（头文件用 `-x c-header`/`c++-header`）；写入 Liditor state 目录 `clangd/<fnv(root)>/compile_commands.json` 并传 `--compile-commands-dir=`，绝不修改用户工程。
- **测试**：`clangd_translates_vscode_cpp_properties_into_compile_commands` 单测（JSONC 注释+尾逗号、`${workspaceFolder}/inc`、`drivers/**` 递归到 `drivers/sub`、defines、forcedInclude、c11、xc32-gcc 的 `--query-driver`）PASS；原有 clangd build 目录探测单测保持 PASS。
- **版本/发布**：Cargo.toml/Cargo.lock/README/release-portable.yml 0.5.2（单测 114 / 冒烟 173），`.release-trigger` 触发便携包发布。


### 第四十七批：许可证迁移准备（MIT → MITNC-1.0，随 0.5.2 之后版本生效）

- 起因：Anthropic 于 12-18 公告限制公众用户用 Claude 做 LLM 预训练研究、内部研究模型却豁免；社区 12-19 发布 MITNC-1.0（MIT + NO Claude，`https://github.com/the-shop/mitnc`），在 MIT 宽松条款上排除 Anthropic, PBC 及其关联方、代其行事的员工/承包商/代理，以及其拥有或控制的爬虫/训练评测管线/产品/内部研究模型，并保留文本与数据挖掘权（欧盟 DSM 指令第 4 条第 3 款）。属 source-available，非 OSI 开源。
- **改动**：`LICENSE` 替换为 MITNC-1.0 原文（版权行改为 `Copyright (c) 2026 Zhyuan0001 and editor-lite contributors`，SPDX `LicenseRef-MITNC-1.0`）；根 `Cargo.toml` 的 `license = "MIT"` 改为 `license-file = "LICENSE"`，五个子 crate 改 `license-file.workspace = true`（`cargo metadata` 验证均解析到根 `LICENSE`）；README 顶部加 MITNC-1.0 徽章、底部「许可」改为完整说明（注明 v0.5.2 及更早版本仍为 MIT，已授予授权不追溯撤销）；`scripts/package-portable.{sh,ps1}` 便携包 README 的许可行更新；i18n `msg.about` 改为「MITNC-1.0 许可，本地优先，无遥测」/「MITNC-1.0 licensed, local-first, no telemetry」，冒烟断言同步。
- **版本策略**：版本号暂保持 0.5.2，不重新发布；许可变更随下一版本发布。私有课程文档（docs/ 下被忽略的 md/docx）未改动。

### 第四十八批：语法高亮修复（括号着色、主题映射、自定义主题语法色、token 归类）

- **彩虹括号不再染字符串/注释/正则**：`decorations::bracket_color_spans` 增加 `lang: Option<&str>` 参数，复用 `rune_kit::syntax::highlight` 的 token，跳过 `Syntax::String/Comment/Regex` 覆盖的字节（不再受 Rune 额外 span 覆盖字符串字色影响）；只扫描词法器覆盖的前 128 KiB（`syntax_covered_len`，截到行尾）。`views/editor.rs` 传入 `d.lang`，`DecorCache` 增加 `lang` 字段参与缓存键。
- **SyntaxTheme 映射补全（theme.rs）**：`syntax_from_palette` 补上缺失的 `Regex→string`、`Inserted→success`、`Deleted→error`、`Parameter→variable`，并给 `Heading` 加粗（`with_weight(700)`）；10 套主题全部映射到 palette 角色。
- **自定义主题 `[syntax]` 生效**：`palette_from_custom` 之前只读 `[colors]`，`[syntax]`（含新建模板与 VS Code 导入生成的关键字/字符串/注释等）被忽略；现按 `keyword/control/string/number/comment/function/type_/variable/constant` 覆盖 palette，随后 `syntax_from_palette` 生效。
- **Rune token 归类（新补丁 0007）**：`patches/rune/0007-syntax-token-kind-mapping.patch` 修改 `rune-kit/src/syntax.rs` 的 `KINDS`：`boolean`/`label`/`variable.special` → `Keyword`，`namespace`/`variant` → `Type`，`string.escape`/`string.special` → `String`，`constant` → `Attribute`（主题 `constant` 角色），不再一律归入 `Number`；`patches/rune/README.md` 与 `apply-rune-patches.sh` 流程同步（已验证脚本重新应用）。
- **确认**：Rune 内建 Markdown 词法器已对围栏代码块做嵌套语言高亮（`fn main() { let x = (1); }` 在 markdown 中切出 Keyword/Function/Number），无需额外改动。
- **测试**：新增单测 `brackets_inside_strings_comments_and_regexes_are_skipped`、`brackets_in_other_languages_skip_strings_and_comments`、`rune_token_kinds_use_consistent_roles`（liditor-editor 18 条）与 `syntax_roles_use_theme_colours`（覆盖全部 10 主题与全部 17 种 Syntax）、自定义主题 `[syntax]` 断言（liditor-ui 11 条）全部通过；冒烟回归（主题循环/自定义主题/新建主题模板/Markdown 预览）与本地截图复核。

### 第四十九批：Sticky Scroll、Git 按行暂存与提交图、Vim 块可视化、LSP 智能扩选

- **Sticky Scroll**：`liditor-editor/src/folding.rs` 新增 `model_line_at_display`（折叠后显示行→模型行）与 `scope_chain`（`start < top <= end` 的嵌套作用域链，最多 max 条）；`App.editor_scroll: Rc<Cell<f32>>` 由 `editor_doc` 的 `on_vertical_scroll` 共享更新（仅 active 窗格），`poll` 中比较 `sticky_headers` 变化才触发重建；`editor::sticky_scroll` 用 `pin(0,0)` 覆盖在 `editor_col` 顶部（≥512KB 跳过、空列表/分屏/预览隐藏），每行 `sticky-line-{i}` 点击 `goto_line_col` 跳回标题行。单测 2 条（作用域链、折叠映射）。
- **Git 按行暂存**：`DiffHunk` 增加 `old_start`/`tail`/`lines: Vec<HunkLine{tag,text,selected}>`，`parse_file_hunks` 解析 `@@` 头与每行；`partial_hunk_patch` 只保留勾选变更（未选删除→上下文、未选新增→省略）并重算计数与 `@@ -old +old` 头；`git_stage_hunk_lines` 复用 worker `StageHunk{lines:true}` → `apply_cached_patch`；差异视图 hunk 行新增“按行”按钮 (`hunk-lines-{i}`)，展开 `hunk-lines-panel` 勾选行（`hunk-line-{i}-{ci}`）与“暂存所选行”(`hunk-stage-lines-{i}`)，事件成功后 `diff_line_open=None` 并刷新 Diff；i18n 4 条。单测：真实仓库中在同一 hunk 只暂存 alpha→ALPHA 后索引保留 beta，再暂存其余行。
- **Git 提交图**：`log_entries` 改用 `%h%x1f%H%x1f%P%x1f%an%x1f%s`，`parse_log` 计算 lane 图返回 `GitLogEntry{hash,author,subject,graph: Vec<GraphCell>}`（●、│、合并 ╮/╭，按 lane 着色）；侧栏历史每行前缀按 cell 渲染彩色单宽字形；过滤/分页/点击 patch 标签保持。单测改为线性 + 合并图断言；`git_log` 类型同步为 `Vec<GitLogEntry>`。
- **Vim 块可视化**：`VimMode::VisualBlock`（状态栏 `V-BLOCK`）；`Ctrl+V` 进入/退出，`vim_block_bounds`/`vim_block_ranges` 按字符列计算矩形；`editor_doc` 以 accent 0.28 背景绘制块选区；`d`/`x`/`y`/`c` 走 `vim_block_yank_delete`（yank 逐行以 `\n` 连接、寄存器/系统剪贴板、从下往上删除），`I`/`A` 走 `vim_block_insert_start` 进入 Insert 并记录 `BlockInsert`，Esc 时 `vim_block_insert_finish` 把首行输入文本复制到其余行同一列（`c` 删除后同样按块插入复制）；`vim_move_to` 在块模式保持折叠光标；新增 3 条冒烟（块删除、I 左插入、A 右插入）。
- **LSP 智能扩选/缩选**：命令 `expand selection` / `shrink selection`（`Shift+Alt+Right/Left`，`editor_key` 优先拦截）；`expand_selection` 在服务器支持 `selectionRange` 时发请求并在 `PendingKind::SelectionRange` 中选择包含当前选区且严格更大的最近节点、记录 `selection_history`；本地回退 `local_expand_selection` 为 单词→行→文档，`local_shrink_selection` 回退单词或塌缩；文档切换清理历史；fake LSP 增加 `selectionRangeProvider` 与嵌套范围响应；新增 3 条冒烟（两次扩展 `(9)`、缩回 `(2)`、无 LSP 回退 `(2)`）。
- **测试**：单测 120 条全过（editor 20、ui 11、app 16、core 58、lsp 15）；新增冒烟 9 条（Sticky 2、Vim 块 3、Git 按行 1、LSP 选区 3）全部通过，相关 Git 历史/差异冒烟回归通过；README 功能与已知限制同步。

### 第五十批：v0.6.0 发布准备

- 版本升级：`Cargo.toml` 与 `Cargo.lock`（5 个 liditor crate）→ **0.6.0**；`.release-trigger`、`release-portable.yml`（VERSION 0.6.0、发布说明新增 0.6.0 许可变更/语法高亮/Sticky Scroll/Git 按行暂存与提交图/Vim 块/LSP 智能选区、测试数 120 单测/182 冒烟、Rune 补丁 0001–0007、已知限制）同步；README 状态、功能/已知限制标题与许可段落（自 0.6.0 起 MITNC-1.0，0.5.2 及更早仍为 MIT）更新。

### 第五十一批：接收云智能体分支并发布 v0.6.1

- **接收**：云端 `fix/demo-safety-polish` 线性链（98 个提交，CI Linux+Windows 全绿）快进合并进本地 `main` / `v0.3-refactor`；敏感扫描无课程文档/个人路径；Rune 补丁 0001–0007 校验通过。
- **文案与讲解清理**：源码注释和 `docs/CODE_WALKTHROUGH*.md` 中内部 Wave 1–4 / 底座分支 / 完整分支叙述改为版本化表述（保持行号不变以维持导读链接）；`brand.rs` 补顶部中文模块导读；导读统计改为“53 个 `.rs` 约 1,000 行中文注释，所有生产文件第一屏有中文 `//!` 导读”；更新 Q20/质量表为当前版本描述。
- **版本发布**：`Cargo.toml` / `Cargo.lock` 五个 crate → 0.6.1；`.release-trigger` 更新触发便携包发布；`CHANGELOG.md` 转入 v0.6.1（2026-12-23）条目；`release-notes/v0.6.1.md` 补充「代码导读与注释」亮点；双语 README 校验示例文件名更新为 0.6.1；发布由 `release-portable.yml` 自动从 `release-notes/v0.6.1.md` 生成双语正文并读取 Cargo 版本号。
- **验证**：本地 193 个单元测试、关键冒烟（配置往返、跨文件替换、Vim 块插入）通过；推送 `main` / `v0.3-refactor` 后 CI 与 Release 待确认。


### 第五十二批：v0.6.1 后交互打磨（粘性滚动、Markdown/LaTeX/Mermaid、小地图与悬停预览）

- **粘性滚动融合**：`sticky_scroll` 宽度改为编辑区宽度（避开小地图），背景改用 `p.bg`、等宽字体、按标题缩进偏移、细线底边与左侧细强调条，去掉割裂的 `›` 图标；`views/mod.rs` 传入 `editor_w - 74`。
- **Markdown 复杂格式修复**：`liditor_core::text::markdown_sections`/`section_at` 重写为围栏（反引号/波浪线）感知的 ATX 标题扫描，跳过代码块内 `#` 注释与 `#include`/`#hashtag` 非标题行；含引用链接/脚注定义的文档保持单段以保证定义跨全文解析。新增 core 单测。
- **LaTeX 渲染唤醒**：`App` 新增 `math_client: rune_kit::math::Client`，`setup` 注册 waker，`poll` 预览可见时 `hold()` 并 `changed()` 唤醒重绘，修复公式后台渲染完成后界面不刷新的问题。
- **小地图升级**：新增 `liditor-editor::minimap` 纯模块（按高度预算采样行、统计缩进/可见列、合并语法 token 片段，带 4 条单测）；`views/editor.rs::minimap` 用语法色板画 `Code` 模式代码轮廓或 `Bars` 模式粗横条，光标行 accent 标记、悬停竖线标记；新增 `MinimapMode` 配置（默认 `code`，支持 `minimap_mode = "code" | "bars"`）、设置页分段控件与 i18n；`minimap_preview` 悬停显示目标行 + 上下文 9 行卡片并定位在编辑区右侧。
- **测试**：全量单测 198 项通过（core 73 / editor 25 / lsp 24 / ui 11 / app 65）；冒烟新增 5 条（小地图悬停预览与默认代码轮廓、bars 配置、设置切换持久化、复杂 Markdown 围栏/公式/Mermaid 保持 3 节、编辑后新输入 LaTeX 自动唤醒渲染）；`--only=minimap` 5/5、sticky 2/2、complex markdown 1/1、edited markdown 1/1、`layout.py` 6/6 均通过；README 双语功能/配置与 CHANGELOG Unreleased 同步。未发版、未改版本号（保持 0.6.1）。

### 第五十三批：作者历史清理与全历史 MITNC-1.0 统一

- **作者重写**：用 `git filter-repo` 重写全部 242 个提交的 author/committer 为 `Zhyuan0001 <jackyuan0001@sjtu.edu.cn>`，移除 `Co-Authored-By: Kai` 尾注，历史中的 `editor-lite bot`、`ci`、`github-actions[bot]` 等身份全部清除。
- **许可统一**：所有历史提交与标签的 `LICENSE` 文件替换为 MITNC-1.0（版权行只保留 `Copyright (c) 2026 Zhyuan0001`）；README（双语）、CHANGELOG、release-notes（模板/0.6.0/0.6.1）、打包脚本里的「0.5.2 及更早版本仍为 MIT」表述全部改为「所有发布版本与历史版本统一按 MITNC-1.0 授权分发，此前 MIT 条款撤回并由 MITNC-1.0 替代」。
- **验证**：`git log --all` 仅剩单一作者/提交者、无 Co-Authored-By；v0.1.0–v0.6.1 各标签 `LICENSE` 均为 MITNC-1.0；重写前完整备份位于 `../liditor-pre-rewrite-20261224.bundle`。


### 第五十四批：高分辨率 Logo、SVG 图标与「关于 Liditor」信息面板

- **Logo**：由 `assets/icon.svg` 重新栅格化透明的 `assets/icons/liditor-512.png`（修复旧 512 PNG 白底不透明问题），生成 `liditor-512.rgba` 并接入 `icon_rgba.rs` / `brand.rs`（256→512）；新增 `views::brand_mark` 统一圆角底托 + 强调环 + 柔和阴影。
- **SVG 图标集**：`liditor-ui/icons.rs` 新增 LAYERS、PALETTE、SLIDERS、MARKDOWN、KEYBOARD、INFO、USER、REPO、LICENSE、CPU、TAG、OPEN_FILE、GOTO_FILE、GOTO_LINE、COMMAND（16px 网格、1.4 描边、圆角端点）；空白编辑区改为大号 `brand_mark(108)` + Liditor 标题 + 带 SVG 图标的三个按钮；欢迎页动作与最近文件夹全部换成 SVG 图标并加版权/仓库页脚；设置标题用 30px `brand_mark`，分类导航改用 SVG 图标。
- **关于面板**：App 新增 `about_open`，命令/帮助菜单打开 `about_view`（浮层 + 遮罩、Esc/关闭按钮关闭）；展示 92px 品牌图标、Liditor、版本徽标 v0.6.1、简介、开发者 Zhyuan0001、项目仓库 github.com/Zhyuan0001/liditor（复制按钮写剪贴板并弹 Toast）、许可证 MITNC-1.0、技术栈 Rust · Rune · wgpu、版权；设置左侧底部新增「关于 Liditor v0.6.1」入口。
- **测试**：冒烟更新 about 弹窗、复制仓库地址、设置入口、Toast 关闭/自动消失（改用 Vim 切换命令触发）均通过；空白编辑区、启动页、设置页回归通过；截图复核空白页/关于/设置/欢迎页。

### 第五十五批：云端审查问题修复（lsp.no_result 翻译与 demo.md 刷新）

- **lsp.no_result**：`crates/liditor-ui/src/i18n.rs` 补 `("lsp.no_result", "无悬停信息", "No hover info")`；`lsp_ops.rs` 悬停测试补充空结果断言（使用翻译而非原始 key）；i18n 单测同步。
- **demo.md**：根目录演示文档从旧的 “Rune Edit / LSP 故意不做” 更新为 Liditor 专属展示（能力表、Rust 代码块、Mermaid 架构图、LaTeX 公式、任务列表、项目仓库/许可/开发者信息）。
- **云端建议保留项**：主动 Git 操作/外部格式化同步执行、Snippet 单停点保持现状，封板前不改架构。


### 第五十六批：v0.6.2 发布准备

- `Cargo.toml` / `Cargo.lock` 五个 liditor crate → **0.6.2**；`.release-trigger` 更新；`CHANGELOG.md` 将 Unreleased 转入 v0.6.2（2026-12-24）并加发布链接；新建 `release-notes/v0.6.2.md` 双语发布说明（粘性滚动/小地图、Markdown/LaTeX/Mermaid、Logo/SVG 图标/关于面板、lsp.no_result 与 demo.md 修复）；双语 README 校验示例更新为 0.6.2；`release-notes/README.md` 示例同步。
- 发布由 `release-portable.yml` 自动读取 Cargo 版本号与 `release-notes/v0.6.2.md` 生成双语正文与 v0.6.2 便携包。


### 第五十七批：v0.6.3 条纹 Logo 热修复

- 发现 0.6.2 的 512px Logo 由 ImageMagick MSVG 渲染渐变时每行交替输出渐变色端点，产生横向条纹；改用 Python/Pillow 超采样矢量路径（圆角/折角/渐变/内描边）重新生成无条纹透明 `assets/icons/liditor-512.png` 与 `liditor-512.rgba`，浅色主题截图确认干净。
- 同步修复 CI 失败的编辑 Markdown 自动渲染 LaTeX 冒烟：`typed()` 每字符 35ms，按键 Enter 需排在字符串输入完成后，公式改为多行 `$$` 块并延长等待；本地通过。
- 版本升至 0.6.3：Cargo.toml/Cargo.lock、README 校验示例、`.release-trigger`、`CHANGELOG.md`、`release-notes/v0.6.3.md`。


### 第五十八批：云端三包（P1/P2/P3）审查落地与合并（2026-12-25，不发版）

- **PR #1 P1（稳定性与测试根因）** `fix/p1-preview-math-smoke` 快进合并为 `388af70`：Markdown 预览节流补尾部唤醒（`preview_debounce` + 5 条单测，180ms 窗口内的最后一次编辑不再丢帧）；LaTeX 数学冷启动修复（补丁 0008：worker 预热、`Invalid`/`Transient` 分流、500ms 单次预算 + 3 次退避重试、`clear_bitmaps` 清理 `Failed`、`pending_count`）；`tests/smoke.py` 支持 `--settle` 并改用确定性等待替代固定 sleep。Rune 补丁链本地升级到 8 个（`apply-rune-patches.sh ../rune` 校验通过）。
- **PR #2 P2（CI / 发布门禁）** `chore/p2-ci-release-gates` 变基后 CI Linux/Windows 全绿，快进合并为 `3182bb1`：push 仅 `main` + `pull_request` + `workflow_dispatch`，按 ref 并发取消旧跑；所有 checkout 锁定 `github.sha`；发布先跑全工作区单测 → 打生产包并记录 SHA256 → 另建带 `rune/tooling` 的 release 冒烟二进制跑 `--fast` → 校验 `sha256sum -c` 防污染 → `publish` 仅 `main` 且 `target_commitish` 固定；Release 正文自动读取 `release-notes/v<版本>.md`（缺省回退模板）；actions 升级到 node24 版本（checkout/setup-node/upload-artifact/download-artifact v5/v5/v7/v7、action-gh-release v3）。
- **PR #3 P3（文档漂移与文案校准）** `docs/p3-readme-doc-drift` 变基后 CI 全绿，快进合并为 `463c80f`：双语 README 指标改为 v0.6.3 可复现实测（`App::init` 2.1ms、`startup root=` 60.0ms、外部墙钟 85.8ms、Linux 包 21.90MiB、二进制 51.77MiB），发布/许可证政策与 `release-notes/`、打包脚本说明对齐（MITNC-1.0；此前 MIT 副本保持原授权）；新增 `scripts/bench-startup.py`（启动与包体积复现）与 `scripts/check-doc-links.py`（导读行号与文档相对链接校验，`--fix` 刷新）；Markdown 模式「预览编辑 / Live Edit」更名「上下双栏 / Live Stack」并同步设置搜索与说明。
- 本地验证：`cargo test --workspace` **203 项通过**（app 70 / core 73 / editor 25 / lsp 24 / ui 11）；三包均先等 CI 绿再合并；本轮**不升级版本号、不触发 Release**（仍为 0.6.3）。


### 第五十九批：命令行打开 `path[:line[:col]]`、`-` 标准输入与 `--version`

- 新增 `crates/liditor-app/src/cli.rs`：`parse_open_args` 跳过 `--` 选项、保留单独的 `-`；`split_line_col` 从右侧最多剥两段 `:<数字>`（保留 Windows 盘符 `C:\...`）；`resolve_root` 在无 `LIDITOR_ROOT/EDITOR_ROOT` 时按目标推断工作区（目录→该目录、cwd 外文件→父目录、cwd 内文件或无目标→cwd）；`App::open_cli_targets` 依次打开目标、`-` 读标准输入进未命名缓冲区、最后一个带行号的文件跳转到 1 起行列（仅文件确实打开成功时跳转），并设置 `cli_scroll` 让 `poll` 用 `scroll_to_y` 把目标行滚到视口顶部（按折叠隐藏行换算显示行，重试一帧防首帧视图未挂载）。
- `app::init` 读取 `rune::extra_args()`（Rune 工具参数先被剥离；`#[cfg(test)]` 下恒为空，避免 `cargo test` 过滤词被当成文件）；命令行给了目标时不再自动打开工作区首个文件；`main.rs` 增加 `--version`/`-V` 与正式构建的 `--help`/`-h` 用法输出（用 `writeln!` 忽略无控制台的 Windows GUI 输出错误）。
- 测试：`cli` 单元测试通过；新增冒烟 3 条（`cli opens file at line and column`、`cli stdin opens an untitled buffer`、`cli version prints the crate version`）全部 PASS；`cargo test --workspace` 207 项通过；无头 `--snap` 对比第 1 行与第 150 行截图确认编辑区确实滚动到目标行（状态栏「行 150，列 1」）；`scripts/check-doc-links.py` 0 stale（外移后导读行号已 `--fix` 刷新）。
- 文档：双语 README「命令行 / Command Line」章节与 `LIDITOR_ROOT` 说明同步。


### 第六十批：分支统一为单一 `main`（2026-12-26）

- 确认 12 条旧分支均已并入 `main`（`git merge-base --is-ancestor` 全部通过）：`v0.3-refactor`、`chore/p2-ci-release-gates`、`docs/bilingual-readme-release`、`docs/code-comments-walkthrough`、`docs/p3-readme-doc-drift`、`feat/cli-open-path`、`fix/0.6.1-stability`、`fix/config-keys-roundtrip`、`fix/demo-safety-polish`、`fix/lsp-context-and-edits`、`fix/p1-preview-math-smoke`、`fix/replace-vim-git-polish`。
- 远端与本地均删除上述 12 条分支并 `git fetch --prune`；仓库只保留 `main`（默认分支，`894da2c`），23 个 tag 与已发布 Release 不动。
- 贡献者核对：全部 261 个提交的 author/committer 统一为 `Zhyuan0001 <jackyuan0001@sjtu.edu.cn>`，无其他身份/`Co-Authored-By`。
- 说明：上文历史批次提到的 `v0.3-refactor` 等旧分支名只作开发记录保留；此后只在 `main` 上直接提交或用短命分支、合并后即删。CI（push 仅 `main` + PR）与 Release（仅 `main`）此前已由 P2 收窄，无需改动。


### 第六十一批：粘性滚动修正与对齐 + 小地图悬停预览语法高亮

- **粘性滚动 bug 修复**：`sticky_scope_lines` 原来用 `(off - 2.0) / line_h` 估算顶部行，漏掉 CodeEditor 顶部 8pt 内边距（`PAD_Y`），每行边界提前约 1/3 行吸顶、把还露在顶端的真实标题重复盖住；改为 `top_display_line(off, line_h)` 先扣 `CODE_EDITOR_PAD_Y = 8.0` 再取整，并加单测覆盖 0/7.9/8/25.99/26/80pt 边界。`on_vertical_scroll` 回调现在会唤醒一帧（`s.wake`），滚动动画最后一帧结束后 `poll` 再按最终偏移重算 `sticky_headers`，不再停在旧标题上。
- **粘性滚动视觉对齐**：旧实现用 `MONO_CAPTION` + `pl(12 + indent*4)`，既没对齐代码列又把行首空格重复缩进一次；改为按 CodeEditor 同一公式测出 gutter 宽（数字位数测量 + 两侧 10pt + 折叠列 14pt）加 code-pane 左内边距 10pt 作为 `code_x`，使用与编辑区相同的 `kit.ty.mono` 字体与原始行缩进直接落在代码列上；标签复用 `minimap::preview_lines` 做语法着色，行左侧细强调条 + 底部细分隔线 + 轻阴影，选中悬停/点击跳转保持。
- **小地图悬停预览升级**：新增 `liditor-editor::minimap::preview_lines(text, focus, lang, context, max_chars)` 纯函数（整篇高亮取上下文窗、保留跨行注释/字符串着色、按字符裁剪、去 CRLF 与行尾空白）及 3 条单测；`minimap_preview` 改用 `kit.ty.mono` 字号、语法高亮 spans、目标行强调条 + 强调底色 + 强调色行号、`L<N>` 徽标 + 语言标签 + 分隔线、按目标行居中定位、加宽卡片（0.52×编辑区宽，320–440pt，常用代码行不再过早省略）。
- **验证**：`cargo test --workspace` 211 项通过（app 75 / core 73 / editor 28 / lsp 24 / ui 11）；冒烟 `--only=sticky` 2/2、`--only="minimap hover"` 1/1 PASS；无头 `--snap` 截图复核粘性标题与代码列对齐、语法着色，小地图预览显示逐 token 语法色与目标行高亮；`scripts/check-doc-links.py` 0 stale（外移后 2 处导读行号已刷新）。不发版、不改版本号。


### 第六十二批：CSV / TSV 只读表格预览

- **解析器**：新增 `liditor-core::delimited`（`Table` / `parse_table` + 5 条单测）：支持双引号字段内的分隔符、换行与 `""` 转义，`\n` / `\r\n` / `\r` 行终止，TSV 制表符分隔，去尾换行不多出行；达到行/列预算立即停止并置 `truncated_rows` / `truncated_cols`，大文件不卡顿。
- **表格视图**：新增 `views/table.rs`：最多 200 行 × 24 列只读网格（首行表头高亮、行号列、隔行浅底色、1px 网格线、单元格单行截断、双向滚动），截断时顶部显示「仅预览前 N 行、前 M 列」提示，空数据有占位文案；复用 Modern/玻璃/Classic 面板样式。
- **切换与接线**：`App.csv_table` + `Doc::is_table/table_delimiter`；`toggle preview` 命令（`Ctrl+E`）对 CSV/TSV 切表格、对 Markdown 保持原逻辑；标签栏为 CSV/TSV 显示「源代码 / 表格」按钮（`table-view-source` / `table-view-table`）；表格模式下隐藏小地图与粘性滚动；`files::is_text_file` 白名单补上 `tsv`（顺手大小写无关匹配扩展名，此前 `.tsv` 不会出现在资源管理器/快速打开里）。
- **测试**：`cargo test --workspace` 全过（core 78，含 delimited 5 条；app 75 / editor 28 / lsp 24 / ui 11）；冒烟新增 `csv table preview renders parsed cells`（点击标签栏按钮，断言 `csv-preview`/`csv-table`/引号内逗号单元格）与 `tsv table preview toggles with Ctrl+E`（两次 Ctrl+E 回到源代码）；无头 `--snap` 截图复核表格外观；双语 README 功能表新增「表格预览 / Table Preview」行。不发版、不改版本号。


### 第六十三批：图片 / SVG 只读预览

- **文件识别**：`files::is_image_file`（png/jpg/jpeg/gif/webp/bmp/ico/svg/svgz/avif/jxl）与 `is_listed_file = is_text_file || is_image_file` 接入资源管理器与快速打开；`App::open` 对图片走专用分支（空文本缓冲区 + `read_only`，不读二进制当文本），`reload_from_disk` 对外部修改的图片只刷新时间戳并丢弃旧解码句柄；`Doc::is_image` 按文件名扩展名判断；`toggle_preview` 对图片忽略 `Ctrl+E`。
- **解码与查看器**：新增 `views/image.rs`：`ImageCache::file_scaled(path, 2048, 1.0)` 后台解码（PNG/JPEG/GIF/WebP/BMP/ICO/AVIF/JXL/SVG，SVG 由 resvg 光栅化并保留原始逻辑尺寸），解码句柄保存在 `App.image_handles`（按路径强引用，避免视图重建时句柄被丢弃导致解码任务取消）；工具条显示文件名 / 原始尺寸 / 格式，按钮支持缩小 / 放大 / 适应窗口 / 1:1，`Ctrl+滚轮` 缩放，`scroll_xy` 双向滚动平移；解码中/失败有中英文占位文案；画布尺寸超出视口时可滚动，小于视口时居中。
- **周边适配**：状态栏语言槽对图片显示「图片 / Image」；文件徽标修正为按扩展名判断图片图标（原先拿完整文件名比扩展名导致图片永远显示 `Fl`）；`is_listed_file` 补齐 `.tsv` 等列表过滤。
- **测试**：`cargo test --workspace` 全过；冒烟新增 `image preview renders SVG and supports 1:1 zoom`（打开 SVG、点 1:1 断言 `100%` 与 `160 × 90`）与 `image preview decodes PNG dimensions`（1 个 8×5 PNG 十六进制夹具断言 `8 × 5` / `PNG`）；无头 `--snap` 截图复核 SVG 渲染、工具条与状态栏；双语 README 功能表新增「图片预览 / Image Preview」行。不发版、不改版本号。


### 第六十四批：资源管理器显示全部文件并按类型区分

- **移除白名单过滤**：`files::scan_files` 不再按扩展名白名单过滤；资源管理器 `collect_entries` 不再跳过隐藏文件/`target`/`node_modules`，仅保留 `.git` 内部目录隐藏（原有 300/目录、2000 行与深度上限保留）。打开文件夹/启动时默认自动打开的文件优先 `.md`，其次首个非 `Other` 文件。
- **文件分类**：`files::FileKind::{Text, Image, Other}` + `file_kind`（只按名称/扩展名判断，避免树每帧读文件内容）；`looks_binary` / `file_looks_binary`（前 8 KiB 含 NUL 或控制字符比例高判为二进制）。资源管理器中文本文件保留彩色语言徽标，图片显示图片图标，其余文件显示淡色通用文件图标 + 名称变淡 + 悬停提示。
- **二进制安全打开**：`Doc.binary` 字段；`App::open` 对 `FileKind::Other` 且内容为二进制的文件创建只读二进制文档，不使用文本解码器，改由新增 `views/binary.rs` 显示文件图标、名称、大小/格式与「二进制文件，无法以文本方式显示」信息页；未知扩展名的文本文件（如 `.xyz`）仍走普通文本编辑器；状态栏对图片/二进制隐藏行列、编码、换行等文本芯片，语言槽分别显示「图片 / 二进制」；`reload_from_disk` 对图片/二进制只刷新时间戳；`Ctrl+E` 对二进制忽略。
- **测试**：新增 `kind_tests`（分类与二进制嗅探 2 条）；冒烟新增 `explorer lists hidden unknown and binary files`、`binary file opens in the read-only info pane`、`unknown extension text file stays editable`；无头 `--snap` 截图复核文件树（`.github`、`.env`、`src`、`target`、`blob.bin`、`notes.xyz`、`pic.svg`）与二进制信息页；双语 README「项目与搜索」行同步。不发版、不改版本号。

### 第六十五批：发布前小打磨与 v0.7.0 准备（2027-01-01）

- **打磨**：资源管理器文件计数加 tooltip（`sidebar.file_count_tip`，说明是遵循 `.gitignore` 的索引文件数，树里仍显示其余文件）；快速打开文件列表复用 `sidebar::file_badge_for_kind` 增加文本语言徽标 / 图片图标 / 淡色通用图标；`CODE_WALKTHROUGH` 双语补齐 `cli.rs`、`views/table.rs / image.rs / binary.rs` 速查行、演示前清单改为支持命令行打开并提示准备 CSV/图片/二进制/`.env` 演示 fixture、新增 Q23–Q26（CLI、粘性滚动与小地图、CSV/TSV 表格、图片/二进制/全文件资源管理器），单测数量更新为 218；导读行号用 `check-doc-links.py --fix` 刷新。
- **版本与发布准备**：`Cargo.toml` / `Cargo.lock` 五个 crate → **0.7.0**；`CHANGELOG.md` 新增 v0.7.0（2027-01-01）双语条目；新增 `release-notes/v0.7.0.md` 双语发布说明；README 双语校验示例文件名更新为 0.7.0（启动实测表仍保留 v0.6.3 口径）；`.release-trigger` 更新触发便携包发布。
- 发布工作流（`release-portable.yml`）会自动先跑全工作区单测、构建生产包、另跑 release 冒烟、校验 SHA256 再发布 `v0.7.0`；`publish` 仅 `main` 执行。
- 首次 v0.7.0 发布时 Linux 作业卡在 release-profile 全量冒烟（40+ 分钟无输出，取消处理）：改为 `--fast --release-gate` 代表性子集（15 条：CLI / 表格 / 图片 / 资源管理器 / 二进制 / 粘性滚动 / 小地图 / Markdown / 状态栏 / 保存 / Git / F12），加 `python3 -u` 行缓冲与 `timeout 1200` 兜底；全量 `--fast` 冒烟仍由 push main 的 `ci` 每次执行。
