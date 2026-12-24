# Rune 补丁（固定 rev `f118ed6f0aa1920ee2f3f773f9ad4f600658bff9`）

语言 / Language：[简体中文](./README.md)（当前） | [English](./README.en.md)

Liditor 以路径依赖使用同级 `../rune` 检出。对 Rune 的最小改动集中在本目录，作为 `git apply`
可用的补丁保存，由 `scripts/apply-rune-patches.sh` 应用到 `../rune`（本地与 CI 相同），不依赖
手工修改。升级 Rune rev 时若补丁上下文不再匹配，脚本会明确报错而不是静默跳过。

| 补丁 | 作用 |
|---|---|
| `0001-code-editor-original-line-numbers.patch` | `rune-kit::CodeEditor` 的 gutter 在存在显示变换（折叠/替换）时，用 `TextEdit::model_index` 把每个可见显示行映射回原始模型行号，保持折叠后的行号与文档一致；gutter 宽度按最大行号计算。 |
| `0002-editor-gutter-folds-and-pointer-multicursor.patch` | `rune-kit::CodeEditor` 新增 `FoldMarker`/`folds()`/`on_fold_toggle()`：gutter 为可见的折叠头显示可点击箭头（▾ 展开 / ▸ 折叠），并在折叠时保持原行号映射；`rune` 运行时文本输入支持 `Alt+Click` 追加光标/选区与 `Shift+Alt+拖动` 列（框）选择（`click.rs`：`column_carets`）。 |
| `0003-code-editor-gutter-change-marks.patch` | `rune-kit::CodeEditor` 新增 `ChangeMark`/`change_marks()`：在 gutter 左缘为指定模型行绘制 3pt 彩色变更条（Git 新增/修改/删除行标记），并遵循折叠后的模型行映射。 |
| `0004-x11-self-drawn-titlebar.patch` | X11 上带 `App::titlebar` 的窗口默认也使用 Rune 自绘窗口框架：去掉窗口管理器装饰，由 Rune 绘制标题栏按钮与边缘缩放带，`.window_drag()` 拖动/双击最大化可用；`RUNE_LINUX_FRAME=0` 可保留原生框架。Wayland 逻辑不变。 |
| `0005-code-editor-seamless-gutter.patch` | `rune-kit::CodeEditor` 的 gutter 去掉独立底色 `layer_01` 与右侧竖分隔线，行号区与编辑区同底色、无接缝（VS Code/Winc 风格）；活动行高亮仍覆盖两侧。 |
| `0006-code-editor-scroll-offset-callback.patch` | `rune-kit::CodeEditor` 新增 `on_vertical_scroll(|offset, max, viewport|)`：把内部滚动视口的位置通过 `on_scroll_offset` 报告给应用（用于编辑器右侧小地图的视口指示器，不触发 view 重建）。 |
| `0007-syntax-token-kind-mapping.patch` | 修正 `rune-kit::syntax` 的 token→`Syntax` 映射：`boolean`/`label`/`variable.special` 归入 `Keyword`，`namespace`/`variant` 归入 `Type`，`string.escape`/`string.special` 留在 `String`，`constant` 归入 `Attribute`（主题的 `constant` 角色），不再一律当作 `Number`；Liditor 的 `SyntaxTheme` 映射随之使用这些角色。 |
| `0008-math-warmup-and-transient-retry.patch` | 修复数学沙箱冷启动偶发失败被永久缓存 `Failed` 的问题：`rune-math` worker 在收第一个任务前先预热 guest 实例与字体光栅缓存（避免首条公式承担 160–970ms 冷启动成本）；每条公式在预热实例上使用 500ms 墙钟预算，确定性失败（语法错误、fuel trap、非法 wire）立即缓存 `Failed` 不重试，宿主机瞬时超时/实例分配失败则用新 `Store` 退避重试至多 3 次；所有窗口休息后 `clear_bitmaps` 一并清理 `Failed`（保留在途 `Pending`），重开预览可恢复；新增公开 `rune_kit::math::pending_count()` 供无头 `--settle` 就绪判断使用。 |

同步应用：

```sh
bash scripts/setup-rune.sh        # 检出固定 rev 并应用本目录补丁
bash scripts/apply-rune-patches.sh ../rune
```
