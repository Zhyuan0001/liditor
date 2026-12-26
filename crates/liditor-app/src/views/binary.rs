//! Read-only placeholder for opaque / binary files: shown instead of decoding bytes as text.
//!
//! 中文模块导读（二进制信息页）：资源管理器显示所有文件，二进制文件点开后不再按文本强行解码成
//! 乱码，而是显示文件图标、名称、大小、格式与「无法以文本方式显示」的只读提示。

use rune::tok::{self, type_};
use rune::{El, col, el, row, text};

use crate::app::App;

pub(crate) fn binary_preview(s: &App, t: &tok::Theme, height: f32) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let Some(d) = s.docs.get(s.active) else { return col().w(0.0).h(0.0) };
    let mut pane = col().key("binary-preview").w_full().h_full().grow(1.0).shrink();
    pane = if sf.modern && s.glass_on() {
        pane.fill(p.surface.alpha(s.glass_fill_alpha(0.62)))
            .radius(sf.radius)
            .border(1.0, p.text.alpha(0.08))
            .continuous_corners()
    } else if sf.modern {
        pane.fill(p.surface).radius(sf.radius).border(1.0, p.text.alpha(0.08)).continuous_corners()
    } else {
        pane.fill(t.card)
    };
    let size = d
        .path
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| crate::files::size_label(m.len()))
        .unwrap_or_default();
    let ext = d
        .name
        .rsplit('.')
        .next()
        .filter(|e| !e.is_empty() && *e != d.name)
        .unwrap_or("")
        .to_ascii_uppercase();
    let meta = match (size.is_empty(), ext.is_empty()) {
        (true, true) => String::new(),
        (true, false) => ext,
        (false, true) => size,
        (false, false) => format!("{size}  ·  {ext}"),
    };
    let mut card = col()
        .key("binary-card")
        .items_center()
        .gap(8.0)
        .padding(24.0)
        .child(rune::icon(&rune_kit::glyphs::FILE, 40.0).color(t.text_secondary.alpha(0.55)))
        .child(text(&d.name).font(type_::SECTION).color(t.text));
    if !meta.is_empty() {
        card = card.child(text(&meta).font(type_::SECTION).color(t.text_secondary));
    }
    card = card.child(
        row()
            .key("binary-message")
            .items_center()
            .child(text(s.t("binary.message")).font(type_::SECTION).color(t.text_secondary)),
    );
    pane.child(el().key("binary-body").w_full().h((height - 12.0).max(80.0)).center().child(card))
}
