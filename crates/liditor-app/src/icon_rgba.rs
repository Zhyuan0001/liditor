//! 512x512 straight-alpha RGBA pixels of the Liditor folded-page mark (rendered from
//! `assets/icon.svg` at 512px for crisp HiDPI downscaling), embedded for the top bar,
//! empty surface, settings header and About panel.
//! Kept as a raw include so a 46pt logo stays crisp on HiDPI and zoomed views.
//!
//! 内嵌应用图标像素数据（编译期由 `scripts/` 下的图标生成工具生成的高宽 RGBA 原始字节数组）：用 `include_bytes!` / 常量字节数组直接编进可执行文件，保证单文件绿色版（portable `.exe`）不携带外部 `.png` 资源文件也能画出窗口 Logo 与任务栏图标。由 `brand::logo()` 首次调用时包装成 `Pixels` 并缓存。

pub const WIDTH: u32 = 512;
pub const HEIGHT: u32 = 512;
pub const RGBA: &[u8] = include_bytes!("../../../assets/icons/liditor-512.rgba");
