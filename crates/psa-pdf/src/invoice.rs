//! The invoice as the client receives it: our company (as frozen at finalize) and logo, bill
//! to, dates and terms, lines with quantity, price, amount and tax, totals, payments and the
//! balance due, how to pay, the footer. Words, header layout, logo and footer come from the
//! invoice template (#78); with the default template the page is what it always was.

use crate::style::*;
use crate::*;
use psa_core::templates::{PdfKind, PdfTemplate};

/// The invoice with the default template: refused for a draft.
pub fn invoice_pdf(inv: &Invoice, months: &HashMap<Id, i64>, paid: Cents, logo: Option<&[u8]>) -> Result<Vec<u8>, String> {
    invoice_pdf_with(inv, months, paid, 0, logo)
}

/// The same, with what credit notes and credit on account settled (#34) as its own row.
pub fn invoice_pdf_with(inv: &Invoice, months: &HashMap<Id, i64>, paid: Cents, credited: Cents, logo: Option<&[u8]>) -> Result<Vec<u8>, String> {
    invoice_pdf_styled(inv, months, paid, credited, logo, &PdfTemplate::default(), None)
}

/// The invoice through a template. `pay_line` (a card payment link's line) goes under the
/// payment instructions.
pub fn invoice_pdf_styled(inv: &Invoice, months: &HashMap<Id, i64>, paid: Cents, credited: Cents, logo: Option<&[u8]>, t: &PdfTemplate, pay_line: Option<&str>) -> Result<Vec<u8>, String> {
    invoice_doc(inv, months, paid, credited, logo, t, pay_line).map(Doc::pdf)
}

pub fn invoice_doc(inv: &Invoice, months: &HashMap<Id, i64>, paid: Cents, credited: Cents, logo: Option<&[u8]>, t: &PdfTemplate, pay_line: Option<&str>) -> Result<Doc, String> {
    if inv.state != InvoiceState::Finalized {
        return Err("Finalize the invoice before printing it; a draft has no number yet.".into());
    }
    let logo = match logo {
        Some(b) => Some(Image::from_bytes(b)?),
        None => None,
    };
    let number = inv.number.clone().unwrap_or_default();
    let who = &inv.parties;
    let tot = totals(&inv.lines);
    let words = Txt {
        t,
        kind: PdfKind::Invoice,
        v: Values::new()
            .with("company", who.from_name.as_str())
            .with("number", number.as_str())
            .with("client", who.bill_to.as_str())
            .with("total", fmt_money(tot.total))
            .with("balance", fmt_money((tot.total - paid - credited).max(0)))
            .with("due_date", long_date(&inv.due_on)),
    };
    let (left, right) = (LEFT, RIGHT);
    let mut pages = vec![Page::default()];
    let mut p = pages.last_mut().unwrap();

    // Our company at the top, with the logo; the title and the number.
    let head = Head { name: &who.from_name, address: &who.from_address, phone: &who.from_phone, email: &who.from_email, tax: &who.from_tax_number };
    header(p, t, logo.as_ref(), &head, &words.s("title"), &number);

    p.text(left, 160.0, &words.s("bill_to"), Font::Bold, 8.0);
    p.text(left, 176.0, &fit(&who.bill_to, Font::Bold, 12.0, 280.0), Font::Bold, 12.0);
    let issued = inv.issued_on.as_deref().and_then(|x| parse_date(x).ok());
    let due = inv.due_on.as_deref().and_then(|x| parse_date(x).ok());
    let terms = match (issued, due) {
        (Some(a), Some(b)) => fmt_terms((b - a).num_days()),
        _ => String::new(),
    };
    let period = match (parse_date(&inv.period_start), parse_date(&inv.period_end)) {
        (Ok(s), Ok(e)) => fmt_period(&Period { start: s, end: e.succ_opt().unwrap_or(e) }),
        _ => String::new(),
    };
    let info = [(words.s("invoice_date"), long_date(&inv.issued_on)), (words.s("terms"), terms), (words.s("due_date"), long_date(&inv.due_on)), (words.s("period"), period)];
    for (i, (k, v)) in info.iter().enumerate() {
        let y = 160.0 + i as f32 * 16.0;
        p.text(340.0, y, k, Font::Regular, 9.5);
        p.text_right(right, y, v, Font::Bold, 9.5);
    }

    // Lines: description, quantity, price, amount, tax.
    let (qty_r, price_r, amount_r, tax_r) = (right - 220.0, right - 140.0, right - 62.0, right - 6.0);
    let (h_desc, h_qty, h_price, h_amount, h_tax) = (words.s("description"), words.s("quantity"), words.s("price"), words.s("amount"), words.s("tax"));
    let head_row = |p: &mut Page, y: f32| {
        table_head(p, t, y);
        p.text(left + 6.0, y, &h_desc, Font::Bold, 8.0);
        p.text_right(qty_r, y, &h_qty, Font::Bold, 8.0);
        p.text_right(price_r, y, &h_price, Font::Bold, 8.0);
        p.text_right(amount_r, y, &h_amount, Font::Bold, 8.0);
        p.text_right(tax_r, y, &h_tax, Font::Bold, 8.0);
    };
    let head_y = 248.0;
    head_row(p, head_y);
    let mut y = head_y + 22.0;
    let desc_w = qty_r - 70.0 - left - 6.0;
    for l in &inv.lines {
        if y > PAGE_H - 170.0 {
            pages.push(Page::default());
            p = pages.last_mut().unwrap();
            p.text(left, 54.0, &words.s("continued"), Font::Regular, 9.0);
            head_row(p, 84.0);
            y = 106.0;
        }
        p.text(left + 6.0, y, &fit(&l.description, Font::Regular, 10.0, desc_w), Font::Regular, 10.0);
        p.text_right(qty_r, y, &l.quantity_for(months.get(&l.id).copied().unwrap_or(1)), Font::Regular, 10.0);
        p.text_right(price_r, y, &l.price_text(), Font::Regular, 10.0);
        p.text_right(amount_r, y, &fmt_money(l.amount), Font::Regular, 10.0);
        p.text_right(tax_r, y, &fmt_money(l.tax), Font::Regular, 10.0);
        p.line(left, y + 7.0, right, y + 7.0, 0.4, 0.85);
        y += 20.0;
    }

    // Totals: subtotal, tax, total, payments, balance due.
    let tax_label = if inv.tax_region.is_empty() { words.s("tax") } else { words.with(&[("region", inv.tax_region.clone()), ("rate", fmt_percent(inv.tax_rate_ppm))], "tax_line") };
    let mut rows: Vec<(String, Cents, bool)> = vec![(words.s("subtotal"), tot.subtotal, false), (tax_label, tot.tax, false), (words.s("total"), tot.total, false)];
    if paid != 0 {
        rows.push((words.s("paid"), -paid, false));
    }
    if credited != 0 {
        rows.push((words.s("credited"), -credited, false));
    }
    rows.push((words.s("balance_due"), (tot.total - paid - credited).max(0), true));
    if y + rows.len() as f32 * 17.0 + 20.0 > PAGE_H - 70.0 {
        pages.push(Page::default());
        p = pages.last_mut().unwrap();
        y = 84.0;
    }
    y += 10.0;
    for (k, v, strong) in rows {
        let font = if strong { Font::Bold } else { Font::Regular };
        let size = if strong { 12.0 } else { 10.0 };
        if strong {
            p.line(330.0, y - 12.0, right, y - 12.0, 0.75, 0.3);
            y += 4.0;
        }
        p.text(330.0, y, &fit(&k, font, size, 160.0), font, size);
        p.text_right(right - 6.0, y, &fmt_money(v), font, size);
        y += 17.0;
    }
    // How to pay: the template's text when it has one, else the company's from Settings; a card
    // payment link goes under it.
    let own = words.s("payment_instructions");
    let mut pay = if own.trim().is_empty() { who.payment_instructions.clone() } else { own };
    if let Some(l) = pay_line {
        pay = format!("{}{}{l}", pay.trim_end(), if pay.trim().is_empty() { "" } else { "\n" });
    }
    if !pay.trim().is_empty() {
        let lines = wrap(&pay, Font::Regular, 9.0, right - left);
        if y + 20.0 + lines.len() as f32 * 11.0 > PAGE_H - 70.0 {
            pages.push(Page::default());
            p = pages.last_mut().unwrap();
            y = 84.0;
        }
        y += 14.0;
        p.text(left, y, &words.s("how_to_pay"), Font::Bold, 8.0);
        y += 14.0;
        for line in lines {
            p.text(left, y, &line, Font::Regular, 9.0);
            y += 11.0;
        }
    }
    footers(&mut pages, &words);
    Ok(Doc { pages, title: format!("{number} {}", who.bill_to), logo })
}

/// The file name an invoice is saved under: its number, "INV-00001.pdf".
pub fn invoice_file_name(inv: &Invoice) -> Option<String> {
    inv.number.as_ref().map(|n| format!("{n}.pdf"))
}
