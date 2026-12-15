//! Brand assets shared by the chrome.

use std::cell::RefCell;

use rune::Pixels;

thread_local! {
    static LOGO: RefCell<Option<Pixels>> = const { RefCell::new(None) };
}

/// Cached pixel-backed logo for the top bar (cheap to clone: the pixels are shared).
pub(crate) fn logo() -> Pixels {
    LOGO.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| Pixels::from_rgba(crate::icon_rgba::WIDTH, crate::icon_rgba::HEIGHT, crate::icon_rgba::RGBA.to_vec()))
            .clone()
    })
}
