//! Read-only CSV / TSV table preview.
//!
//! 中文模块导读（表格预览）：解析在 `liditor_core::delimited::parse_table` 完成；这里把最多
//! 200 行 × 24 列的单元格画成只读表格——首行作表头高亮、数据行隔行浅底色、细网格线、行号列，
//! 超过预览预算时在顶部显示截断提示，并用双向滚动容器承载宽表。

use liditor_core::delimited;
use rune::tok::{self, type_};
use rune::{El, col, el, row, text};
use rune_kit::Kit;

use crate::app::App;

/// Preview budget: rows/columns beyond this are not rendered (a truncation note is shown).
pub(crate) const MAX_ROWS: usize = 200;
pub(crate) const MAX_COLS: usize = 24;

/// Build the read-only table pane for the active CSV/TSV buffer.
pub(crate) fn table_preview(s: &App, k: &Kit, t: &tok::Theme, height: f32, width: f32) -> El {
    let p = s.palette_colors();
    let sf = s.surface_style();
    let Some(d) = s.docs.get(s.active) else { return col().w(0.0).h(0.0) };
    let table = delimited::parse_table(&d.edit.text, d.table_delimiter(), MAX_ROWS, MAX_COLS);
    let mut pane = col().key("csv-preview").w_full().h_full().grow(1.0).shrink();
    pane = if sf.modern && s.glass_on() {
        pane.fill(p.surface.alpha(s.glass_fill_alpha(0.62)))
            .radius(sf.radius)
            .border(1.0, p.text.alpha(0.08))
            .continuous_corners()
            .padding(6.0)
    } else if sf.modern {
        pane.fill(p.surface).radius(sf.radius).border(1.0, p.text.alpha(0.08)).continuous_corners().padding(6.0)
    } else {
        pane.fill(t.card)
    };
    let inner_h = (height - 14.0).max(60.0);
    let cols = table.cols().min(MAX_COLS);
    if table.rows.is_empty() || cols == 0 {
        return pane.child(
            el()
                .key("csv-empty")
                .w_full()
                .h(inner_h)
                .center()
                .child(text(s.t("table.empty")).font(type_::SECTION).color(t.text_secondary)),
        );
    }
    let style = k.ty.mono;
    let line_h = style.line_px().max(12.0);
    let row_h = line_h + 10.0;
    let num_w = 44.0;
    let border = p.text.alpha(0.08);
    let header_bg = p.accent.alpha(if p.dark { 0.16 } else { 0.10 });
    let inner_w = (width - 14.0).max(140.0);
    let col_w = ((inner_w - num_w) / cols as f32).clamp(88.0, 240.0);
    let table_w = num_w + col_w * cols as f32;
    let mut body = col().key("csv-table").w(table_w).shrink();
    for (ri, cells) in table.rows.iter().enumerate() {
        let header = ri == 0;
        let mut r = row()
            .key(format!("csv-row-{ri}"))
            .w(table_w)
            .h(row_h)
            .items_center()
            .fill(if header { header_bg } else if ri % 2 == 1 { p.text.alpha(0.022) } else { p.text.alpha(0.0) })
            .border_sides([0.0, 0.0, 1.0, 0.0], border);
        r = r.child(
            el()
                .key(format!("csv-num-{ri}"))
                .w(num_w)
                .h(row_h)
                .items_center()
                .justify_end()
                .pr(8.0)
                .border_sides([0.0, 1.0, 0.0, 0.0], border)
                .child(text(format!("{}", ri + 1)).font(style).color(if header { p.accent } else { p.muted })),
        );
        for ci in 0..cols {
            let raw = cells.get(ci).map(String::as_str).unwrap_or("");
            let cell: String = raw.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
            let shown = if cell.is_empty() { " ".to_string() } else { cell };
            r = r.child(
                el()
                    .key(format!("csv-cell-{ri}-{ci}"))
                    .w(col_w)
                    .h(row_h)
                    .items_center()
                    .px(8.0)
                    .border_sides([0.0, 1.0, 0.0, 0.0], border)
                    .child(
                        text(&shown)
                            .font(style)
                            .color(if header { t.text } else { t.text_secondary })
                            .grow(1.0)
                            .truncate(),
                    ),
            );
        }
        body = body.child(r);
    }
    let mut column = col().w_full().h(inner_h).grow(1.0).shrink().gap(4.0);
    if table.truncated_rows || table.truncated_cols {
        let base = liditor_ui::i18n::fill(s.t("table.truncated"), "rows", &MAX_ROWS.to_string());
        let note = liditor_ui::i18n::fill(&base, "cols", &MAX_COLS.to_string());
        column = column.child(row().w_full().h(22.0).items_center().pl(6.0).child(
            text(&note).font(type_::SECTION).color(t.text_secondary),
        ));
    }
    column = column.child(
        col()
            .key("csv-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll_xy()
            .child(body),
    );
    pane.child(column)
}
