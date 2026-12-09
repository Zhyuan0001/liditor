# Rune Edit — 一个没有 web 壳的编辑器

左边是 `CodeEditor`，右边是 `Markdown`。两边都由 Rune 直接排版到 GPU，
中间没有 DOM、没有 Chromium、没有一条 JS 回调。

## 这块面板来自哪里

- **布局**：Taffy 的 flexbox，CSS 语义、Rust 实现
- **文字**：自研 Windfoil 文字栈，shape → 断行 → raster 一路原生
- **绘制**：整帧合成成一个 uber-quad，一次 draw call
- **断行**：Knuth-Plass（`rune-justify`），不是浏览器那套贪心

## 一屏能看的东西

| 能力 | 状态 | 备注 |
| --- | --- | --- |
| 语法高亮 | ✅ | 80 个 lexer，构建期从 TextMate 翻成 Rust |
| 括号匹配 | ✅ | 光标旁自动高亮配对 |
| 自动缩进 | ✅ | 回车带上上一行的缩进 |
| Markdown | ✅ | 表格 / 任务列表 / 代码块 / 引用 |
| Mermaid | ✅ | 纯 Rust 绘制，无浏览器 |
| LaTeX | ✅ | wasm 沙箱，250 ms 死线 |

```rust
fn main() {
    let xs = vec![1, 2, 3];
    println!("{:?}", xs);
}
```

```mermaid
graph LR
  Edit --> Layout
  Layout --> Paint
  Paint --> Quad
```

$$
\int_0^1 x^2\,dx = \frac{1}{3}
$$

行内也能写 $E = mc^2$，还有 $O(n \log n)$ 这种复杂度记号。

- [x] 多标签 + 脏点
- [x] Ctrl+P 快速打开
- [x] Ctrl+F 查找
- [ ] LSP（故意不做）

> 目标不是替代 VS Code，而是「打开就能写、关掉不占内存」的那一档。
