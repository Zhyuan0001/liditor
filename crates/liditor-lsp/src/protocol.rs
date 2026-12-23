//! LSP payload shapes used by Liditor, plus parsing and conversion helpers.
//!
//! The wire format is JSON-RPC 2.0; parameters are built from the request types in `lsp-types`
//! and responses are parsed defensively from JSON so one odd server field never breaks a feature.
//!
//! 中文模块导读（LSP 数据模型、JSON 解析、URI 规范化与文本编辑计算）：
//! - 坐标类型 `Position`/`Range` 直接复用官方 `lsp_types` crate（行列都是 0 起，列是 UTF-16 码元）；`TextEditItem` 是 Liditor 自定义文本替换项（`range` + `new_text`）。注意区分三个相似名字：`lsp_types::Range`（位置区间）、`liditor_lsp::protocol::TextEditItem`（LSP 编辑指令）、`rune::TextEdit`（内存编辑器缓冲区）。
//! - 防御性解析原则（文件顶部注释也强调）：所有 `parse_*` 函数面对服务器返回的异形 JSON 都不 panic——字段缺失就用 `?` 跳过或给默认值，因为现实中每个语言服务器的返回都有小差异（例如 `Location` 可能是单个对象也可能是数组，还可能是 `LocationLink` 新格式）。
//! - 两个最容易考的核心函数：`normalize_uri_key`（把不同写法文件 URI 归一化成唯一 Map 键）与 `apply_text_edits`（逆序应用多个文本编辑防止偏移错位）。

use std::path::{Path, PathBuf};

use lsp_types::{Position, Range, Url};
use serde_json::{Value, json};

use liditor_core::text::{line_starts, pos_byte};

/// Client name and version announced in `initialize`.
pub const CLIENT_NAME: &str = "liditor";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub uri: String,
    pub range: Range,
}

impl Location {
    pub fn start(&self) -> Position {
        self.range.start
    }
}

/// One diagnostic in our own model. Severity: 1 error, 2 warning, 3 information, 4 hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub severity: u8,
    pub message: String,
    pub source: Option<String>,
    pub code: Option<String>,
}

impl Diag {
    /// The LSP-shaped JSON for this diagnostic (used in `codeAction` context).
    pub fn to_lsp(&self) -> Value {
        let mut v = json!({
            "range": {
                "start": {"line": self.line, "character": self.col},
                "end": {"line": self.end_line, "character": self.end_col}
            },
            "severity": self.severity,
            "message": self.message
        });
        if let Some(s) = &self.source {
            v["source"] = json!(s);
        }
        if let Some(c) = &self.code {
            v["code"] = json!(c);
        }
        v
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// 单个文本替换指令：把 `range`（LSP 坐标区间）替换成 `new_text`。重命名符号、格式化、代码操作返回的都是一堆 `TextEditItem`。
pub struct TextEditItem {
    pub range: Range,
    pub new_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// 针对某一个文件（`uri`）的一批文本编辑；`version` 若存在可用于校验缓冲区版本是否匹配（防止基于过期文本计算出的修改覆盖新编辑）。
pub struct FileEdits {
    pub uri: String,
    pub version: Option<i64>,
    pub edits: Vec<TextEditItem>,
}

/// One entry of `WorkspaceEdit.documentChanges` in execution order: text edits or a file
/// resource operation (`create` / `rename` / `delete`). LSP requires applying entries in the
/// array order they were sent (e.g. a `RenameFile` followed by `TextDocumentEdit` on the new URI).
#[derive(Clone, Debug, PartialEq, Eq)]
/// 工作区变更原子项（执行顺序敏感）：`Text` 改文本，或 `Create`/`Rename`/`Delete` 文件资源操作。LSP 规定 `documentChanges` 数组必须按顺序执行（例如先 `Rename` 重命名文件，再对新 URI 发 `Text` 修改其内容）。
pub enum WorkspaceChange {
    Text(FileEdits),
    Create { uri: String, overwrite: bool, ignore_if_exists: bool },
    Rename { old_uri: String, new_uri: String, overwrite: bool, ignore_if_exists: bool },
    Delete { uri: String, recursive: bool, ignore_if_not_exists: bool },
}

/// A workspace edit. `ordered` preserves the full `documentChanges` sequence (including resource
/// operations); `files` also lists every `TextDocumentEdit` (or all `changes` entries when only
/// the plain map was sent) for callers that inspect files directly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// 跨文件编辑结果：`ordered` 保存完整顺序的 `documentChanges`（含文件移动/新建/删除），`files` 汇总纯文本编辑便于快速预览。
pub struct WorkspaceEdit {
    pub files: Vec<FileEdits>,
    pub ordered: Vec<WorkspaceChange>,
}

impl WorkspaceEdit {
    pub fn is_empty(&self) -> bool {
        if !self.ordered.is_empty() {
            return self.ordered.iter().all(|c| matches!(c, WorkspaceChange::Text(f) if f.edits.is_empty()));
        }
        self.files.iter().all(|f| f.edits.is_empty())
    }

    /// Changes in execution order (`documentChanges` order when present, else `changes` files).
    pub fn ordered_changes(&self) -> Vec<WorkspaceChange> {
        if !self.ordered.is_empty() {
            self.ordered.clone()
        } else {
            self.files.iter().cloned().map(WorkspaceChange::Text).collect()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompletionEntry {
    pub label: String,
    pub kind: Option<u8>,
    pub detail: Option<String>,
    pub documentation: Option<String>,
    pub insert_text: Option<String>,
    pub filter_text: Option<String>,
    pub sort_text: Option<String>,
    pub is_snippet: bool,
    pub text_edit: Option<TextEditItem>,
    pub additional_edits: Vec<TextEditItem>,
    /// Whether `completionItem/resolve` has already filled this item in. Items that already
    /// carry detail/documentation still need resolve when the server provides
    /// `additionalTextEdits` (automatic imports) only on resolve.
    pub resolved: bool,
    /// The original item, sent back verbatim to `completionItem/resolve`.
    pub raw: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompletionList {
    pub items: Vec<CompletionEntry>,
    pub is_incomplete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoverInfo {
    pub text: String,
    pub is_markdown: bool,
    pub range: Option<Range>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParameterInfo {
    pub label: String,
    pub documentation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureInfo {
    pub label: String,
    pub documentation: Option<String>,
    pub parameters: Vec<ParameterInfo>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignatureHelpInfo {
    pub signatures: Vec<SignatureInfo>,
    pub active_signature: Option<u32>,
    pub active_parameter: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolNode {
    pub name: String,
    pub detail: Option<String>,
    pub kind: u32,
    pub range: Range,
    pub selection_range: Range,
    pub children: Vec<SymbolNode>,
    pub deprecated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceSymbol {
    pub name: String,
    pub kind: u32,
    pub container: Option<String>,
    pub location: Location,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldingRangeItem {
    pub start_line: u32,
    pub end_line: u32,
    pub kind: Option<String>,
    pub collapsed_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionRangeNode {
    pub range: Range,
    pub parent: Option<Box<SelectionRangeNode>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandItem {
    pub title: String,
    pub command: String,
    pub arguments: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodeActionItem {
    pub title: String,
    pub kind: Option<String>,
    pub is_preferred: bool,
    pub disabled_reason: Option<String>,
    pub edit: Option<WorkspaceEdit>,
    pub command: Option<CommandItem>,
    pub raw: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepareRenameInfo {
    pub range: Range,
    pub placeholder: Option<String>,
}

/// Server capabilities Liditor checks before offering a feature.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerCaps {
    pub hover: bool,
    pub definition: bool,
    pub declaration: bool,
    pub type_definition: bool,
    pub implementation: bool,
    pub references: bool,
    pub document_highlight: bool,
    pub completion: bool,
    pub completion_resolve: bool,
    pub completion_triggers: Vec<String>,
    pub signature_help: bool,
    pub signature_triggers: Vec<String>,
    pub document_symbol: bool,
    pub workspace_symbol: bool,
    pub folding_range: bool,
    pub selection_range: bool,
    pub document_formatting: bool,
    pub document_range_formatting: bool,
    pub rename: bool,
    pub prepare_rename: bool,
    pub code_action: bool,
    pub code_action_resolve: bool,
    pub code_action_kinds: Vec<String>,
    pub inlay_hint: bool,
    pub semantic_tokens: bool,
    pub save_notifications: bool,
    pub server_name: Option<String>,
    /// `textDocumentSync` kind: 0 = none/unknown, 1 = Full, 2 = Incremental. `didChange` uses
    /// incremental ranges only when this is 2, and full text otherwise.
    pub text_sync: u32,
    /// Whether the server handles `workspace/executeCommand` requests.
    pub execute_command: bool,
}

/// 判断服务器某个能力开关是否开启：`true` 或任何非 null 对象/配置值均视为开启，只有缺失、`null` 或 `false` 视为关闭。
fn provider_on(cap: &Value, key: &str) -> bool {
    match cap.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => true,
    }
}

fn string_array(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

impl ServerCaps {
    /// Read the capabilities from an `initialize` result.
    /// 从 `initialize` 响应的 `capabilities` 字段解析服务器能力表 `ServerCaps`。
    /// LSP 能力字段格式多变：可能是布尔 `true`，也可能是对象 `{ ... }`（对象也代表支持！），还可能是嵌套表（`completionProvider.resolveProvider`、`documentFormattingProvider` 等）——`provider_on` 辅助函数统一处理布尔/对象两种形态。
    pub fn from_initialize_result(result: &Value) -> ServerCaps {
        let cap = result.get("capabilities").cloned().unwrap_or(Value::Null);
        let mut c = ServerCaps {
            hover: provider_on(&cap, "hoverProvider"),
            definition: provider_on(&cap, "definitionProvider"),
            declaration: provider_on(&cap, "declarationProvider"),
            type_definition: provider_on(&cap, "typeDefinitionProvider"),
            implementation: provider_on(&cap, "implementationProvider"),
            references: provider_on(&cap, "referencesProvider"),
            document_highlight: provider_on(&cap, "documentHighlightProvider"),
            document_symbol: provider_on(&cap, "documentSymbolProvider"),
            workspace_symbol: provider_on(&cap, "workspaceSymbolProvider"),
            folding_range: provider_on(&cap, "foldingRangeProvider"),
            selection_range: provider_on(&cap, "selectionRangeProvider"),
            document_formatting: provider_on(&cap, "documentFormattingProvider"),
            document_range_formatting: provider_on(&cap, "documentRangeFormattingProvider"),
            inlay_hint: provider_on(&cap, "inlayHintProvider"),
            semantic_tokens: provider_on(&cap, "semanticTokensProvider"),
            ..Default::default()
        };
        if let Some(server) = result.pointer("/serverInfo/name").and_then(Value::as_str) {
            c.server_name = Some(server.to_string());
        }
        match cap.get("completionProvider") {
            Some(Value::Bool(b)) => c.completion = *b,
            Some(v) if v.is_object() => {
                c.completion = true;
                c.completion_triggers = string_array(v.get("triggerCharacters"));
                c.completion_resolve = v.get("resolveProvider").and_then(Value::as_bool).unwrap_or(false);
            }
            _ => {}
        }
        if let Some(v) = cap.get("signatureHelpProvider").filter(|v| v.is_object()) {
            c.signature_help = true;
            c.signature_triggers = string_array(v.get("triggerCharacters"));
        }
        match cap.get("renameProvider") {
            Some(Value::Bool(b)) => c.rename = *b,
            Some(v) if v.is_object() => {
                c.rename = true;
                c.prepare_rename = v.get("prepareProvider").and_then(Value::as_bool).unwrap_or(false);
            }
            _ => {}
        }
        match cap.get("codeActionProvider") {
            Some(Value::Bool(b)) => c.code_action = *b,
            Some(v) if v.is_object() => {
                c.code_action = true;
                c.code_action_resolve = v.get("resolveProvider").and_then(Value::as_bool).unwrap_or(false);
                c.code_action_kinds = string_array(v.get("codeActionKinds"));
            }
            _ => {}
        }
        c.save_notifications = match cap.get("textDocumentSync") {
            Some(Value::Number(n)) => n.as_u64().unwrap_or(0) >= 3,
            Some(v) if v.is_object() => v.get("save").is_some_and(|s| !s.is_null() && s != &Value::Bool(false)),
            _ => false,
        };
        c.text_sync = match cap.get("textDocumentSync") {
            Some(Value::Number(n)) => n.as_u64().unwrap_or(0) as u32,
            Some(v) if v.is_object() => v.get("change").and_then(Value::as_u64).unwrap_or(1) as u32,
            _ => 0,
        };
        c.execute_command = provider_on(&cap, "executeCommandProvider");
        c
    }
}

fn get_pos(v: &Value) -> Option<Position> {
    Some(Position {
        line: v.get("line")?.as_u64()? as u32,
        character: v.get("character")?.as_u64()? as u32,
    })
}

fn get_range(v: &Value) -> Option<Range> {
    Some(Range {
        start: get_pos(v.get("start")?)?,
        end: get_pos(v.get("end")?)?,
    })
}

fn code_to_string(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn documentation_text(v: Option<&Value>) -> Option<String> {
    let v = v?;
    match v {
        Value::String(s) => Some(s.clone()).filter(|s| !s.is_empty()),
        Value::Object(o) => o.get("value").and_then(Value::as_str).map(str::to_string).filter(|s| !s.is_empty()),
        _ => None,
    }
}

/// Parse a `textDocument/publishDiagnostics` notification's params.
/// 解析 `textDocument/publishDiagnostics` 通知参数为 `(uri, Vec<Diag>)`，严重度限制在 1..=4 区间防异常值。
pub fn parse_diagnostics(params: &Value) -> Option<(String, Vec<Diag>)> {
    let uri = params.get("uri")?.as_str()?.to_string();
    let list = params.get("diagnostics").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out = Vec::with_capacity(list.len());
    for d in list {
        let Some(range) = d.get("range").and_then(get_range) else { continue };
        let Some(message) = d.get("message").and_then(Value::as_str) else { continue };
        out.push(Diag {
            line: range.start.line,
            col: range.start.character,
            end_line: range.end.line,
            end_col: range.end.character,
            severity: d.get("severity").and_then(Value::as_u64).unwrap_or(1).clamp(1, 4) as u8,
            message: message.to_string(),
            source: d.get("source").and_then(Value::as_str).map(str::to_string),
            code: code_to_string(d.get("code")),
        });
    }
    Some((uri, out))
}

/// Parse a definition/declaration/type-definition/implementation/references response. Accepts a
/// single `Location`, an array of `Location`, or an array of `LocationLink`.
/// 解析跳转目标（定义/引用返回）：兼容 LSP 规定的三种输入形态——单个对象 `{}` 或数组 `[...]`；每个元素又兼容两种结构：标准 `Location`（`uri` + `range`）和 LSP 3.14 引入的 `LocationLink`（`targetUri` + `targetSelectionRange`，取不到再用 `targetRange`）。
pub fn parse_locations(v: &Value) -> Vec<Location> {
    let mut out = Vec::new();
    let push_one = |item: &Value, out: &mut Vec<Location>| {
        if let Some(uri) = item.get("uri").and_then(Value::as_str) {
            if let Some(range) = item.get("range").and_then(get_range) {
                out.push(Location { uri: uri.to_string(), range });
            }
        } else if let Some(uri) = item.get("targetUri").and_then(Value::as_str) {
            let range = item.get("targetSelectionRange").and_then(get_range).or_else(|| item.get("targetRange").and_then(get_range));
            if let Some(range) = range {
                out.push(Location { uri: uri.to_string(), range });
            }
        }
    };
    match v {
        Value::Array(items) => {
            for item in items {
                push_one(item, &mut out);
            }
        }
        Value::Object(_) => push_one(v, &mut out),
        _ => {}
    }
    out
}

/// Parse a hover response. MarkedString/MarkupContent arrays are flattened into one text.
/// 解析悬停提示内容：兼容纯字符串、Markdown 标记对象 `{kind, value}`、带语言标注的代码片段对象 `{language, value}`（自动包成 Markdown 围栏代码块高亮）以及多段混合数组。空内容返回 `None` 不弹空框。
pub fn parse_hover(v: &Value) -> Option<HoverInfo> {
    let contents = v.get("contents")?;
    let (text, is_markdown) = match contents {
        Value::String(s) => (s.clone(), false),
        Value::Object(o) => {
            if let Some(value) = o.get("value").and_then(Value::as_str) {
                (value.to_string(), o.get("kind").and_then(Value::as_str) == Some("markdown"))
            } else {
                // MarkedString { language, value }
                let lang = o.get("language").and_then(Value::as_str).unwrap_or("");
                let value = o.get("value").and_then(Value::as_str).unwrap_or("");
                (format!("```{lang}\n{value}\n```"), true)
            }
        }
        Value::Array(items) => {
            let mut parts = Vec::new();
            for item in items {
                match item {
                    Value::String(s) => parts.push(s.clone()),
                    Value::Object(o) => {
                        let value = o.get("value").and_then(Value::as_str).unwrap_or("");
                        if let Some(lang) = o.get("language").and_then(Value::as_str) {
                            parts.push(format!("```{lang}\n{value}\n```"));
                        } else {
                            parts.push(value.to_string());
                        }
                    }
                    _ => {}
                }
            }
            (parts.join("\n\n"), true)
        }
        _ => return None,
    };
    if text.trim().is_empty() {
        return None;
    }
    Some(HoverInfo { text, is_markdown, range: v.get("range").and_then(get_range) })
}

/// Parse a completion response (either `CompletionItem[]` or a `CompletionList`).
/// 解析补全列表响应：LSP 允许直接返回 `CompletionItem[]` 或返回 `CompletionList { isIncomplete, items }` 对象（`isIncomplete` 为 true 表示结果不完整，用户继续打字时要重新请求补全）。
/// `textEdit` 解析兼容两种格式：普通 `{range, newText}` 和 LSP 3.16 的 `InsertReplaceEdit`（`insert` 与 `replace` 两个区间，取 `insert.start` 到 `replace.end` 合成统一区间方便编辑器直接替换）。
pub fn parse_completion(v: &Value) -> CompletionList {
    let (items, is_incomplete) = if let Some(items) = v.as_array() {
        (items.clone(), false)
    } else {
        let list = v.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let incomplete = v.get("isIncomplete").and_then(Value::as_bool).unwrap_or(false);
        (list, incomplete)
    };
    let mut entries = Vec::with_capacity(items.len());
    for item in items {
        let Some(label) = item.get("label").and_then(Value::as_str) else { continue };
        let text_edit = item.get("textEdit").and_then(|te| {
            let new_text = te.get("newText")?.as_str()?.to_string();
            let range = te.get("range").and_then(get_range).or_else(|| {
                // 处理 `InsertReplaceEdit`：插入模式用 `insert` 起点，替换模式用 `replace` 终点，合成一个保守的替换区间。
                let insert = te.get("insert").and_then(get_range)?;
                let replace = te.get("replace").and_then(get_range).unwrap_or(insert);
                Some(Range { start: insert.start, end: replace.end })
            })?;
            Some(TextEditItem { range, new_text })
        });
        entries.push(CompletionEntry {
            label: label.to_string(),
            kind: item.get("kind").and_then(Value::as_u64).map(|k| k as u8),
            detail: item.get("detail").and_then(Value::as_str).map(str::to_string),
            documentation: documentation_text(item.get("documentation")),
            insert_text: item.get("insertText").and_then(Value::as_str).map(str::to_string),
            filter_text: item.get("filterText").and_then(Value::as_str).map(str::to_string),
            sort_text: item.get("sortText").and_then(Value::as_str).map(str::to_string),
            is_snippet: item.get("insertTextFormat").and_then(Value::as_u64) == Some(2),
            text_edit,
            additional_edits: item.get("additionalTextEdits").map(parse_text_edits).unwrap_or_default(),
            resolved: false,
            raw: item,
        });
    }
    CompletionList { items: entries, is_incomplete }
}

/// `(detail, documentation, additionalTextEdits)` returned by `completionItem/resolve`.
pub fn parse_completion_resolve(v: &Value) -> (Option<String>, Option<String>, Vec<TextEditItem>) {
    (
        v.get("detail").and_then(Value::as_str).map(str::to_string),
        documentation_text(v.get("documentation")),
        v.get("additionalTextEdits").map(parse_text_edits).unwrap_or_default(),
    )
}

fn utf16_slice(s: &str, start: u32, end: u32) -> String {
    let mut out = String::new();
    let mut units = 0u32;
    for ch in s.chars() {
        let next = units + ch.len_utf16() as u32;
        if next > start && units < end {
            out.push(ch);
        }
        units = next;
        if units >= end {
            break;
        }
    }
    out
}

/// Parse a signature help response.
pub fn parse_signature_help(v: &Value) -> Option<SignatureHelpInfo> {
    let mut info = SignatureHelpInfo {
        active_signature: v.get("activeSignature").and_then(Value::as_u64).map(|x| x as u32),
        active_parameter: v.get("activeParameter").and_then(Value::as_u64).map(|x| x as u32),
        ..Default::default()
    };
    for sig in v.get("signatures").and_then(Value::as_array)? {
        let label = sig.get("label").and_then(Value::as_str).unwrap_or("").to_string();
        let mut params = Vec::new();
        for p in sig.get("parameters").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            let plabel = match p.get("label") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(a)) if a.len() == 2 => {
                    let s = a[0].as_u64().unwrap_or(0) as u32;
                    let e = a[1].as_u64().unwrap_or(0) as u32;
                    utf16_slice(&label, s, e)
                }
                _ => String::new(),
            };
            params.push(ParameterInfo { label: plabel, documentation: documentation_text(p.get("documentation")) });
        }
        info.signatures.push(SignatureInfo { label, documentation: documentation_text(sig.get("documentation")), parameters: params });
    }
    if info.signatures.is_empty() { None } else { Some(info) }
}

fn parse_symbol(value: &Value) -> Option<SymbolNode> {
    if let Some(selection) = value.get("selectionRange").and_then(get_range) {
        let range = value.get("range").and_then(get_range).unwrap_or(selection);
        let children = value.get("children").and_then(Value::as_array).map(|a| a.iter().filter_map(parse_symbol).collect()).unwrap_or_default();
        return Some(SymbolNode {
            name: value.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            detail: value.get("detail").and_then(Value::as_str).map(str::to_string),
            kind: value.get("kind").and_then(Value::as_u64).unwrap_or(13) as u32,
            range,
            selection_range: selection,
            children,
            deprecated: value.get("deprecated").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    // Flat SymbolInformation.
    let loc = value.get("location")?;
    let range = loc.get("range").and_then(get_range)?;
    Some(SymbolNode {
        name: value.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        detail: value.get("containerName").and_then(Value::as_str).map(str::to_string),
        kind: value.get("kind").and_then(Value::as_u64).unwrap_or(13) as u32,
        range,
        selection_range: range,
        children: Vec::new(),
        deprecated: value.get("deprecated").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// Parse `textDocument/documentSymbol` results (hierarchical or flat).
pub fn parse_document_symbols(v: &Value) -> Vec<SymbolNode> {
    v.as_array().map(|a| a.iter().filter_map(parse_symbol).collect()).unwrap_or_default()
}

/// Parse `workspace/symbol` results.
pub fn parse_workspace_symbols(v: &Value) -> Vec<WorkspaceSymbol> {
    let Some(items) = v.as_array() else { return Vec::new() };
    let mut out = Vec::new();
    for item in items {
        let Some(name) = item.get("name").and_then(Value::as_str) else { continue };
        let kind = item.get("kind").and_then(Value::as_u64).unwrap_or(13) as u32;
        let container = item.get("containerName").and_then(Value::as_str).map(str::to_string);
        let Some(loc) = item.get("location") else { continue };
        let Some(uri) = loc.get("uri").and_then(Value::as_str) else { continue };
        let range = loc.get("range").and_then(get_range).unwrap_or(Range {
            start: Position { line: 0, character: 0 },
            end: Position { line: 0, character: 0 },
        });
        out.push(WorkspaceSymbol { name: name.to_string(), kind, container, location: Location { uri: uri.to_string(), range } });
    }
    out
}

/// Parse `textDocument/foldingRange` results.
pub fn parse_folding_ranges(v: &Value) -> Vec<FoldingRangeItem> {
    let Some(items) = v.as_array() else { return Vec::new() };
    let mut out = Vec::new();
    for item in items {
        let Some(start) = item.get("startLine").and_then(Value::as_u64) else { continue };
        let Some(end) = item.get("endLine").and_then(Value::as_u64) else { continue };
        out.push(FoldingRangeItem {
            start_line: start as u32,
            end_line: end as u32,
            kind: item.get("kind").and_then(Value::as_str).map(str::to_string),
            collapsed_text: item.get("collapsedText").and_then(Value::as_str).map(str::to_string),
        });
    }
    out
}

fn parse_selection_node(v: &Value) -> Option<SelectionRangeNode> {
    let range = v.get("range").and_then(get_range)?;
    let parent = v.get("parent").and_then(parse_selection_node).map(Box::new);
    Some(SelectionRangeNode { range, parent })
}

/// Parse `textDocument/selectionRange` results.
pub fn parse_selection_ranges(v: &Value) -> Option<SelectionRangeNode> {
    v.as_array()?.first().and_then(parse_selection_node)
}

/// Parse an array of `TextEdit`.
pub fn parse_text_edits(v: &Value) -> Vec<TextEditItem> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    let range = e.get("range").and_then(get_range)?;
                    let new_text = e.get("newText").and_then(Value::as_str)?.to_string();
                    Some(TextEditItem { range, new_text })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parse a `WorkspaceEdit`, preferring `documentChanges` (preserving text and resource operation
/// order) and falling back to the plain `changes` map only when `documentChanges` is absent.
/// 解析跨文件编辑 `WorkspaceEdit`：LSP 定义了两种字段格式——新版数组 `documentChanges`（元素可为文本编辑 `{textDocument, edits}` 或带 `kind` 的资源操作 `create`/`rename`/`delete`）与旧版映射表 `changes`（`{uri: [edits]}`）。
/// 代码同时提取两份视图：`ordered` 严格按 `documentChanges` 出现顺序存放所有变更（有资源操作时执行顺序至关重要！）；若 `documentChanges` 不存在则回退解析 `changes` 填进 `files`。
pub fn parse_workspace_edit(v: &Value) -> WorkspaceEdit {
    let mut files: Vec<FileEdits> = Vec::new();
    let mut ordered: Vec<WorkspaceChange> = Vec::new();
    let mut has_doc_changes = false;
    if let Some(changes) = v.get("documentChanges").and_then(Value::as_array) {
        has_doc_changes = true;
        for change in changes {
            match change.get("kind").and_then(Value::as_str) {
                Some("create") => {
                    let Some(uri) = change.get("uri").and_then(Value::as_str) else { continue };
                    ordered.push(WorkspaceChange::Create {
                        uri: uri.to_string(),
                        overwrite: change.pointer("/options/overwrite").and_then(Value::as_bool).unwrap_or(false),
                        ignore_if_exists: change.pointer("/options/ignoreIfExists").and_then(Value::as_bool).unwrap_or(true),
                    });
                }
                Some("rename") => {
                    let (Some(old_uri), Some(new_uri)) = (
                        change.get("oldUri").and_then(Value::as_str),
                        change.get("newUri").and_then(Value::as_str),
                    ) else { continue };
                    ordered.push(WorkspaceChange::Rename {
                        old_uri: old_uri.to_string(),
                        new_uri: new_uri.to_string(),
                        overwrite: change.pointer("/options/overwrite").and_then(Value::as_bool).unwrap_or(false),
                        ignore_if_exists: change.pointer("/options/ignoreIfExists").and_then(Value::as_bool).unwrap_or(false),
                    });
                }
                Some("delete") => {
                    let Some(uri) = change.get("uri").and_then(Value::as_str) else { continue };
                    ordered.push(WorkspaceChange::Delete {
                        uri: uri.to_string(),
                        recursive: change.pointer("/options/recursive").and_then(Value::as_bool).unwrap_or(false),
                        ignore_if_not_exists: change.pointer("/options/ignoreIfNotExists").and_then(Value::as_bool).unwrap_or(true),
                    });
                }
                _ => {
                    // `kind` 不是 create/rename/delete（或没有 `kind` 字段）时，按标准 `TextDocumentEdit` 解析其中的 `textDocument.uri`、`version` 与 `edits` 文本替换列表。
                    let Some(uri) = change.pointer("/textDocument/uri").and_then(Value::as_str) else { continue };
                    let version = change.pointer("/textDocument/version").and_then(Value::as_i64);
                    let edits = change.get("edits").map(parse_text_edits).unwrap_or_default();
                    let f = FileEdits { uri: uri.to_string(), version, edits };
                    ordered.push(WorkspaceChange::Text(f.clone()));
                    files.push(f);
                }
            }
        }
    }
    if !has_doc_changes {
        if let Some(map) = v.get("changes").and_then(Value::as_object) {
            for (uri, edits) in map {
                let parsed = parse_text_edits(edits);
                if !parsed.is_empty() {
                    files.push(FileEdits { uri: uri.clone(), version: None, edits: parsed });
                }
            }
        }
    }
    WorkspaceEdit { files, ordered }
}

fn parse_command(v: &Value) -> Option<CommandItem> {
    let command = v.get("command").and_then(Value::as_str)?.to_string();
    Some(CommandItem {
        title: v.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
        command,
        arguments: v.get("arguments").cloned(),
    })
}

/// Parse `textDocument/codeAction` results (Command or CodeAction objects).
/// 解析灯泡代码操作列表：兼容「纯命令项」（有字符串 `command` 字段但无 `edit`，点击后走 `workspace/executeCommand`）与「代码操作项」（带 `edit`/`command` 对象、`kind` 分类如 `quickfix`、`isPreferred` 首选标记、`disabled` 禁用原因）。
pub fn parse_code_actions(v: &Value) -> Vec<CodeActionItem> {
    let Some(items) = v.as_array() else { return Vec::new() };
    let mut out = Vec::new();
    for item in items {
        let title = item.get("title").and_then(Value::as_str).unwrap_or("").to_string();
        if item.get("command").and_then(Value::as_str).is_some() && item.get("edit").is_none() {
            // A bare Command.
            if let Some(cmd) = parse_command(item) {
                out.push(CodeActionItem {
                    title: if title.is_empty() { cmd.title.clone() } else { title },
                    kind: item.get("kind").and_then(Value::as_str).map(str::to_string),
                    is_preferred: false,
                    disabled_reason: None,
                    edit: None,
                    command: Some(cmd),
                    raw: item.clone(),
                });
            }
            continue;
        }
        let edit = item.get("edit").map(parse_workspace_edit);
        let command = item.get("command").and_then(parse_command);
        out.push(CodeActionItem {
            title,
            kind: item.get("kind").and_then(Value::as_str).map(str::to_string),
            is_preferred: item.get("isPreferred").and_then(Value::as_bool).unwrap_or(false),
            disabled_reason: item.get("disabled").and_then(|d| d.get("reason")).and_then(Value::as_str).map(str::to_string),
            edit,
            command,
            raw: item.clone(),
        });
    }
    out
}

/// Parse a `textDocument/prepareRename` result: a range, `{range, placeholder}` or `{defaultBehavior}`.
pub fn parse_prepare_rename(v: &Value) -> Option<PrepareRenameInfo> {
    if v.is_null() {
        return None;
    }
    if let Some(range) = get_range(v) {
        return Some(PrepareRenameInfo { range, placeholder: None });
    }
    if let Some(range) = v.get("range").and_then(get_range) {
        return Some(PrepareRenameInfo {
            range,
            placeholder: v.get("placeholder").and_then(Value::as_str).map(str::to_string),
        });
    }
    // { defaultBehavior: true } — rename the word under the cursor.
    v.get("defaultBehavior").and_then(Value::as_bool).and_then(|on| if on { Some(PrepareRenameInfo { range: Range { start: Position { line: 0, character: 0 }, end: Position { line: 0, character: 0 } }, placeholder: None }) } else { None })
}

/// Convert a `file://` URI to a path, percent-decoding the way `Url` does.
/// 把 `file://` URI 转换成本地文件系统路径：优先用标准 `url` crate 解析并做 percent 解码（如 `%20` 还原成空格），失败时兜底手动剥 `file://` 前缀并解码。
pub fn uri_to_path(uri: &str) -> PathBuf {
    if let Ok(u) = Url::parse(uri) {
        if let Ok(p) = u.to_file_path() {
            return p;
        }
    }
    let raw = uri.strip_prefix("file://").unwrap_or(uri);
    PathBuf::from(percent_decode(raw))
}

#[cfg(windows)]
fn strip_verbatim(path: &Path) -> &Path {
    if let Some(s) = path.to_str() {
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return Path::new(rest);
        }
    }
    path
}

#[cfg(not(windows))]
fn strip_verbatim(path: &Path) -> &Path {
    path
}

/// Canonical key for a file URI so diagnostics/symbol maps match regardless of encoding or
/// Windows drive-letter case: decodes `%XX`, unifies slashes, drops a `\\?\` verbatim prefix
/// and leading `/` before a drive, lowercases the drive letter, trims trailing slashes and
/// re-encodes spaces/percent/hash/query characters.
/// 把五花八门的文件 URI 归一化成**唯一标准键**，供所有 HashMap（诊断缓存、LSP 同步账本、文档查找）当 key 使用——Windows 上同一个文件可能因为斜杠方向、盘符大小写、末尾斜杠、`\?\` 扩展长度前缀不同而被当成两个文件，这个函数把它们全部统一！
/// 归一化步骤：percent 解码 → 反斜杠 `\` 全部换正斜杠 `/` → 剥掉 `?/`（来自 `\?\` 扩展路径）→ 去掉 `/C:/...` 多余的根斜杠 → 盘符字母转小写 → 去掉末尾多余斜杠（根目录保留）→ 重新 percent 编码特殊字符（`%`、` `、`#`、`?`）→ 补齐 `file://` 或 `file:///` 前缀。
pub fn normalize_uri_key(uri: &str) -> String {
    let s = uri.trim();
    let raw = if let Some(rest) = s.strip_prefix("file://") {
        percent_decode(rest)
    } else if s.starts_with("file:") {
        percent_decode(s.trim_start_matches("file:"))
    } else {
        percent_decode(s)
    };
    let mut p = raw.replace('\\', "/");
    {
        let trimmed = p.trim_start_matches('/');
        if let Some(rest) = trimmed.strip_prefix("?/") {
            p = rest.to_string();
        }
    }
    if p.starts_with('/')
        && p.len() >= 3
        && p.as_bytes()[1].is_ascii_alphabetic()
        && p.as_bytes()[2] == b':'
    {
        p.remove(0);
    }
    if p.len() >= 2 && p.as_bytes()[0].is_ascii_alphabetic() && p.as_bytes()[1] == b':' {
        let d = (p.as_bytes()[0] as char).to_ascii_lowercase();
        p.replace_range(0..1, &d.to_string());
    }
    while p.len() > 3 && p.ends_with('/') {
        p.pop();
    }
    let enc = encode_uri_path(&p);
    if enc.starts_with('/') {
        format!("file://{enc}")
    } else {
        format!("file:///{enc}")
    }
}

fn encode_uri_path(p: &str) -> String {
    let mut enc = String::with_capacity(p.len() + 8);
    for ch in p.chars() {
        match ch {
            '%' => enc.push_str("%25"),
            ' ' => enc.push_str("%20"),
            '#' => enc.push_str("%23"),
            '?' => enc.push_str("%3F"),
            other => enc.push(other),
        }
    }
    enc
}

/// Convert a path to a `file://` URI (normalized key form, without Windows `\\?\` prefixes).
/// 把本地路径转成规范 URI：先 `canonicalize()` 解析符号链接和 `.`/`..`（Windows 上顺带解析 8.3 短路径如 `RUNNER~1` 为长路径！），再剥掉 Windows `\\?\` 扩展路径前缀，最后交给 `Url::from_file_path` 与 `normalize_uri_key` 统一格式化。
/// 注意：正因为内部调用 `canonicalize` 要求文件**真实存在**，所以 Wave 1 在处理「删除/移动文件前」的 URI key 时必须提前算好或换用不依赖存在的规范化逻辑。
pub fn path_to_uri(path: &Path) -> String {
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let abs = strip_verbatim(&abs);
    if let Ok(u) = Url::from_file_path(abs) {
        return normalize_uri_key(&u.to_string());
    }
    let slashed = abs.to_string_lossy().replace('\\', "/");
    format!("file:///{}", encode_uri_path(slashed.trim_start_matches('/')))
}

/// 手写 URL percent 解码：把 `%20` 这类百分号加两位十六进制数还原为字节，最后 `from_utf8_lossy` 转回字符串（中文 URI 常被编码成 `%E4%B8%AD` 多字节序列，逐字节解码后再整体按 UTF-8 拼接即可）。
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Apply LSP text edits to `text`, returning `None` when two edits overlap or a range is invalid.
/// 把一组 LSP 文本替换应用到纯字符串 `text` 上并返回新字符串（格式化、纯文本批量修改使用）。
/// 两步关键算法：① 先用 `pos_byte` 把所有 LSP `(line, utf16_col)` 一次性换算成**原文**的字节区间 `(a, b)` 并按起点升序排序，检查相邻区间是否有重叠（`pair[0].1 > pair[1].0` 有重叠则返回 `None` 拒绝应用——因为重叠替换在 LSP 里语义未定义，硬改必坏代码！）。② 应用时**逆序（从后往前）**调用 `replace_range`：先改文件后面的位置，后面文本长度怎么变都不会影响前面尚未修改位置的 `[a, b)` 字节下标！
/// 一句话答辩总结：「先统一换算成字节坐标 + 校验不重叠，再从后往前替换，偏移量永不失效」。
/// 换行符不变量保护：编辑器内存缓冲统一只存 `\n`（LF），但 Windows 上的语言服务器（rust-analyzer/clangd）或格式化器返回的 `newText` 常带 `\r\n`。若原样塞进内存缓冲，之后按 `Eol::Crlf` 保存时 `with_eol` 会把 `\n` 替换成 `\r\n`，导致原 `\r\n` 膨胀成 `\r\r\n`（双回车换行损坏文件）！这里统一把 `newText` 里的 `\r\n` 和孤立 `\r` 归一成 `\n`；落盘文件的 CRLF 由后续 `encoding::encode` 统一还原，职责单一不打架。
pub fn apply_text_edits(text: &str, edits: &[TextEditItem]) -> Option<String> {
    if edits.is_empty() {
        return Some(text.to_string());
    }
    let starts = line_starts(text);
    let mut spans: Vec<(usize, usize, std::borrow::Cow<'_, str>)> = Vec::with_capacity(edits.len());
    for e in edits {
        if e.range.start > e.range.end {
            return None;
        }
        let a = pos_byte(text, &starts, e.range.start.line, e.range.start.character);
        let b = pos_byte(text, &starts, e.range.end.line, e.range.end.character);
        if b < a {
            return None;
        }
        // 不含 `\r` 时用 Cow::Borrowed 零拷贝借用原文；含 CR 时才分配新 String 归一化，热路径零额外开销。
        let norm = if e.new_text.contains('\r') {
            std::borrow::Cow::Owned(e.new_text.replace("\r\n", "\n").replace('\r', "\n"))
        } else {
            std::borrow::Cow::Borrowed(e.new_text.as_str())
        };
        spans.push((a, b, norm));
    }
    spans.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.cmp(&y.1)));
    for pair in spans.windows(2) {
        if pair[0].1 > pair[1].0 {
            return None;
        }
    }
    let mut out = text.to_string();
    // 核心逆序替换循环：倒着遍历已排好序的区间执行替换，保证每个待替换区间的下标 `a..b` 始终对应未改动的原文位置。
    for (a, b, new_text) in spans.into_iter().rev() {
        out.replace_range(a..b, new_text.as_ref());
    }
    Some(out)
}

/// `textDocument/position` params shared by most requests.
pub fn text_position_params(uri: &str, line: u32, character: u32) -> Value {
    json!({
        "textDocument": {"uri": uri},
        "position": {"line": line, "character": character}
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_action_command_string_vs_nested_object_and_lazy_data() {
        let v = json!([
            {"title": "BareCmd", "command": "editor.bare"},
            {"title": "CmdObjOnly", "command": {"title": "Inner", "command": "editor.obj", "arguments": [1]}, "kind": "refactor"},
            {"title": "LazyOnlyData", "data": {"k": 7}},
            {"title": "Both", "edit": {"changes": {}}, "command": {"title": "T", "command": "editor.both"}, "data": 1}
        ]);
        let out = parse_code_actions(&v);
        assert_eq!(out.len(), 4, "command-object CodeActions without edit must never be dropped");
        assert_eq!(out[0].command.as_ref().map(|c| c.command.as_str()), Some("editor.bare"));
        assert_eq!(out[1].title, "CmdObjOnly");
        assert_eq!(out[1].command.as_ref().map(|c| c.command.as_str()), Some("editor.obj"));
        assert_eq!(out[1].kind.as_deref(), Some("refactor"));
        assert!(out[2].command.is_none() && out[2].edit.is_none());
        assert_eq!(out[2].raw.get("data"), Some(&json!({"k": 7})));
        assert!(out[3].edit.is_some());
        assert_eq!(out[3].command.as_ref().map(|c| c.command.as_str()), Some("editor.both"));
    }

    #[test]
    fn locations_from_all_shapes() {
        let single = json!({"uri": "file:///a.rs", "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}}});
        assert_eq!(parse_locations(&single).len(), 1);
        let arr = json!([single, {"targetUri": "file:///b.rs", "targetRange": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "targetSelectionRange": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}}]).clone();
        let locs = parse_locations(&arr);
        assert_eq!(locs.len(), 2);
        assert_eq!(locs[1].uri, "file:///b.rs");
        assert!(parse_locations(&Value::Null).is_empty());
    }

    #[test]
    fn hover_and_completion_shapes() {
        let plain = parse_hover(&json!({"contents": "hello"})).unwrap();
        assert_eq!(plain.text, "hello");
        assert!(!plain.is_markdown);
        let md = parse_hover(&json!({"contents": {"kind": "markdown", "value": "**bold**"}})).unwrap();
        assert!(md.is_markdown);
        let arr = parse_hover(&json!({"contents": [{"language": "rust", "value": "fn f()"}, "docs"]})).unwrap();
        assert!(arr.text.contains("```rust\nfn f()\n```"));
        assert!(parse_hover(&json!({"contents": []})).is_none());

        let list = parse_completion(&json!({"isIncomplete": true, "items": [
            {"label": "print", "kind": 3, "detail": "fn", "insertText": "print", "sortText": "b"},
            {"label": "snippet_fn", "insertTextFormat": 2, "textEdit": {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 2}}, "newText": "fn $0"}}
        ]}));
        assert!(list.is_incomplete);
        assert_eq!(list.items.len(), 2);
        assert_eq!(list.items[0].kind, Some(3));
        assert!(list.items[1].is_snippet);
        assert_eq!(list.items[1].text_edit.as_ref().unwrap().new_text, "fn $0");
    }

    #[test]
    fn signature_help_with_label_offsets() {
        let v = json!({
            "signatures": [{"label": "fn add(a: i32, b: i32)", "parameters": [{"label": [7, 13]}, {"label": "b: i32"}], "documentation": "Adds"}],
            "activeSignature": 0, "activeParameter": 1
        });
        let help = parse_signature_help(&v).unwrap();
        assert_eq!(help.active_parameter, Some(1));
        assert_eq!(help.signatures[0].parameters[0].label, "a: i32");
        assert_eq!(help.signatures[0].parameters[1].label, "b: i32");
        assert_eq!(help.signatures[0].documentation.as_deref(), Some("Adds"));
        assert!(parse_signature_help(&json!({"signatures": []})).is_none());
    }

    #[test]
    fn document_symbols_tree_and_flat() {
        let tree = parse_document_symbols(&json!([{
            "name": "main", "kind": 12,
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 5, "character": 0}},
            "selectionRange": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 7}},
            "children": [{"name": "x", "kind": 13, "range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 5}}, "selectionRange": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 5}}}]
        }]));
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].children.len(), 1);
        assert_eq!(tree[0].children[0].name, "x");
        let flat = parse_document_symbols(&json!([{"name": "greet", "kind": 12, "location": {"uri": "file:///a.py", "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 5}}}}]));
        assert_eq!(flat[0].name, "greet");
        assert_eq!(flat[0].range.start.line, 0);
    }

    #[test]
    fn workspace_symbols_and_folds() {
        let ws = parse_workspace_symbols(&json!([{"name": "foo", "kind": 12, "containerName": "mod", "location": {"uri": "file:///a.rs", "range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 3}}}}]));
        assert_eq!(ws[0].location.uri, "file:///a.rs");
        assert_eq!(ws[0].container.as_deref(), Some("mod"));
        let folds = parse_folding_ranges(&json!([{"startLine": 1, "endLine": 9, "kind": "region"}, {"startLine": 2, "endLine": 3}]));
        assert_eq!(folds.len(), 2);
        assert_eq!(folds[0].kind.as_deref(), Some("region"));
    }

    #[test]
    fn selection_ranges_walk_up() {
        let sr = parse_selection_ranges(&json!([{"range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}}, "parent": {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 2, "character": 0}}}}])).unwrap();
        assert_eq!(sr.range.start.line, 1);
        assert_eq!(sr.parent.unwrap().range.end.line, 2);
    }

    #[test]
    fn workspace_edit_parses_both_forms() {
        let r = json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 3}});
        let changes = json!({"changes": {"file:///a.rs": [{"range": r, "newText": "new"}]}});
        let we = parse_workspace_edit(&changes);
        assert_eq!(we.files.len(), 1);
        assert_eq!(we.files[0].uri, "file:///a.rs");
        let doc_changes = json!({"documentChanges": [{"textDocument": {"uri": "file:///b.rs", "version": 4}, "edits": [{"range": r, "newText": ""}]}]});
        let we = parse_workspace_edit(&doc_changes);
        assert_eq!(we.files[0].version, Some(4));
        assert_eq!(we.files[0].edits[0].new_text, "");
    }

    #[test]
    fn code_actions_parse_objects_and_commands() {
        let v = json!([
            {"title": "Fix it", "kind": "quickfix", "isPreferred": true, "diagnostics": [], "edit": {"changes": {"file:///a.rs": []}}},
            {"title": "Run", "command": "do.thing", "arguments": [1]}
        ]);
        let actions = parse_code_actions(&v);
        assert_eq!(actions.len(), 2);
        assert!(actions[0].is_preferred);
        assert!(actions[0].edit.is_some());
        assert_eq!(actions[1].command.as_ref().unwrap().command, "do.thing");
    }

    #[test]
    fn applying_edits_is_order_independent_and_rejects_overlap() {
        let r = |sl, sc, el, ec| Range { start: Position { line: sl, character: sc }, end: Position { line: el, character: ec } };
        let edits = vec![
            TextEditItem { range: r(0, 0, 0, 3), new_text: "hi".into() },
            TextEditItem { range: r(1, 2, 1, 5), new_text: "there".into() },
        ];
        assert_eq!(apply_text_edits("foo\nxxbar", &edits).as_deref(), Some("hi\nxxthere"));
        let overlap = vec![
            TextEditItem { range: r(0, 0, 0, 4), new_text: "a".into() },
            TextEditItem { range: r(0, 2, 0, 6), new_text: "b".into() },
        ];
        assert!(apply_text_edits("abcdef", &overlap).is_none());
        // Insertions at the same point are allowed in sequence.
        let inserts = vec![
            TextEditItem { range: r(0, 1, 0, 1), new_text: "X".into() },
            TextEditItem { range: r(0, 1, 0, 1), new_text: "Y".into() },
        ];
        let out = apply_text_edits("ab", &inserts).unwrap();
        assert!(out == "aXYb" || out == "aYXb");
    }

    #[test]
    fn apply_text_edits_normalizes_crlf_to_lf_buffer_invariant() {
        let r = |sl, sc, el, ec| Range { start: Position { line: sl, character: sc }, end: Position { line: el, character: ec } };
        // 模拟 Windows 语言服务器格式化返回带 \r\n 和孤立 \r 的 newText。
        let edits = vec![TextEditItem { range: r(0, 2, 0, 2), new_text: "\r\nlet s = \"中\";\rx = 1".into() }];
        let out = apply_text_edits("ab\n", &edits).unwrap();
        assert_eq!(out, "ab\nlet s = \"中\";\nx = 1\n", "CRLF and lone CR must become LF in memory");
        assert!(!out.contains('\r'), "memory buffer must stay LF-only");
        // 落盘按 CRLF 编码时绝不应出现 \r\r\n（双回车）。
        let encoded = liditor_core::encoding::encode(&out, liditor_core::text::Eol::Crlf, false, liditor_core::encoding::TextEncoding::Utf8);
        assert_eq!(String::from_utf8(encoded).unwrap(), "ab\r\nlet s = \"中\";\r\nx = 1\r\n");
    }

    #[test]
    fn capabilities_are_detected() {
        let init = json!({
            "capabilities": {
                "hoverProvider": true,
                "definitionProvider": {"workDoneProgress": false},
                "completionProvider": {"triggerCharacters": [".", ":"], "resolveProvider": true},
                "signatureHelpProvider": {"triggerCharacters": ["(", ","]},
                "renameProvider": {"prepareProvider": true},
                "codeActionProvider": {"codeActionKinds": ["quickfix", "refactor"], "resolveProvider": true},
                "documentSymbolProvider": true,
                "textDocumentSync": {"openClose": true, "change": 2, "save": {"includeText": true}}
            },
            "serverInfo": {"name": "fake-lsp", "version": "1.0"}
        });
        let c = ServerCaps::from_initialize_result(&init);
        assert!(c.hover && c.definition && c.completion && c.completion_resolve);
        assert_eq!(c.completion_triggers, vec![".".to_string(), ":".to_string()]);
        assert!(c.signature_help && c.rename && c.prepare_rename && c.code_action && c.code_action_resolve);
        assert_eq!(c.code_action_kinds, vec!["quickfix".to_string(), "refactor".to_string()]);
        assert!(c.document_symbol && c.save_notifications);
        assert!(!c.references && !c.folding_range);
        assert_eq!(c.server_name.as_deref(), Some("fake-lsp"));
    }

    #[test]
    fn uri_round_trip() {
        let uri = path_to_uri(Path::new("/tmp/a b/c%20d.rs"));
        assert!(uri.starts_with("file://"));
        assert_eq!(uri_to_path(&uri), PathBuf::from("/tmp/a b/c%20d.rs"));
        assert_eq!(uri_to_path("file:///tmp/a%20b/c%2520d.rs"), PathBuf::from("/tmp/a b/c%20d.rs"));
    }

    #[test]
    fn diagnostics_parse_and_serialize() {
        let (uri, diags) = parse_diagnostics(&json!({
            "uri": "file:///a.py",
            "diagnostics": [{"range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 4}}, "severity": 2, "message": "careful", "source": "py", "code": "E1"}]
        })).unwrap();
        assert_eq!(uri, "file:///a.py");
        assert_eq!(diags[0].severity, 2);
        assert_eq!(diags[0].code.as_deref(), Some("E1"));
        let back = diags[0].to_lsp();
        assert_eq!(back["range"]["start"]["character"], 2);
        assert_eq!(back["message"], "careful");
    }

    #[test]
    fn workspace_edit_document_changes_preserve_order_and_resource_ops() {
        let r = json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 3}});
        let v = json!({
            "changes": {"file:///should-not-be-merged.rs": [{"range": r, "newText": "x"}]},
            "documentChanges": [
                {"kind": "rename", "oldUri": "file:///a.rs", "newUri": "file:///b.rs", "options": {"overwrite": false, "ignoreIfExists": false}},
                {"textDocument": {"uri": "file:///b.rs", "version": 3}, "edits": [{"range": r, "newText": "mod"}]},
                {"kind": "create", "uri": "file:///c.rs"},
                {"kind": "delete", "uri": "file:///old.rs", "options": {"recursive": true, "ignoreIfNotExists": false}}
            ]
        });
        let we = parse_workspace_edit(&v);
        assert!(!we.is_empty());
        assert_eq!(we.files.len(), 1, "only TextDocumentEdit lands in files");
        assert_eq!(we.ordered.len(), 4, "all four documentChanges entries stay in order");
        assert!(matches!(&we.ordered[0], WorkspaceChange::Rename { old_uri, new_uri, ignore_if_exists: false, .. } if old_uri == "file:///a.rs" && new_uri == "file:///b.rs"));
        assert!(matches!(&we.ordered[1], WorkspaceChange::Text(f) if f.version == Some(3) && f.uri == "file:///b.rs"));
        assert!(matches!(&we.ordered[2], WorkspaceChange::Create { ignore_if_exists: true, .. }));
        assert!(matches!(&we.ordered[3], WorkspaceChange::Delete { recursive: true, ignore_if_not_exists: false, uri } if uri == "file:///old.rs"));
        assert_eq!(we.ordered_changes(), we.ordered);

        let only_rename = parse_workspace_edit(&json!({"documentChanges": [{"kind": "rename", "oldUri": "file:///a.rs", "newUri": "file:///b.rs"}]}));
        assert!(!only_rename.is_empty(), "a pure rename documentChange is not an empty WorkspaceEdit");
        let empty_doc_changes = parse_workspace_edit(&json!({"documentChanges": [], "changes": {"file:///x.rs": []}}));
        assert!(empty_doc_changes.ordered.is_empty(), "explicit empty documentChanges must not fall back to changes map");
    }

    #[test]
    fn completion_resolve_parses_additional_text_edits() {
        let r = json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}});
        let (detail, doc, adds) = parse_completion_resolve(&json!({
            "label": "HashMap",
            "detail": "pub struct HashMap<K, V>",
            "documentation": {"kind": "markdown", "value": "Hash map docs"},
            "additionalTextEdits": [{"range": r, "newText": "use std::collections::HashMap;\n"}]
        }));
        assert_eq!(detail.as_deref(), Some("pub struct HashMap<K, V>"));
        assert_eq!(doc.as_deref(), Some("Hash map docs"));
        assert_eq!(adds.len(), 1);
        assert_eq!(adds[0].new_text, "use std::collections::HashMap;\n");
    }

    #[test]
    fn caps_parse_text_sync_and_execute_command() {
        let init = json!({"capabilities": {
            "textDocumentSync": 1,
            "executeCommandProvider": {"commands": ["x.cmd"]}
        }});
        let c = ServerCaps::from_initialize_result(&init);
        assert_eq!(c.text_sync, 1);
        assert!(c.execute_command);

        let inc = ServerCaps::from_initialize_result(&json!({"capabilities": {"textDocumentSync": 2}}));
        assert_eq!(inc.text_sync, 2);
        assert!(!inc.execute_command);

        let obj = ServerCaps::from_initialize_result(&json!({"capabilities": {"textDocumentSync": {"openClose": true, "change": 2}}}));
        assert_eq!(obj.text_sync, 2);
    }

    #[test]
    fn normalizes_windows_and_encoded_uris() {
        let a = normalize_uri_key("file:///C:/Users/Dev/a%20b.rs");
        let b = normalize_uri_key("file:///c%3A/Users/Dev/a%20b.rs");
        let c = normalize_uri_key("file:///c:/Users/Dev/a b.rs");
        assert_eq!(a, "file:///c:/Users/Dev/a%20b.rs");
        assert_eq!(a, b);
        assert_eq!(a, c);
        assert_eq!(normalize_uri_key("file:///c:/x/../y"), "file:///c:/x/../y");
        assert_eq!(normalize_uri_key("file:///home/u/f.rs"), "file:///home/u/f.rs");
        assert_eq!(normalize_uri_key("file:///%5C%5C%3F%5CC%3A/tmp/x"), "file:///c:/tmp/x");
    }
}