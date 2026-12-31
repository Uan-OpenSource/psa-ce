//! A report (#36) as a landscape PDF: title, period, figures, then every table with its heading
//! row repeated on each new page, totals in bold, "Page n of m" at the foot.

use crate::writer::*;
use psa_core::ReportView;

const LEFT: f32 = 36.0;
const RIGHT: f32 = PAGE_H - 36.0;
const BOTTOM: f32 = PAGE_W - 44.0;
const SIZE: f32 = 8.0;
const ROW: f32 = 11.5;

/// Column widths: numbers as wide as their widest cell; text shares the rest by content.
fn widths(cols: &[String], numeric: &[bool], rows: &[&Vec<String>]) -> Vec<f32> {
    let want: Vec<f32> = (0..cols.len())
        .map(|i| {
            let cells = rows.iter().filter_map(|r| r.get(i)).map(|c| text_width(c, Font::Regular, SIZE));
            cells.chain([text_width(&cols[i], Font::Bold, SIZE)]).fold(0.0f32, f32::max) + 10.0
        })
        .collect();
    let room = RIGHT - LEFT;
    let fixed: f32 = (0..cols.len()).filter(|i| numeric.get(*i).copied().unwrap_or(false)).map(|i| want[i].min(120.0)).sum();
    let text_want: f32 = (0..cols.len()).filter(|i| !numeric.get(*i).copied().unwrap_or(false)).map(|i| want[i].min(260.0)).sum();
    let text_room = (room - fixed).max(60.0);
    (0..cols.len())
        .map(|i| {
            if numeric.get(i).copied().unwrap_or(false) {
                want[i].min(120.0)
            } else if text_want <= text_room {
                want[i].min(260.0) + (text_room - text_want) * want[i].min(260.0) / text_want.max(1.0)
            } else {
                want[i].min(260.0) * text_room / text_want
            }
        })
        .collect()
}

pub fn report_pdf(r: &ReportView) -> Vec<u8> {
    let mut pages = vec![Page::landscape()];
    let mut y = 50.0;
    {
        let p = pages.last_mut().unwrap();
        p.text(LEFT, y, &r.title, Font::Bold, 16.0);
        p.text_right(RIGHT, y, &r.period, Font::Regular, 10.0);
        y += 22.0;
        let figs = r.figures.iter().map(|f| format!("{}: {}", f.label, f.value)).collect::<Vec<_>>().join("     ");
        for line in crate::wrap(&figs, Font::Bold, 10.0, RIGHT - LEFT) {
            p.text(LEFT, y, &line, Font::Bold, 10.0);
            y += 14.0;
        }
        for n in &r.notes {
            for line in crate::wrap(n, Font::Regular, 7.5, RIGHT - LEFT) {
                p.text(LEFT, y, &line, Font::Regular, 7.5);
                y += 10.0;
            }
        }
        y += 6.0;
    }
    for t in &r.tables {
        let mut all: Vec<&Vec<String>> = t.rows.iter().collect();
        if let Some(tot) = &t.total {
            all.push(tot);
        }
        let w = widths(&t.columns, &t.numeric, &all);
        let header = |p: &mut Page, y: f32, title: &str| -> f32 {
            p.text(LEFT, y, title, Font::Bold, 10.5);
            let y = y + 14.0;
            let mut x = LEFT;
            for (i, c) in t.columns.iter().enumerate() {
                let s = fit(c, Font::Bold, SIZE, w[i] - 6.0);
                if t.numeric.get(i).copied().unwrap_or(false) {
                    p.text_right(x + w[i] - 4.0, y, &s, Font::Bold, SIZE);
                } else {
                    p.text(x, y, &s, Font::Bold, SIZE);
                }
                x += w[i];
            }
            p.line(LEFT, y + 3.0, RIGHT, y + 3.0, 0.6, 0.5);
            y + ROW
        };
        if y + 14.0 + 2.0 * ROW > BOTTOM {
            pages.push(Page::landscape());
            y = 50.0;
        }
        y = header(pages.last_mut().unwrap(), y, &t.title);
        if t.rows.is_empty() {
            pages.last_mut().unwrap().text(LEFT, y, "Nothing in this range.", Font::Regular, SIZE);
            y += ROW;
        }
        let n_rows = t.rows.len();
        for (k, row) in all.iter().enumerate() {
            let bold = k >= n_rows;
            if y > BOTTOM {
                pages.push(Page::landscape());
                y = header(pages.last_mut().unwrap(), 50.0, &format!("{} (continued)", t.title));
            }
            let p = pages.last_mut().unwrap();
            if bold {
                p.line(LEFT, y - ROW + 3.0, RIGHT, y - ROW + 3.0, 0.4, 0.6);
            }
            let font = if bold { Font::Bold } else { Font::Regular };
            let mut x = LEFT;
            for (i, c) in row.iter().enumerate().take(w.len()) {
                let s = fit(c, font, SIZE, w[i] - 6.0);
                if t.numeric.get(i).copied().unwrap_or(false) {
                    p.text_right(x + w[i] - 4.0, y, &s, font, SIZE);
                } else {
                    p.text(x, y, &s, font, SIZE);
                }
                x += w[i];
            }
            y += ROW;
        }
        y += 14.0;
    }
    let n = pages.len();
    for (i, p) in pages.iter_mut().enumerate() {
        p.text(LEFT, PAGE_W - 24.0, &format!("{} report, {}", r.title, r.period), Font::Regular, 7.5);
        p.text_right(RIGHT, PAGE_W - 24.0, &format!("Page {} of {n}", i + 1), Font::Regular, 7.5);
    }
    document(pages, &format!("{} report {}", r.title, r.period))
}

#[cfg(test)]
mod tests {
    use super::*;
    use psa_core::{ReportKind, ReportTable};

    #[test]
    fn a_long_report_runs_over_pages_with_its_heading_again() {
        let rows: Vec<Vec<String>> = (0..120).map(|i| vec![format!("T-{i:05}"), "A title, with a comma".into(), format!("{i}")]).collect();
        let r = ReportView {
            kind: ReportKind::Tickets,
            title: "Tickets".into(),
            from: "2026-12-01".into(),
            to: "2026-12-14".into(),
            period: "Dec 1, 2026 to Dec 14, 2026".into(),
            figures: vec![],
            tables: vec![ReportTable { id: "t".into(), title: "Tickets".into(), columns: vec!["Ticket".into(), "Title".into(), "N".into()], numeric: vec![false, false, true], rows, total: Some(vec!["Total".into(), String::new(), "120".into()]) }],
            notes: vec![],
        };
        let pdf = report_pdf(&r);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("Page 1 of 3") && text.contains("Page 3 of 3"), "three pages");
        assert!(text.contains("Tickets \\(continued\\)"));
        assert!(text.contains("T-00119"));
    }
}
