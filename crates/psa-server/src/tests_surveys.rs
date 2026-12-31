//! Satisfaction surveys (#42) through the server: the settings, a survey emailed on resolve to a
//! stand-in mail server, the ticket page sentence and Reports > Satisfaction.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "uuuuuuuuuuuuuuuuuuuuuuuuuuuuuuua";
const B: &str = "uuuuuuuuuuuuuuuuuuuuuuuuuuuuuuub";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

#[test]
fn a_resolved_ticket_emails_a_survey_and_the_report_counts_answers() {
    use crate::stub_smtp::StubSmtp;
    let smtp = StubSmtp::start();
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "jamie");
    let settings = json!({ "host": "127.0.0.1", "port": smtp.port, "security": "plain", "username": "", "from_address": "help@example.com", "from_name": "Example IT", "reply_to": "" });
    s.call(A, None, "save_mail_settings", &json!({ "settings": settings, "password": null })).unwrap();
    assert_eq!(s.call(B, None, "survey_settings", &json!({})).unwrap()["enabled"], false, "off in the sample");
    assert!(matches!(s.call(B, None, "set_survey_settings", &json!({ "settings": { "enabled": true, "throttle_days": 14, "low_score": 2 } })), Err(m) if m.contains("Change settings")));
    assert!(s.call(A, None, "set_survey_settings", &json!({ "settings": { "enabled": true, "throttle_days": 0, "low_score": 2 } })).is_err());
    s.call(A, None, "set_survey_settings", &json!({ "settings": { "enabled": true, "throttle_days": 14, "low_score": 2 } })).unwrap();
    // A new ticket for a contact with an email address, resolved.
    let client = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["id"].as_i64().unwrap();
    let contact = s.call(A, None, "contacts", &json!({ "clientId": client })).unwrap().as_array().unwrap().iter().find(|c| c["email"].as_str().unwrap_or("").contains('@')).unwrap().clone();
    // A contact asked recently is skipped by the throttle; use a fresh one.
    let fresh = s.call(A, None, "add_contact", &json!({ "clientId": client, "name": "Sam Fresh", "email": "sam.fresh@client.example.com", "phone": "" })).unwrap().as_i64().unwrap();
    let _ = contact;
    let t = s.call(B, None, "create_ticket", &json!({ "input": { "client_id": client, "contact_id": fresh, "title": "Scanner jams", "priority": null, "assign": "unassigned", "description": "", "board_id": null, "category_id": null } })).unwrap().as_i64().unwrap();
    s.call(B, None, "move_status", &json!({ "ticketId": t, "statusId": 5 })).unwrap();
    // Delivered on the next beat.
    s.tick(now());
    let got = smtp.last();
    assert!(got.contains("How did we do on"), "{got}");
    assert!(got.contains("To: sam.fresh@client.example.com") || got.contains("sam.fresh@client.example.com"), "{got}");
    assert!(got.contains("mailto:help@example.com?subject=3DRating%205") || got.contains("mailto:help@example.com?subject=Rating%205"), "{got}");
    let det = s.call(B, None, "ticket_detail", &json!({ "id": t })).unwrap();
    assert!(det["survey"].as_str().unwrap().starts_with("Survey: asked Sam Fresh"), "{}", det["survey"]);
    // The sample's answers show in the report.
    let today = s.call(A, None, "today", &json!({})).unwrap().as_str().unwrap().to_string();
    let v = s.call(A, None, "report", &json!({ "kind": "satisfaction", "from": "2026-01-01", "to": today })).unwrap();
    let fig = |id: &str| v["figures"].as_array().unwrap().iter().find(|f| f["id"] == id).unwrap()["value"].as_str().unwrap().to_string();
    assert!(fig("answered").parse::<i64>().unwrap() > 0 && fig("average").contains('.'), "{}", v["figures"]);
    assert_eq!(v["tables"][0]["title"], "By tech");
}
