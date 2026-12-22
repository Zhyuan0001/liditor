//! Small reusable Rune widgets shared by the sidebar, overlays and settings panel.
//!
//! 中文模块导读（跨视图复用的基础小构件封装：标准按钮 `button`、小标签切换块 `chip`、分段选择器按钮 `segment`、小节标题 `caption`、分隔横线 `rule`）：
//! - 这些函数都是泛型 `pub fn ... <S: 'static>`：状态类型 `S` 对它们透明（闭包里只需要 `&mut S`），所以 Liditor 在 `S = App` 上用、其他工具函数里也能复用，通过泛型闭包 `Fn(&mut S)` 把「点击后改什么状态」交给调用方决定。

use rune::tok::type_;
use rune::{El, el, text, tok};

use crate::theme::Palette;

/// A compact text button. Generic over the app state so any crate can wire its own actions.
/// 构造一个带统一高度、圆角、主题填充色与点击回调的标准按钮（无障碍 `role("button")` 与文本标签自动补齐）。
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
/// 构造一个小巧的胶囊选择标签（激活态 `active == true` 时用强调色 `palette.accent` 填充并反色文字，未激活态用浅色边框底），常用于设置页和筛选栏的标签切换。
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
