//! Session file model, atomic session writes and Hot Exit backup naming.
//!
//! The session persists on every meaningful change (debounced by the app through a fingerprint):
//! open buffers, cursors, appearance and unsaved buffer backups.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::sibling_backups_dir;

/// One open buffer in the session file.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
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
pub fn backup_file_name(key: &str) -> String {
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
