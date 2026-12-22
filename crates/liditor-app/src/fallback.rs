//! Editor-side fallbacks that work without a language server: token-based definition and
//! usage lookup, plus whole-document formatting through external tools (rustfmt, ruff/black,
//! gofmt, prettier, clang-format).
//!
//! 中文模块导读（「降级兜底」层：没有装语言服务器时，Liditor 依然好用的秘密）：
//! - 设计思想：LSP 提供的是理想体验，但用户的电脑上不一定装了 pyright / rust-analyzer / clangd。本模块提供两条不依赖 LSP 的独立退路：① **轻量符号定义/引用搜索**（基于 `liditor_core::search` 的词法级搜索）；② **外部命令行格式化器**（rustfmt / ruff / black / gofmt / prettier / clang-format，通过管道 stdin/stdout 交互）。
//! - 答辩加分点：这体现了**渐进增强（Graceful Degradation）**的工程架构——核心编辑功能零外部依赖开箱即用，有 LSP 时自动升级成 IDE 级语义体验。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use liditor_core::process::hidden_command;
use liditor_core::search::{find_definition, find_usages, looks_binary};
use liditor_core::text::word_range_at;

use crate::app::{App, Loc, LocationList};

/// 在常见位置查找外部格式化工具可执行文件：先查用户目录下的 `~/.cargo/bin`、`~/.local/bin`、`~/lsp/node_modules/.bin`（很多用户装了工具但 GUI 启动的应用没继承 shell 的 PATH！），再遍历系统 `PATH` 每个目录查找，Windows 下额外尝试 `.exe`/`.cmd`/`.bat` 扩展名。
fn resolve_tool(name: &str) -> Option<PathBuf> {
    let candidates = |dir: &Path| -> Option<PathBuf> {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
        #[cfg(windows)]
        for ext in ["exe", "cmd", "bat"] {
            let cand = dir.join(format!("{name}.{ext}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
        None
    };
    if let Some(home) = std::env::var_os("HOME") {
        for sub in [".cargo/bin", ".local/bin", "lsp/node_modules/.bin"] {
            if let Some(p) = candidates(&PathBuf::from(&home).join(sub)) {
                return Some(p);
            }
        }
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        if let Some(p) = candidates(&dir) {
            return Some(p);
        }
    }
    None
}

impl App {
    fn active_symbol(&self) -> Option<String> {
        let d = self.docs.get(self.active)?;
        let (a, b) = word_range_at(&d.edit.text, d.edit.focus.min(d.edit.text.len()))?;
        (b > a).then(|| d.edit.text[a..b].to_string())
    }

    /// 给本地符号搜索读取文件内容时的保护与优化：文件已在编辑器打开则**直接用内存最新文本**（包含用户刚写还没保存的函数！）；否则跳过大于 512KB 的文件和二进制文件（`looks_binary` 检查 NUL 字节），限制扫描成本。
    fn read_for_scan(&self, path: &Path) -> Option<String> {
        if let Some(d) = self.docs.iter().find(|d| d.path.as_deref() == Some(path)) {
            return Some(d.edit.text.clone());
        }
        let meta = std::fs::metadata(path).ok()?;
        if meta.len() > 512 * 1024 {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        if looks_binary(&bytes) {
            return None;
        }
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Jump to a definition-looking occurrence of the symbol under the caret across the
    /// workspace without a language server. Returns false when no symbol or no hit.
    /// 无 LSP 时的 F12 本地兜底：取光标所在单词，遍历工作区文本文件用 `search::find_definition` 匹配类似定义的语句（函数/类/结构体声明特征），找到第一处就调 `open_location` 跳转并在状态栏标明是轻量定义结果。
    pub(crate) fn lightweight_definition(&mut self) -> bool {
        let Some(word) = self.active_symbol() else { return false };
        let files = self.files.clone();
        for path in files {
            let Some(text) = self.read_for_scan(&path) else { continue };
            if let Some((line, col)) = find_definition(&text, &word) {
                self.open_location(&Loc { path, line, col });
                self.note = format!("{}: {word}", self.t("msg.lightweight_definition"));
                return true;
            }
        }
        false
    }

    /// List whole-word usages of the symbol under the caret across the workspace.
    /// 无 LSP 时的查引用兜底：在工作区里搜光标下符号的全词匹配（`find_usages`），最多收集 200 条防止超大项目卡死，结果放入 `locations` 列表浮层供用户选择跳转。
    pub(crate) fn lightweight_references(&mut self) -> bool {
        let Some(word) = self.active_symbol() else { return false };
        let files = self.files.clone();
        let mut items = Vec::new();
        for path in files {
            let Some(text) = self.read_for_scan(&path) else { continue };
            let remaining = 200usize.saturating_sub(items.len());
            for (line, col) in find_usages(&text, &word, remaining) {
                items.push(Loc { path: path.clone(), line, col });
                if items.len() >= 200 {
                    break;
                }
            }
            if items.len() >= 200 {
                break;
            }
        }
        if items.is_empty() {
            self.note = format!("{}: {word}", self.t("lsp.no_references"));
            return false;
        }
        self.locations = Some(LocationList { title_key: "lsp.references", items, index: 0 });
        self.note = format!("{}: {word}", self.t("msg.lightweight_references"));
        true
    }

    /// Format the active buffer through an external formatter. `Some(true)` formatted,
    /// `Some(false)` unsupported language, `None` formatter missing or failed (note set).
    pub(crate) fn external_format_document(&mut self) -> Option<bool> {
        self.external_format_doc(self.active)
    }

    /// Format document `idx` through an external formatter (works for non-active documents too,
    /// so a deferred format-on-save timeout formats the right file).
    /// 外部格式化器调度核心（接受文档下标 `idx` 而非写死 `active`——因为 format-on-save 超时回退时要格式化的是当初发起保存的那个文件！）。
    /// 按语言选工具链并支持多候选顺序尝试：Rust → `rustfmt`；Python → `ruff format -` 失败再试 `black -q -`；Go → `gofmt`；JS/TS/JSON → `prettier --stdin-filepath`；C/C++ → `clang-format`。
    /// 交互方式：通过 `Stdio::piped()` 把源码写进子进程 stdin，等待进程结束从 stdout 读格式化结果（不用落临时文件）。**安全护栏**：若子进程非 0 退出（比如代码有语法错误 rustfmt 失败）或输出为空，直接把错误首行显示在底部提示并返回 `None`，**绝不覆盖原文**（绝不因格式化失败把代码清成空白！）；只有成功输出非空时才替换文本。
    pub(crate) fn external_format_doc(&mut self, idx: usize) -> Option<bool> {
        let Some(d) = self.docs.get(idx) else { return Some(false) };
        let ext = d.path.as_ref().and_then(|p| p.extension()).and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let lang = d.lang.unwrap_or("");
        let text = d.edit.text.clone();
        let name = d.name.clone();
        let tools: Vec<(&str, Vec<String>)> = match (lang, ext.as_str()) {
            ("rust", _) | (_, "rs") => {
                vec![("rustfmt", vec!["--emit".into(), "stdout".into(), "--edition".into(), "2021".into()])]
            }
            ("python", _) | (_, "py") | (_, "pyi") => {
                vec![("ruff", vec!["format".into(), "-".into()]), ("black", vec!["-q".into(), "-".into()])]
            }
            (_, "go") => vec![("gofmt", vec![])],
            ("javascript", _) | ("typescript", _) | ("json", _) | (_, "js") | (_, "ts") | (_, "jsx")
            | (_, "tsx") | (_, "json") => vec![("prettier", vec!["--stdin-filepath".into(), name.clone()])],
            (_, "c") | (_, "h") | (_, "cpp") | (_, "cc") | (_, "hpp") => {
                vec![("clang-format", vec![format!("--assume-filename={name}")])]
            }
            _ => return Some(false),
        };
        let mut missing = Vec::new();
        for (prog, args) in tools {
            let Some(bin) = resolve_tool(prog) else {
                missing.push(prog);
                continue;
            };
            let mut cmd = hidden_command(&bin);
            // 用管道捕获 stdout/stderr 而不把子进程输出刷到终端；`hidden_command` 在 Windows 上带 `CREATE_NO_WINDOW` 标志，保证后台调用格式化器/Git 不会突然弹出一个黑色控制台窗口抢焦点。
            cmd.args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            let Ok(mut child) = cmd.spawn() else {
                missing.push(prog);
                continue;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let Ok(out) = child.wait_with_output() else {
                missing.push(prog);
                continue;
            };
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("").trim().to_string();
                self.note = if err.is_empty() { format!("{prog}: failed") } else { format!("{prog}: {err}") };
                return None;
            }
            let formatted = String::from_utf8_lossy(&out.stdout).into_owned();
            // 防空输出护栏：外部格式化器万一异常输出空白，绝不用空白替换用户代码，直接报错保留原稿。
            if formatted.trim().is_empty() {
                self.note = format!("{prog}: empty output");
                return None;
            }
            if formatted != text {
                let d = &mut self.docs[idx];
                d.edit.set_selection(0, d.edit.text.len());
                d.edit.insert(&formatted);
                d.folds_dirty = true;
                d.dirty = true;
                self.preview_dirty = true;
            }
            self.note = format!("{}: {prog}", self.t("msg.formatted_external"));
            return Some(true);
        }
        self.note = format!("{}: {}", self.t("msg.formatter_missing"), missing.join(", "));
        None
    }
}
