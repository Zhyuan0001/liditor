//! Language Server Protocol support for Liditor: the language table, payload parsing and the
//! process client. No Rune or UI dependency, so it can be unit-tested and reused.

#![forbid(unsafe_code)]

pub mod client;
pub mod lang;
pub mod protocol;

pub use client::{LspClient, PendingKind, Response, Wake};
pub use lang::{LANGS, Lang, default_servers, exts_of, lang_id_of, lang_of_path, resolve};
pub use protocol::*;
