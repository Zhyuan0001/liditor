//! Session file model, atomic session writes and Hot Exit backup naming.
//!
//! The session persists on every meaningful change (debounced by the app through a fingerprint):
//! open buffers, cursors, appearance and unsaved buffer backups.
//!
//! 中文模块导读（会话持久化与热退出 Hot Exit 备份）：
//! - `session.json` 记录上次打开了哪些文件、光标在哪、外观设置和工作区根目录；通过内容指纹防抖，在状态变化时写入。
//! - 热退出保护：未保存（dirty）的缓冲区内容另外备份到同目录 `backups/<FNV-1a哈希>.bak` 文件里。即使编辑器崩溃，下次启动也能找回未保存内容。
//! - 所有字段都带 `#[serde(default)]`，旧版本或手改残缺的 `session.json` 也能容错反序列化，不会 panic。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::sibling_backups_dir;

/// One open buffer in the session file.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
/// 单个已打开缓冲区在会话文件里的持久化快照。
/// `path` 为磁盘路径（未命名新文件为 `None`，靠 `name` 标识）；`dirty` 表示有未保存改动，若 `true` 则内容存在 `backup` 指向的备份文件中。
pub struct SessionBuffer {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub cursor: usize,
    #[serde(default)]
    pub dirty: bool,
    #[serde(default)]
    pub backup: Option<String>,
    #[serde(default)]
    pub eol: Option<String>,
    #[serde(default)]
    pub bom: bool,
    #[serde(default)]
    pub read_only: bool,
}

/// The on-disk `session.json`. Every field is optional so a partial or older file still restores.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
/// `session.json` 顶层结构：`active` 记录当前激活的文件路径，其余字段大多可选以兼容 0.2.x 旧版（如旧 `look` 键别名、`zh` 布尔值）。
pub struct SessionFile {
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub active: Option<String>,
    /// Theme name; accepts the 0.2.x `look` key as an alias.
    #[serde(default, alias = "look")]
    pub theme: Option<String>,
    #[serde(default)]
    pub lang: Option<String>,
    /// 0.2.x boolean for Chinese; still written so older builds can restore the language.
    #[serde(default)]
    pub zh: Option<bool>,
    #[serde(default)]
    pub zoom: Option<f32>,
    #[serde(default)]
    pub mono: Option<usize>,
    #[serde(default)]
    pub aa: Option<usize>,
    #[serde(default)]
    pub wrap: Option<bool>,
    #[serde(default)]
    pub vim: Option<bool>,
    #[serde(default)]
    pub buffers: Vec<SessionBuffer>,
    /// Very old sessions listed open files instead of buffers.
    #[serde(default)]
    pub files: Vec<String>,
    /// Recently opened workspaces, newest first.
    #[serde(default)]
    pub recent: Vec<String>,
}

/// Deterministic backup file name for a dirty buffer: FNV-1a of its key (path or untitled name).
/// 用 FNV-1a 64 位非加密哈希把缓冲区 key（路径或临时名）映射成固定 16 位十六进制文件名 `<hash>.bak`，同一路径每次对应同一备份文件，覆盖更新不产生垃圾。
pub fn backup_file_name(key: &str) -> String {
    // FNV-1a 标准起始偏移基（offset basis）常量。
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}.bak")
}

/// Full path of the Hot Exit backup for `key` under the state directory of `session_file`.
pub fn backup_path(session_file: &Path, key: &str) -> PathBuf {
    sibling_backups_dir(session_file).join(backup_file_name(key))
}

/// Read a session file. A missing, unreadable or corrupt file yields `None`.
pub fn load_session_file(path: &Path) -> Option<SessionFile> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<SessionFile>(&raw).ok()
}

/// Write the session atomically: a temporary file in the same directory is renamed over the
/// target, so a crash mid-write never leaves half a JSON document.
/// 序列化成 JSON 后先写 `session.json.tmp`，再 `rename` 覆盖正式文件的原子写入（崩溃时不会留下半个 JSON 导致下次会话恢复失败）。
pub fn save_session_file(path: &Path, session: &SessionFile) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = serde_json::to_string(session).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_names_are_stable_and_distinct() {
        assert_eq!(backup_file_name("a"), backup_file_name("a"));
        assert_ne!(backup_file_name("a"), backup_file_name("b"));
        assert_eq!(backup_file_name("a").len(), 20);
        let p = backup_path(Path::new("/tmp/state/session.json"), "k");
        assert_eq!(p.parent().unwrap(), Path::new("/tmp/state/backups"));
    }

    #[test]
    fn reads_old_and_new_session_files() {
        let old = r#"{"root":"/p","active":"/p/a.md","look":"nocturne","zh":false,"zoom":1.0,"mono":1,"aa":0,"wrap":false,"vim":false,"buffers":[{"path":"/p/a.md","name":"a.md","cursor":3,"dirty":false,"backup":null,"eol":"LF","bom":false,"read_only":false}]}"#;
        let s: SessionFile = serde_json::from_str(old).unwrap();
        assert_eq!(s.theme.as_deref(), Some("nocturne"));
        assert_eq!(s.zh, Some(false));
        assert_eq!(s.buffers.len(), 1);
        assert_eq!(s.buffers[0].cursor, 3);

        let minimal: SessionFile = serde_json::from_str(r#"{"root":"/r"}"#).unwrap();
        assert_eq!(minimal.root, "/r");
        assert!(minimal.buffers.is_empty());
    }

    #[test]
    fn atomic_write_round_trip() {
        let dir = std::env::temp_dir().join(format!("liditor-session-{}", std::process::id()));
        let path = dir.join("session.json");
        let mut s = SessionFile::default();
        s.root = "/work".into();
        s.theme = Some("mirage".into());
        s.buffers.push(SessionBuffer { path: Some("/work/a.rs".into()), name: "a.rs".into(), cursor: 7, dirty: true, ..Default::default() });
        save_session_file(&path, &s).unwrap();
        assert!(!path.with_extension("json.tmp").exists());
        let loaded = load_session_file(&path).unwrap();
        assert_eq!(loaded, s);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(load_session_file(&path).is_none());
    }
}
