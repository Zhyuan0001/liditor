//! 256x256 straight-alpha RGBA pixels of the Liditor folded-page mark (rendered from
//! `assets/icon.svg`), embedded for the top bar, welcome/empty surface and settings header.
//! Kept as a raw include so a 46pt logo stays crisp on HiDPI and zoomed views.

pub const WIDTH: u32 = 256;
pub const HEIGHT: u32 = 256;
pub const RGBA: &[u8] = include_bytes!("../../../assets/icons/liditor-256.rgba");
