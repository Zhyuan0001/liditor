# Liditor

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-red.svg)](https://github.com/the-shop/mitnc/blob/main/LICENSE)

介于记事本与 IDE 之间的原生轻量代码编辑器：一个窗口、多标签、懒加载文件树、语法高亮、
支持大小写/全词/正则开关的查找替换与项目搜索、编码/EOL/BOM 处理、真正的命令面板、十套主题、
Markdown 实时预览、完整能力的 LSP 客户端（诊断/悬停/补全/签名/引用/符号/格式化/重命名/代码操作）、
内置 Git 工作流（暂存/提交/差异/blame）以及常用 Vim 子集。界面完全由 [Rune](https://github.com/anomalyco/rune) 绘制，没有 Electron、
没有 WebView、没有 Web 打包产物，单二进制、本地优先、零遥测。

**当前状态：0.6.0** —— 0.6.0 把许可证从 MIT 迁移到 **MITNC-1.0（MIT + NO Claude，source-available）**，修复语法高亮（彩虹括号不再染字符串/注释/正则，补全 SyntaxTheme 映射，自定义主题 `[syntax]` 生效，Rune 0007 补丁修正 token 归类），并新增 **Sticky Scroll**、**Git 按行暂存**与**彩色 Lane 提交图**、**Vim 块可视化（`Ctrl+V`）**、**LSP 智能扩选/缩选（`Shift+Alt+→/←`）**。此前 0.5.2 在 0.3.0-alpha 基础上加入圆角现代/方正简洁两套界面风格
（磨砂玻璃、氛围渐变、柔影）、Markdown 四种视图模式；0.4.2 按 Windows 实测反馈重构为
VS Code/Winc 式页面外壳（编辑区内标签栏、全高可调宽侧栏、扁平化文件树与彩色语言徽章、
斜体预览/双击固定标签、左右与上下分栏、右侧代码小地图与精简状态栏）；0.4.3 继续整改：
活动栏与侧栏收起按钮、两栏式设置窗口（左侧搜索+分类导航）、关闭最后标签的 Liditor 空状态页、
状态栏可点击路径弹层（复制/显示/快速打开/符号跳转）、浮动玻璃弹层（查找引用/Peek/面板/搜索等）、
悬停提示、`vsync` 垂直同步选项，并修复非首行代码折叠后无法展开与 C 文件误用 Markdown 视图的问题；
0.4.4 同时把品牌 logo 换成由 `assets/icon.svg` 渲染的 256px 高清 RGBA（空白页/顶栏/设置头部不再模糊）；并让玻璃真正可见：Windows 11 透明窗口 + 系统 Desktop Acrylic 背景（`window_backdrop`，重启生效，`LIDITOR_WINDOW_BACKDROP=off` 可关闭；不支持的环境自动回退到界面内玻璃）、大幅降低所有面板不透明度、增强 30–37σ 背景模糊、第四层极光氛围、更亮的高光描边与顶部高光渐变；
0.4.5 按反馈重写设置页为 VS Code/Winc 风格行式偏好设置（紧凑胶囊开关、分段控件、单选卡片与细分隔线），并把「Git 与 LSP」分类做成真正可配置的页面：Git 页提供仓库状态（分支/已暂存/未暂存）与刷新、`git_blame`/`git_gutter_marks` 开关、`git_program` 可执行文件路径输入（留空自动探测或指定 `git.exe`，即时写回 config.toml 并生效）与配置说明；LSP 页提供总开关、`LIDITOR_LSP` 覆盖提示、14 种内置语言服务器列表（命令、安装/运行/缺失/禁用状态、逐语言开关写 `off`）、自定义 `[lsp]` 条目列表的编辑/删除与新增表单（校验并保留其它表与注释）、重新探测、“打开 config.toml”和优先级/`compile_commands.json` 配置说明。
0.4.5 之后（待发布）的玻璃改造：软件对外使用透明窗口 + 系统亚克力磨砂（Windows 11 `WindowBackdrop::Acrylic`，设置里可即时开关），内部菜单/弹窗/设置卡片改为液态玻璃（`backdrop_blur` + 顶部镜面高光 + 斜向光带 + 底部强调色焦散 + 渐变折射描边 + 内阴影 + 柔和强调色光晕）；外观设置新增可调参数——玻璃模糊强度 `glass_blur`、着色浓度 `glass_tint`、液态高光与边缘 `glass_highlight`、背景光晕 `glass_ambient`、背景样式 `background`（极光/日落/海洋/纯色/图片）、背景图片路径 `background_image`、背景压暗 `background_dim` 与一键恢复默认；背景图片经 Rune ImageCache 异步解码（PNG/JPG/WebP/SVG 等）并随玻璃面板实时模糊透出。浮动玻璃层（菜单/命令面板/查找条/设置/模态）取消 Rune 默认 0.3s 淡入并整棵子树无入场过渡，打开即为完整模糊玻璃，避免淡入期间模糊失效透字与逐帧重模糊卡顿；命令面板可见行 40→24 降低首帧开销。布局改为 Winc 式：去掉左侧常驻活动栏与侧栏头部收起键，侧栏顶部只保留紧凑下划线标签（资源管理器/大纲/Git），展开/收起按钮移到编辑区标签行最左侧；收起后左侧完全隐藏、编辑区占满全宽（无幽灵淡出，`main-col` 稳定 key + 即时布局）；菜单/查找/设置/命令面板整体无淡入挂载。 后续打磨：瞬时提示（保存/格式化/LSP/关于/设置反馈）从状态栏改为底部居中浮动玻璃胶囊 toast，3.5 秒自动消失或点击关闭，并动态显示当前版本号；左侧文件树默认使用更清晰的不透明度（`sidebar_opacity = 0.82`，可 35%–100% 调节，磨砂更轻）；菜单/弹窗液态玻璃新增旋涡状光波焦散并压低浅色主题高光以提升对比度；小地图支持点击/拖动跳转并居中滚动；关闭最后一个标签页时保留左侧文件管理器与标签行，右侧显示“没有打开的文件”空状态（含新建/打开/转到文件）；快速打开/跳转嵌套文件会自动展开资源管理器对应目录。 进阶补齐：资源管理器支持键盘导航（↑/↓ 移动，Enter 打开/切换目录，Space 预览，←/→ 折叠/展开）与右键菜单（打开、在资源管理器中显示、新建文件/文件夹、重命名、删除、复制路径、刷新）；保存时自动格式化优先请求语言服务器（超时/不可用回退外部格式化器，再回退普通保存）；Git 提交历史支持关键字过滤与“显示更多”分页（一次取 60 条）；项目搜索新增“预览”按钮，先以逐行 -/+ 差异列表确认再应用跨文件替换；Vim 增加 `Y`（复制整行）并修正行级 `p` 粘贴换行位置。 代码片段：输入 `fn` / `def` / `for` / `if` / `main` / `log` / `table` 等前缀后按 `Tab` 展开模板并把光标放到占位处（`snippets`，设置可关）；分屏支持三个窗格（再次拆分添加第三窗格，独立标题与拖拽分隔条）。 Vim 支持命名寄存器（`"a`–`"z` 复制/删除/粘贴）与宏录制回放（`q{寄存器}` 开始/结束录制，`@{寄存器}` 回放）。 clangd 启动时若没有 `compile_commands.json`/`compile_flags.txt`，会自动读取 `.vscode/c_cpp_properties.json`（支持 JSONC 注释、`${workspaceFolder}`/`${env:}`、`includePath` 的 `/**` 递归目录、`defines`、`forcedInclude`、`cStandard`/`cppStandard`），把 `compilerPath`（GCC/Clang/XC32 等）转为 `--query-driver`，在 Liditor state 目录生成私有编译数据库传给 clangd，不修改工程文件。
远程仓库为 [Zhyuan0001/liditor](https://github.com/Zhyuan0001/liditor)，便携包见 Releases。

## 定位与边界

- **做**：无插件状态下的 VS Code / Zed 编辑与查看核心——编辑、多光标、折叠、文件树、标签与分屏、
  查找/项目搜索、Markdown 预览、Vim 子集、LSP 全能力、主题与中英切换、会话恢复/本地历史。
- **不做**：扩展/插件市场、AI/Agent、协作、远程开发、调试器、集成终端。
- **Git 集成**：命令行 `git` 的内置工作流 MVP（暂存/提交/差异/blame），不内嵌 libgit2、不做合并/变基 UI。
- 仅支持 Windows x64 与 Linux x86_64；不提供 macOS 制品。

## 仓库结构（Cargo workspace）

```
crates/
  liditor-core/     纯逻辑，无 Rune 依赖：文本/UTF-16 换算、编码、搜索、glob/ignore、折叠、配置、会话、注释（cargo test 快速通过）
  liditor-lsp/      LSP 协议层与客户端：JSON-RPC 帧、能力探测、全部常用请求与 WorkspaceEdit 解析（无 Rune 依赖）
  liditor-editor/   Rune CodeEditor 之上的编辑操作、折叠显示与 Span 装饰
  liditor-ui/       i18n 中英文案表、命令表、10 套主题 token、可复用组件
  liditor-app/      二进制入口 `liditor`：应用状态、服务编排、视图（shell/sidebar/editor/overlays/*）与按键分发
assets/             图标源 SVG、多尺寸 PNG/ICO、图标概念稿
tests/              tests/smoke.py 无头回归 + tests/feel.py 帧/手感基线 + tests/layout.py 控件无位移/多尺寸检查 + tests/fake_lsp.py 替身语言服务器
scripts/            打包（portable/deb）与无 GPU 环境脚本
docs/               公开文档（Windows 手工验证清单、架构与平台复盘 ARCHITECTURE.md）
```

## 功能（0.6.0）

- **文件与工作区** — 打开文件/文件夹、懒加载文件树（`.gitignore` 感知，跳过隐藏与 `target`/`node_modules`；可按名称/修改时间排序并可选显示文件大小）、
  命令面板“保存全部”（保存所有有路径的脏缓冲，跳过未命名缓冲）、标签页双击关闭、
  保存时可清除行尾空白（`trim_on_save`，Markdown 跳过以保留两空格硬换行）、末尾补换行（`insert_final_newline`）与自动格式化（`format_on_save`，调用外部格式化器 rustfmt/ruff/black/gofmt/prettier/clang-format，缺失时不阻塞保存）、编辑区内 `Ctrl+滚轮` 缩放（0.7–2.0，持久化 `zoom`）、
  新建文件/文件夹、重命名、删除（二次确认）、按路径关键词过滤文件树、最近文件/最近工作区欢迎页。
- **开始页** — 空工作区启动时显示极简开始页：版本、开始动作（设置 `Ctrl+,`、新建 `Ctrl+N`、打开文件/文件夹、转到文件、转行、项目查找、命令面板，均带快捷键胶囊）与最近工作区（可清空）；开始页隐藏侧栏与标签栏，`Ctrl+N` 新建后进入普通空白编辑器。关闭最后一个标签页时不再退回整页开始页：保留左侧资源管理器与标签行，右侧编辑区显示“没有打开的文件”空状态（新建文件/打开文件/转到文件三个入口）。
- **标签与分栏** — 标签栏位于编辑区列顶部，标签满高贴边（VS Code 风格：无胶囊圆角、激活标签用编辑器底色 + 顶部 2pt 强调条）；单击文件树中的文件以斜体「预览标签」打开（再次单击替换为新的预览），双击（或在已激活的预览标签上再次单击）固定为普通标签，双击标签关闭，可拖拽排序；关闭最后一个标签后保留左侧资源管理器与标签行，右侧编辑区显示空状态（没有打开的文件 + 新建/打开/转到文件）；Markdown 文件在标签栏右侧显示四种视图图标（源码/实时/分栏/预览），源码文件始终使用代码编辑器；标签条右侧还有新建标签、向右拆分（左右并排）与向下拆分（上下堆叠）；第二分栏带文件头（点击切换焦点、`×` 关闭）与可拖拽分隔条（`split_frac` 20%–80%）；视图菜单/命令面板提供 `split editor right`、`split editor down`、`close split`。
- **小地图** — 编辑区右侧 74pt 代码小地图（`show_minimap` 默认开）：按行采样横条、当前行强调色、`Live` 视口指示器随滚动同帧移动；**支持点击与拖动跳转**（按比例定位到对应行并把光标移到该行、编辑器居中滚动）；编辑区窄于 520pt 或文档超过 512 KB 自动隐藏。
- **编辑** — Tab/Shift+Tab 软制表符、Alt+↑/↓ 移动行、Shift+Alt+Down 复制行、Ctrl+L 选行、
  Ctrl+/ 切换行注释、清除行尾空白、撤销/重做、多光标（Ctrl+D 下一个匹配、Ctrl+Shift+L 全部匹配、
  Ctrl+Alt+↑/↓ 增删上下光标、Ctrl+U 撤销上一个光标、Alt+Click 追加光标、Shift+Alt+拖动列选择）、
  Vim 子集（Normal/Insert/Visual/VisualBlock（`Ctrl+V` 列选，`d`/`y`/`c`/`x` 矩形操作，`I`/`A` 在选区左右边缘逐行块插入，`c` 删除后逐行块替换）、操作符/文本对象/计数/重复/Ctrl+R 重做/`/` 搜索与 n/N/`*` `#`/`:s`、`:e`、`:bn`、`:bp`；命名寄存器 `"a`–`"z` 与宏录制回放 `q{reg}`/`@{reg}`；
  `^` `e` `gg`/`G`（带计数）、`f`/`t`/`F`/`T`、`J`、`~`、`X`/`D`/`C`/`s`/`S`/`r<char>`、`>>`/`<<` 缩进）。
- **编辑器右键菜单** — 右键打开 VS Code/Winc 风格上下文菜单：转到定义（F12）、查找引用（Shift+F12）、重命名符号（F2）、格式化文档（Shift+Alt+F）、与已保存内容比较、命令面板（Ctrl+Shift+P），以及剪切/复制/粘贴/全选（按选区与只读状态启用）；Linux 无原生弹出菜单时由应用内 `rune_kit::Menu` 渲染，选中项经 `Tx::resolve_field_menu` 执行。
- **渲染辅助** — 缩进参考线、配对括号彩虹着色、光标所在括号匹配高亮、跳到匹配括号命令。
- **界面尺寸（自适应密度）** — 默认 `ui_density = "auto"`：随窗口宽度放大整体字号、行高、控件与面板（<760pt 紧凑 1.0×，<1100 1.08×，<1500 1.16×，<1900 1.24×，≥1900 1.32×），并与系统 DPI 逻辑缩放叠加；设置“外观 → 界面尺寸”可固定为 紧凑/舒适(1.16×)/大(1.32×)；默认窗口 1320×880；与“缩放”相乘做细调。
- **状态栏（VS Code 风格）** — 左侧：问题计数 `N 错误 M 警告`（点击打开/关闭问题面板）、Git 分支（点击进入源代码管理）、**可点击的路径芯片**（`工作区 › 路径 › 符号`，取代原先的编辑器面包屑行；点击弹出路径弹层：路径段可点击在资源管理器中展开/定位，符号段跳到对应大纲行，另有复制完整路径/复制相对路径/在资源管理器中显示/快速打开）；右侧：行列位置（含选中字符数）、空格缩进（点击进入设置编辑器页）、编码、换行符（EOL，点击切换）、BOM、只读、语言——各项使用定宽槽（语言槽 88pt），语言切换（`C`/`markdown`/`纯文本`）不再让相邻项左右跳动；启用 Vim 时显示 `NORMAL/INSERT/VISUAL` 模式标签，多光标时显示光标数。瞬时提示（保存、格式化、LSP 请求、关于、设置反馈等）不再写入状态栏，而是以底部居中的浮动玻璃胶囊 toast 显示，约 3.5 秒自动消失，点击可立即关闭。
- **个性化** — **颜色模式**（`color_mode = "auto" | "light" | "dark"`，默认跟随系统；浅色/深色分别记忆 `theme_light`/`theme_dark`）、主题 10 套（6 深 4 浅：极夜 Night、白昼 Day、幻境 Mirage、暖棕 Gruvbox、北境 Nord、东京夜 Tokyo Night、摩卡 Catppuccin Mocha、拿铁 Catppuccin Latte、日光 Solarized Light、素白 One Light；设置中以缩略预览卡展示迷你编辑器配色与深浅标记）、**自定义主题文件**（`<config 目录>/themes/*.toml`，设置“新建主题”生成模板并打开、“导入 VS Code 主题…”读取 `*-color-theme.json` 映射为同目录 TOML；保存后即时重载）、7 种强调色（`accent = "#RRGGBB"` 覆盖当前主题强调色与选中色，可恢复默认）、
  9 档等宽字体预设 + **自定义字体列表**（`font_primary` 英文/等宽主字体、`font_fallback` 中文/回退字体，均支持逗号分隔多字体按优先级；设置里直接输入或从“本机字体”列表点击“主/回退”选用；`fc-list`/Windows 注册表自动发现本机字体；自定义时自动追加平台默认 CJK 回退与 `monospace`；可一键恢复预设）、
  **字体抗锯齿/平滑选择**（`font_smoothing = "auto" | "gray" | "dilated" | "rgb" | "off" | "slug"`，默认跟随系统；`Ctrl+Alt+A` 或设置“字体抗锯齿与平滑”循环切换，写入 `config.toml`）、
  文件类型彩色图标（资源管理器与标签页，可在设置关闭 `file_icons = false`）。
- **跨平台窗口与性能** — 自绘标题栏（Windows/macOS 由 Rune 接管窗口框架与窗口按钮；Linux 在 Wayland 与 X11 下均去掉系统标题栏、由 Rune 绘制窗口按钮与 5pt 边缘缩放带，标题栏可拖动/双击最大化/右键窗口菜单；`RUNE_LINUX_FRAME=0` 可保留原生框架；左上角品牌与菜单为拖拽区）；
  磨砂特效默认全平台开启（`glass_effects` 默认 true），每帧按 Rune 实际渲染后端（`Cx::renderer_kind()`）门控：CPU 渲染（软件 Vulkan/lavapipe/WARP 或 CPU-first 阶段）时自动停用磨砂与氛围特效，避免模糊层把窗口交给软件 GPU，硬件 GPU 接管后自动恢复；`LIDITOR_GLASS=on` 可强制开启（截图/视觉检查）；**Windows 11 窗口亚克力背景**（`window_backdrop` 默认 true，设置 → 外观可即时开关）：现代风格 + 磨砂开启时以透明 DirectComposition 窗口启动并请求系统 Desktop Acrylic（`WindowBackdrop::Acrylic`），磨砂面板因此能模糊桌面与背后窗口；DWM 接受后 `Cx::window_backdrop().is_active()` 为真，界面自动切到低不透明度（顶栏 0.24、侧栏 0.28、标签栏 0.20、编辑区 0.58、卡片 0.50–0.56）让亚克力透出，设置外观显示“窗口亚克力背景：已生效”，`diag.log` 记录 `window backdrop os_glass=...`；Win10/WARP/X11/无头环境自动回退为不透明界面内玻璃；`LIDITOR_WINDOW_BACKDROP=off` 可临时关闭请求；**垂直同步** `vsync`（默认 `true`：帧率跟随显示器刷新率 60/120Hz，空闲不重绘；`false`：不等待垂直消隐、不限帧率但可能撕裂；在设置外观中切换，重启后生效）；
  Git 全部 CLI 调用在后台单线程执行（`git_worker`，UI 线程零阻塞，非仓库退避 10s）；所有子进程在 Windows 使用 `CREATE_NO_WINDOW`；
  Windows 字体栈默认 Segoe UI / Microsoft YaHei UI / Cascadia Mono / Consolas；URI 键归一化（盘符小写、`%3A`、`\?\`）；图标透明圆角。
- **诊断日志** — `LIDITOR_DIAG=1` 或 `--diag` 将启动信息、渲染后端切换与慢 poll 阶段耗时写入状态目录 `diag.log`（`LIDITOR_DIAG_FILE` 可指定路径），供 `Windows 真机 30 秒黑匣子` 用；真实帧/交互耗时请用 Rune 自带工具（`RUNE_COMMIT_BUDGET_MS=8`、`RUNE_PERF=1`、`RUNE_FRAME_LOG`）。
- **界面布局（Winc 风格，无活动栏）** — 顶部标题/菜单栏（左上角 Liditor 品牌 logo + 文件/编辑/选择/视图/转到/帮助，右上角设置齿轮）；**没有常驻左侧竖栏**：侧栏展开时贴左显示，顶部是紧凑下划线标签（资源管理器 / 大纲 / Git，`side-tab-*`），右侧边缘可拖动调宽（宽度写入 `sidebar_width`）；**展开/收起按钮在编辑区标签行最左侧**（`sidebar-toggle`，与文件名同一行，`Ctrl+B` 亦可切换），收起后左侧完全隐藏（树、标签、拖柄都不渲染，不留任何竖栏），编辑区占满整窗宽；标签栏位于编辑区列顶部，带新建标签、向右拆分、向下拆分按钮；**设置改为两栏式偏好窗口**（`Ctrl+,`：左栏搜索框 + 全部分类导航 + config.toml 提示，右栏当前分类卡片；打开时自动聚焦搜索；居中玻璃模态，点遮罩或 `Esc` 关闭）；文件夹/文件使用 16px 彩色字符徽章（C/H/C+/Py/Rs/Js/Ts/Go/C#/Md/{}/Tm/Ym/CM 等 35+ 类，按语言配色，深浅主题自动调亮度；文件夹有展开/收起图标），文件树统一 22pt 行高与 12pt 层级缩进、支持名称/修改时间排序与文件大小；资源管理器单击文件以斜体预览标签打开（再次单击替换），双击固定为普通标签；编辑区右侧提供代码小地图（`show_minimap`，滚动时视口指示器实时跟随）；所有仅图标按钮（侧栏工具、侧栏展开/收起、设置、新建/拆分/关闭标签、Markdown 视图、分栏关闭、查找上下/关闭、路径芯片等）悬停约 0.5s 显示 Rune 自绘 tooltip 并带快捷键提示。
- **界面风格** — `style = "modern"`（圆角现代：圆角卡片、磨砂玻璃面板、氛围渐变背景、柔影、连续曲率）与
  `style = "classic"`（方正简洁：直角、扁平、高对比、紧凑）；顶栏左上角为折角书页图标 + 菜单（文件/编辑/选择/视图/转到/帮助），
  右侧为预览/设置胶囊按钮；可在设置或命令面板（“切换界面风格”）即时切换并保存。现代风格包含：磨砂玻璃面板
  （顶栏/标签栏/侧栏/状态栏/菜单/设置/预览/模态）、双径向极光氛围背景、连续圆角、柔影与细描边。
- **特效开关与性能自适应** — 设置“外观”中的“磨砂玻璃与氛围特效”可手动开关（`glass_effects = false` 时保留圆角布局但关闭模糊与极光；旧版 `config.toml` 若仍写着 `glass_effects = false` 请在设置里重新打开）；玻璃面板（顶栏、侧栏、标签栏、状态栏、编辑器、菜单、设置弹窗、路径弹层、查找条、浮动卡片）大幅降低不透明度（顶栏 0.42、侧栏 0.42、标签栏 0.42、编辑区 0.66、菜单/卡片 0.64、查找条 0.62；Windows 亚克力生效时再降 0.12–0.22）+ 30–37σ `backdrop_blur` + 高光描边 + 更亮顶部渐变高光（`glass_sheen`）与四层极光氛围渐变（accent/control/success/warning）；查找引用/Peek/代码操作/命令面板/项目搜索/各类输入提示均为浮在编辑器之上的玻璃卡片（浅遮罩，编辑器仍在背后可见，点遮罩或 `Esc` 关闭），不再整页替换编辑器；
  启动时若检测到软件 Vulkan（环境变量指向 lavapipe/llvmpipe）或前 5 帧耗时超过约 420ms，会在当前会话自动降级为无磨砂并提示，
  再次点击开关即可强制开启（不覆盖自动降级标记直到手动开启）。
- **折叠** — 缩进、Markdown 标题、`#region`/`#endregion` 与 LSP `foldingRange` 合并；
  折叠/展开/切换/全部折叠/全部展开命令、行内 `…` 省略提示，以及 gutter 处的 ▾/▸ 折叠箭头可直接点击折叠/展开。
- **Sticky Scroll** — 滚动源码时把当前所在作用域（嵌套折叠链，最多 3 层）的标题行固定在编辑区顶部（`sticky-scroll`/`sticky-line-*`），点击可跳回标题行；折叠隐藏行会被正确跳过，仅在单窗格源码编辑视图显示，文档滚到顶时不显示。
- **查找与搜索** — 文件内查找替换（`Aa` 大小写、`ab` 全词、`.*` 正则、`$1` 捕获替换、全部替换单步撤销）、
  项目搜索（忽略规则、跳过二进制与 >2 MB 文件、每行首命中、300 条上限）、选区预填。
- **命令面板与快速打开** — `Ctrl+P` 快速打开（`>` 命令、`:` 行[:列]、`@` 文件符号、`#` 工作区符号、`?` 帮助），
  标题行右侧显示命中数量，文件结果右侧以弱化色显示工作区相对路径；中文/英文命令名模糊搜索、最近命令优先、快捷键提示；命令结果行在中文界面附英文副标题（英文界面附中文副标题）。
- **导航与语言服务** — 诊断与问题面板（跨已打开文件、F8/Shift+F8）、**智能扩选/缩选**（`Shift+Alt+→`/`Shift+Alt+←`，有支持 `selectionRange` 的服务器时按语法节点逐级扩展，无服务器回退为 单词→行→文档，缩选回退历史选区）、悬停（Markdown 渲染）、
  补全（详情/文档/resolve/snippet）、签名帮助、转到定义/声明/类型定义/实现、查找引用、内联 Peek 定义、
  文件符号 Outline、工作区符号、重命名符号、格式化文档/选区、代码操作、导航后退/前进（Alt+←/→）。
  按语言按需启动服务器，`[lsp]` 配置命令行或 `off`。
- **无 LSP 回退** — 没有语言服务器时：`F12` 跳转定义使用轻量 token 匹配（跨文件识别 `fn/def/class/struct/let/#define` 与 C 风格声明/调用），`Shift+F12` 查找用法列出工作区中整个词的引用列表；`Shift+Alt+F` 格式化回退到外部工具（Rust→rustfmt，Python→ruff/black，Go→gofmt，JS/TS/JSON→prettier，C/C++→clang-format，缺失时提示工具名）。
- **文件安全** — 编码（UTF-8/UTF-16 LE/BE/GBK/Shift-JIS/Latin-1；状态栏可“以编码重新打开/保存”）、
  LF/CRLF、BOM 切换、外部修改检测（干净缓冲自动重载，脏缓冲冲突提示：重载/覆盖）、
  非 UTF-8 无指定编码时只读保护、保存时可选清除行尾空白、自动保存（off / afterDelay / onFocusChange）。
- **恢复与历史** — 会话恢复（缓冲区、光标、外观、语言、Vim、脏缓冲备份 Hot Exit）、最近工作区、本地历史快照浏览器（与当前比较 / 恢复）、与已保存内容比较（差异视图）。
- **源代码管理（Git 工作流）** — 侧栏 Git 页签基于命令行 `git`：分支与状态徽标（`git status --porcelain=v2`）、
  暂存/取消暂存单个文件或全部、提交信息输入框（Enter 提交）与 amend 切换、提交结果提示；点击文件打开，
  差异按钮复用内置差异视图查看暂存区/工作区改动（`Git 差异 — 文件 (暂存区/工作区)`）；“放弃/全部放弃”带确认浮层，
  可恢复已跟踪文件并删除未跟踪文件（同步刷新已打开缓冲与备份）；编辑器 gutter 左缘显示新增/修改/删除的彩色变更条；
  状态栏在当前行显示内联 blame（作者 · 提交摘要）；侧栏“提交历史”列出最近 8 个提交，点击在只读 `.patch` 标签查看提交头/stat/补丁；
  “全部差异”把未跟踪/工作区/仅暂存的全部改动汇总到一个多文件差异视图（词级高亮由差异视图提供）。
  **按 hunk 暂存**：打开未暂存的单文件差异时，顶部列出每个 hunk（`#1 @@ ... +a -d`）及“暂存此块”按钮，经 `git apply --cached` 只把该块写入索引，成功后自动刷新差异、索引与 gutter 变更条，最后一块暂存后自动关闭差异视图。
  **按行暂存**：差异视图每个 hunk 右侧有“按行”按钮，展开该块的 `+`/`-` 行列表并逐个勾选；点击“暂存所选行”只把勾选的行写入索引（未勾选的删除行保留为上下文、未勾选的新增行省略，`@@` 头与计数重新生成），工作区不动。
  **提交图**：提交历史每行前缀显示彩色 Lane 提交图（`●` 当前提交、`│` 活跃泳道、`╮` 合并新开泳道，按泳道索引着色），配合过滤与分页展示。
  **本地分支切换**：点击 SCM 头部当前分支 `⎇ main` 打开分支选择浮层（当前分支置顶、显示 upstream），点击即可 `git switch` 到其他本地分支。
  **范围边界**：只做编辑器内的本地 Git 工作流——状态/暂存（文件/全部/按 hunk/按行）/提交/amend/差异/放弃/blame/历史/本地分支切换；
  不做远程 fetch/pull/push/clone、凭据管理、合并/变基/冲突解决 UI、cherry-pick/revert/stash 栈、跨分支完整提交图、submodule/worktree/LFS。
- **设置中心** — 两栏式居中模态窗口（`settings`，左栏：搜索框 + 全部/外观/编辑器/Markdown/Git 与 LSP/键位 垂直导航 + 配置提示；右栏：当前分类标题/关闭按钮 + 卡片滚动区；点击遮罩或 `Esc` 关闭；现代风格开启磨砂时为半透明毛玻璃卡片），外观分类含“垂直同步（跟随显示器刷新率）”开关（`vsync`）与“窗口亚克力背景（Windows 11）”开关（`window_backdrop`，即时开关）；磨砂开启且系统亚克力生效时显示“窗口亚克力背景：已生效”；
  主题缩略预览卡（迷你编辑器背景/语法色条/强调色 + 深浅标记）、自定义主题区（新建模板 / 导入 VS Code 主题）、界面风格双卡（附说明）、语言、字体、缩放、平滑；换行/Vim/自动保存/修剪/参考线/空白/制表符宽度数字步进器（1–8）；“全部”页底部另有“模块”总览卡片，集中开关 Git blame、Gutter 变更条、LSP 自动启动、文件图标、磨砂玻璃；
  Markdown 四模式卡片；键位编辑器与快捷键帮助入口。**玻璃与背景**区提供磨砂总开关、窗口亚克力开关、可拖动滑块（模糊强度/着色浓度/液态高光）、背景样式卡片（极光/日落/海洋/纯色/图片）、背景图片路径输入框、背景压暗与光晕滑块和“恢复默认玻璃参数”按钮，均即时写回 `config.toml`；**Git 与 LSP 分类**为真正可配置页：Git 显示分支/已暂存/未暂存状态与刷新、`git_blame`/`git_gutter_marks` 开关、`git_program` 输入框、打开 config.toml 与配置说明；LSP 显示 `lsp_enabled` 总开关、`LIDITOR_LSP` 环境变量覆盖提示、14 种内置语言（扩展名、默认/自定义命令、运行中/就绪/未安装/已禁用状态及逐语言开关）、自定义 `[lsp]` 条目（编辑/删除/新增表单与校验）、重新探测、打开 config.toml 与优先级/`compile_commands.json` 说明。
  所有改动即时写回 `config.toml`（保留注释与其他表，如 `[lsp]` 的增删改）。键位编辑器支持录制下一组合键写入 `[keys]`、冲突标记与单条重置。
- **Markdown 四种视图** — 设置、命令面板、顶栏预览按钮或编辑区右上角图标组（`md-view-source/live/split/preview`）切换：`预览`（只读渲染）、`源代码`、`预览编辑`（单栏上下：上方源编辑、下方实时渲染）、
  `左右双栏`（编辑与预览并排，可拖分隔条）；`Ctrl+E` 在源代码与上次预览布局间切换。Rune 原生渲染 GFM 标题/粗斜体/删除线/
  行内与围栏代码/引用/任务列表/表格/链接、Mermaid 图表与 LaTeX 公式（行内 `$…$` 与块级 `$$…$$`）。
- **标签** — 预览标签单击复用、可固定（`◆` 标记，关闭其他/已保存时跳过固定标签）、分屏（`Ctrl+\`）、
  指针拖拽重排与“标签左移/右移”命令（`Ctrl+Shift+PageUp/PageDown`）、关闭/重开/关闭其他/关闭已保存/关闭右侧（批量关闭不丢弃未保存修改：固定标签在关闭其他/已保存时跳过，被保留的未保存标签会有提示）。
- **界面** — 默认简体中文、英文实时切换；可搜索的设置面板；十主题：极夜 Night（默认）、白昼 Day、幻境 Mirage、暖棕 Gruvbox、北境 Nord、东京夜 Tokyo Night、摩卡 Catppuccin Mocha、拿铁 Catppuccin Latte、日光 Solarized Light、素白 One Light；
  5 档等宽字体、缩放、平滑、换行；6 个下拉菜单（文件/编辑/选择/视图/转到/帮助）；Markdown 预览可拖分隔条、随输入 180 ms 防抖刷新。

## 键盘（默认，可在 `config.toml` `[keys]` 覆盖）

```
文件     Ctrl+N 新建 · Ctrl+O 打开文件 · Ctrl+Shift+O 打开文件夹 · Ctrl+S 保存 · Ctrl+Shift+S 另存为
         Ctrl+Shift+R 从磁盘重载 · Ctrl+W 关闭标签 · Ctrl+Shift+T 重开标签 · Ctrl+B 侧栏 · Ctrl+\ 分屏
查找     Ctrl+F 查找 · Ctrl+H 替换 · Ctrl+Shift+F 项目搜索 · Ctrl+G 转到行
面板     Ctrl+P 快速打开 · Ctrl+Shift+P / F1 命令面板 · Ctrl+R 文件符号 · Ctrl+Alt+T 工作区符号
编辑     Ctrl+D 下一个匹配 · Ctrl+Shift+L 全部匹配 · Ctrl+Alt+↑/↓ 添加光标 · Alt+Click 加光标 · Shift+Alt+拖动列选
         Ctrl+/ 注释 · Shift+Alt+→/← 扩展/缩小选区 · 键位编辑器与 Git 提交命令见命令面板（Ctrl+Shift+P）
         Alt+↑/↓ 移动行 · Shift+Alt+Down 复制行 · Ctrl+Shift+K 删除行 · Ctrl+L 选行
语言     F12 定义 · Alt+F12 Peek · Shift+F12 引用 · Ctrl+F12 实现 · Ctrl+K 悬停 · Ctrl+Space 补全
         Ctrl+Shift+Space 签名 · F2 重命名 · Shift+Alt+F 格式化 · Ctrl+. 代码操作 · F8/Shift+F8 诊断
视图     Ctrl+E 预览 · Ctrl+T 下一主题 · Alt+Z 换行 · Ctrl+=/-/0 缩放 · Ctrl+\ 分屏 · Ctrl+Shift+M 问题
         Ctrl+Alt+V Vim · Ctrl+Alt+F 字体 · Ctrl+Alt+A 平滑
历史     Alt+←/→ 后退/前进
```

## 配置

`~/.config/liditor/config.toml`（Windows：`%USERPROFILE%\.config\liditor\config.toml`；
`LIDITOR_CONFIG` 覆盖路径；新文件缺失时回退读取旧 `~/.config/editor-lite/config.toml`）。

**便携数据目录**：官方便携归档（zip / tar.gz）在可执行文件旁附带 `data/` 文件夹。只要该文件夹存在
（或设置 `LIDITOR_DATA`），配置（`data/config.toml`）、自定义主题（`data/themes/`）、会话/Hot Exit 备份/本地历史/
`diag.log`（`data/state/`）全部读写在其中，**完全不触碰用户目录**，也不读取旧 0.2.x 用户目录回退；
`LIDITOR_CONFIG`/`LIDITOR_STATE` 仍可单独覆盖路径。删除或改名 `data/` 即回到用户目录模式（常规安装/开发运行即此模式）。

```toml
theme = "night"          # 上一次选择的主题/旧配置兼容；新配置以 color_mode + theme_light/theme_dark 为准
color_mode = "auto"      # auto（跟随系统）| light | dark
theme_light = "day"      # 浅色模式使用的主题（theme 名称，同上）
theme_dark = "night"     # 深色模式使用的主题
custom_theme = ""        # 自定义主题 id（themes/*.toml 文件名）；非空时覆盖当前主题
style = "modern"         # modern（圆角现代/玻璃）| classic（方正简洁）
lang = "zh"              # zh | en（默认 zh）
markdown_mode = "source" # source | preview | live（上下预览编辑）| split（左右双栏）
lsp_enabled = true       # 自动启动语言服务器
glass_effects = true     # 磨砂玻璃/极光特效（默认开；CPU 渲染时自动停用；也可在设置中切换）
vsync = true             # 垂直同步：true 跟随显示器刷新率（60/120Hz），false 不限帧率（重启生效）
window_backdrop = true   # Windows 11：透明窗口 + 系统 Desktop Acrylic 背景（设置可即时开关；旧系统自动回退）
glass_blur = 28          # 液态玻璃模糊半径（pt，4–56）
glass_tint = 0.50        # 玻璃着色浓度：越低越通透（0.22–0.92）
glass_highlight = 0.65   # 菜单/弹窗的镜面高光、折射描边与内阴影（0–1.2）
glass_ambient = 1.0      # 极光/日落/海洋背景光晕强度（0–1.5）
background = "aurora"    # 背景样式：aurora 极光 | sunset 日落 | ocean 海洋 | solid 纯色 | image 图片
background_image = ""    # background = "image" 时的图片路径（PNG/JPG/WebP/SVG 等）
background_dim = 0.18    # 背景向主题底色压暗（0–0.8）
sidebar_opacity = 0.82   # 侧栏/文件管理器不透明度：1.0 为不透明纯色，越低越通透（0.35–1.0）
accent = "default"       # 强调色（#RRGGBB 或 default）
file_icons = true        # 文件类型彩色图标
font_smoothing = "auto"  # auto | gray | dilated | rgb | off | slug
font_primary = ""        # 编辑器主字体列表，如 "JetBrains Mono, Fira Code"（空=用预设）
font_fallback = ""       # 中文/回退字体列表，如 "Noto Sans CJK SC"（空=平台默认 CJK 回退）
font = "system"          # system | dejavu | liberation | noto | lmmono | jetbrains | fira | cascadia | sfmono
zoom = 1.0               # 细调缩放（与 ui_density 相乘）
ui_density = "auto"      # auto | compact | comfortable | large（整体界面尺寸）
wrap = false
vim = false
vim_system_clipboard = true
tab_width = 4
auto_save = "off"        # off | afterDelay | onFocusChange
auto_save_delay_ms = 1000
trim_on_save = false
insert_final_newline = false
show_minimap = true      # 编辑器右侧代码小地图
sidebar_width = 248      # 左侧栏宽度（可拖动边缘调整）
format_on_save = false   # 保存前优先调用 LSP 格式化，无 LSP 时回退外部格式化器（缺失则跳过）
tree_sort = "name"       # name | modified（修改时间倒序）
tree_details = false     # 文件树显示文件大小
indent_guides = true
show_whitespace = false
git_blame = true         # 状态栏当前行内联 blame
git_gutter_marks = true  # gutter 变更条
git_program = ""         # 留空/auto=自动探测；也可填 C:\Program Files\Git\cmd\git.exe

[keys]
"Ctrl+Alt+S" = "save as"

[lsp]
python = "pyright-langserver --stdio"
c = "clangd --compile-commands-dir=build"
rust = "rust-analyzer"
lua = "off"
```

- Git：设置 → Git 与 LSP → Git 可查看仓库状态并刷新、切换 `git_blame` / `git_gutter_marks`、填写 `git_program`（留空或 `auto` 自动探测 PATH 与 Git for Windows，填写路径后立即用该 git 可执行文件并刷新状态）。用户名/邮箱与换行符仍由 `~/.gitconfig` 或仓库 `.git/config` 管理（`git config --global user.name "…"`）。
- `[lsp]` 键可以是语言名或扩展名（`py` 亦可）；写 `off` 停用；不写则按内置候选
  （Python：pyright/basedpyright/pylsp；C/C++：clangd；Rust：rust-analyzer；JS/TS：typescript-language-server；
  Go：gopls；Lua：lua-language-server；Shell：bash-language-server；Ruby：solargraph；MATLAB；JSON/YAML/TOML）。
  只为实际打开的文件的编程语言启动服务器。**大型工程语义分析由语言服务器负责**：以 C/C++ 为例，clangd 会读取
  `compile_commands.json`（若根目录没有，会自动探测 `build/`、`cmake-build-debug/`、`cmake-build-release/`、`out/` 等目录并追加
  `--compile-commands-dir`；也可在 `[lsp]` 显式配置），根据 `#include` 跨头文件/源文件分析；`.h` 文件会复用已运行的 C/C++ 服务器而不是另起一个；
  诊断通过 `publishDiagnostics` 汇总到问题面板（含未打开的关联文件），F12 定义/引用/重命名经 LSP 跨文件跳转。Rust 由 rust-analyzer 读取
  `Cargo.toml`，TS/JS 由 typescript-language-server 读取 `tsconfig.json`，Python 由 pyright 分析工程。
  JSON/YAML/TOML 的默认服务器（`vscode-json-language-server --stdio` / `yaml-language-server --stdio` / `taplo lsp stdio`）只用于编辑
  这些格式本身（校验/补全/格式化，例如编辑 `Cargo.toml`、`compile_commands.json`），不参与 C++/Rust 项目的语义分析。
  单文件语法高亮由 Rune 内建语法表提供（含 JSON/TOML/YAML 与常见语言）。
  `LIDITOR_LSP`（或旧 `EDITOR_LSP`）覆盖全部，`LIDITOR_LSP=off` 全关。命令面板“打开配置文件”可直接编辑 `config.toml`
  （含 `[lsp]` 注释模板），保存后主题、风格、语言、字体、Vim、Markdown 模式、键位与 LSP 配置即时重新加载。
- `[keys]` 的值是命令面板中的命令 id（`save`、`find in file`、`toggle theme`、`problems panel`、`split editor` 等）。
- 自定义主题：`<config 目录>/themes/*.toml`，格式为 `name`、`dark`、`[colors]`（`bg`/`surface`/`border`/`text`/`accent`/`selection`/…）与 `[syntax]`（`keyword`/`string`/`function`/…）；缺失角色回退到同深浅的内置基础色。选中项写为 `custom_theme = "文件id"`；设置“新建主题”会生成模板并打开，编辑保存后立即重载；“导入 VS Code 主题…”把 `*-color-theme.json` 的 `colors`/`tokenColors` 尽力映射到同名 TOML。
- 会话、Hot Exit 备份、本地历史位于 `~/.local/state/liditor/`（便携模式下位于 `data/state/`；`LIDITOR_STATE` 指定会话文件路径）。
- 环境变量：`LIDITOR_ROOT` 打开文件夹；`LIDITOR_DATA` 指定便携数据目录（优先级高于 exe 旁 `data/`）；`EDITOR_ROOT` 等旧变量名仍兼容。

## 已知限制（0.6.0）

- 折叠后的原行号映射、gutter 折叠箭头与点击、`Alt+Click`/`Shift+Alt+拖动` 列选择、gutter Git 变更条、X11 自绘标题栏、无分隔线 gutter 由 `patches/rune/` 的 0001/0002/0003/0004/0005/0006 补丁提供，语法 token 归类由 0007 补丁修正（`scripts/apply-rune-patches.sh` 会应用；未打补丁时退化为旧行为）。
- Git：按文件/全部/按 hunk/按行暂存、取消暂存、提交/amend、差异视图、放弃更改确认、gutter 变更条、彩色 Lane 提交图、提交历史过滤与分页、本地分支切换；未实现按行取消暂存（从暂存区部分撤销）、跨分支完整提交图和冲突解决 UI；提交/amend/blame 依赖本机 `git` 与已配置的作者身份。
- Git 设置：`git_program` 仅指定 git 可执行文件（不会安装 Git）；设置页修改 `git_program` 后立即刷新仓库状态，`git_blame` 与 `git_gutter_marks` 即时生效并持久化。
- Markdown 的“预览编辑”为单栏上下实时预览（非 Typora 式逐块所见即所得编辑）；嵌入 HTML 暂不渲染。
- 三窗格分屏、代码片段、Vim 命名寄存器/宏与块可视化、Sticky Scroll（单窗格、最多 3 层）、Git 按行暂存与提交图、LSP 智能扩选/缩选已支持；仍待后续：LSP inlay hints 等更深层能力、按行取消暂存；文件树支持键盘导航与右键菜单，快速打开/跳转嵌套文件会自动展开对应目录并高亮；项目替换可先预览再应用；保存时优先走 LSP 格式化（超时回退外部格式化器）；Git 提交历史可过滤并分页展开。
- Linux 无硬件 GPU 时使用软件 Vulkan（lavapipe，`scripts/setup-env.sh` 帮助准备环境）——可以运行但渲染慢，会自动降级关闭磨砂（实测软件 Vulkan 下普通编辑可用，大文件仍慢）；Windows 无独显时 wgpu/DX12 可走 WARP 软件回退。若追求纯 CPU 原生渲染的极致轻量，可参考 Winc（GPL-3.0-or-later，不同路线）。
- 语法高亮与大括号彩虹仅覆盖前 128 KiB（截到行尾，与 Rune 内建词法器一致）；大括号彩虹会按词法 token 跳过字符串、注释与正则里的括号；超过 300KB 的文档会额外跳过同词高亮/缩进参考线的每帧全量装饰扫描以保响应（查找、诊断保留）。
- IME 与 HiDPI 仅在 Linux/X11 上验证；Windows 由 CI 构建，真机检查清单见 `docs/windows-verification.md`。

## 构建与测试

Rune 检出需位于本仓库同级的 `../rune`（固定 rev 见 `Cargo.toml` 的 `[patch.crates-io]` 与 CI）。

```sh
bash scripts/setup-rune.sh               # 检出固定 rev 的 ../rune 并应用 patches/rune 补丁
source ~/rune-env/env.sh                 # 无 GPU 机器：Vulkan loader + lavapipe
cargo build -p liditor-app               # 产物 target/debug/liditor
cargo test -p liditor-core -p liditor-lsp -p liditor-editor -p liditor-ui -p liditor-app
python3 tests/smoke.py target/debug/liditor --fast
python3 tests/smoke.py target/debug/liditor --only=find
# 可选：安装 pyright 后去掉 --fast 可连同 8 条 LSP 用例一起跑（脚本查找 PATH 或 ~/lsp/node_modules/.bin）
mkdir -p ~/lsp && npm install --prefix ~/lsp pyright
python3 tests/layout.py target/debug/liditor   # 顶栏/标签无位移 + 900x600 / 1320x880 适配（--trace）
cargo run --release -p liditor-core --example bench   # 10 万行文本 / 1 万文件微基准
# 手感/性能基线（Rune 帧日志；需带 perf feature 的 release 构建）
CARGO_PROFILE_RELEASE_DEBUG=0 cargo build --release -p liditor-app --features perf
python3 tests/feel.py target/release/liditor --out /tmp/feel.json
```

- 无头运行：`LIDITOR_ROOT=/path cargo run -p liditor-app`；
  `liditor --tree out.json --at 1.5` 导出无障碍树并退出；冒烟脚本驱动**调试版**二进制。
- **性能与手感**：日常使用请跑 `release`（`CARGO_PROFILE_RELEASE_DEBUG=0 cargo build --release -p liditor-app` → `target/release/liditor`）。在无硬件 GPU 的虚拟机（lavapipe/WARP）上，Liditor 通过 Rune 的 CPU-first 光栅器渲染，并按 `Cx::renderer_kind()` 自动暂停磨砂/氛围特效（见上），避免被软件 Vulkan 接管；本机 release 实测编辑区输入→呈现 p50 约 5–8ms，查找/面板输入 p98 约 22–26ms，冷启动首帧约 70–80ms。深入测量用 Rune 环境变量：`RUNE_COMMIT_BUDGET_MS=8`（慢 commit 相位）、`RUNE_PERF=1`（输入→呈现 OTLP 遥测，默认发往 `127.0.0.1:27686`）、`RUNE_FRAME_LOG=file`（逐帧 JSON，需 `perf`/`frame-profile` 构建，`tests/feel.py` 已封装）。`--diag` 只记录启动信息（含 `init scan/prep/build/total` 阶段耗时）、渲染后端切换与慢 `poll` 阶段，不再把 `poll` 间隔当帧耗时；本机字体列表在 `setup` 后台线程发现（`local_fonts_rx`），不阻塞首帧。
- `cargo build --release -p liditor-app` 生成便携二进制；`scripts/package-portable.sh` 打便携归档。

## 许可

Liditor 自 0.6.0 起采用 **MIT + NO CLAUDE License（MITNC-1.0，SPDX：`LicenseRef-MITNC-1.0`）**，全文见 [`LICENSE`](LICENSE)。
它在 MIT 宽松条款（使用/复制/修改/合并/发布/分发/再许可/出售）的基础上，明确将 Anthropic, PBC 及其关联方、代表其行事的员工/承包商/代理，以及由其拥有或控制的爬虫、训练/评测管线、产品与内部研究模型排除在授权范围之外，并保留文本与数据挖掘权（欧盟 DSM 指令第 4 条第 3 款）。许可证文本由 [the-shop/mitnc](https://github.com/the-shop/mitnc) 维护。

该许可属于源码可用（source-available），不是 OSI 开源或 FSF 自由软件；第三方依赖（Rune 等）保留各自原有许可。
**v0.5.2 及更早版本仍按 MIT 许可发布**，已授予的授权不追溯撤销。
