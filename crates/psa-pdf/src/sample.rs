//! Example documents for the template preview (#78): made-up figures through the real layout code,
//! so what the preview shows is what a print looks like.

use crate::*;
use psa_core::templates::{PdfKind, PdfTemplate};

fn line(id: Id, kind: InvoiceLineKind, description: &str, quantity: i64, unit_price: Cents, taxable: bool) -> InvoiceLine {
    let amount = match kind {
        InvoiceLineKind::Hourly => hourly_amount(quantity, unit_price),
        _ => unit_price * quantity,
    };
    InvoiceLine { id, kind, description: description.into(), contract_line_id: None, quantity, unit_price, amount, taxable, tax: line_tax(amount, taxable, Some(88_750)) }
}

/// A finalized sample invoice.
pub fn sample_invoice() -> Invoice {
    let lines = vec![
        line(1, InvoiceLineKind::Fixed, "Managed workstation", 24, 4_500, true),
        line(2, InvoiceLineKind::Hourly, "Remote support", 65, 12_500, false),
        line(3, InvoiceLineKind::Manual, "Replacement network cable", 1, 10_000, true),
    ];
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
            from_name: "Example IT".into(),
            from_address: "100 Example Street\nNew York, NY 10001".into(),
            from_phone: "555-0100".into(),
            from_email: "billing@example.com".into(),
            from_tax_number: "EIN 00-0000000".into(),
            payment_instructions: "Pay by ACH to account 000000000. Put the invoice number on your payment.".into(),
            bill_to: "Acme Ltd".into(),
        },
        totals: totals(&lines),
        lines,
    }
}

fn sample_company() -> Company {
    Company { name: "Example IT".into(), address: "100 Example Street\nNew York, NY 10001".into(), phone: "555-0100".into(), email: "billing@example.com".into(), tax_number: "EIN 00-0000000".into(), ..Company::default() }
}

/// What the preview draws for a PDF template: the sample invoice, quote or credit note. The
/// company's own logo is used when it has one.
pub fn sample_doc(kind: PdfKind, t: &PdfTemplate, logo: Option<&[u8]>) -> Result<Doc, String> {
    match kind {
        PdfKind::Invoice => {
            let months = HashMap::from([(1, 3)]);
            invoice_doc(&sample_invoice(), &months, 5_000, 0, logo, t, None)
        }
        PdfKind::Quote => {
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
            quote_doc(&q, &v, &QuoteParties { company: &sample_company(), client: "Acme Ltd", contact: "Pat Lee" }, logo, t)
        }
        PdfKind::CreditNote => {
            let cn = CreditNote { id: 1, number: "CN-00003".into(), client_id: 1, invoice_id: 1, issued_on: "2026-12-16".into(), reason: "Billed twice for the December managed workstations".into(), amount: 60_000, to_invoice: 45_000 };
            credit_note_doc(&cn, &sample_invoice(), logo, t)
        }
    }
}
