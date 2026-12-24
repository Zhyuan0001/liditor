//! Brand assets shared by the chrome.
//!
//! 中文模块导读（应用内嵌 Logo 像素缓存）：把 `icon_rgba.rs` 里的 512×512 RGBA 原始字节在首次使用时包装成 Rune 的 `Pixels` 并缓存在线程局部 `RefCell<Option<Pixels>>` 中，之后各处只 clone 轻量句柄，不在运行时读磁盘图片。
use std::cell::RefCell;

use rune::Pixels;

thread_local! {
    static LOGO: RefCell<Option<Pixels>> = const { RefCell::new(None) };
}

/// Cached 512px pixel-backed logo for the top bar, welcome surface and settings header
/// (cheap to clone: the pixels are shared).
/// 获取应用 Logo 的像素图（用于顶栏、欢迎页、设置页）：
/// 用线程局部缓存 `thread_local! { RefCell<Option<Pixels>> }` 缓存解码结果：第一次调用把内嵌在二进制里的 RGBA 像素数组（`icon_rgba.rs`，编译期生成，无需运行时再去读磁盘图片文件）包装成 Rune 的 `Pixels`，之后每次调用只 clone 轻量句柄（底层像素数据是共享的引用计数）。
pub(crate) fn logo() -> Pixels {
    LOGO.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| Pixels::from_rgba(crate::icon_rgba::WIDTH, crate::icon_rgba::HEIGHT, crate::icon_rgba::RGBA.to_vec()))
            .clone()
    })
}
