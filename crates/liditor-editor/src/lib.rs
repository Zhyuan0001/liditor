//! Editor surfaces built on Rune's `CodeEditor` and `TextEdit`: text operations (line moves,
//! comments, tabs, multi-cursor helpers), fold display and span decorations.
//!
//! The crate owns the editing model glue. View layout lives in `liditor-ui` and application
//! state lives in `liditor-app`.
//!
//! 中文模块导读：`liditor-editor` 是「编辑模型胶水层」，夹在底层 UI 组件库 Rune（提供 `CodeEditor` 视图与 `TextEdit` 文本/撤销栈）与上层应用 `liditor-app` 之间。
//! 四个子模块分工：`ops`（行移动/复制/软 Tab/多光标等文本编辑命令）、`folding`（折叠显示映射）、`decorations`（诊断波浪线、彩虹括号、缩进参考线等着色区间计算）、`minimap`（小地图按行采样与语法着色片段计算）。

#![forbid(unsafe_code)]

pub mod decorations;
pub mod folding;
pub mod minimap;
pub mod ops;
