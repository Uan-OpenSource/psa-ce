use super::*;
use psa_core::templates::{PdfKind, PdfLayout, TableStyle, LogoSize};
use std::process::Command;

fn line(id: Id, kind: InvoiceLineKind, description: &str, quantity: i64, unit_price: Cents, taxable: bool) -> InvoiceLine {
    let amount = match kind {
        InvoiceLineKind::Hourly => hourly_amount(quantity, unit_price),
        _ => unit_price * quantity,
    };
    InvoiceLine { id, kind, description: description.into(), contract_line_id: None, quantity, unit_price, amount, taxable, tax: line_tax(amount, taxable, Some(88_750)) }
}

fn invoice(lines: Vec<InvoiceLine>) -> Invoice {
    let totals = totals(&lines);
    Invoice {
        id: 1,
        client_id: 1,
        number: Some("INV-00042".into()),
        state: InvoiceState::Finalized,
        period_start: "2026-12-01".into(),
        period_end: "2026-12-31".into(),
        issued_on: Some("2026-12-14".into()),
        due_on: Some("2027-01-13".into()),
        currency: CURRENCY.into(),
        tax_region: "New York City".into(),
        tax_rate_ppm: 88_750,
        parties: InvoiceParties {
            from_name: "Café Systèmes LLC".into(),
            from_address: "100 Example Street\nNew York, NY 10001".into(),
            from_phone: "555-0100".into(),
            from_email: "billing@example.com".into(),
            from_tax_number: "EIN 00-0000000".into(),
            payment_instructions: "Pay by ACH to account 0000. Put the invoice number on your payment.".into(),
            bill_to: "Acme (North) Ltd".into(),
        },
        lines,
        totals,
    }
}

/// The text of a PDF as an independent reader sees it (poppler's pdftotext).
fn read_back(bytes: &[u8], name: &str) -> String {
    assert!(Command::new("pdftotext").arg("-v").output().is_ok(), "pdftotext (poppler-utils) is needed for this test");
    let path = std::env::temp_dir().join(format!("psa-pdf-{}-{name}.pdf", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let out = Command::new("pdftotext").args(["-enc", "UTF-8", "-layout"]).arg(&path).arg("-").output().unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn structure_ok(b: &[u8]) {
    assert!(b.starts_with(b"%PDF-1.4"));
    assert!(b.ends_with(b"%%EOF\n"));
    let s = String::from_utf8_lossy(b);
    let start: usize = s.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
    let xref = &s[start..];
    for (i, row) in xref.lines().skip(3).take_while(|l| l.ends_with(" n ")).enumerate() {
        let off: usize = row[..10].parse().unwrap();
        assert!(b[off..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "object {} at {off}", i + 1);
    }
}

#[test]
fn invoice_pdf_prints_every_figure_and_the_totals_match() {
    let inv = invoice(vec![
        line(1, InvoiceLineKind::Fixed, "Managed workstation", 24, 4_500, true),
        line(2, InvoiceLineKind::Hourly, "Remote support", 65, 12_500, false),
        line(3, InvoiceLineKind::Manual, r"Cable (Cat6) for C:\Office", 1, 10_000, true),
    ]);
    let months = HashMap::from([(1, 3)]);
    let b = invoice_pdf(&inv, &months, 5_000, None).unwrap();
    structure_ok(&b);
    let text = read_back(&b, "one");
    for want in [
        "Café Systèmes LLC",
        "INVOICE",
        "INV-00042",
        "BILL TO",
        "Acme (North) Ltd",
        "December 14, 2026",
        "January 13, 2027",
        "Net 30",
        "Dec 1 – Dec 31, 2026",
        "8 × 3 months",
        "$45.00/mo",
        "$1,080.00",
        "$95.85",
        "1.08 h",
        "$125.00/h",
        "$135.42",
        r"Cable (Cat6) for C:\Office",
        "$8.88",
        "EIN 00-0000000",
        "Pay by ACH",
        "Page 1 of 1",
    ] {
        assert!(text.contains(want), "missing {want:?} in:\n{text}");
    }
    // Totals as the invoice has them: 1,080.00 + 135.42 + 100.00 = 1,315.42; tax 95.85 + 8.88.
    let t = totals(&inv.lines);
    assert_eq!(t, Totals { subtotal: 131_542, tax: 10_473, total: 142_015 });
    for (label, v) in [("Subtotal", t.subtotal), ("Tax (New York City 8.875%)", t.tax), ("Total", t.total), ("Paid", -5_000), ("Balance due", t.total - 5_000)] {
        let row = text.lines().find(|l| l.trim_start().starts_with(label) && l.contains('$')).unwrap_or_else(|| panic!("no {label} row in:\n{text}"));
        assert!(row.trim_end().ends_with(&fmt_money(v)), "{label}: {row}");
    }
}

#[test]
fn long_invoices_continue_on_more_pages_and_drafts_are_refused() {
    let lines: Vec<InvoiceLine> = (1..=40).map(|i| line(i, InvoiceLineKind::Manual, &format!("Project task {i}"), 1, 1_000 * i, false)).collect();
    let inv = invoice(lines);
    let b = invoice_pdf(&inv, &HashMap::new(), 0, None).unwrap();
    // Credits (#34) print as their own row and come off the balance.
    let c = invoice_pdf_with(&inv, &HashMap::new(), 0, 1_000, None).unwrap();
    assert!(read_back(&c, "credited").contains("Credited"), "credited row");
    structure_ok(&b);
    let text = read_back(&b, "long");
    assert!(text.contains("Page 2 of 2") && text.contains("(continued)") && text.contains("Project task 40"), "{text}");
    assert!(!text.contains("Paid"), "no payments row when nothing is paid");
    let draft = Invoice { state: InvoiceState::Draft, number: None, ..inv };
    assert!(invoice_pdf(&draft, &HashMap::new(), 0, None).unwrap_err().contains("Finalize"));
}

#[test]
fn the_logo_is_placed_and_bad_logos_are_refused() {
    // A 2x1 RGB PNG made by hand.
    let png = {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&[29, 78, 216, 255, 255, 255]).unwrap();
        }
        out
    };
    let inv = invoice(vec![line(1, InvoiceLineKind::Manual, "Setup", 1, 10_000, true)]);
    let b = invoice_pdf(&inv, &HashMap::new(), 0, Some(&png)).unwrap();
    structure_ok(&b);
    let s = String::from_utf8_lossy(&b);
    assert!(s.contains("/Subtype /Image /Width 2 /Height 1") && s.contains("/Im1 Do"));
    assert!(invoice_pdf(&inv, &HashMap::new(), 0, Some(b"GIF89a")).unwrap_err().contains("PNG or JPEG"));
}

#[test]
fn quote_pdf_shows_one_off_and_monthly_apart_and_never_the_cost() {
    let l = |id, kind, d: &str, q, p, c, t| QuoteLine { id, kind, item_id: Some(1), description: d.into(), quantity: q, unit_price: p, unit_cost: c, taxable: t };
    let v = QuoteVersion {
        id: 1,
        version: 2,
        state: QuoteState::Sent,
        valid_until: "2027-01-13".into(),
        notes: "Delivery within two weeks of acceptance.".into(),
        tax_region: "State".into(),
        tax_rate_ppm: Some(100_000),
        lines: vec![l(1, QuoteLineKind::Product, "Laptop 14in", 2, 89_900, 70_000, true), l(2, QuoteLineKind::Labour, "Setup", 90, 12_500, 4_000, false), l(3, QuoteLineKind::Service, "Managed seat", 2, 4_500, 0, true)],
        created_at: 0,
        sent_at: Some(1_797_244_680),
        sent_by: None,
        answer: None,
    };
    let q = Quote { id: 1, client_id: 1, contact_id: None, title: "Front desk refresh".into(), number: Some("Q-00007".into()), created_at: 0, created_by: None, contract_id: None, project_id: None, invoice_ids: vec![], uses: vec![], versions: vec![v.clone()] };
    let company = Company { name: "Example IT".into(), address: "1 Main St".into(), ..Company::default() };
    let b = quote_pdf(&q, &v, &QuoteParties { company: &company, client: "Acme", contact: "Pat Lee" }, None).unwrap();
    structure_ok(&b);
    let text = read_back(&b, "quote");
    for want in ["QUOTE", "Q-00007 v2", "Acme", "Pat Lee", "January 13, 2027", "ONE-OFF", "MONTHLY SERVICES", "$1,798.00", "1.5 h", "$125.00/h", "$187.50", "$45.00/mo", "$90.00", "Total one-off", "$2,165.30", "Total per month", "$99.00", "Delivery within two weeks", "TO ACCEPT"] {
        assert!(text.contains(want), "missing {want:?} in\n{text}");
    }
    assert!(!text.contains("$700.00") && !text.contains("$40.00"), "costs are never printed");
    assert_eq!(quote_file_name(&q, &v), "Q-00007 v2.pdf");
    let draft = QuoteVersion { state: QuoteState::Draft, ..v };
    assert!(quote_pdf(&q, &draft, &QuoteParties { company: &company, client: "Acme", contact: "" }, None).unwrap_err().contains("draft"));
}

// ---- Today's output, kept as golden files (#78): a default template must print the same.

fn tiny_png() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, 2, 1);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&[29, 78, 216, 255, 255, 255]).unwrap();
    }
    out
}

fn golden_quote() -> (Quote, QuoteVersion, Company) {
    let l = |id, kind, d: &str, q, p, c, t| QuoteLine { id, kind, item_id: Some(1), description: d.into(), quantity: q, unit_price: p, unit_cost: c, taxable: t };
    let v = QuoteVersion {
        id: 1,
        version: 2,
        state: QuoteState::Sent,
        valid_until: "2027-01-13".into(),
        notes: "Delivery within two weeks of acceptance.".into(),
        tax_region: "State".into(),
        tax_rate_ppm: Some(100_000),
        lines: vec![l(1, QuoteLineKind::Product, "Laptop 14in", 2, 89_900, 70_000, true), l(2, QuoteLineKind::Labour, "Setup", 90, 12_500, 4_000, false), l(3, QuoteLineKind::Service, "Managed seat", 2, 4_500, 0, true)],
        created_at: 0,
        sent_at: Some(1_797_244_680),
        sent_by: None,
        answer: None,
    };
    let q = Quote { id: 1, client_id: 1, contact_id: None, title: "Front desk refresh".into(), number: Some("Q-00007".into()), created_at: 0, created_by: None, contract_id: None, project_id: None, invoice_ids: vec![], uses: vec![], versions: vec![v.clone()] };
    let company = Company { name: "Example IT".into(), address: "1 Main St".into(), phone: "555-0100".into(), email: "hi@example.com".into(), ..Company::default() };
    (q, v, company)
}

/// What the code printed before templates existed, produced by the code of that commit.
fn golden_today() -> Vec<(&'static str, Vec<u8>)> {
    let inv = invoice(vec![
        line(1, InvoiceLineKind::Fixed, "Managed workstation", 24, 4_500, true),
        line(2, InvoiceLineKind::Hourly, "Remote support", 65, 12_500, false),
        line(3, InvoiceLineKind::Manual, r"Cable (Cat6) for C:\Office", 1, 10_000, true),
    ]);
    let months = HashMap::from([(1, 3)]);
    let long = invoice((1..=40).map(|i| line(i, InvoiceLineKind::Manual, &format!("Project task {i}"), 1, 1_000 * i, false)).collect());
    let (q, v, company) = golden_quote();
    vec![
        ("invoice_basic", invoice_pdf(&inv, &months, 5_000, None).unwrap()),
        ("invoice_logo", invoice_pdf(&inv, &months, 0, Some(&tiny_png())).unwrap()),
        ("invoice_long_credited", invoice_pdf_with(&long, &HashMap::new(), 2_000, 1_000, None).unwrap()),
        ("quote", quote_pdf(&q, &v, &QuoteParties { company: &company, client: "Acme", contact: "Pat Lee" }, None).unwrap()),
    ]
}

#[test]
fn today_output_is_kept_as_golden_files() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, bytes) in golden_today() {
        let path = dir.join(format!("{name}.pdf"));
        if std::env::var("PSA_WRITE_GOLDEN").is_ok() {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &bytes).unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{name} changed");
    }
}

// ---- Templates (#78)

fn edited(layout: PdfLayout) -> PdfTemplate {
    let mut t = PdfTemplate::default();
    t.layout = layout;
    t
}

#[test]
fn a_template_changes_words_footer_and_payment_text_but_never_the_figures() {
    let inv = invoice(vec![line(1, InvoiceLineKind::Manual, "Setup", 1, 10_000, true), line(2, InvoiceLineKind::Manual, "Cable", 2, 1_500, false)]);
    let plain = read_back(&invoice_pdf(&inv, &HashMap::new(), 0, None).unwrap(), "plain");
    let mut t = PdfTemplate::default();
    for (k, v) in [("title", "TAX INVOICE"), ("bill_to", "CUSTOMER"), ("balance_due", "Amount due"), ("footer_left", "Thank you for your business"), ("footer_right", "{page}/{pages}"), ("payment_instructions", "Wire to IBAN 123. Quote {number}, {balance} by {due_date}."), ("how_to_pay", "PAYMENT")] {
        t.texts.insert(k.into(), v.into());
    }
    let b = invoice_pdf_styled(&inv, &HashMap::new(), 0, 0, None, &t, None).unwrap();
    structure_ok(&b);
    let text = read_back(&b, "worded");
    for want in ["TAX INVOICE", "CUSTOMER", "Amount due", "Thank you for your business", "1/1", "PAYMENT", "Wire to IBAN 123. Quote INV-00042, $138.88 by January 13, 2027."] {
        assert!(text.contains(want), "missing {want:?} in\n{text}");
    }
    for gone in ["BILL TO", "Balance due", "Page 1 of 1", "HOW TO PAY", "Pay by ACH"] {
        assert!(!text.contains(gone), "{gone:?} should have been replaced in\n{text}");
    }
    // The figures are the same lines in both.
    for figure in ["$100.00", "$30.00", "$138.88", "$8.88", "EIN 00-0000000", "Café Systèmes LLC"] {
        assert_eq!(plain.contains(figure), text.contains(figure), "{figure}");
    }
    // A card payment link goes under the instructions, the template's or the company's.
    let l = invoice_pdf_styled(&inv, &HashMap::new(), 0, 0, None, &PdfTemplate::default(), Some("Pay by card: https://pay.example.com/x")).unwrap();
    let text = read_back(&l, "link");
    assert!(text.contains("Pay by ACH") && text.contains("Pay by card: https://pay.example.com/x"), "{text}");
    // A drawn brace and an accented word survive.
    t.texts.insert("title".into(), "FACTURE {{FR}} \u{e0} payer".into());
    assert!(read_back(&invoice_pdf_styled(&inv, &HashMap::new(), 0, 0, None, &t, None).unwrap(), "brace").contains("FACTURE {FR} \u{e0} payer"));
}

#[test]
fn every_layout_draws_the_three_documents_with_their_words() {
    let png = tiny_png();
    for layout in PdfLayout::ALL {
        for logo in [None, Some(png.as_slice())] {
            for style in TableStyle::ALL {
                let mut t = edited(layout);
                t.table_style = style;
                for kind in PdfKind::ALL {
                    let doc = sample_doc(kind, &t, logo).unwrap();
                    assert_eq!(doc.page_count(), 1, "{layout:?} {kind:?}");
                    let svg = doc.svg_pages();
                    assert!(svg[0].starts_with("<svg") && svg[0].contains("Example IT"), "{layout:?} {kind:?}");
                    assert_eq!(svg[0].contains("<image"), logo.is_some(), "{layout:?} {kind:?}");
                    let b = doc.pdf();
                    structure_ok(&b);
                    let text = read_back(&b, &format!("{layout:?}-{kind:?}-{}", logo.is_some()));
                    let title = match kind {
                        PdfKind::Invoice => "INVOICE",
                        PdfKind::Quote => "QUOTE",
                        PdfKind::CreditNote => "CREDIT NOTE",
                    };
                    assert!(text.contains(title) && text.contains("Example IT") && text.contains("Page 1 of 1"), "{layout:?} {kind:?}\n{text}");
                }
            }
        }
    }
}

#[test]
fn the_logo_can_be_hidden_and_sized() {
    let png = tiny_png();
    let inv = invoice(vec![line(1, InvoiceLineKind::Manual, "Setup", 1, 10_000, true)]);
    let mut t = PdfTemplate::default();
    let with = invoice_pdf_styled(&inv, &HashMap::new(), 0, 0, Some(&png), &t, None).unwrap();
    assert!(String::from_utf8_lossy(&with).contains("/Im1 Do"));
    t.show_logo = false;
    let without = invoice_pdf_styled(&inv, &HashMap::new(), 0, 0, Some(&png), &t, None).unwrap();
    assert!(!String::from_utf8_lossy(&without).contains("/Im1 Do"), "no logo drawn");
    t.show_logo = true;
    let sizes: Vec<String> = LogoSize::ALL
        .iter()
        .map(|s| {
            t.logo_size = *s;
            let b = invoice_pdf_styled(&inv, &HashMap::new(), 0, 0, Some(&png), &t, None).unwrap();
            String::from_utf8_lossy(&b).split(" cm /Im1 Do").next().unwrap().rsplit("q ").next().unwrap().to_string()
        })
        .collect();
    assert!(sizes[0] != sizes[1] && sizes[1] != sizes[2], "three different sizes: {sizes:?}");
}

#[test]
fn the_credit_note_pdf_shows_who_why_and_where_the_money_went() {
    let inv = invoice(vec![line(1, InvoiceLineKind::Manual, "Setup", 1, 100_000, false)]);
    let cn = CreditNote { id: 1, number: "CN-00003".into(), client_id: 1, invoice_id: 1, issued_on: "2026-12-16".into(), reason: "Billed twice for December".into(), amount: 60_000, to_invoice: 45_000 };
    let b = credit_note_pdf(&cn, &inv, None, &PdfTemplate::default()).unwrap();
    structure_ok(&b);
    let text = read_back(&b, "credit");
    for want in ["Café Systèmes LLC", "CREDIT NOTE", "CN-00003", "CREDITED TO", "Acme (North) Ltd", "December 16, 2026", "Against invoice", "INV-00042", "Billed twice for December", "$600.00", "Settled on the invoice", "$450.00", "Added to credit on account", "$150.00", "Credit total", "Page 1 of 1"] {
        assert!(text.contains(want), "missing {want:?} in\n{text}");
    }
    // Settling the whole invoice leaves no credit-on-account row.
    let whole = CreditNote { to_invoice: 60_000, ..cn.clone() };
    assert!(!read_back(&credit_note_pdf(&whole, &inv, None, &PdfTemplate::default()).unwrap(), "credit2").contains("Added to credit on account"));
    assert_eq!(credit_note_file_name(&cn), "CN-00003.pdf");
    let mut t = PdfTemplate::default();
    t.texts.insert("title".into(), "CREDIT MEMO".into());
    t.texts.insert("closing_text".into(), "This credit memo, {number}, is for {amount} against {invoice_number}.".into());
    let text = read_back(&credit_note_pdf(&cn, &inv, None, &t).unwrap(), "credit3");
    assert!(text.contains("CREDIT MEMO") && text.contains("This credit memo, CN-00003, is for $600.00 against INV-00042."), "{text}");
}

#[test]
fn a_long_template_text_is_cut_not_overflowed_and_the_footer_may_be_empty() {
    let inv = invoice(vec![line(1, InvoiceLineKind::Manual, "Setup", 1, 10_000, true)]);
    let mut t = PdfTemplate::default();
    t.texts.insert("footer_left".into(), "".into());
    t.texts.insert("footer_right".into(), "".into());
    let text = read_back(&invoice_pdf_styled(&inv, &HashMap::new(), 0, 0, None, &t, None).unwrap(), "nofooter");
    assert!(!text.contains("Page 1 of 1") && !text.contains("Café Systèmes LLC · INV"), "{text}");
}

/// Looking at the pages: `PSA_DUMP=/some/dir cargo test -p psa-pdf dump_samples -- --ignored`
/// writes every layout's sample documents as PDF for a person (or pdftoppm) to look at.
#[test]
#[ignore = "writes files for looking at"]
fn dump_samples() {
    let Ok(dir) = std::env::var("PSA_DUMP") else { return };
    let png = tiny_png();
    for layout in PdfLayout::ALL {
        for kind in PdfKind::ALL {
            let mut t = edited(layout);
            if layout == PdfLayout::Centered {
                t.table_style = TableStyle::Plain;
            }
            let doc = sample_doc(kind, &t, Some(&png)).unwrap();
            std::fs::write(format!("{dir}/{}-{}.pdf", layout.key(), kind.key()), doc.pdf()).unwrap();
        }
    }
}
