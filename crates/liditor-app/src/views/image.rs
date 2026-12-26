//! Read-only image viewer for PNG / JPEG / GIF / WebP / BMP / ICO / AVIF / JXL / SVG.
//!
//! 中文模块导读（图片预览）：解码交给 `rune::ImageCache::file_scaled`（后台线程、失败/解码中都有
//! 醒目的占位文案；SVG 由 resvg 按目标尺寸光栅化并保留原始逻辑尺寸）；上方工具条显示文件名、
//! 原始尺寸与格式，右侧提供缩小 / 百分比 / 放大 / 适应 / 1:1 按钮，画布支持 `Ctrl+滚轮` 缩放与
//! 双向滚动平移。

use rune::tok::{self, type_};
use rune::{El, col, el, row, text};

use crate::app::App;

/// Build the image viewer pane for the active image buffer.
pub(crate) fn image_preview(s: &App, t: &tok::Theme, height: f32, width: f32) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let Some(d) = s.docs.get(s.active) else { return col().w(0.0).h(0.0) };
    let Some(path) = d.path.as_ref() else { return col().w(0.0).h(0.0) };
    let mut pane = col().key("image-preview").w_full().h_full().grow(1.0).shrink();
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
    let img = s.bg_cache.as_ref().map(|cache| {
        let mut handles = s.image_handles.borrow_mut();
        handles.entry(path.clone()).or_insert_with(|| cache.file_scaled(path, 2048.0, 1.0)).clone()
    });
    let intrinsic = img.as_ref().and_then(|i| i.intrinsic_size().or_else(|| i.size().map(|[w, h]| [w as f32, h as f32])));
    let avail_w = (width - 24.0).max(60.0);
    let avail_h = (height - 50.0).max(60.0);
    let fit = intrinsic.map(|[iw, ih]| (avail_w / iw.max(1.0)).min(avail_h / ih.max(1.0))).unwrap_or(1.0);
    let scale = d.image_zoom.unwrap_or(fit).clamp(0.05, 16.0);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_uppercase();
    let dims = intrinsic.map(|[w, h]| format!("{} × {}", w.round() as i64, h.round() as i64));
    let info = match &dims {
        Some(dim) if ext.is_empty() => dim.clone(),
        Some(dim) => format!("{dim}  ·  {ext}"),
        None => s.t("image.loading").to_string(),
    };
    let btn = |key: &'static str, glyph: &str, tip: String, active: bool| -> El {
        el()
            .key(key)
            .role("button")
            .label(tip.clone())
            .h(22.0)
            .px(7.0)
            .center()
            .radius(if sf.modern { sf.radius_xs } else { 4.0 })
            .fill(if active { p.accent.alpha(if p.dark { 0.24 } else { 0.15 }) } else { p.text.alpha(0.06) })
            .hover_fill(if active { p.accent.alpha(0.30) } else { p.text.alpha(0.12) })
            .motion(rune::Spring::NONE)
            .child(text(glyph.to_string()).font(type_::SECTION).color(if active { p.accent } else { t.text_secondary }))
            .help(tip)
    };
    let zoom_pct = format!("{}%", (scale * 100.0).round() as i64);
    let fit_active = d.image_zoom.is_none();
    let actual_active = d.image_zoom.is_some_and(|z| (z - 1.0).abs() < 0.01);
    let controls = row()
        .items_center()
        .gap(4.0)
        .child(btn("image-zoom-out", "−", s.t("image.zoom_out").to_string(), false).on_press(move |s: &mut App| s.bump_image_zoom(1.0 / 1.25, fit)))
        .child(el().key("image-zoom-label").w(46.0).h(22.0).center().child(text(&zoom_pct).font(type_::SECTION).color(t.text_secondary)))
        .child(btn("image-zoom-in", "+", s.t("image.zoom_in").to_string(), false).on_press(move |s: &mut App| s.bump_image_zoom(1.25, fit)))
        .child(btn("image-zoom-fit", s.t("image.fit"), s.t("image.fit").to_string(), fit_active).on_press(|s: &mut App| s.set_image_zoom(None)))
        .child(btn("image-zoom-actual", "1:1", s.t("image.actual").to_string(), actual_active).on_press(|s: &mut App| s.set_image_zoom(Some(1.0))));
    let toolbar = row()
        .key("image-toolbar")
        .w_full()
        .h(32.0)
        .items_center()
        .justify_between()
        .px(10.0)
        .gap(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.text.alpha(0.08))
        .child(
            row()
                .items_center()
                .gap(8.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(text(&d.name).font(type_::SECTION).color(t.text).truncate())
                .child(el().w(1.0).h(14.0).fill(p.text.alpha(0.12)))
                .child(text(&info).font(type_::SECTION).color(t.text_secondary).truncate()),
        )
        .child(controls);
    let area_h = (height - 33.0).max(60.0);
    let area = if let (Some(img), Some([iw, ih])) = (&img, intrinsic) {
        let dw = (iw * scale).max(1.0);
        let dh = (ih * scale).max(1.0);
        col()
            .key("image-scroll")
            .w_full()
            .h(area_h)
            .grow(1.0)
            .min_h(0.0)
            .scroll_xy()
            .on_wheel(move |s: &mut App, ev: rune::WheelEvent, _tx: &mut rune::Tx| {
                if !ev.mods.primary() || ev.dy == 0.0 {
                    return false;
                }
                s.bump_image_zoom(if ev.dy < 0.0 { 1.1 } else { 1.0 / 1.1 }, fit);
                true
            })
            .child(
                el()
                    .w(dw.max(avail_w))
                    .h(dh.max(avail_h))
                    .center()
                    .child(el().key("image-preview-el").w(dw).h(dh).radius(if sf.modern { 4.0 } else { 0.0 }).pixels_fit(img.pixels(), rune::SurfaceFit::Fit)),
            )
    } else {
        let message = if img.as_ref().is_some_and(|i| i.error().is_some()) || img.is_none() {
            s.t("image.failed")
        } else {
            s.t("image.loading")
        };
        col()
            .key("image-scroll")
            .w_full()
            .h(area_h)
            .center()
            .child(text(message).font(type_::SECTION).color(t.text_secondary))
    };
    pane.child(toolbar).child(area)
}
