//! What the PDF templates (#78) change in the page: the header in each layout, the table's
//! heading style, the footer and the words. The documents' own figures stay in their files.

use crate::*;
use psa_core::templates::{PdfKind, PdfLayout, PdfTemplate, TableStyle, Values};

pub(crate) const LEFT: f32 = 54.0;
pub(crate) const RIGHT: f32 = PAGE_W - 54.0;

/// The words of one document: the template's text for a field with the document's values filled in.
pub(crate) struct Txt<'a> {
    pub t: &'a PdfTemplate,
    pub kind: PdfKind,
    pub v: Values,
}

impl Txt<'_> {
    pub fn s(&self, key: &str) -> String {
        self.t.render(self.kind, key, &self.v).text
    }
    pub fn with(&self, extra: &[(&'static str, String)], key: &str) -> String {
        let mut v = self.v.clone();
        for (k, x) in extra {
            v.set(k, x.clone());
        }
        self.t.render(self.kind, key, &v).text
    }
}

/// Who the document is from.
pub(crate) struct Head<'a> {
    pub name: &'a str,
    pub address: &'a str,
    pub phone: &'a str,
    pub email: &'a str,
    /// Printed under the address; empty on a quote.
    pub tax: &'a str,
}

fn company_lines(h: &Head, max: usize) -> Vec<String> {
    let contact = [h.phone, h.email].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("   ");
    h.address.lines().map(str::trim).filter(|s| !s.is_empty()).map(String::from).chain([contact].into_iter().filter(|s| !s.is_empty())).take(max).collect()
}

/// The top of the first page. Returns the y of the rule under it.
pub(crate) fn header(p: &mut Page, t: &PdfTemplate, logo: Option<&Image>, h: &Head, title: &str, number: &str) -> f32 {
    let logo = if t.show_logo { logo } else { None };
    let (lw, lh) = t.logo_size.fit();
    match t.layout {
        PdfLayout::Classic => {
            let mut x = LEFT;
            if let Some(img) = logo {
                x += p.image(img, LEFT, 50.0, lw, lh) + 12.0;
            }
            let room = 320.0 - (x - LEFT);
            p.text(x, 66.0, &fit(h.name, Font::Bold, 16.0, room), Font::Bold, 16.0);
            let mut cy = 80.0;
            for line in company_lines(h, 5) {
                p.text(x, cy, &fit(&line, Font::Regular, 8.5, room), Font::Regular, 8.5);
                cy += 10.5;
            }
            if !h.tax.is_empty() {
                p.text(x, cy, &fit(h.tax, Font::Regular, 8.5, room), Font::Regular, 8.5);
            }
            p.text_right(RIGHT, 72.0, title, Font::Bold, 22.0);
            p.text_right(RIGHT, 92.0, number, Font::Regular, 11.0);
            p.line(LEFT, 140.0, RIGHT, 140.0, 0.75, 0.6);
            140.0
        }
        PdfLayout::Mirrored => {
            // The company block against the right margin, right-aligned; the title on the left.
            let mut edge = RIGHT;
            if let Some(img) = logo {
                let (w, _) = img.fit_size(lw, lh);
                p.image(img, RIGHT - w, 50.0, lw, lh);
                edge = RIGHT - w - 12.0;
            }
            let room = 320.0 - (RIGHT - edge);
            let name = fit(h.name, Font::Bold, 16.0, room);
            p.text_right(edge, 66.0, &name, Font::Bold, 16.0);
            let mut cy = 80.0;
            for line in company_lines(h, 5) {
                p.text_right(edge, cy, &fit(&line, Font::Regular, 8.5, room), Font::Regular, 8.5);
                cy += 10.5;
            }
            if !h.tax.is_empty() {
                p.text_right(edge, cy, &fit(h.tax, Font::Regular, 8.5, room), Font::Regular, 8.5);
            }
            p.text(LEFT, 72.0, title, Font::Bold, 22.0);
            p.text(LEFT, 92.0, number, Font::Regular, 11.0);
            p.line(LEFT, 140.0, RIGHT, 140.0, 0.75, 0.6);
            140.0
        }
        PdfLayout::Centered => {
            let mid = PAGE_W / 2.0;
            let (mut name_y, max_lines) = (56.0, 5);
            let mut lines_max = max_lines;
            if let Some(img) = logo {
                let (w, _) = img.fit_size(lw, lh.min(40.0));
                p.image(img, mid - w / 2.0, 30.0, lw, lh.min(40.0));
                name_y = 84.0;
                lines_max = 3;
            }
            p.text_center(mid, name_y, &fit(h.name, Font::Bold, 16.0, 420.0), Font::Bold, 16.0);
            let mut cy = name_y + 13.0;
            for line in company_lines(h, lines_max) {
                p.text_center(mid, cy, &fit(&line, Font::Regular, 8.5, 420.0), Font::Regular, 8.5);
                cy += 10.5;
            }
            if !h.tax.is_empty() {
                p.text_center(mid, cy, &fit(h.tax, Font::Regular, 8.5, 420.0), Font::Regular, 8.5);
            }
            let both = if number.is_empty() { title.to_string() } else { format!("{title}  {number}") };
            p.text_center(mid, 142.0, &fit(&both, Font::Bold, 13.0, 480.0), Font::Bold, 13.0);
            p.line(LEFT, 150.0, RIGHT, 150.0, 0.75, 0.6);
            150.0
        }
    }
}

/// The line of column headings: a shaded band, or plain with a rule under it.
pub(crate) fn table_head(p: &mut Page, t: &PdfTemplate, y: f32) {
    match t.table_style {
        TableStyle::Shaded => p.fill(LEFT, y - 12.0, RIGHT - LEFT, 18.0, 0.92),
        TableStyle::Plain => p.line(LEFT, y + 6.0, RIGHT, y + 6.0, 0.9, 0.3),
    }
}

/// The footer on every page: a rule, the left text and "Page n of m" (or what the template says).
pub(crate) fn footers(pages: &mut [Page], x: &Txt) {
    let count = pages.len();
    for (i, pg) in pages.iter_mut().enumerate() {
        pg.line(LEFT, PAGE_H - 54.0, RIGHT, PAGE_H - 54.0, 0.4, 0.8);
        let mut v = x.v.clone();
        v.set("page", (i + 1).to_string());
        v.set("pages", count.to_string());
        let left = x.t.render(x.kind, "footer_left", &v).text;
        let right = x.t.render(x.kind, "footer_right", &v).text;
        if !left.is_empty() {
            pg.text(LEFT, PAGE_H - 40.0, &fit(&left, Font::Regular, 8.0, 400.0), Font::Regular, 8.0);
        }
        if !right.is_empty() {
            pg.text_right(RIGHT, PAGE_H - 40.0, &right, Font::Regular, 8.0);
        }
    }
}
