# Liditor — 原生轻量代码编辑器

**Liditor** 是用 Rust 编写、由 Rune 原生绘制的轻量代码编辑器：单二进制、无 Electron / WebView、无插件市场、零遥测，本地优先。它介于记事本与完整 IDE 之间——打开就能写，启动快、体积小，数据完全留在本地。

> 演示提示：按 `Ctrl+E` 切换 Markdown 预览；下面的表格、Rust 代码块、Mermaid 图与 LaTeX 公式全部由 Rune 直接排版，离线渲染，不依赖浏览器内核。

## 能力一览

| 模块 | 能力 | 说明 |
| --- | --- | --- |
| 编辑 | 多光标、列选择、代码折叠、Sticky Scroll、智能扩选 | 原生 `TextEdit` 缓冲区，操作合并撤销 |
| LSP | 诊断、补全、悬停、定义/引用/Peek、重命名、格式化 | 每语言独立进程；clangd 读取 `.vscode/c_cpp_properties.json` |
| 搜索 | 快速打开、命令面板、项目搜索、预览后替换 | 后台线程 + 原子取消标志，保护编码与未保存内容 |
| Git | 状态、差异、按行/按块暂存、彩色提交图谱、分支切换 | 后台 worker 串行执行，状态查询不锁 index |
| Markdown | 源码 / 实时 / 分栏 / 预览 | 表格、任务列表、Mermaid、LaTeX（沙箱渲染） |
| Vim | 操作符、文本对象、块可视 `Ctrl+V`、宏、`.` 重复 | 命名寄存器 `"a`–`"z`，可选系统剪贴板 |
| 外观 | 10 套内置主题、自定义 TOML / VS Code 主题导入 | 中英双语、磨砂玻璃、Windows 11 亚克力、缩放 |

## 源码片段示例

```rust
use std::path::Path;

/// 先把用户的文本保护好，再谈其它。
fn atomic_save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}
```

## 架构示意（Mermaid）

```mermaid
graph LR
  Core[liditor-core 纯逻辑] --> Editor[liditor-editor 编辑层]
  Core --> Lsp[liditor-lsp LSP 客户端]
  Core --> Ui[liditor-ui 主题与界面基础]
  App[liditor-app 主程序] --> Editor
  App --> Lsp
  App --> Ui
  App --> Rune[Rune 原生渲染]
```

## 数学公式（LaTeX）

行内公式：$O(n \log n)$、$e^{i\pi} + 1 = 0$；块级公式：

$$
\sum_{k=1}^{n} k = \frac{n(n+1)}{2}
\qquad
\int_0^1 x^2 \, dx = \frac{1}{3}
$$

对齐环境同样支持：

$$
\begin{aligned}
(a+b)^2 &= a^2 + 2ab + b^2 \\
(a-b)^2 &= a^2 - 2ab + b^2
\end{aligned}
$$

## 演示清单

- [x] 完整 LSP：诊断、补全、悬停、定义跳转、引用、重命名、格式化
- [x] 多光标、代码折叠、Sticky Scroll、智能扩选
- [x] Git 按行/按块暂存与彩色提交图谱
- [x] Markdown 四视图 + Mermaid + LaTeX
- [x] Vim 模式、块可视编辑、宏录制回放
- [x] 中英双语、主题与磨砂玻璃外观
- [ ] 插件市场、内置 AI、集成终端（明确边界：不做）

---

**项目仓库**：<https://github.com/Zhyuan0001/liditor> · **许可**：MITNC-1.0 · **开发者**：Zhyuan0001

> Liditor 的目标不是替代完整 IDE，而是「打开就能写、快、干净、数据在自己手里」。
