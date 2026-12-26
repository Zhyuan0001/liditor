//! Pure, UI-independent logic shared by every Liditor crate.
//!
//! Nothing in here knows about Rune, windows or the event loop, so the whole crate is covered
//! by fast `cargo test` unit tests. The application crate owns state and orchestration; the
//! editor and UI crates own rendering; the language-server crate owns processes and protocol.
//!
//! 中文导读（基础核心库 `liditor-core`：纯逻辑、不依赖任何 GUI 的底层积木）：
//! - 架构定位：workspace 五个 crate 里最底层的一个，**不依赖 Rune 渲染框架也不依赖其他内部 crate**，所以编译快、单测好写、跨平台行为纯粹。上层的 `liditor-editor`、`liditor-lsp`、`liditor-app` 都复用这里的函数。
//! - 各模块一句话地图：
//! · `text` —— UTF-8 字节偏移 / 行列号换算、行边界、最小差异区间、Markdown 小节切分；
//! · `encoding` —— 文件编码嗅探（UTF-8 BOM/UTF-16/GBK 等）与无损解码编码、EOL/BOM 保持、原子写盘；
//! · `config` —— `config.toml` 的读取、**保留注释的无损键值改写**、路径优先级与命令行分词；
//! · `search` —— 查找/替换（大小写、全词、正则）、模糊搜索打分 `fuzzy_score`、无 LSP 的定义/引用文本启发搜索、二进制探测；
//! · `fold` / `glob` / `comment` —— 代码折叠区间计算、带 include/exclude 的目录遍历、各语言注释符表；
//! · `session` / `theme_file` / `process` —— 会话 JSON 与备份路径、自定义主题文件读写、Windows 隐藏控制台子进程封装。

#![forbid(unsafe_code)]

pub mod comment;
pub mod config;
pub mod delimited;
pub mod encoding;
pub mod fold;
pub mod glob;
pub mod process;
pub mod search;
pub mod session;
pub mod text;
pub mod theme_file;
