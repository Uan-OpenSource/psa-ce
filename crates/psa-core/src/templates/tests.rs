//! The default templates print what the fixed code printed before (#78): the old functions are
//! kept here as they were, and every default must equal them over many inputs.

use super::*;
use crate::{fmt_money, QuoteTotals, SCORE_WORDS};

fn legacy_invoice(company: &str, client: &str, number: &str, total: i64, due: &str, contact: &str) -> (String, String) {
    let hello = if contact.trim().is_empty() { format!("Hello {client},") } else { format!("Hello {},", contact.trim()) };
    (format!("Invoice {number} from {company}"), format!("{hello}\n\nPlease find invoice {number} for {} attached, due {due}.\n\nThank you,\n{company}\n", fmt_money(total)))
}

fn legacy_with_pay_line(body: &str, line: &str) -> String {
    match body.rfind("\n\nThank you") {
        Some(i) => format!("{}\n\n{line}{}", &body[..i], &body[i..]),
        None => format!("{}\n\n{line}\n", body.trim_end()),
    }
}

fn legacy_reminder(company: &str, number: &str, balance: i64, due: &str, overdue: bool) -> (String, String) {
    let when = if overdue { format!("was due {due}") } else { format!("is due {due}") };
    (
        format!("Reminder: invoice {number} from {company}"),
        format!("Hello,\n\nA friendly reminder that invoice {number} {when}; {} is still open. A copy is attached.\n\nIf you have already paid, thank you, and please ignore this email.\n\n{company}\n", fmt_money(balance)),
    )
}

fn legacy_reply(company: &str, reference: &str, title: &str, body: &str, by: &str) -> (String, String) {
    let sign = if by.trim().is_empty() { company.to_string() } else { format!("{}\n{company}", by.trim()) };
    (format!("[{reference}] {title}"), format!("{}\n\n{sign}\n", body.trim()))
}

fn legacy_mailto(addr: &str, subject: &str) -> String {
    let mut enc = String::new();
    for b in subject.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => enc.push(b as char),
            _ => enc.push_str(&format!("%{b:02X}")),
        }
    }
    format!("mailto:{addr}?subject={enc}")
}

fn legacy_survey(company: &str, contact: &str, reference: &str, title: &str, reply_to: &str) -> (String, String) {
    let from = if company.trim().is_empty() { "us" } else { company.trim() };
    let hello = match contact.split_whitespace().next() {
        Some(first) => format!("Hello {first},"),
        None => "Hello,".to_string(),
    };
    let mut body = format!("{hello}\n\nWe have resolved {reference}: {title}.\nHow did we do? Click one score below; it opens an email to us, which you can send as it is or with a comment.\n\n");
    for n in (1..=5).rev() {
        body.push_str(&format!("{n} - {}: {}\n", SCORE_WORDS[(n - 1) as usize], legacy_mailto(reply_to, &crate::survey_subject(n, reference))));
    }
    body.push_str(&format!("\nOr reply to this email with the subject \"Rating N [{reference}]\", N from 1 (very poor) to 5 (excellent).\n\nThank you,\n{from}\n"));
    (format!("How did we do on {reference}?"), body)
}

fn legacy_quote(company: &str, reference: &str, title: &str, t: &QuoteTotals, valid_until: &str, contact: &str) -> (String, String) {
    let from = if company.trim().is_empty() { "us" } else { company.trim() };
    let hello = if contact.trim().is_empty() { "Hello,".to_string() } else { format!("Hello {},", contact.trim().split_whitespace().next().unwrap_or("")) };
    let mut sums = vec![];
    if t.one_off > 0 {
        sums.push(format!("one-off {} (with tax {})", fmt_money(t.one_off + t.one_off_tax), fmt_money(t.one_off_tax)));
    }
    if t.monthly > 0 {
        sums.push(format!("then {} a month (with tax {})", fmt_money(t.monthly + t.monthly_tax), fmt_money(t.monthly_tax)));
    }
    let body = format!(
        "{hello}\n\nPlease find our quote {reference} for {title} attached{}.\nIt is valid until {valid_until}. To accept it, reply to this email or call us quoting {reference}.\n\nThank you,\n{from}\n",
        if sums.is_empty() { String::new() } else { format!(": {}", sums.join(", ")) }
    );
    (format!("Quote {reference} from {from}: {title}"), body)
}

fn same(label: &str, got: &MailRendered, want: (String, String)) {
    assert_eq!((got.subject.as_str(), got.body.as_str()), (want.0.as_str(), want.1.as_str()), "{label}");
}

const COMPANIES: [&str; 3] = ["Example IT", "Café Systèmes {LLC}", ""];
const CONTACTS: [&str; 4] = ["", "Pat Doe", "  Zoë  Lee ", "Cher"];

#[test]
fn default_invoice_reminder_reply_emails_equal_the_old_texts() {
    for company in COMPANIES {
        for contact in CONTACTS {
            let t = default_mail(MailTemplateKind::Invoice);
            same("invoice", &compose_invoice(&t, company, "Acme", "INV-00042", 123_456, "Jan 13, 2027", contact, None), legacy_invoice(company, "Acme", "INV-00042", 123_456, "Jan 13, 2027", contact));
            // With a card payment line, before the sign-off exactly as before.
            let (s, b) = legacy_invoice(company, "Acme", "INV-00042", 123_456, "Jan 13, 2027", contact);
            same("invoice+pay", &compose_invoice(&t, company, "Acme", "INV-00042", 123_456, "Jan 13, 2027", contact, Some("Pay by card: https://pay.example.com/x")), (s, legacy_with_pay_line(&b, "Pay by card: https://pay.example.com/x")));
        }
        for overdue in [true, false] {
            same("reminder", &compose_reminder(&default_mail(MailTemplateKind::Reminder), company, "Acme", "INV-1", 5_000, "Jan 13, 2027", overdue), legacy_reminder(company, "INV-1", 5_000, "Jan 13, 2027", overdue));
        }
        for by in ["", "Robin Tech"] {
            same("reply", &compose_reply(&default_mail(MailTemplateKind::Reply), company, "T-000123", "Printer jam", "  Fixed it.  \n", by), legacy_reply(company, "T-000123", "Printer jam", "  Fixed it.  \n", by));
        }
    }
}

#[test]
fn default_survey_and_quote_emails_equal_the_old_texts() {
    for company in COMPANIES {
        for contact in CONTACTS {
            same("survey", &compose_survey(&default_mail(MailTemplateKind::Survey), company, contact, "T-004821", "Printer \"offline\"", "help@example.com"), legacy_survey(company, contact, "T-004821", "Printer \"offline\"", "help@example.com"));
            for t in [QuoteTotals { one_off: 100_000, one_off_tax: 10_000, monthly: 9_000, monthly_tax: 900, margin: 0 }, QuoteTotals { one_off: 0, one_off_tax: 0, monthly: 9_000, monthly_tax: 0, margin: 0 }, QuoteTotals { one_off: 0, one_off_tax: 0, monthly: 0, monthly_tax: 0, margin: 0 }] {
                same("quote", &compose_quote(&default_mail(MailTemplateKind::Quote), company, "Q-00001", "Laptops", &t, "Jan 13, 2027", contact), legacy_quote(company, "Q-00001", "Laptops", &t, "Jan 13, 2027", contact));
            }
        }
    }
}

#[test]
fn the_escalation_default_equals_the_old_text() {
    let t = default_mail(MailTemplateKind::Escalation);
    let r = render_mail(MailTemplateKind::Escalation, &t, &escalation_values("T-000123", "Printer jam", "response", 70, 74, 133, 180, 1));
    assert_eq!(r.subject, format!("SLA {}%: {} {} ({} target)", 70, "T-000123", "Printer jam", "response"));
    assert_eq!(r.body, format!("{} {} has used {}% of its {} target ({} of {} business minutes).\n\nLevel {} of 3 (70%, 90%, 110%).", "T-000123", "Printer jam", 74, "response", 133, 180, 1));
    assert!(r.missing.is_empty());
}

#[test]
fn every_default_validates_renders_clean_with_its_sample_and_uses_only_its_placeholders() {
    for r in TemplateRef::system().into_iter().chain([TemplateRef::Custom(1)]) {
        let json = default_content(r);
        assert_eq!(validate_content(r, &json).unwrap(), json, "{}", r.key());
        assert_eq!(TemplateRef::parse(&r.key()), Some(r));
        if let Some(kind) = r.mail_kind() {
            let t = default_mail(kind);
            let out = render_mail(kind, &t, &sample_values(kind));
            assert!(out.missing.is_empty(), "{}: {:?}", r.key(), out.missing);
            assert!(!out.subject.contains('{') && !out.body.contains('{'), "{}", r.key());
        }
    }
    assert_eq!(TemplateRef::parse("mail.custom.0"), None);
    assert_eq!(TemplateRef::parse("pdf.nope"), None);
    assert_eq!(TemplateRef::parse("mail"), None);
}

#[test]
fn saving_refuses_unknown_placeholders_and_a_survey_without_its_links() {
    let mut t = default_mail(MailTemplateKind::Invoice);
    t.subject = "Invoice {numbr}".into();
    let e = validate_mail(MailTemplateKind::Invoice, &t).unwrap_err();
    assert!(e.starts_with("The subject: {numbr} is not a placeholder"), "{e}");
    t.subject = "Invoice {number}".into();
    t.body = "Hello {nobody}".into();
    assert!(validate_mail(MailTemplateKind::Invoice, &t).unwrap_err().starts_with("The body: {nobody}"));
    // A placeholder of another template is unknown here.
    t.body = "Total {balance}".into();
    assert!(validate_mail(MailTemplateKind::Invoice, &t).is_err());
    let mut s = default_mail(MailTemplateKind::Survey);
    s.body = "How did we do?".into();
    assert!(validate_mail(MailTemplateKind::Survey, &s).unwrap_err().contains("score_links"));
    assert!(validate_content(TemplateRef::Mail(MailTemplateKind::Invoice), "{\"subject\":\"\",\"body\":\"x\"}").unwrap_err().contains("subject"));
    assert!(validate_content(TemplateRef::Mail(MailTemplateKind::Invoice), "nonsense").is_err());
}

#[test]
fn a_missing_value_prints_empty_and_is_reported_but_an_optional_one_is_not() {
    let t = MailTemplate { subject: "Hi {contact}{pay_block}".into(), body: "{greeting} {total} {due_date}".into() };
    let v = invoice_values("Example IT", "Acme", "INV-1", 1_000, "", "", None);
    let r = render_mail(MailTemplateKind::Invoice, &t, &v);
    assert_eq!(r.subject, "Hi ");
    assert_eq!(r.body, "Hello Acme, $10.00 ");
    assert_eq!(r.missing, vec!["due_date".to_string()], "contact and pay_block are empty by design");
}

#[test]
fn a_card_payment_line_is_never_lost_to_an_edited_body() {
    let t = MailTemplate { subject: "x".into(), body: "Please pay {total}.".into() };
    let v = invoice_values("Example IT", "Acme", "INV-1", 1_000, "Jan 1", "", Some("Pay by card: https://x"));
    let r = render_mail(MailTemplateKind::Invoice, &t, &v);
    assert_eq!(r.body, "Please pay $10.00.\n\nPay by card: https://x\n");
}

#[test]
fn custom_emails_use_ticket_or_invoice_values_and_report_what_does_not_apply() {
    let t = MailTemplate { subject: "About {reference}".into(), body: "{greeting}\n{title} is {status}. Invoice {number}.".into() };
    let f = CustomFacts { company: "Example IT".into(), client: "Acme".into(), contact: "Pat Lee".into(), reference: "T-000123".into(), title: "Printer jam".into(), status: "Open".into(), ..Default::default() };
    let r = render_mail(MailTemplateKind::Custom, &t, &custom_values(&f));
    assert_eq!(r.subject, "About T-000123");
    assert_eq!(r.body, "Hello Pat,\nPrinter jam is Open. Invoice .");
    assert_eq!(r.missing, vec!["number".to_string()]);
}

#[test]
fn the_change_line_names_what_differs() {
    let r = TemplateRef::Mail(MailTemplateKind::Invoice);
    let a = default_content(r);
    let b = validate_content(r, "{\"subject\":\"Bill {number}\",\"body\":\"Pay {total}\"}").unwrap();
    assert_eq!(describe_change(r, &a, &b), "Changed subject and body");
    assert_eq!(describe_change(r, &b, &b), "No change");
    let p = TemplateRef::Pdf(PdfKind::Invoice);
    let mut t = PdfTemplate::default();
    t.layout = PdfLayout::Centered;
    t.texts.insert("title".into(), "TAX INVOICE".into());
    let after = serde_json::to_string(&t).unwrap();
    assert_eq!(describe_change(p, &default_content(p), &after), "Changed layout centered, title");
}

#[test]
fn the_documentation_lists_every_placeholder() {
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/templates.md")).expect("docs/templates.md");
    let mut all: Vec<&str> = vec![];
    for kind in MailTemplateKind::SYSTEM.iter().chain([&MailTemplateKind::Custom]) {
        all.extend(mail_placeholders(*kind).iter().map(|p| p.name));
    }
    for kind in PdfKind::ALL {
        for f in pdf_fields(kind) {
            all.extend(f.placeholders.iter().map(|p| p.name));
        }
    }
    for name in all {
        assert!(doc.contains(&format!("`{{{name}}}`")), "docs/templates.md does not list {{{name}}}");
    }
    for kind in MailTemplateKind::SYSTEM {
        assert!(doc.contains(&format!("`mail.{}`", kind.key())), "{}", kind.key());
    }
}
