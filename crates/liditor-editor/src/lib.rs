//! Editor surfaces built on Rune's `CodeEditor` and `TextEdit`: text operations (line moves,
//! comments, tabs, multi-cursor helpers), fold display and span decorations.
//!
//! The crate owns the editing model glue. View layout lives in `liditor-ui` and application
//! state lives in `liditor-app`.

#![forbid(unsafe_code)]

pub mod decorations;
pub mod folding;
pub mod ops;
