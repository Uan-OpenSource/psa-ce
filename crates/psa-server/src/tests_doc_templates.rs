//! Templates (#78) through the server's commands and the role guard: listing, the live preview,
//! saving with who and when, the history, every email and PDF built from the template, the
//! credit note's PDF and email, and automations that send from a template. Mail goes to a
//! stand-in SMTP server only.

use super::tests::{sample_server, PW};
use super::*;
use crate::stub_smtp::StubSmtp;
use serde_json::json;

const A: &str = "ttttttttttttttttttttttttttttttta";
const B: &str = "ttttttttttttttttttttttttttttttb";
const C: &str = "ttttttttttttttttttttttttttttttc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(m) if m.contains(words))
}

fn pdf_text(b64: &str, name: &str) -> String {
    let bytes = unbase64(b64).unwrap();
    let path = std::env::temp_dir().join(format!("psa-doc-template-{}-{name}.pdf", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let out = std::process::Command::new("pdftotext").args(["-enc", "UTF-8", "-layout"]).arg(&path).arg("-").output().expect("pdftotext (poppler-utils) is needed for this test");
    let _ = std::fs::remove_file(&path);
    String::from_utf8(out.stdout).unwrap()
}

fn mail_json(subject: &str, body: &str) -> String {
    serde_json::to_string(&json!({ "subject": subject, "body": body })).unwrap()
}

fn mail_setup(s: &Server, who: &str, smtp: &StubSmtp) {
    let settings = json!({ "host": "127.0.0.1", "port": smtp.port, "security": "plain", "username": "", "from_address": "billing@example.com", "from_name": "Example IT", "reply_to": "" });
    s.call(who, None, "save_mail_settings", &json!({ "settings": settings, "password": null })).unwrap();
}

#[test]
fn the_screens_data_the_preview_and_the_guard() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "skyler");
    sign_in(&s, C, "robin");
    let v = s.call(A, None, "doc_templates", &json!({})).unwrap();
    let rows = v["rows"].as_array().unwrap();
    let keys: Vec<&str> = rows.iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["pdf.invoice", "pdf.quote", "pdf.credit_note", "mail.invoice", "mail.quote", "mail.credit_note", "mail.reminder", "mail.reply", "mail.survey", "mail.escalation", "mail.credit_expiry", "mail.ticket_watch"]);
    assert!(rows.iter().all(|r| r["edited"] == false));
    assert_eq!(v["layouts"].as_array().unwrap().len(), 3);
    // Finance looks, cannot change; a technician sees nothing.
    assert!(s.call(B, None, "doc_template", &json!({ "key": "mail.invoice" })).is_ok());
    assert!(refused(s.call(B, None, "save_doc_template", &json!({ "key": "mail.invoice", "content": mail_json("x", "y") })), "Templates: edit"));
    for cmd in ["doc_templates", "doc_template", "doc_template_preview", "save_doc_template", "reset_doc_template", "new_email_template"] {
        assert!(refused(s.call(C, None, cmd, &json!({ "key": "mail.invoice", "content": "", "name": "x" })), "Templates"), "{cmd}");
    }
    // The detail documents every placeholder.
    let d = s.call(A, None, "doc_template", &json!({ "key": "mail.invoice" })).unwrap();
    let names: Vec<&str> = d["placeholders"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    for want in ["company", "client", "greeting", "number", "total", "due_date", "pay_block"] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
    assert!(d["placeholders"][0]["meaning"].as_str().unwrap().len() > 3 && d["default"].as_str().unwrap().contains("{number}"));
    let p = s.call(A, None, "doc_template", &json!({ "key": "pdf.invoice" })).unwrap();
    assert!(p["fields"].as_array().unwrap().iter().any(|f| f["key"] == "footer_left" && f["placeholders"].as_array().unwrap().len() == 3));
    // Preview: a draft is drawn with sample data; an unknown placeholder says so; a left-out value warns.
    let pv = s.call(A, None, "doc_template_preview", &json!({ "key": "mail.invoice", "content": mail_json("Bill {number} ({client})", "{greeting} pay {total}, {contact}."), "blank": null })).unwrap();
    assert_eq!((pv["error"].as_str().unwrap(), pv["subject"].as_str().unwrap()), ("", "Bill INV-00042 (Acme)"));
    assert!(pv["body"].as_str().unwrap().starts_with("Hello Pat Doe, pay $1,234.56, Pat Doe."), "{pv}");
    let bad = s.call(A, None, "doc_template_preview", &json!({ "key": "mail.invoice", "content": mail_json("Bill {numbr}", "x"), "blank": null })).unwrap();
    assert!(bad["error"].as_str().unwrap().contains("{numbr} is not a placeholder"), "{bad}");
    let blank = s.call(A, None, "doc_template_preview", &json!({ "key": "mail.invoice", "content": mail_json("Bill {number}", "Due {due_date}"), "blank": ["due_date"] })).unwrap();
    assert!(blank["body"].as_str().unwrap().starts_with("Due\n\nPay by card"), "the sample card link goes last when the body has no {{pay_block}}: {blank}");
    assert_eq!(blank["warnings"], json!(["{due_date} has no value here and prints empty."]));
    let pdfp = s.call(A, None, "doc_template_preview", &json!({ "key": "pdf.credit_note", "content": serde_json::to_string(&json!({ "layout": "centered", "table_style": "plain", "show_logo": true, "logo_size": "normal", "texts": { "title": "CREDIT MEMO" } })).unwrap(), "blank": null })).unwrap();
    assert_eq!(pdfp["error"], "");
    let pages = pdfp["pages"].as_array().unwrap();
    assert!(pages.len() == 1 && pages[0].as_str().unwrap().starts_with("<svg") && pages[0].as_str().unwrap().contains("CREDIT MEMO"), "one page drawn");
    let warn = s.call(A, None, "doc_template_preview", &json!({ "key": "pdf.invoice", "content": serde_json::to_string(&json!({ "texts": { "footer_left": "{company} {client}" } })).unwrap(), "blank": ["company"] })).unwrap();
    assert!(warn["error"] == "" && warn["warnings"].as_array().unwrap().contains(&json!("{company} has no value here and prints empty (footer, left).")), "{warn}");
    assert!(s.call(A, None, "doc_templates", &json!({})).unwrap()["rows"].as_array().unwrap().iter().all(|r| r["edited"] == false), "a preview saves nothing");
}

#[test]
fn saving_keeps_who_and_when_resets_restores_and_every_email_and_pdf_follow_the_template() {
    let smtp = StubSmtp::start();
    let s = sample_server();
    sign_in(&s, A, "avery");
    mail_setup(&s, A, &smtp);
    let fin = s.call(A, None, "invoices", &json!({ "clientId": null, "state": "finalized" })).unwrap();
    let row = fin.as_array().unwrap().iter().find(|r| r["summary"]["paid"] == json!(0) && r["summary"]["credited"] == json!(0)).unwrap().clone();
    let id = row["summary"]["id"].as_i64().unwrap();
    let to = "pat@client.example.com";
    // The invoice email and PDF as they are by default.
    let default_pdf: PdfFile = serde_json::from_value(s.call(A, None, "save_invoice_pdf", &json!({ "invoiceId": id })).unwrap()).unwrap();
    let before = pdf_text(&default_pdf.pdf, "before");
    assert!(before.contains("INVOICE") && before.contains("BILL TO") && before.contains("Page 1 of 1"));
    s.call(A, None, "email_invoice", &json!({ "invoiceId": id, "to": to })).unwrap();
    assert!(smtp.last().contains("Subject: Invoice INV-"), "{}", smtp.last());
    // Edit both templates.
    let said = s.call(A, None, "save_doc_template", &json!({ "key": "mail.invoice", "content": mail_json("Your bill {number}", "{greeting} Please pay {total} by {due_date}. -- {company}") })).unwrap();
    assert_eq!(said, "Invoice email saved.");
    s.call(A, None, "save_doc_template", &json!({ "key": "pdf.invoice", "content": serde_json::to_string(&json!({ "layout": "mirrored", "table_style": "plain", "show_logo": true, "logo_size": "normal", "texts": { "title": "TAX INVOICE", "footer_left": "Thanks from {company}" } })).unwrap() })).unwrap();
    let after: PdfFile = serde_json::from_value(s.call(A, None, "save_invoice_pdf", &json!({ "invoiceId": id })).unwrap()).unwrap();
    let text = pdf_text(&after.pdf, "after");
    assert!(text.contains("TAX INVOICE") && text.contains("Thanks from ") && text.contains("Page 1 of 1"), "{text}");
    s.call(A, None, "email_invoice", &json!({ "invoiceId": id, "to": to })).unwrap();
    let mail = smtp.last();
    assert!(mail.contains("Subject: Your bill INV-") && mail.contains("Please pay $") && mail.contains("application/pdf"), "{mail}");
    // The email's attachment is made with the edited PDF template too (not asserting its bytes here).
    // The list shows both as edited, with who and when; the history says what changed.
    let v = s.call(A, None, "doc_templates", &json!({})).unwrap();
    let inv_mail = v["rows"].as_array().unwrap().iter().find(|r| r["key"] == "mail.invoice").unwrap().clone();
    assert_eq!(inv_mail["edited"], true);
    assert!(inv_mail["last_edit"].as_str().unwrap().ends_with("by Avery Admin") || inv_mail["last_edit"].as_str().unwrap().contains(" by "), "{inv_mail}");
    let d = s.call(A, None, "doc_template", &json!({ "key": "mail.invoice" })).unwrap();
    assert_eq!(d["history"].as_array().unwrap().len(), 1);
    assert_eq!(d["history"][0]["note"], "Changed subject and body");
    assert!(!d["history"][0]["by"].as_str().unwrap().is_empty());
    // Unchanged saves add nothing; reset goes back, is recorded, and the email is the old text again.
    let again = s.call(A, None, "save_doc_template", &json!({ "key": "mail.invoice", "content": mail_json("Your bill {number}", "{greeting} Please pay {total} by {due_date}. -- {company}") })).unwrap();
    assert!(again.as_str().unwrap().contains("nothing to save"));
    s.call(A, None, "reset_doc_template", &json!({ "key": "mail.invoice" })).unwrap();
    s.call(A, None, "email_invoice", &json!({ "invoiceId": id, "to": to })).unwrap();
    assert!(smtp.last().contains("Subject: Invoice INV-"), "{}", smtp.last());
    let d = s.call(A, None, "doc_template", &json!({ "key": "mail.invoice" })).unwrap();
    let notes: Vec<&str> = d["history"].as_array().unwrap().iter().map(|h| h["note"].as_str().unwrap()).collect();
    assert_eq!(notes, ["Reset to default", "Changed subject and body"]);
    // Restore the edited version from the history.
    let first = d["history"][1]["id"].as_i64().unwrap();
    s.call(A, None, "restore_doc_template_version", &json!({ "versionId": first })).unwrap();
    s.call(A, None, "email_invoice", &json!({ "invoiceId": id, "to": to })).unwrap();
    assert!(smtp.last().contains("Subject: Your bill INV-"), "{}", smtp.last());
    // A wrong template is refused when saved and the old one stays.
    let e = s.call(A, None, "save_doc_template", &json!({ "key": "mail.reminder", "content": mail_json("Late {nmber}", "x") })).unwrap_err();
    assert!(e.contains("{nmber} is not a placeholder"), "{e}");
    assert_eq!(s.call(A, None, "doc_template", &json!({ "key": "mail.reminder" })).unwrap()["edited"], false);
    // The reminder and the quote use theirs.
    s.call(A, None, "save_doc_template", &json!({ "key": "mail.reminder", "content": mail_json("Please pay {number}", "{balance} {due_phrase} {company}") })).unwrap();
    s.call(A, None, "email_reminder", &json!({ "invoiceId": id, "to": to })).unwrap();
    assert!(smtp.last().contains("Subject: Please pay INV-"), "{}", smtp.last());
}

#[test]
fn a_credit_note_has_a_pdf_and_an_email_through_its_templates() {
    let smtp = StubSmtp::start();
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, C, "robin");
    mail_setup(&s, A, &smtp);
    let fin = s.call(A, None, "invoices", &json!({ "clientId": null, "state": "finalized" })).unwrap();
    let row = fin.as_array().unwrap().iter().find(|r| r["summary"]["paid"] == json!(0) && r["summary"]["credited"] == json!(0)).unwrap().clone();
    let id = row["summary"]["id"].as_i64().unwrap();
    s.call(A, None, "issue_credit_note", &json!({ "invoiceId": id, "amount": "2.50", "reason": "Rounding down" })).unwrap();
    let credits = s.call(A, None, "invoice_credits", &json!({ "invoiceId": id })).unwrap();
    let cn = credits["notes"][0]["note"]["id"].as_i64().unwrap();
    let number = credits["notes"][0]["note"]["number"].as_str().unwrap().to_string();
    // A technician has neither.
    assert!(refused(s.call(C, None, "save_credit_note_pdf", &json!({ "creditNoteId": cn })), "Invoices: view"));
    assert!(refused(s.call(C, None, "email_credit_note", &json!({ "creditNoteId": cn, "to": "a@b.example.com" })), "Invoices: edit"));
    let f = s.call(A, None, "save_credit_note_pdf", &json!({ "creditNoteId": cn })).unwrap();
    assert_eq!((f["folder"].as_str().unwrap(), f["name"].as_str().unwrap()), ("Credit notes", format!("{number}.pdf").as_str()));
    let text = pdf_text(f["data"].as_str().unwrap(), "cn");
    for want in ["CREDIT NOTE", number.as_str(), "Rounding down", "$2.50", "Credit total", "Against invoice"] {
        assert!(text.contains(want), "missing {want} in\n{text}");
    }
    // Emailed with its PDF, logged as a credit note; the wording is the template's.
    let said = s.call(A, None, "email_credit_note", &json!({ "creditNoteId": cn, "to": "pat@client.example.com" })).unwrap();
    assert!(said.as_str().unwrap().contains("Sent to pat@client.example.com"), "{said}");
    let mail = smtp.last();
    assert!(mail.contains(&format!("Subject: Credit note {number} from")) && mail.contains("application/pdf") && mail.contains("Rounding down"), "{mail}");
    assert_eq!(s.call(A, None, "mail_log", &json!({})).unwrap()[0]["kind_label"], "Credit note");
    s.call(A, None, "save_doc_template", &json!({ "key": "pdf.credit_note", "content": serde_json::to_string(&json!({ "texts": { "title": "CREDIT MEMO" } })).unwrap() })).unwrap();
    s.call(A, None, "save_doc_template", &json!({ "key": "mail.credit_note", "content": mail_json("Memo {number}", "{greeting} we credited {amount} on {invoice_number}.") })).unwrap();
    let f = s.call(A, None, "save_credit_note_pdf", &json!({ "creditNoteId": cn })).unwrap();
    assert!(pdf_text(f["data"].as_str().unwrap(), "cn2").contains("CREDIT MEMO"));
    s.call(A, None, "email_credit_note", &json!({ "creditNoteId": cn, "to": "pat@client.example.com" })).unwrap();
    assert!(smtp.last().contains(&format!("Subject: Memo {number}")), "{}", smtp.last());
}

#[test]
fn automations_send_email_from_a_template_send_a_canned_reply_and_add_a_charge_through_the_server() {
    let smtp = StubSmtp::start();
    let s = sample_server();
    sign_in(&s, A, "avery");
    mail_setup(&s, A, &smtp);
    let key = s.call(A, None, "new_email_template", &json!({ "name": "Ticket received" })).unwrap();
    let key = key.as_str().unwrap().to_string();
    assert!(refused(s.call(A, None, "new_email_template", &json!({ "name": "ticket RECEIVED" })), "already"));
    s.call(A, None, "save_doc_template", &json!({ "key": key, "content": mail_json("We have {reference}", "{greeting}\nYour {title} is {status}. -- {company}") })).unwrap();
    let n = key.rsplit('.').next().unwrap();
    let canned = s.call(A, None, "canned_responses", &json!({})).unwrap()["canned"][0]["id"].as_i64().unwrap();
    let items = s.call(A, None, "charge_items", &json!({})).unwrap();
    let item = items["items"].as_array().unwrap().iter().find(|i| i["item"]["unit"] == "each" && i["item"]["retired"] == false).unwrap()["item"]["id"].as_i64().unwrap();
    let rule = json!({ "id": 0, "name": "Acknowledge", "enabled": true, "trigger": "ticket_created", "board_id": null, "position": 0, "stop_after": false, "conditions": [{ "field": "title_contains", "op": "contains", "value": "zzz-ack" }],
        "actions": [{ "kind": "send_email", "value": n }, { "kind": "send_canned_reply", "value": canned.to_string() }, { "kind": "add_charge", "value": format!("{item}:2") }] });
    let rid = s.call(A, None, "save_automation", &json!({ "rule": rule })).unwrap().as_i64().unwrap();
    // A rule sending it blocks the template's deletion and the screen says which rule.
    assert!(refused(s.call(A, None, "delete_email_template", &json!({ "key": key })), "Acknowledge"));
    assert_eq!(s.call(A, None, "doc_template", &json!({ "key": key })).unwrap()["used_by"], json!(["Acknowledge"]));
    let acme = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["id"].as_i64().unwrap();
    let contact = s.call(A, None, "add_contact", &json!({ "clientId": acme, "name": "Pat Lee", "email": "pat@acme.example.com", "phone": "" })).unwrap().as_i64().unwrap();
    let t = s.call(A, None, "create_ticket", &json!({ "input": { "client_id": acme, "contact_id": contact, "title": "zzz-ack wifi", "priority_id": 2, "assign": "board_default", "description": "", "board_id": null, "category_id": null } })).unwrap().as_i64().unwrap();
    // The server queued two emails and the beat sends them (the stand-in server is the only receiver).
    let log = s.call(A, None, "automation_log", &json!({ "ruleId": rid })).unwrap();
    assert_eq!(log[0]["outcome"], "ran", "{log}");
    assert!(log[0]["done"].as_str().unwrap().contains("send the email \"Ticket received\" to the contact (queued for pat@acme.example.com)"), "{}", log[0]["done"]);
    assert_eq!(s.deliver_due(now()), 2);
    assert_eq!(smtp.count(), 2);
    let all = smtp.got.lock().unwrap().join("\n----\n");
    assert!(all.contains("Subject: We have T-") && all.contains("Your zzz-ack wifi is New"), "{all}");
    let detail = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap();
    assert!(detail.to_string().contains("pat@acme") || detail["charges"].as_array().is_some_and(|c| c.len() == 1), "{detail}");
    let charges = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap()["charges"].as_array().unwrap().len();
    assert_eq!(charges, 1);
    // The mail log names them as automation emails.
    assert!(s.call(A, None, "mail_log", &json!({})).unwrap().as_array().unwrap().iter().filter(|m| m["kind_label"] == "Automation").count() == 2);
}
