//! Pure, UI-independent logic shared by every Liditor crate.
//!
//! Nothing in here knows about Rune, windows or the event loop, so the whole crate is covered
//! by fast `cargo test` unit tests. The application crate owns state and orchestration; the
//! editor and UI crates own rendering; the language-server crate owns processes and protocol.

#![forbid(unsafe_code)]

pub mod comment;
pub mod config;
pub mod encoding;
pub mod fold;
pub mod glob;
pub mod process;
pub mod search;
pub mod session;
pub mod text;
pub mod theme_file;
