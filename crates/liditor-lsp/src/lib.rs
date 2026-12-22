//! Language Server Protocol support for Liditor: the language table, payload parsing and the
//! process client. No Rune or UI dependency, so it can be unit-tested and reused.
//!
//! 中文模块导读：`liditor-lsp` 是独立的 LSP（Language Server Protocol）客户端 crate，不依赖 UI 与 `App` 状态，可单独测试与复用。
//! 三个子模块：`client`（子进程拉起、stdio 线程读写、JSON-RPC 分帧、请求追踪与文档同步状态机）、`protocol`（LSP 数据模型、JSON 解析、URI 规范化与 WorkspaceEdit 计算）、`lang`（内置 15 种语言及其默认 LSP 命令映射）。
//! 上层 `liditor-app` 的 `lsp_ops.rs` 负责把本 crate 的事件接到 `App` 界面上。

#![forbid(unsafe_code)]

pub mod client;
pub mod lang;
pub mod protocol;

pub use client::{LspClient, PendingKind, Response, Wake};
pub use lang::{LANGS, Lang, default_servers, exts_of, lang_id_of, lang_of_path, resolve};
pub use protocol::*;
