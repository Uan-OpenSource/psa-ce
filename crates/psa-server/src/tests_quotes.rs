//! Quotes (#41) through the server's commands and the role guard.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqa";
const B: &str = "qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqb";
const C: &str = "qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(m) if m.contains(words))
}

/// Finance drafts a quote from the catalog, emails it with its PDF (numbered on first send),
/// records the client's acceptance and converts it into a contract and a one-off invoice; a
/// technician is refused every quote command; the sample data has quotes in each state.
#[test]
fn a_quote_is_drafted_emailed_with_its_pdf_accepted_and_converted() {
    use crate::stub_smtp::StubSmtp;
    let smtp = StubSmtp::start();
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "skyler");
    sign_in(&s, C, "robin");
    let settings = json!({ "host": "127.0.0.1", "port": smtp.port, "security": "plain", "username": "", "from_address": "billing@example.com", "from_name": "Example IT", "reply_to": "" });
    s.call(A, None, "save_mail_settings", &json!({ "settings": settings, "password": null })).unwrap();
    // The sample file holds quotes already.
    let list = s.call(B, None, "quotes", &json!({ "clientId": null })).unwrap();
    let states: Vec<&str> = list.as_array().unwrap().iter().map(|q| q["state"].as_str().unwrap()).collect();
    for want in ["draft", "sent", "accepted", "declined", "expired"] {
        assert!(states.contains(&want), "sample quotes in state {want}: {states:?}");
    }
    assert!(refused(s.call(C, None, "quotes", &json!({ "clientId": null })), "Quotes: view"));
    let picks = s.call(B, None, "quote_picks", &json!({})).unwrap();
    let pick = |kind: &str| picks["items"].as_array().unwrap().iter().find(|p| p["kind"] == kind).unwrap()["id"].as_i64().unwrap();
    let client = s.call(B, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["id"].as_i64().unwrap();
    let form = json!({ "id": null, "client_id": client, "contact_id": null, "title": "Server room upgrade", "valid_until": "", "notes": "", "lines": [
        { "kind": "product", "item_id": pick("product"), "description": "", "quantity": "2", "unit_price": "", "taxable": true },
        { "kind": "labour", "item_id": pick("labour"), "description": "", "quantity": "3", "unit_price": "", "taxable": false },
        { "kind": "service", "item_id": pick("service"), "description": "", "quantity": "4", "unit_price": "", "taxable": true },
    ]});
    assert!(refused(s.call(C, None, "save_quote", &json!({ "form": form.clone() })), "Quotes"));
    let id = s.call(B, None, "save_quote", &json!({ "form": form })).unwrap().as_i64().unwrap();
    let v = s.call(B, None, "quote", &json!({ "id": id })).unwrap();
    assert_eq!((v["reference"].as_str(), v["may_send"].as_bool(), v["versions"][0]["lines"].as_array().unwrap().len()), (Some("Draft"), Some(true), 3));
    assert!(refused(s.call(B, None, "save_quote_pdf", &json!({ "id": id, "version": null })), "draft"));
    // Emailed: numbered, sent with the PDF, in the send log as a quote.
    let said = s.call(B, None, "send_quote", &json!({ "id": id, "to": "pat@client.example.com" })).unwrap();
    let said = said.as_str().unwrap();
    assert!(said.starts_with("Q-") && said.contains("Sent to pat@client.example.com"), "{said}");
    let mail = smtp.last();
    assert!(mail.contains("Subject: Quote Q-") && mail.contains("application/pdf") && mail.contains("Server room upgrade"), "{mail}");
    let log = s.call(B, None, "mail_log", &json!({})).unwrap();
    assert_eq!(log[0]["kind_label"], "Quote");
    let pdf = s.call(B, None, "save_quote_pdf", &json!({ "id": id, "version": 1 })).unwrap();
    assert!(pdf["name"].as_str().unwrap().ends_with(".pdf") && pdf["folder"] == "Quotes");
    // Accepted, then converted once each.
    assert!(refused(s.call(B, None, "convert_quote", &json!({ "id": id, "target": "invoice", "startOn": "", "lineIds": [], "billing": "" })), "accepted"));
    assert!(refused(s.call(B, None, "record_quote_answer", &json!({ "id": id, "accepted": true, "clientPerson": "", "note": "" })), "who answered"));
    s.call(B, None, "record_quote_answer", &json!({ "id": id, "accepted": true, "clientPerson": "Pat Lee", "note": "PO 7" })).unwrap();
    let v = s.call(B, None, "quote", &json!({ "id": id })).unwrap();
    assert_eq!(v["may_convert"], json!(["contract", "invoice", "project"]));
    assert!(v["versions"][0]["answer"].as_str().unwrap().starts_with("Accepted by Pat Lee (PO 7), recorded"));
    let inv = s.call(B, None, "convert_quote", &json!({ "id": id, "target": "invoice", "startOn": "", "lineIds": [], "billing": "" })).unwrap().as_i64().unwrap();
    let k = s.call(B, None, "convert_quote", &json!({ "id": id, "target": "contract", "startOn": "2027-01-01", "lineIds": [], "billing": "" })).unwrap().as_i64().unwrap();
    let iv = s.call(B, None, "invoice", &json!({ "id": inv })).unwrap();
    assert_eq!(iv["lines"].as_array().unwrap().len(), 2);
    assert!(iv["quote"].as_str().unwrap().starts_with("Q-"), "the invoice names its quote: {}", iv["quote"]);
    let kv = s.call(B, None, "contract", &json!({ "id": k })).unwrap();
    assert_eq!(kv["contract"]["start_on"], "2027-01-01");
    assert!(refused(s.call(B, None, "convert_quote", &json!({ "id": id, "target": "invoice", "startOn": "", "lineIds": [], "billing": "" })), "already"));
    // #73: the invoice took every one-off line and the contract the service, so nothing is left; the
    // quote shows where each line went and its links; undoing the draft invoice frees its lines.
    let qv = s.call(B, None, "quote", &json!({ "id": id })).unwrap();
    assert_eq!(qv["may_convert"], json!([]));
    assert_eq!(qv["links"].as_array().unwrap().len(), 2);
    assert!(qv["versions"][0]["lines"].as_array().unwrap().iter().all(|l| l["used"].as_str().unwrap().starts_with("Invoice") || l["used"].as_str().unwrap().starts_with("Contract")));
    assert!(qv["quoted"].as_str().unwrap().starts_with('$') && qv["billed"] == "$0.00", "{qv}");
    assert_eq!(qv["billed_parts"], "", "nothing billed, no parts");
    assert!(refused(s.call(B, None, "undo_quote_conversion", &json!({ "id": id, "target": "invoice", "targetId": 99_999 })), "not something this quote made"));
    s.call(B, None, "undo_quote_conversion", &json!({ "id": id, "target": "invoice", "targetId": inv })).unwrap();
    assert_eq!(s.call(B, None, "quote", &json!({ "id": id })).unwrap()["may_convert"], json!(["invoice", "project"]), "the freed lines can be invoiced or made a project");
    // Numbering is a setting: Finance reads it, an administrator changes it.
    assert!(s.call(A, None, "quote_numbering", &json!({})).unwrap()["last_issued"].as_i64().unwrap() >= 1);
    assert!(refused(s.call(B, None, "set_quote_numbering", &json!({ "numbering": { "prefix": "Q-", "digits": 5, "next": 900, "valid_days": 30 } })), "Change settings"));
    s.call(A, None, "set_quote_numbering", &json!({ "numbering": { "prefix": "Q-", "digits": 5, "next": 900, "valid_days": 30 } })).unwrap();
}

/// A role with Quotes but no Contracts: create cannot convert into a contract.
#[test]
fn converting_needs_the_targets_own_permission() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let role = s.call(A, None, "save_role", &json!({ "id": null, "name": "Sales", "permissions": ["quotes.view", "quotes.create", "quotes.edit", "clients.view"] })).unwrap().as_i64().unwrap();
    s.call(A, None, "add_user", &json!({ "name": "Sam Sales", "username": "sam", "password": PW, "roleIds": [role], "email": "" })).unwrap();
    sign_in(&s, B, "sam");
    let list = s.call(B, None, "quotes", &json!({ "clientId": null })).unwrap();
    let accepted = list.as_array().unwrap().iter().find(|q| q["state"] == "accepted" && q["became"] == "").expect("a sample quote accepted and not converted")["id"].as_i64().unwrap();
    assert!(refused(s.call(B, None, "convert_quote", &json!({ "id": accepted, "target": "contract", "startOn": "2027-01-01", "lineIds": [], "billing": "" })), "Contracts and billing setup: create"));
    assert!(refused(s.call(B, None, "convert_quote", &json!({ "id": accepted, "target": "invoice", "startOn": "", "lineIds": [], "billing": "" })), "Invoices: create"));
    assert!(refused(s.call(B, None, "discard_quote_draft", &json!({ "id": accepted })), "Quotes: delete"));
    assert!(refused(s.call(B, None, "convert_quote", &json!({ "id": accepted, "target": "project", "startOn": "", "lineIds": [], "billing": "fixed_fee" })), "Projects: create"));
    assert!(refused(s.call(B, None, "undo_quote_conversion", &json!({ "id": accepted, "target": "project", "targetId": 1 })), "Projects: create"));
}
