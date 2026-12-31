//! The credit note as the client receives it (#78, the PDF part of #83): our company and logo as
//! on the invoice it credits, the client, the credit note's number and date, the invoice credited
//! and why, the amount, and how much of it settled the invoice and how much went to credit on
//! account. Words, header layout, logo and footer come from the credit note template.

use crate::style::*;
use crate::*;
use psa_core::templates::{PdfKind, PdfTemplate};

/// The credit note through a template. `invoice` is the one it credits (its company and client as
/// frozen when it was finalized).
pub fn credit_note_doc(cn: &CreditNote, invoice: &Invoice, logo: Option<&[u8]>, t: &PdfTemplate) -> Result<Doc, String> {
    let logo = match logo {
        Some(b) => Some(Image::from_bytes(b)?),
        None => None,
    };
    let who = &invoice.parties;
    let invoice_number = invoice.number.clone().unwrap_or_default();
    let words = Txt {
        t,
        kind: PdfKind::CreditNote,
        v: Values::new().with("company", who.from_name.as_str()).with("number", cn.number.as_str()).with("client", who.bill_to.as_str()).with("amount", fmt_money(cn.amount)).with("invoice_number", invoice_number.as_str()),
    };
    let (left, right) = (LEFT, RIGHT);
    let mut pages = vec![Page::default()];
    let p = pages.last_mut().unwrap();
    let head = Head { name: &who.from_name, address: &who.from_address, phone: &who.from_phone, email: &who.from_email, tax: &who.from_tax_number };
    header(p, t, logo.as_ref(), &head, &words.s("title"), &cn.number);

    p.text(left, 160.0, &words.s("credited_to"), Font::Bold, 8.0);
    p.text(left, 176.0, &fit(&who.bill_to, Font::Bold, 12.0, 280.0), Font::Bold, 12.0);
    let info = [(words.s("credit_date"), long_date(&Some(cn.issued_on.clone()))), (words.s("against"), invoice_number.clone())];
    for (i, (k, v)) in info.iter().enumerate() {
        let y = 160.0 + i as f32 * 16.0;
        p.text(340.0, y, k, Font::Regular, 9.5);
        p.text_right(right, y, &fit(v, Font::Bold, 9.5, 150.0), Font::Bold, 9.5);
    }

    // One row: why, and the amount.
    let (amount_r, head_y) = (right - 6.0, 248.0);
    table_head(p, t, head_y);
    p.text(left + 6.0, head_y, &words.s("description"), Font::Bold, 8.0);
    p.text_right(amount_r, head_y, &words.s("amount"), Font::Bold, 8.0);
    let mut y = head_y + 22.0;
    let label = format!("{} {}: {}", words.s("against"), invoice_number, cn.reason.trim());
    let lines = wrap(&label, Font::Regular, 10.0, amount_r - left - 90.0);
    for (i, line) in lines.iter().enumerate() {
        p.text(left + 6.0, y, line, Font::Regular, 10.0);
        if i == 0 {
            p.text_right(amount_r, y, &fmt_money(cn.amount), Font::Regular, 10.0);
        }
        y += 13.0;
    }
    p.line(left, y - 3.0, right, y - 3.0, 0.4, 0.85);
    y += 14.0;

    // How it was used.
    let rest = cn.amount - cn.to_invoice;
    let mut rows: Vec<(String, Cents, bool)> = vec![];
    if cn.to_invoice > 0 {
        rows.push((words.s("to_invoice"), cn.to_invoice, false));
    }
    if rest > 0 {
        rows.push((words.s("to_account"), rest, false));
    }
    rows.push((words.s("credit_total"), cn.amount, true));
    for (k, v, strong) in rows {
        let font = if strong { Font::Bold } else { Font::Regular };
        let size = if strong { 12.0 } else { 10.0 };
        if strong {
            p.line(300.0, y - 12.0, right, y - 12.0, 0.75, 0.3);
            y += 4.0;
        }
        p.text(300.0, y, &fit(&k, font, size, 190.0), font, size);
        p.text_right(right - 6.0, y, &fmt_money(v), font, size);
        y += 17.0;
    }
    let closing = words.s("closing_text");
    if !closing.trim().is_empty() {
        y += 14.0;
        for line in wrap(&closing, Font::Regular, 9.0, right - left) {
            p.text(left, y, &line, Font::Regular, 9.0);
            y += 11.0;
        }
    }
    footers(&mut pages, &words);
    Ok(Doc { pages, title: format!("{} {}", cn.number, who.bill_to), logo })
}

pub fn credit_note_pdf(cn: &CreditNote, invoice: &Invoice, logo: Option<&[u8]>, t: &PdfTemplate) -> Result<Vec<u8>, String> {
    credit_note_doc(cn, invoice, logo, t).map(Doc::pdf)
}

/// "CN-00003.pdf".
pub fn credit_note_file_name(cn: &CreditNote) -> String {
    format!("{}.pdf", cn.number)
}
