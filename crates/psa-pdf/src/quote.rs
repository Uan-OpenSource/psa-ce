//! The quote as the client receives it (#41): our company and logo, the client, the quote's
//! reference and valid-until date, one-off lines and monthly lines in their own tables with their
//! totals, the margin never shown, the notes, and how to accept. A draft is refused (no number).
//! Words, header layout, logo and footer come from the quote template (#78).

use crate::style::*;
use crate::*;
use psa_core::templates::{PdfKind, PdfTemplate};

/// What the quote page needs besides the quote: our company, the client's name and the contact.
pub struct QuoteParties<'a> {
    pub company: &'a Company,
    pub client: &'a str,
    pub contact: &'a str,
}

/// The quote with the default template.
pub fn quote_pdf(q: &Quote, v: &QuoteVersion, who: &QuoteParties, logo: Option<&[u8]>) -> Result<Vec<u8>, String> {
    quote_pdf_styled(q, v, who, logo, &PdfTemplate::default())
}

pub fn quote_pdf_styled(q: &Quote, v: &QuoteVersion, who: &QuoteParties, logo: Option<&[u8]>, t: &PdfTemplate) -> Result<Vec<u8>, String> {
    quote_doc(q, v, who, logo, t).map(Doc::pdf)
}

pub fn quote_doc(q: &Quote, v: &QuoteVersion, who: &QuoteParties, logo: Option<&[u8]>, t: &PdfTemplate) -> Result<Doc, String> {
    if v.state == QuoteState::Draft {
        return Err("Send the quote (or mark it sent) before printing it; a draft has no number yet.".into());
    }
    let logo = match logo {
        Some(b) => Some(Image::from_bytes(b)?),
        None => None,
    };
    let reference = quote_reference(q.number.as_deref(), v.version);
    let (left, right) = (LEFT, RIGHT);
    let mut pages = vec![Page::default()];
    let mut p = pages.last_mut().unwrap();
    let c = who.company;
    let date = |s: &str| parse_date(s).map(fmt_date_long).unwrap_or_default();
    let words = Txt {
        t,
        kind: PdfKind::Quote,
        v: Values::new().with("company", c.name.as_str()).with("number", reference.as_str()).with("reference", reference.as_str()).with("client", who.client).with("valid_until", date(&v.valid_until)),
    };

    let head = Head { name: &c.name, address: &c.address, phone: &c.phone, email: &c.email, tax: "" };
    header(p, t, logo.as_ref(), &head, &words.s("title"), &reference);

    p.text(left, 160.0, &words.s("prepared_for"), Font::Bold, 8.0);
    p.text(left, 176.0, &fit(who.client, Font::Bold, 12.0, 280.0), Font::Bold, 12.0);
    if !who.contact.is_empty() {
        p.text(left, 192.0, &fit(who.contact, Font::Regular, 10.0, 280.0), Font::Regular, 10.0);
    }
    let sent = v.sent_at.map(|t| fmt_utc(t).chars().take(10).collect::<String>()).unwrap_or_default();
    let info = [(words.s("quote_date"), date(&sent)), (words.s("valid_until"), date(&v.valid_until)), (words.s("subject"), q.title.clone())];
    for (i, (k, val)) in info.iter().enumerate() {
        let y = 160.0 + i as f32 * 16.0;
        p.text(340.0, y, k, Font::Regular, 9.5);
        p.text_right(right, y, &fit(val, Font::Bold, 9.5, 150.0), Font::Bold, 9.5);
    }

    let rate = v.tax_rate_ppm;
    let tot = quote_totals(&v.lines, rate);
    let (qty_r, price_r, amount_r, tax_r) = (right - 220.0, right - 140.0, right - 62.0, right - 6.0);
    let desc_w = qty_r - 70.0 - left - 6.0;
    let mut y = 236.0;
    for monthly in [false, true] {
        let lines: Vec<&QuoteLine> = v.lines.iter().filter(|l| l.kind.monthly() == monthly).collect();
        if lines.is_empty() {
            continue;
        }
        if y > PAGE_H - 200.0 {
            pages.push(Page::default());
            p = pages.last_mut().unwrap();
            y = 84.0;
        }
        p.text(left, y, &words.s(if monthly { "monthly" } else { "one_off" }), Font::Bold, 9.0);
        y += 18.0;
        table_head(p, t, y);
        p.text(left + 6.0, y, &words.s("description"), Font::Bold, 8.0);
        p.text_right(qty_r, y, &words.s("quantity"), Font::Bold, 8.0);
        p.text_right(price_r, y, &words.s("price"), Font::Bold, 8.0);
        p.text_right(amount_r, y, &words.s(if monthly { "per_month" } else { "amount" }), Font::Bold, 8.0);
        p.text_right(tax_r, y, &words.s("tax"), Font::Bold, 8.0);
        y += 22.0;
        for l in lines {
            if y > PAGE_H - 120.0 {
                pages.push(Page::default());
                p = pages.last_mut().unwrap();
                p.text(left, 54.0, &words.s("continued"), Font::Regular, 9.0);
                y = 84.0;
            }
            let (qty, price) = match l.kind {
                QuoteLineKind::Labour => (format!("{} h", quote_hours_text(l.quantity)), format!("{}/h", fmt_money(l.unit_price))),
                QuoteLineKind::Service => (l.quantity.to_string(), format!("{}/mo", fmt_money(l.unit_price))),
                _ => (l.quantity.to_string(), fmt_money(l.unit_price)),
            };
            p.text(left + 6.0, y, &fit(&l.description, Font::Regular, 10.0, desc_w), Font::Regular, 10.0);
            p.text_right(qty_r, y, &qty, Font::Regular, 10.0);
            p.text_right(price_r, y, &price, Font::Regular, 10.0);
            p.text_right(amount_r, y, &fmt_money(l.amount()), Font::Regular, 10.0);
            p.text_right(tax_r, y, &fmt_money(line_tax(l.amount(), l.taxable, rate)), Font::Regular, 10.0);
            p.line(left, y + 7.0, right, y + 7.0, 0.4, 0.85);
            y += 20.0;
        }
        let (sub, tax) = if monthly { (tot.monthly, tot.monthly_tax) } else { (tot.one_off, tot.one_off_tax) };
        let tax_label = if v.tax_region.is_empty() { words.s("tax") } else { words.with(&[("region", v.tax_region.clone()), ("rate", fmt_percent(rate.unwrap_or(0)))], "tax_line") };
        y += 8.0;
        for (k, val, strong) in [(words.s("subtotal"), sub, false), (tax_label, tax, false), (words.s(if monthly { "total_monthly" } else { "total_one_off" }), sub + tax, true)] {
            let font = if strong { Font::Bold } else { Font::Regular };
            p.text(330.0, y, &fit(&k, font, 10.0, 160.0), font, 10.0);
            p.text_right(right - 6.0, y, &fmt_money(val), font, 10.0);
            y += 15.0;
        }
        y += 14.0;
    }
    let mut tail: Vec<(String, Font)> = vec![];
    if !v.notes.trim().is_empty() {
        tail.push((words.s("notes"), Font::Bold));
        for l in wrap(&v.notes, Font::Regular, 9.0, right - left) {
            tail.push((l, Font::Regular));
        }
    }
    tail.push((words.s("to_accept"), Font::Bold));
    for l in wrap(&words.s("accept_text"), Font::Regular, 9.0, right - left) {
        tail.push((l, Font::Regular));
    }
    for (text, font) in tail {
        if y > PAGE_H - 70.0 {
            pages.push(Page::default());
            p = pages.last_mut().unwrap();
            y = 84.0;
        }
        if font == Font::Bold {
            y += 6.0;
            p.text(left, y, &text, Font::Bold, 8.0);
            y += 13.0;
        } else {
            p.text(left, y, &text, Font::Regular, 9.0);
            y += 11.0;
        }
    }
    footers(&mut pages, &words);
    Ok(Doc { pages, title: format!("{reference} {}", who.client), logo })
}

/// "Q-00012 v2.pdf".
pub fn quote_file_name(q: &Quote, v: &QuoteVersion) -> String {
    format!("{}.pdf", quote_reference(q.number.as_deref(), v.version))
}
