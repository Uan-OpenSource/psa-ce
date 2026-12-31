//! Credit expiry (#83) through the server: the beat catches up lapsed credit once and sends the
//! reminder once, the screens' data, the permission, and expired credit out of every figure.
//! Mail goes to a stand-in SMTP server only.

use super::tests::{sample_server, PW};
use super::*;
use crate::stub_smtp::StubSmtp;
use serde_json::json;

const A: &str = "cccccccccccccccccccccccccccccca";
const B: &str = "cccccccccccccccccccccccccccccb";
const C: &str = "cccccccccccccccccccccccccccccc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(m) if m.contains(words))
}

fn mail_setup(s: &Server, smtp: &StubSmtp) {
    let settings = json!({ "host": "127.0.0.1", "port": smtp.port, "security": "plain", "username": "", "from_address": "billing@example.com", "from_name": "Example IT", "reply_to": "" });
    s.call(A, None, "save_mail_settings", &json!({ "settings": settings, "password": null })).unwrap();
}

/// (client id, the credit view) of every client whose credit has a date.
fn dated(s: &Server) -> Vec<(i64, Value)> {
    let clients = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap();
    clients
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| {
            let id = c["id"].as_i64()?;
            let v = s.call(A, None, "client_credit", &json!({ "clientId": id })).unwrap();
            v["rows"].as_array().unwrap().iter().any(|r| !r["expires"].as_str().unwrap_or("").is_empty()).then_some((id, v))
        })
        .collect()
}

fn mails(s: &Server) -> Vec<Value> {
    s.call(A, None, "mail_log", &json!({})).unwrap().as_array().unwrap().iter().filter(|m| m["kind_label"] == "Credit expiry").cloned().collect()
}

#[test]
fn the_beat_catches_up_the_lapsed_sample_credit_once_and_sends_each_reminder_once() {
    let smtp = StubSmtp::start();
    let s = sample_server();
    sign_in(&s, A, "avery");
    mail_setup(&s, &smtp);
    let before = dated(&s);
    assert_eq!(before.len(), 2, "the sample has a credit dated a month out and a lapsed one");
    // Before the beat the lapsed credit is dated and still on the books but not counted.
    let lapsed_row = |v: &Value| v["rows"].as_array().unwrap().iter().find(|r| r["expiry_state"] == "lapsed").cloned();
    let (lapsed_client, lapsed_view) = before.iter().find(|(_, v)| lapsed_row(v).is_some()).unwrap();
    assert_eq!(lapsed_view["balance_cents"], json!(0), "a lapsed credit is not available, even before the beat");
    let (soon_client, soon_view) = before.iter().find(|(c, _)| c != lapsed_client).unwrap();
    let soon_client = *soon_client;
    let credit = soon_view["rows"].as_array().unwrap().iter().find(|r| !r["expires"].as_str().unwrap().is_empty()).unwrap()["entry"]["id"].as_i64().unwrap();
    // A date a month out is outside the 14-day reminder window: the beat sends nothing yet.
    let t = now();
    s.tick(t);
    assert!(mails(&s).is_empty(), "outside the window");
    // The date is moved to five days from now; the client's billing address gets the reminder.
    let five = { let d = lk(&s.desk); date_text(d.today(t).unwrap() + DateSpan::days(5)) };
    s.call(A, None, "set_credit_expiry", &json!({ "creditId": credit, "expiresOn": five })).unwrap();
    s.call(A, None, "set_client_terms", &json!({ "terms": { "client_id": soon_client, "terms_days": null, "billing_email": "ap@soon.example.com" } })).unwrap();
    s.tick(t);
    s.tick(t + 30);
    s.tick(t + 60);
    let after = s.call(A, None, "client_credit", &json!({ "clientId": lapsed_client })).unwrap();
    let rows = after["rows"].as_array().unwrap();
    assert_eq!(rows.iter().filter(|r| r["what"] == "Expired").count(), 1, "one Expired line, however many beats");
    assert!(rows.iter().any(|r| r["expiry_state"] == "expired" && r["left"] == "$0.00"));
    assert!(after["expired_total"].as_str().unwrap().starts_with('$'));
    assert_eq!(after["balance_cents"], json!(0));
    let m = mails(&s);
    assert_eq!(m.len(), 1, "one reminder for the one credit in the window: {m:?}");
    assert!(smtp.last().contains("To: ap@soon.example.com") && smtp.last().contains("Subject: Your credit with"), "{}", smtp.last());
    let log = s.call(A, None, "mail_log", &json!({})).unwrap();
    assert!(log.as_array().unwrap().iter().any(|m| m["kind_label"] == "Credit expiry" && m["entry"]["state"] == "sent"), "{log}");
    // The history of the soon credit shows the reminder.
    let soon_view = s.call(A, None, "client_credit", &json!({ "clientId": soon_client })).unwrap();
    assert!(soon_view["rows"].as_array().unwrap().iter().any(|r| r["expiry_state"] == "soon" && r["days_left"] == json!(5)), "{soon_view}");
    let h = s.call(A, None, "credit_expiry_history", &json!({ "creditId": credit })).unwrap();
    assert!(h["reminder"].as_str().unwrap().contains("ap@soon.example.com"), "{h}");
    assert_eq!(h["changes"].as_array().unwrap().len(), 2, "the sample's date and the new one");
}

#[test]
fn setting_a_date_is_a_permission_the_settings_are_admin_and_every_refusal_is_plain() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "skyler");
    sign_in(&s, C, "robin");
    let (client, view) = dated(&s).into_iter().find(|(_, v)| v["rows"].as_array().unwrap().iter().any(|r| !r["expires"].as_str().unwrap().is_empty() && r["expiry_state"] == "")).unwrap();
    let credit = view["rows"].as_array().unwrap().iter().find(|r| !r["expires"].as_str().unwrap().is_empty()).unwrap()["entry"]["id"].as_i64().unwrap();
    // Finance may, the technician may not; the settings are for the administrator.
    assert!(refused(s.call(C, None, "set_credit_expiry", &json!({ "creditId": credit, "expiresOn": "2030-06-30" })), "Set credit expiry"));
    assert!(refused(s.call(B, None, "set_credit_expiry_settings", &json!({ "expireDays": 30, "remindDays": 7 })), "Change settings"));
    assert!(refused(s.call(A, None, "set_credit_expiry_settings", &json!({ "expireDays": 5000, "remindDays": 7 })), "0 (never) to 3650"));
    s.call(A, None, "set_credit_expiry_settings", &json!({ "expireDays": 30, "remindDays": 7 })).unwrap();
    let got = s.call(B, None, "credit_expiry_settings", &json!({}));
    assert!(got.is_ok() || refused(got, "Settings"), "readable by those who see settings");
    assert_eq!(s.call(A, None, "credit_expiry_settings", &json!({})).unwrap()["settings"], json!({ "expire_days": 30, "remind_days": 7 }));
    assert!(refused(s.call(B, None, "set_credit_expiry", &json!({ "creditId": credit, "expiresOn": "2020-01-01" })), "past"));
    assert!(refused(s.call(B, None, "set_credit_expiry", &json!({ "creditId": credit, "expiresOn": "next week" })), "date"));
    let said = s.call(B, None, "set_credit_expiry", &json!({ "creditId": credit, "expiresOn": "2030-06-30" })).unwrap();
    assert!(said.as_str().unwrap().contains("expires after Jun 30, 2030"), "{said}");
    let v = s.call(B, None, "client_credit", &json!({ "clientId": client })).unwrap();
    let row = v["rows"].as_array().unwrap().iter().find(|r| r["entry"]["id"] == json!(credit)).unwrap().clone();
    assert_eq!((row["expires"].as_str().unwrap(), row["expiry_state"].as_str().unwrap()), ("Jun 30, 2030", ""));
    assert!(row["days_left"].as_i64().unwrap() > 1000, "{row}");
    let cleared = s.call(B, None, "set_credit_expiry", &json!({ "creditId": credit, "expiresOn": "" })).unwrap();
    assert!(cleared.as_str().unwrap().contains("no longer expires"));
    let h = s.call(B, None, "credit_expiry_history", &json!({ "creditId": credit })).unwrap();
    let dates: Vec<&str> = h["changes"].as_array().unwrap().iter().map(|c| c["date"].as_str().unwrap()).collect();
    assert_eq!((dates.len(), dates[0], dates[1]), (3, "No expiry", "Jun 30, 2030"), "newest first, the sample's own date last");
    // A credit note takes the company's default date and can be given its own.
    let fin = s.call(A, None, "invoices", &json!({ "clientId": null, "state": "finalized" })).unwrap();
    let id = fin.as_array().unwrap().iter().find(|r| r["summary"]["paid"] == json!(0) && r["summary"]["credited"] == json!(0)).unwrap()["summary"]["id"].as_i64().unwrap();
    let ic = s.call(A, None, "invoice_credits", &json!({ "invoiceId": id })).unwrap();
    assert!(ic["default_expiry"].as_str().unwrap().len() == 10, "the 30-day default shows on the credit note form: {ic}");
    assert!(refused(s.call(A, None, "issue_credit_note", &json!({ "invoiceId": id, "amount": "1.00", "reason": "x", "expiresOn": "2020-01-01" })), "past"));
}

#[test]
fn expired_credit_is_out_of_the_invoice_screen_the_client_glance_and_applying() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let (client, view) = dated(&s).into_iter().find(|(_, v)| v["rows"].as_array().unwrap().iter().any(|r| r["expiry_state"] == "lapsed")).unwrap();
    assert_eq!(view["balance_cents"], json!(0));
    let g = s.call(A, None, "client_glance", &json!({ "clientId": client })).unwrap();
    assert_eq!(g["credit"], json!("$0.00"), "money at a glance leaves it out: {g}");
    let fin = s.call(A, None, "invoices", &json!({ "clientId": client, "state": "finalized" })).unwrap();
    let open = fin.as_array().unwrap().iter().find(|r| r["summary"]["total"].as_i64().unwrap() > r["summary"]["paid"].as_i64().unwrap() + r["summary"]["credited"].as_i64().unwrap());
    if let Some(open) = open {
        let id = open["summary"]["id"].as_i64().unwrap();
        let ic = s.call(A, None, "invoice_credits", &json!({ "invoiceId": id })).unwrap();
        assert_eq!(ic["apply_input"], json!(""), "nothing to apply: {ic}");
        assert!(refused(s.call(A, None, "apply_credit", &json!({ "invoiceId": id, "amount": "1.00" })), "no credit on account"));
    }
}
