//! Liditor's interface layer: the i18n table, the command catalogue, the four themes and the
//! reusable Rune widgets shared by panels.

#![forbid(unsafe_code)]

pub mod commands;
pub mod i18n;
pub mod icons;
pub mod theme;
pub mod widgets;

pub use commands::{COMMANDS, CommandDef, command, primary_key};
pub use i18n::tr;
pub use theme::{Palette, kit, palette, syntax_theme, theme_label, tokens};
