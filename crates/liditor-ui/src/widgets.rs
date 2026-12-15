//! Small reusable Rune widgets shared by the sidebar, overlays and settings panel.

use rune::tok::type_;
use rune::{El, el, text, tok};

use crate::theme::Palette;

/// A compact text button. Generic over the app state so any crate can wire its own actions.
pub fn button<S: 'static>(key: &str, label: &str, t: &tok::Theme, on_press: impl Fn(&mut S) + 'static) -> El {
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(24.0)
        .padding(8.0)
        .radius(5.0)
        .center()
        .fill(t.control_off)
        .hover_fill(t.card)
        .child(text(label).font(type_::SECTION).color(t.text_secondary))
        .on_press(move |s: &mut S| on_press(s))
}

/// A small pill toggle used for `Aa` / `ab` / `.*` and settings choices.
pub fn chip<S: 'static>(key: &str, label: &str, active: bool, palette: &Palette, on_press: impl Fn(&mut S) + 'static) -> El {
    let fg = if active { palette.bg } else { palette.muted };
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(20.0)
        .padding(6.0)
        .radius(4.0)
        .center()
        .fill(if active { palette.accent } else { palette.text.alpha(0.10) })
        .child(text(label).font(type_::SECTION).color(fg))
        .on_press(move |s: &mut S| on_press(s))
}

/// A full-width settings segment: active segments use the accent colour.
pub fn segment<S: 'static>(key: &str, label: &str, active: bool, palette: &Palette, on_press: impl Fn(&mut S) + 'static) -> El {
    let fg = if active { palette.bg } else { palette.muted };
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(24.0)
        .grow(1.0)
        .radius(5.0)
        .center()
        .fill(if active { palette.accent } else { palette.text.alpha(0.10) })
        .child(text(label).font(type_::SECTION).color(fg))
        .on_press(move |s: &mut S| on_press(s))
}

/// A muted uppercase section caption.
pub fn caption(label: &str, palette: &Palette) -> El {
    text(label).font(type_::SECTION).color(palette.muted)
}

/// A one-pixel horizontal rule.
pub fn rule(t: &tok::Theme) -> El {
    el().w_full().h(1.0).fill(t.control_off)
}

#[cfg(test)]
mod tests {
    #[test]
    fn widgets_module_compiles() {
        // Widgets are exercised through the headless smoke suite; this keeps the crate testable.
        assert!(true);
    }
}
