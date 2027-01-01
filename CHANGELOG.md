# Changelog / 更新日志

<p align="left">
  <a href="./README.md">English README</a> · <a href="./README.zh-CN.md">中文 README</a> · <a href="https://github.com/Zhyuan0001/liditor/releases">GitHub Releases</a>
</p>

Every released version lists concise **English** highlights first, followed by **简体中文**. Each version only lists its own delta — no stacked historical changelogs.

每个版本均先列出英文亮点，再列出对应的简体中文说明，只写该版本自身的变化，不重复堆砌历史日志。

**License note / 许可证说明：** Current Liditor source and new releases are distributed under **MITNC-1.0** (`LicenseRef-MITNC-1.0`, source-available). Copies and release archives originally obtained under the MIT license remain licensed under their original MIT terms — an MIT license grant to an existing copy cannot be retroactively withdrawn by editing a repository's license file. See [`LICENSE`](./LICENSE).
当前 Liditor 源码与新发布版本按 **MITNC-1.0**（`LicenseRef-MITNC-1.0`，源码可用许可证）分发。此前已按 MIT 许可证获取的副本与发布压缩包，仍按其原本获得的 MIT 条款继续有效——修改仓库 `LICENSE` 文件不能追溯撤回已经授予给既有副本的 MIT 授权。详见 [`LICENSE`](./LICENSE)。

**Bilingual release policy / 双语发布政策：** Starting after `v0.6.0`, new GitHub Release pages are generated automatically from `release-notes/v<version>.md` in **English + 简体中文** (`v0.6.1` onward is already live). Earlier Releases (`v0.1.0`–`v0.6.0`) were published with English-only pages; their pages and assets stay untouched and their per-version bilingual notes are collected right here.
自 `v0.6.0` 之后的下一个版本起，新的 GitHub Release 网页正文由 `release-notes/v<version>.md` 自动生成中英双语（`v0.6.1` 起均已双语上线）。更早的 Release 页面（`v0.1.0`–`v0.6.0`）发布时为英文正文，原网页与附件保持不动，对应的双语说明按版本整理在本文件中。

---

## v0.7.0 — 2027-01-01

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.7.0) · Licence: **MITNC-1.0** · Archives: `liditor-0.7.0-*`
Standalone bilingual file: [`release-notes/v0.7.0.md`](./release-notes/v0.7.0.md)

**English**

- **Command line:** `liditor path[:line[:col]]` opens a file (or folder as workspace) and scrolls the target line into view; `liditor -` reads standard input into an untitled buffer; `--version` / `-V` (and `--help` in production builds) print version/usage. Workspace root is inferred from the target when `LIDITOR_ROOT` is unset. (4 CLI unit tests + 3 smoke cases.)
- **Editor reliability:** Markdown preview now schedules a trailing-edge wake inside the 180 ms throttle so the last edit is never lost; LaTeX math rendering warms the sandbox/font caches, distinguishes deterministic vs transient failures, retries up to 3 times with backoff (Rune patch 0008), and clears `Failed` entries when previews rest; headless `--settle` readiness replaces fixed sleeps in smoke tests.
- **Sticky Scroll & minimap:** sticky scope headers subtract the editor's 8 pt top padding before mapping display lines (no early/duplicate pinning), refresh once after scroll animation settles, align with the gutter/code column and use syntax-coloured labels; the minimap hover card shows a syntax-highlighted context window with an accent bar, tinted row and accent line number on the target line and a wider card.
- **CSV/TSV table preview:** `Ctrl+E` or the tab-bar Source/Table buttons toggle a read-only grid (header row, row numbers, alternating rows, grid lines, two-way scrolling); quoted fields support delimiters, newlines and `""` escapes; previews are capped at 200 rows × 24 columns with a truncation note.
- **Image / SVG viewer:** PNG, JPEG, GIF, WebP, BMP, ICO, AVIF, JXL and SVG files open in a read-only viewer (SVG rasterized from vector) with natural dimensions/format in the toolbar, zoom out/in, Fit, 1:1, `Ctrl+wheel` zoom and two-way scrolling.
- **Explorer shows everything:** all workspace files and folders (only `.git` stays hidden) with visual distinction — coloured language badges for text, a picture icon for images, and a muted generic icon for other/binary files; binary files open in a read-only info pane instead of lossy text, while unknown-extension text files still open in the editor; `.tsv` is now listed in the workspace index.
- **Engineering & docs:** CI only runs on `main` pushes and PRs with concurrency cancellation, pinned checkout SHAs, full-workspace unit tests, release-profile smoke tests and checksum verification before publishing; actions upgraded to Node 24; bilingual release notes are generated from `release-notes/v<version>.md`; added `scripts/bench-startup.py` and `scripts/check-doc-links.py`; bilingual README metrics/policies and the 26-question code walkthrough updated; repository consolidated to a single `main` branch.

**简体中文**

- **命令行：** `liditor path[:line[:col]]` 打开文件（或把文件夹作为工作区）并把目标行滚到视口顶部；`liditor -` 从标准输入读入未命名缓冲区；`--version` / `-V`（正式构建还有 `--help`）打印版本/用法。未设置 `LIDITOR_ROOT` 时按目标推断工作区根。含 4 条 CLI 单测与 3 条冒烟。
- **编辑可靠性：** Markdown 预览在 180 ms 节流窗口内安排尾部唤醒，不再丢失最后一次编辑；LaTeX 数学渲染预热沙箱/字体缓存，区分确定性/瞬时失败并最多退避重试 3 次（Rune 补丁 0008），所有预览休息后清理 `Failed` 缓存；无头 `--settle` 就绪等待替代冒烟里的固定 sleep。
- **粘性滚动与小地图：** 吸顶标题先扣除编辑区 8pt 顶内边距再换算显示行（不再提前吸顶或重复盖住标题），滚动动画结束后再刷新一帧，按 gutter/代码列对齐并语法着色；小地图悬停卡片显示语法着色的上下文窗口，目标行带强调条、底色与强调色行号，卡片加宽。
- **CSV/TSV 表格预览：** `Ctrl+E` 或标签栏「源代码 / 表格」按钮切换只读网格（表头行、行号列、隔行底色、格线、双向滚动）；引号字段支持分隔符、换行与 `""` 转义；最多预览 200 行 × 24 列并提示截断。
- **图片 / SVG 查看器：** PNG、JPEG、GIF、WebP、BMP、ICO、AVIF、JXL、SVG 在只读查看器中打开（SVG 由矢量光栅化），工具条显示原始尺寸/格式，支持缩小/放大/适应/1:1、`Ctrl+滚轮` 缩放与双向滚动。
- **资源管理器显示全部文件：** 除 `.git` 外列出所有文件/文件夹并用样式区分——文本用彩色语言徽标、图片用图片图标、其他/二进制用淡色通用图标；二进制进入只读信息页而不再按文本解码成乱码，未知扩展名的文本仍可在编辑器打开；工作区索引补齐 `.tsv`。
- **工程与文档：** CI 仅在 `main` 推送与 PR 触发并按 ref 取消旧跑，checkout 固定 SHA；发布前强制执行全工作区单测、release 冒烟与 SHA256 校验；actions 升级到 Node 24；Release 正文自动读取 `release-notes/v<版本>.md` 生成双语；新增 `scripts/bench-startup.py` 与 `scripts/check-doc-links.py`；双语 README 指标/政策与 26 题代码导读更新；仓库统一为单一 `main` 分支。

## v0.6.3 — 2026-12-24

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.6.3) · Licence: **MITNC-1.0** · Archives: `liditor-0.6.3-*`
Standalone bilingual file: [`release-notes/v0.6.3.md`](./release-notes/v0.6.3.md)

**English**

- **Logo hotfix:** regenerated the 512px transparent logo asset with clean gradients and rounded corners, removing the horizontal banding/stripes introduced in 0.6.2.
- Includes the stabilized edited-Markdown LaTeX smoke-test timing from the post-0.6.2 test fix.

**简体中文**

- **Logo 热修复：** 重新生成 512px 透明 Logo 资源，渐变与圆角干净无横纹，修复 0.6.2 引入的横向条纹问题。
- 包含 0.6.2 发布后补推的 Markdown 内输入 LaTeX 冒烟时序修复。

## v0.6.2 — 2026-12-24

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.6.2) · Licence: **MITNC-1.0** · Archives: `liditor-0.6.2-*`
Standalone bilingual file: [`release-notes/v0.6.2.md`](./release-notes/v0.6.2.md)

**English**

- Sticky Scroll rows now match the editor background, monospace typography and header indentation, and stay within the editor width so the minimap remains visible.
- Markdown preview: section splitting only uses real ATX headings outside fenced code blocks and keeps reference-definition documents whole; background LaTeX renders wake the UI immediately so complex Markdown, Mermaid and math stay intact.
- Minimap: syntax-coloured code-shape rendering by default with an optional coarse Bars mode (`minimap_mode = "code" | "bars"` under Settings → Display) and a hover code-preview card highlighting the target line.
- Branding and icons: 512px transparent HiDPI logo, a complete SVG icon set for the empty editor, welcome page and Settings navigation, plus a dedicated About dialog with version, developer, repository, licence and tech-stack information (also reachable from Settings).
- Fixes: hover with no LSP result now shows a translated “No hover info” notice instead of the raw `lsp.no_result` key; `demo.md` is refreshed as a Liditor feature showcase.

**简体中文**

- 吸顶作用域头改为与编辑区统一的背景、等宽字体和标题缩进，并限定在编辑区宽度内，不再盖住小地图。
- Markdown 预览分节只按围栏代码块之外的真实 ATX 标题切分，带引用定义的文档保持整段；后台 LaTeX 渲染完成后主动唤醒界面重绘，复杂 Markdown、Mermaid 与公式不再被切坏或停住。
- 小地图默认按语法着色复现代码轮廓，可在 设置 → 显示 / `minimap_mode` 切换粗横条；鼠标悬停显示附近代码预览卡片并高亮目标行。
- 品牌与图标：升级 512px 透明高分辨率 Logo，为空白编辑区、欢迎页与设置导航补齐精细 SVG 图标，并新增完整「关于 Liditor」面板（版本、开发者、项目仓库、许可证、技术栈，设置页与帮助菜单均可打开）。
- 修复：LSP 悬停无结果时显示已翻译的「无悬停信息」提示，不再露出 `lsp.no_result` 原始键名；`demo.md` 重写为 Liditor 功能演示文档。

---

## v0.6.1 — 2026-12-23

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.6.1) · Licence: **MITNC-1.0** · Archives: `liditor-0.6.1-*`
Standalone bilingual file: [`release-notes/v0.6.1.md`](./release-notes/v0.6.1.md)

**English**

- LSP response routing, completion key handling and auto-import undo grouping, safe `WorkspaceEdit` and Windows/symlink URI canonicalization on rename/delete.
- Git line-staging CRLF/EOF handling, cross-workspace stale event isolation, Discard reload semantics, and gutter marks on unborn `HEAD`.
- Lossless TOML string round-trips, shell-style quoted LSP command parsing, `[keys]` deduplication, and atomic config writes.
- Preview-matched cross-file replace (memory-only undo-grouped edits on open buffers, lossless encoding + atomic writes on disk, read-only safe), Vim block-insert grouped undo, and LSP format-on-save routing/fallback.
- Bilingual README/CHANGELOG/release notes, Chinese module/function comments across 53 source files, and a bilingual code walkthrough with architecture, call chains, demo script and Q&As.

**简体中文**

- LSP 响应路由与补全按键/自动导入撤销分组、`WorkspaceEdit` 安全应用，以及 Windows 短路径/符号链接下重命名删除的规范化 URI 匹配。
- Git 按行暂存的 CRLF/末尾无换行处理、跨工作区迟到事件隔离、Discard 正确重载语义，以及未出生分支（unborn HEAD）gutter 变更条支持。
- TOML 字符串无损读写往返、带空格引号 LSP 命令的 shell 式分词、`[keys]` 冲突去重与配置原子写入。
- 与预览一致的跨文件替换（已打开缓冲区在内存中替换并合并为一次撤销、未打开文件无损编码保留并原子写盘、跳过只读缓冲区）、Vim 块插入合并一次撤销，以及 LSP 保存格式化的精确路由与回退。
- 中英双语 README/更新日志/发布说明、53 个源文件的中文模块/函数注释，以及包含架构、调用链、演示剧本与答辩 Q&A 的双语代码导读。

---

## v0.6.0 — 2026-12-21

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.6.0) · Licence: **MITNC-1.0** · Archives: `liditor-0.6.0-*`
Standalone bilingual file: [`release-notes/v0.6.0.md`](./release-notes/v0.6.0.md)

**English**

- **License:** released under MIT + NO CLAUDE (`MITNC-1.0`, source-available); all versions are distributed under MITNC-1.0.
- **Syntax highlighting fixes:** rainbow brackets skip string/comment/regex tokens; all 17 syntax token kinds mapped in themes; custom `[syntax]` roles apply; Rune patch `0007` fixes boolean/escape/namespace/variant/constant token grouping.
- **Sticky Scroll & LSP smart selection:** enclosing scope headers pin at the top (up to 3 lines, click to jump back); `Shift+Alt+Right` / `←` uses LSP `selectionRange` with local fallback and shrink history.
- **Git & Vim:** line-level staging on diff hunks (`git apply --cached`) and coloured commit lane graph; Vim `Ctrl+V` block visual mode with `d`/`y`/`c`/`x` and `I`/`A` block insert.

**简体中文**

- **许可证：** 采用 MIT + NO CLAUDE（`MITNC-1.0`，源码可用）许可证；所有版本均按 MITNC-1.0 分发。
- **语法高亮修复：** 彩虹括号跳过字符串/注释/正则；主题映射全部 17 类语法 token；自定义主题 `[syntax]` 角色生效；Rune 补丁 `0007` 修正布尔、转义、命名空间、变体和常量的 token 归类。
- **粘性滚动与智能扩选：** 外层作用域标题吸附在编辑区顶部（最多 3 行，点击跳回）；`Shift+Alt+→` / `←` 支持 LSP `selectionRange` 扩选/缩选并带本地回退与历史记录。
- **Git 与 Vim：** 差异块支持按行暂存（`git apply --cached`）与彩色泳道提交图谱；Vim 新增 `Ctrl+V` 块可视模式及 `d`/`y`/`c`/`x`、块插入 `I`/`A`。

## v0.5.2 — 2026-12-18

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.5.2) · Licence: **MITNC-1.0** · Archives: `liditor-0.5.2-*`

**English**

- **clangd reads VS Code / MPLAB projects:** when no `compile_commands.json` or `compile_flags.txt` exists but `.vscode/c_cpp_properties.json` is present, Liditor translates `includePath` (including recursive `/**` paths), `defines`, `forcedInclude`, C/C++ standards and compiler driver into a private `compile_commands.json` in its state folder and passes it via `--query-driver` / `--compile-commands-dir` without touching project files (JSONC comments supported).
- Includes everything from `v0.5.1`.

**简体中文**

- **clangd 直接支持 VS Code / MPLAB 工程：** 当工程没有 `compile_commands.json` / `compile_flags.txt` 但有 `.vscode/c_cpp_properties.json` 时，Liditor 会把 `includePath`（含 `/**` 递归路径）、宏定义、`forcedInclude`、C/C++ 标准和编译器路径转换成状态目录下的私有 `compile_commands.json` 传给 clangd，不改动你的工程文件（支持 JSONC 注释）。
- 包含 `v0.5.1` 的全部内容。

## v0.5.1 — 2026-12-18

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.5.1) · Licence: **MITNC-1.0** · Archives: `liditor-0.5.1-*`

**English**

- **Vim registers and macros:** named registers `"a`–`"z` for yank/delete/paste, and macro recording/playback with `q{reg}` and `@{reg}`.
- **Regression fixes:** fixes menu hover-vs-click switching and dragging the editor column after removal of the activity rail. Includes everything from `v0.5.0`.

**简体中文**

- **Vim 命名寄存器与宏：** 支持用 `"a`–`"z` 命名寄存器做复制/删除/粘贴，支持 `q{reg}` 录制与 `@{reg}` 回放宏。
- **回归修复：** 修复菜单悬停切换与点击切换互相干扰的问题，以及移除活动栏后的编辑区分栏拖动问题。包含 `v0.5.0` 的全部内容。

## v0.5.0 — 2026-12-18

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.5.0) · Licence: **MITNC-1.0** · Archives: `liditor-0.5.0-*`

**English**

- **Liquid glass & backgrounds:** Windows 11 Desktop Acrylic can be toggled live without restarting; in-app menus/dialogs get specular sheen, diagonal light bands and accent halos. New sliders for `glass_blur`, `glass_tint`, `glass_highlight`, `glass_ambient`, `background_dim`, and `sidebar_opacity` (default 0.82); background presets `aurora` / `sunset` / `ocean` / `solid` / `image` (PNG/JPG/WebP/SVG wallpaper) plus a reset button.
- **Winc-style layout & feedback:** no VS Code activity rail; compact underlined sidebar tabs with the collapse toggle in the tab row; closing the last tab keeps the Explorer and shows a clean right-pane empty state; transient notifications float as bottom glass toast pills (auto-dismiss or click to close); Explorer keyboard navigation and right-click menu; minimap click/drag navigation.
- **Editor power-ups:** built-in snippets (`Tab` expansion, toggleable via `snippets`), LSP-first `format_on_save` (3 s timeout with external formatter fallback), project replace preview (`-`/`+` lines before applying), filterable/paginated Git history, Vim `Y` and linewise `p` fixes, and up to three split panes.
- **Polish & fixes:** faster Settings open (local font list collapsed by default), command palette builds 24 rows without ghost-fade stalls, better light-theme glass contrast, cleaner status-bar messages.

**简体中文**

- **液态玻璃与背景个性化：** Windows 11 桌面亚克力可在设置中即时开关（无需重启）；菜单和弹窗具备镜面高光、斜向光带与强调色光晕。新增模糊强度、着色浓度、液态高光、光晕强度、背景压暗与侧栏不透明度（默认 0.82）滑块，支持极光/日落/海洋/纯色/自定义图片壁纸及一键恢复默认参数。
- **Winc 式布局与交互反馈：** 去掉 VS Code 式竖排活动栏；侧栏采用紧凑下划线标签，收起按钮移到标签行左侧；关闭最后一个标签后保留资源管理器并显示简洁空状态；通知改为底部居中的玻璃 Toast 胶囊（自动消失或点击关闭）；文件树支持键盘导航和右键菜单；小地图支持点击/拖动跳转。
- **进阶编辑能力：** 内置代码片段（`Tab` 展开、可用 `snippets` 开关）、保存格式化优先走 LSP（3 秒超时回退外部格式化器）、项目替换先预览 `-`/`+` 行再应用、Git 提交历史支持搜索过滤与分页加载、Vim 增加 `Y` 并修正整行粘贴 `p`、最多支持三分屏。
- **打磨与修复：** 本地字体列表默认折叠使设置打开更快，命令面板单次构建 24 行消除卡顿残影，提升浅色主题玻璃对比度，精简状态栏提示。

## v0.4.5 — 2026-12-17

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.4.5) · Licence: **MITNC-1.0** · Archives: `liditor-0.4.5-*`

**English**

- **Settings layout:** rebuilt as compact preference rows (pill switches, segmented controls, choice cards, hairline dividers) instead of full-width toggle bars, with mini theme preview cards and stable scrolling.
- **Git settings page:** live repository status (branch, staged, unstaged) with Refresh, `git_blame` and `git_gutter_marks` switches, explicit `git_program` path setting, Open config.toml button and an explanation of where `user.name` / `user.email` are stored (`~/.gitconfig`).
- **LSP settings page:** master `lsp_enabled` switch with `LIDITOR_LSP` override notice, 14 built-in languages with live status and per-language toggles, custom `[lsp]` add/edit/remove form with validation, Re-detect button, and a precedence/config guide.

**简体中文**

- **设置界面布局：** 改为紧凑行式偏好控件（胶囊开关、分段选择器、选项卡、细分隔线），取代整行蓝色按钮，主题卡片提供迷你预览，列表滚动更稳定。
- **Git 设置页：** 实时显示仓库状态（分支、已暂存、未暂存）并可手动刷新，开关 `git_blame` / `git_gutter_marks`，支持指定 `git_program` 路径、一键打开 `config.toml`，并内嵌说明 `user.name` / `user.email` 存放位置（`~/.gitconfig`）。
- **LSP 设置页：** 总开关 `lsp_enabled`（并提示 `LIDITOR_LSP` 环境变量覆盖优先级）、14 种内置语言列表显示实时状态与单独开关、支持添加/编辑/删除自定义 `[lsp]` 条目（带输入校验）、一键重新探测，以及完整的配置优先级说明。

## v0.4.4 — 2026-12-17

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.4.4) · Licence: **MITNC-1.0** · Archives: `liditor-0.4.4-*`

**English**

- **Windows 11 Desktop Acrylic:** opens a transparent DirectComposition window with the OS Acrylic backdrop so top bar, sidebar, tab bar and glass panels blur the desktop and windows behind Liditor. Toggle via `window_backdrop` in Settings or `LIDITOR_WINDOW_BACKDROP=off`; unsupported systems (Windows 10, WARP-only, X11, headless) fall back automatically to in-app glass.
- **Stronger in-app glass:** more translucent panel fills, higher blur radius, fourth aurora ambient layer, brighter top sheen and highlight borders on glass panels.
- **Sharp brand icon:** logo rendered at 256px from `assets/icon.svg` instead of scaling up a 32px bitmap, staying crisp on HiDPI and zoomed views.

**简体中文**

- **Windows 11 桌面亚克力背景：** 使用透明 DirectComposition 窗口加系统 Acrylic 背景，让顶栏、侧栏、标签栏和磨砂面板透出背后的桌面壁纸与其他窗口。可在设置里通过 `window_backdrop` 开关（或环境变量 `LIDITOR_WINDOW_BACKDROP=off`）；不支持的环境（Windows 10、纯 WARP、X11、无头环境）自动回退到界面内玻璃效果。
- **更强的界面内磨砂：** 面板底色更通透，模糊半径提高，增加第四层极光氛围渐变，所有玻璃面板顶部高光与描边更明亮。
- **高清品牌图标：** Logo 改为按 256px 渲染 `assets/icon.svg`（不再拉伸 32px 小图），在高 DPI 与放大视图下边缘锐利。

## v0.4.3 — 2026-12-17

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.4.3) · Licence: **MITNC-1.0** · Archives: `liditor-0.4.3-*`

**English**

- **Unfold fix & empty state:** folds starting below line 1 no longer swallow their header line or lose their gutter arrow; closing the last tab is allowed and shows a clean empty surface with logo, version and quick actions.
- **Chrome & tabs:** flush VS Code-style tabs with a 2pt accent strip on the active tab; Markdown view buttons live in the tab bar only for `.md` files; sidebar toggle moved off the brand logo row (36pt compact rail + header control at this release, simplified further in 0.5.0); two-pane Settings dialog with search + category navigation and new VSync toggle (`vsync`).
- **Popovers & status bar:** breadcrumb moved to a clickable status-bar path chip with popover (Copy Path, Copy Relative Path, Reveal in Explorer, Quick Open); references, Peek, code actions, palette and project search float as frosted cards over a soft scrim instead of replacing the editor page.
- **Visuals & glass:** 35+ colour-coded file-type badges and ~0.5 s hover tooltips on icon buttons; glass effects default on across platforms while CPU rendering still falls back automatically; menu items highlight in the accent colour.

**简体中文**

- **展开折叠修复与空状态：** 修复第 1 行以下的代码块折叠时吞掉标题行、丢失行号栏箭头的 bug；允许关闭最后一个标签页，此时显示带 Logo、版本号和快捷操作按钮的干净空页面。
- **界面结构与标签页：** 标签页紧贴编辑列左缘，当前标签顶部显示 2pt 强调色条；Markdown 视图切换按钮移入标签栏且仅对 Markdown 文件显示；侧栏开关从品牌 Logo 行移出（本版为 36pt 窄活动轨加侧栏头按钮，0.5.0 中进一步简化为标签行按钮）；设置升级为左侧搜索+分类、右侧卡片的经典两栏布局，并新增垂直同步开关 `vsync`。
- **弹层与状态栏：** 面包屑改为状态栏左侧可点击的路径胶囊，点击弹出可复制完整/相对路径、在资源管理器中显示和快速打开的浮层；查找引用、Peek、代码操作、命令面板和项目搜索均改为浮在编辑器上方的玻璃卡片（浅遮罩），不再整页替换编辑区。
- **视觉与玻璃：** 35 种以上语言的彩色文件类型徽标，图标按钮悬停约 0.5 秒显示提示；玻璃特效全平台默认开启但 CPU 渲染下自动降级；菜单项悬停改为强调色高亮。

## v0.4.2 — 2026-12-17

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.4.2) · Licence: **MITNC-1.0** · Archives: `liditor-0.4.2-*`

**English**

- **Shell overhaul after Windows feedback:** tabs start above the editor column (not spanning the sidebar); sidebar runs full height with persisted drag-resize; top bar gets a sidebar toggle on the left and a single settings gear on the right; fixed blank band under editor at 100%/125% scaling.
- **Explorer & tabs:** flat 22pt rows with SVG chevrons/folders and colour-coded type icons, icon toolbar (new file/folder, rename, delete, collapse all, filter toggle), hidden filter box until toggled, empty-workspace actions. Single-click opens italic preview tab, double-click pins; double-click a tab to close.
- **Splits, Settings & minimap:** split right / split down with per-pane headers and draggable dividers; Settings becomes a centered frosted modal over a dimmed scrim (Esc/scrim closes, fully searchable); code minimap with live viewport indicator (Rune patch `0006`, hidden for narrow panes or >512 KB files).
- **Status bar, menus & options:** VS Code-style status bar slots (problems, branch, line/col, indent, encoding, EOL, BOM, read-only, language, Vim/multicursor); instant non-spring menu hover; `format_on_save` with external formatters, trim that preserves Markdown hard breaks, and `Ctrl+wheel` zoom (70%–200%, persisted in `zoom`).

**简体中文**

- **响应 Windows 反馈的外壳重构：** 标签栏移到编辑列正上方（不再横跨侧栏顶部）；侧栏从顶栏一直延伸到状态栏且拖动调宽后自动记忆；顶栏左侧放侧栏开关、右侧只留一个设置齿轮；修复 100% / 125% 缩放时编辑区底部出现空白带的问题。
- **资源管理器与标签页：** 改为 22pt 等高扁平行、统一缩进、SVG 箭头/文件夹与彩色类型图标；头部提供新建文件/文件夹、重命名、删除、全部折叠、过滤开关图标按钮；过滤框默认收起；空文件夹提供显式操作按钮。单击文件以斜体“预览标签”打开（再点其他文件会替换），双击固定；双击标签关闭。
- **分屏、设置弹窗与小地图：** 支持向右/向下分屏，每个分栏有独立头部（点击切焦点、`×` 关闭）与可拖动分隔条；设置改为居中磨砂玻璃模态弹窗（按 `Esc` 或点遮罩关闭，全部选项可搜索）；新增带实时视口指示框的代码小地图（Rune 补丁 `0006`，窄于 520pt 或文件大于 512 KB 时自动隐藏）。
- **状态栏、菜单与新选项：** 状态栏信息槽位固定宽度不再跳动（问题计数、分支、行列、缩进、编码、EOL、BOM、只读、语言、Vim/多光标状态）；菜单悬停去掉弹簧延迟即时响应；新增保存时自动格式化（支持外部格式化器）、保留 Markdown 硬换行的去尾空格、`Ctrl+滚轮` 70%–200% 缩放并写入 `zoom` 持久化。

## v0.4.1 — 2026-12-17

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.4.1) · Licence: **MITNC-1.0** · Archives: `liditor-0.4.1-*`

**English**

- **Portable `data/` folder:** portable archives now include a `data/` directory beside the executable. While `data/` exists (or `LIDITOR_DATA` is set), `config.toml`, `themes/`, and `state/` (session, Hot Exit backups, local history, `diag.log`) are read and written only there — nothing touches `%USERPROFILE%` or `$HOME`, and no 0.2.x legacy config fallback is consulted. Delete or rename `data/` to return to user-profile storage.
- Includes all interface and editor features from `v0.4.0`.

**简体中文**

- **便携 `data/` 目录：** 便携压缩包现在自带与可执行文件同级的 `data/` 文件夹。只要 `data/` 存在（或设置了 `LIDITOR_DATA`），`config.toml`、`themes/` 和 `state/`（会话、Hot Exit 备份、本地历史、`diag.log`）就只在其中读写，完全不写入 `%USERPROFILE%` 或 `$HOME`，也不再读取 0.2.x 旧配置。删除或重命名 `data/` 即可恢复用户目录存储。
- 包含 `v0.4.0` 的全部界面与编辑器功能。

## v0.4.0 — 2026-12-17

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.4.0) · Licence: **MITNC-1.0** · Archives: `liditor-0.4.0-*`

**English**

- **Themes & chrome:** Modern rounded style (frosted surfaces, ambient gradients, soft shadows) and Classic square flat style; 10 themes (6 dark / 4 light) with `color_mode = auto|light|dark` and per-mode theme memory; custom TOML themes with template generator and VS Code JSON theme import; 7 accent colours; adaptive UI density and custom primary/CJK font lists; self-drawn title bar on Windows and X11 (patch `0004`) and seamless gutter (patch `0005`); minimal welcome start page.
- **Renderer-aware performance:** Rune CPU-first renderer pauses blur and ambient glass whenever software rendering is active, so software Vulkan never stalls on backdrop blur. Measured on a software-Vulkan VM: ~5–11 ms keystroke-to-present and ~70–80 ms cold start to first frame. Background font discovery keeps startup non-blocking.
- **Editor, Markdown & workspace:** Markdown source / split / live edit / preview with GFM tables, task lists, Mermaid and LaTeX; save-time trim and optional final newline; tab pin/drag/double-click close and context menu; multi-cursor, fold arrows, indent guides, rainbow brackets; file tree with sort/filter/size and new/rename/delete; project search with globs and replace; local history, UTF-16/GBK encodings and Hot Exit.
- **Git, LSP & Settings:** Source Control sidebar with file/hunk staging, commit/amend, branch switching, diff view, blame and gutter marks; full LSP client with JSON/TOML default servers, clangd build-dir detection, lightweight go-to-definition fallback and external formatters; categorized glass Settings modal with live search, theme cards and keybinding recorder.

**简体中文**

- **主题与窗口外观：** 新增现代圆角风格（磨砂表面、氛围渐变、柔和阴影）与经典方角平面风格；10 套主题（6 深 4 浅），支持 `color_mode = auto|light|dark` 跟随系统并分别记忆深浅主题；支持自定义 TOML 主题模板与导入 VS Code JSON 主题；7 种强调色；自适应界面密度与自定义主字体/中文字体选择；Windows 和 X11 自绘标题栏（补丁 `0004`）与无缝行号栏（补丁 `0005`）；新增简洁的单列开始页。
- **按渲染后端自适应的性能：** Rune CPU-first 渲染器在检测到软件渲染时自动暂停磨砂模糊与环境光特效，避免软件 Vulkan 被背景模糊拖垮。在软件 Vulkan 虚拟机实测输入到呈现约 5–11 ms、冷启动首帧约 70–80 ms。本机字体移到后台线程探测，不阻塞首帧。
- **编辑器、Markdown 与工作区：** Markdown 源码 / 分栏 / 实时编辑 / 预览四种模式，支持 GFM 表格、任务列表、Mermaid 和 LaTeX；保存去尾空格与可选补末尾换行；标签固定/拖动排序/双击关闭与右键菜单；多光标、折叠箭头、缩进参考线、彩虹括号；文件树排序/过滤/显示大小与新建/重命名/删除；项目搜索支持包含/排除规则和替换；本地历史、UTF-16/GBK 编码与 Hot Exit。
- **Git、LSP 与设置：** 源代码管理面板支持文件/差异块暂存、提交与修补提交、分支切换、差异视图、行内 blame 与 gutter 变更条；完整 LSP 客户端（内置 JSON/TOML 默认服务器、clangd 构建目录自动探测、无服务器的轻量跳转兜底与外部格式化器）；分类玻璃设置弹窗支持实时搜索、主题预览卡片与快捷键录制器。

## v0.3.0-alpha — 2026-12-15 (prerelease / 预发布)

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.3.0-alpha) · Licence: **MITNC-1.0** · Archives: `liditor-0.3.0-alpha-*`

**English**

- **Rebrand & workspace rebuild:** `editor-lite` renamed to **Liditor** with a folded-page "L" icon; codebase split from one crate into a Cargo workspace (`liditor-core`, `liditor-lsp`, `liditor-editor`, `liditor-ui`, `liditor-app`); config moved to `~/.config/liditor/config.toml` (reading legacy `editor-lite` path as fallback).
- **Editing & workspace:** four initial themes (Night, Day, Mirage, Gruvbox); keyboard and pointer multi-cursor (`Alt+Click`, `Shift+Alt+Drag` column selection), clickable gutter fold arrows keeping original line numbers, indent guides, rainbow brackets, bracket jump; file tree path filter, pinned tabs, background project search with include/exclude and replace, local history, compare with saved, UTF-16/GBK encodings, Hot Exit restore.
- **Git MVP & settings persistence:** source-control panel with branch badge, stage/unstage file or all, commit/amend box, diff view and status-bar blame; settings persist immediately to `config.toml`; keybinding editor records chords into `[keys]` with conflict detection and reset.
- **Full LSP surface:** diagnostics, hover, completion, signature help, definition/declaration/type/implementation, references, peek, document/workspace symbols, rename, format, code actions and folding ranges. CI applies Rune patches `0001`/`0002` from `patches/rune/`.

**简体中文**

- **更名与 Cargo workspace 重构：** `editor-lite` 正式更名为 **Liditor**，启用折角书页 “L” 图标；代码从单 crate 拆分为 Cargo workspace（`liditor-core`、`liditor-lsp`、`liditor-editor`、`liditor-ui`、`liditor-app`）；配置默认路径迁到 `~/.config/liditor/config.toml`（兼容回退读取旧 `editor-lite` 配置）。
- **编辑与工作区：** 四套初始主题（Night、Day、Mirage、Gruvbox）；键盘与鼠标多光标（`Alt+Click` 加光标、`Shift+Alt+拖动` 列选择）、行号栏可点击折叠箭头（保持原始行号）、缩进参考线、彩虹括号与配对跳转；文件树路径过滤、固定标签、带包含/排除规则的后台项目搜索与替换、本地历史、与已保存版本对比、UTF-16/GBK 编码与 Hot Exit 会话恢复。
- **Git 初版与设置即时持久化：** 源代码管理面板支持分支徽标、文件或全量暂存/取消暂存、提交/修补提交输入框、内置差异视图和状态栏 blame；设置修改即时写入 `config.toml`；快捷键编辑器可将新按键写入 `[keys]`、提示冲突并支持重置。
- **完整 LSP 能力面：** 诊断、悬停、补全、参数提示、定义/声明/类型/实现跳转、引用、Peek、文件/工作区符号、重命名、格式化、代码操作与折叠范围。CI 从 `patches/rune/` 自动应用 Rune 补丁 `0001`/`0002`。

## v0.2.6 — 2026-12-11

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.2.6) · Licence: **MITNC-1.0** · Archives: `editor-lite-0.2.6-*`

**English**

- **Menu scrim hit-test fix:** the dimming scrim behind an open menu is painted so clicking on the editor closes the menu properly. Includes the `0.2.5` window work (which had no separate GitHub tag): real dropdown menus (File/Edit/View/Help with shortcuts, group separators and hover wash, `Esc` or click outside to close, slide along bar to switch), Windows PE icon embedded from `assets/icon.ico` and window PNG icon, live-updating Markdown preview (180 ms text-diff debounce instead of needing tab switches) with a draggable 20%–75% split, and a dimmed top-anchored command palette overlay. Smoke suite grows to 36 cases.

**简体中文**

- **菜单遮罩点击修复：** 补上菜单背后的遮罩绘制，现在点击编辑器区域可以正确关闭菜单。同时包含未单独打 tag 发布的 `0.2.5` 窗口改进：真正的下拉菜单（文件/编辑/视图/帮助，左侧菜单名右侧快捷键、分组细线、悬停底色、`Esc` 或点击外部关闭、沿菜单栏滑动切换）；将 `assets/icon.ico` 嵌入 Windows PE 资源作为程序图标；Markdown 预览每 180 ms 比对文本变化自动刷新（不再靠切换标签才更新），预览分栏比例可在 20%–75% 间拖动；命令面板改为顶部居中的暗色遮罩浮层。冒烟测试扩充到 36 个用例。

## v0.2.4 — 2026-12-10

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.2.4) · Licence: **MITNC-1.0** · Archives: `editor-lite-0.2.4-*`

**English**

- **Per-language LSP servers:** each language gets its own server (`.py` → pyright, `.c` → clangd running at the same time), started lazily only when a file of that language is opened. `[lsp]` accepts `"off"` (e.g. `python = "off"`) and full command lines verbatim (e.g. `c = "clangd --compile-commands-dir=build"`). Servers are found on `PATH`, `~/lsp/node_modules/.bin`, and `~/.local/bin`; npm `.cmd` shims on Windows are launched via `cmd /c`. The handshake sends the workspace root and answers `workspace/configuration`; new `server info` palette command shows active servers.
- **Modularization & 6 bug fixes:** the 5,156-line `main.rs` is split into 10 topic modules with unchanged behavior. Fixes: `vim = true` starts in Normal mode; keys typed into `:` / find bar / palette are no longer also executed as Normal-mode commands; `Alt+Left/Right` and `Alt+Up/Down` reach editor commands while caret is in editor; `Ctrl+Space` shortcut match; caret follows moved-down line; config, session and Hot Exit backups fall back to `%USERPROFILE%` when `HOME` is unset. Smoke suite grows to 31 cases.

**简体中文**

- **每种语言独立 LSP 服务器：** 不同语言各起各的服务器（`.py` 交给 pyright、`.c` 交给 clangd，可同时运行），只在打开对应语言文件时才启动。`[lsp]` 支持写 `"off"` 停用（如 `python = "off"`），也支持完整命令行原样传入（如 `c = "clangd --compile-commands-dir=build"`）。服务器可在 `PATH`、`~/lsp/node_modules/.bin`、`~/.local/bin` 中查找；Windows 上 npm 的 `.cmd` 包装脚本自动通过 `cmd /c` 启动。握手时把工作区根目录发给服务器并应答 `workspace/configuration`；新增 `server info` 命令查看运行中的服务器。
- **模块化拆分与 6 处缺陷修复：** 将 5,156 行的 `main.rs` 拆分为 10 个按主题划分的模块（行为不变）。修复：`vim = true` 启动时正确进入 Normal 模式；在 `:` 命令行、查找框或命令面板里输入的按键不再串到 Vim Normal 模式执行；光标在编辑器内时 `Alt+左右` / `Alt+上下` 正确触发编辑器命令；`Ctrl+Space` 快捷键匹配修复；下移行后光标跟随该行；未设置 `HOME` 的 Windows 上配置、会话与 Hot Exit 备份正确回退到 `%USERPROFILE%`。冒烟测试扩充到 31 个用例。

## v0.2.3 — 2026-12-10

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.2.3) · Licence: **MITNC-1.0** · Archives: `editor-lite-0.2.3-*`

**English**

- Adds Chinese command-palette names and Chinese search aliases on top of `0.2.2`'s live English / Simplified Chinese switch, so typing Chinese or English finds the same command.
- Adds regression tests for the live language switch and Chinese command search.

**简体中文**

- 在 `0.2.2` 界面语言实时切换的基础上，为命令面板加入中文命令名与中文搜索别名——输入中文或英文都能搜到同一条命令。
- 新增针对运行时切换语言和中文命令搜索的回归测试。

## v0.2.2 — 2026-12-10

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.2.2) · Licence: **MITNC-1.0** · Archives: `editor-lite-0.2.2-*`

**English**

- Adds a runtime interface-language switch between English and Simplified Chinese covering menus, Settings, the welcome screen, keyboard shortcut labels and the status bar. The choice is saved as `lang` in `config.toml`.
- Builds on the `0.2.1` polish pass and `0.2.0` daily-driver feature set.

**简体中文**

- 新增界面语言在英文与简体中文之间的运行时即时切换，覆盖菜单、设置面板、欢迎界面、快捷键提示与状态栏；选择结果保存为 `config.toml` 中的 `lang`。
- 包含 `0.2.1` 的界面打磨与 `0.2.0` 的日常使用功能集。

## v0.2.1 — 2026-12-10

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.2.1) · Licence: **MITNC-1.0** · Archives: `editor-lite-0.2.1-*`

**English**

- Polish pass on top of `0.2.0`: soft-tab width setting exposed in Settings, font dropdown no longer clips its fifth family, View menu gains a Problems panel toggle, File menu gains Reload from Disk, and Edit menu gains Go to Line.
- Keeps all `0.2.0` daily-driver capabilities (Save As, encodings/EOL, conflict detection, search/replace, fuzzy palette, file tree operations, Hot Exit, incremental LSP, Vim operators/text objects, splits, external config).

**简体中文**

- 在 `0.2.0` 基础上的细节打磨：设置面板暴露软 Tab 宽度调节；字体下拉列表完整显示第 5 个字体预设不再截断；视图菜单增加问题面板开关；文件菜单增加从磁盘重新加载；编辑菜单增加跳转到行。
- 完整保留 `0.2.0` 的日常编辑能力（另存为、编码/换行符、冲突检测、搜索替换、模糊命令面板、文件树操作、Hot Exit、增量 LSP、Vim 操作符/文本对象、分屏与外部配置文件）。

## v0.2.0 — 2026-12-09

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.2.0) · Licence: **MITNC-1.0** · Archives: `editor-lite-0.2.0-*`

**English**

- **Daily-driver pass:** Save As, EOL/BOM/encoding handling, external-change conflict detection, case/word/regex find and project search, fuzzy command palette, lazy file tree with new/rename/delete, Hot Exit session backup, incremental LSP with definition/hover/completion, scrollable Problems panel, debounced section-cached Markdown preview, and external `~/.config/editor-lite/config.toml`.
- **Vim & editing:** Vim operators, text objects, `.` repeat, `:s` substitution, and line operations (duplicate/move/delete), plus split view. No `build.rs` anymore. Still deliberately small: no plugins, marketplace, terminal, debugger or Git panel in this release.

**简体中文**

- **迈向日常主力编辑器：** 新增另存为、换行符/BOM/编码处理、外部修改冲突检测、大小写/全词/正则查找与项目搜索、模糊命令面板、按需懒加载文件树（新建/重命名/删除）、Hot Exit 会话备份、增量 LSP（`didChange`、定义跳转/悬停/补全）、可滚动问题面板、分节缓存防抖的 Markdown 预览，以及外部配置文件 `~/.config/editor-lite/config.toml`。
- **Vim 与编辑体验：** 支持 Vim 操作符、文本对象、`.` 重复和 `:s` 替换，增加行操作（复制/移动/删除行）与分屏视图；移除 `build.rs`。依旧保持刻意精简：本版不含插件、市场、终端、调试器或 Git 面板。

## v0.1.1 — 2026-12-09

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.1.1) · Licence: **MITNC-1.0** · Archives: `editor-lite-0.1.1-*`

**English**

- Adds a real menu bar (File / Edit / View / Help), a Settings panel, native Open file / Open folder dialogs, and hides the console window on Windows.

**简体中文**

- 新增完整的菜单栏（文件 / 编辑 / 视图 / 帮助）、设置面板、系统原生“打开文件 / 打开文件夹”对话框，并在 Windows 下隐藏黑色控制台窗口。

## v0.1.0 — 2026-12-09

[GitHub Release](https://github.com/Zhyuan0001/liditor/releases/tag/v0.1.0) · Licence: **MITNC-1.0** · Archives: `editor-lite-0.1.0-*`

**English**

- First tagged portable release (originally named `editor-lite`), providing no-install Windows x64 `.zip` and Linux x86_64 `.tar.gz` packages with `SHA256SUMS.txt`.
- Core features at first release: tabs, find/replace, command palette, Vim mode, four themes, LSP diagnostics, and session restore.

**简体中文**

- 首个打 tag 发布的便携版本（当时名为 `editor-lite`），提供免安装的 Windows x64 `.zip` 和 Linux x86_64 `.tar.gz` 压缩包以及 `SHA256SUMS.txt` 校验文件。
- 首版核心能力：标签页、查找/替换、命令面板、Vim 模式、四套主题、LSP 诊断与会话恢复。
