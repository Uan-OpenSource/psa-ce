//! Card payments (#43) against the Stripe stand-in: the connector is off until set up, the
//! invoice email carries a payment link, a paid link becomes a card payment with Stripe's fee,
//! a refund is recorded once, and the roles hold.

use super::tests::{sample_server, PW};
use super::*;
use psa_standin::stripe::FakeStripe;
use serde_json::json;

const A: &str = "ssssssssssssssssssssssssssssstra";
const B: &str = "ssssssssssssssssssssssssssssstrb";
const KEY: &str = "sk_test_standin_key";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

#[test]
fn an_emailed_invoice_is_paid_by_card_through_the_stand_in_and_refunded() {
    use crate::stub_smtp::StubSmtp;
    let smtp = StubSmtp::start();
    let stripe = FakeStripe::start(KEY);
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    s.call(A, None, "save_mail_settings", &json!({ "settings": { "host": "127.0.0.1", "port": smtp.port, "security": "plain", "username": "", "from_address": "billing@example.com", "from_name": "Example IT", "reply_to": "" }, "password": null })).unwrap();
    // In the catalogue under Payments, switched off.
    let page = s.call(A, None, "integration", &json!({ "id": "stripe" })).unwrap();
    assert_eq!(page["card"]["category"], "payments");
    assert_eq!(page["card"]["enabled"], false, "a new connector starts switched off");
    // An open invoice: with Stripe off, the email has no link.
    let open = s.call(A, None, "invoices", &json!({ "clientId": null, "state": "finalized" })).unwrap();
    let inv = open.as_array().unwrap().iter().find(|i| i["summary"]["paid"] == 0 && i["summary"]["credited"] == 0).unwrap()["summary"]["id"].as_i64().unwrap();
    let to = s.call(A, None, "invoice_recipients", &json!({ "invoiceId": inv })).unwrap()[0]["email"].as_str().unwrap().to_string();
    s.call(A, None, "email_invoice", &json!({ "invoiceId": inv, "to": to })).unwrap();
    assert!(!smtp.last().contains("Pay by card"));
    assert!(s.call(A, None, "make_payment_link", &json!({ "invoiceId": inv })).unwrap_err().contains("Card payments are off"));
    // Set up against the stand-in: a wrong key is refused in a sentence, the right one connects.
    s.call(A, None, "save_integration", &json!({ "id": "stripe", "values": { "base_url": stripe.base_url(), "poll_minutes": "10" }, "secrets": { "secret_key": "sk_test_wrong" } })).unwrap();
    assert!(s.call(A, None, "integration_test", &json!({ "id": "stripe" })).unwrap_err().contains("refused the secret key"));
    s.call(A, None, "save_integration", &json!({ "id": "stripe", "values": {}, "secrets": { "secret_key": KEY } })).unwrap();
    assert!(s.call(A, None, "integration_test", &json!({ "id": "stripe" })).unwrap().as_str().unwrap().contains("test mode"));
    assert!(!s.call(A, None, "integration", &json!({ "id": "stripe" })).unwrap().to_string().contains(KEY), "the key stays on the server");
    s.call(A, None, "set_integration_enabled", &json!({ "id": "stripe", "on": true })).unwrap();
    // The email now carries a link for the open balance; the PDF too.
    s.call(A, None, "email_invoice", &json!({ "invoiceId": inv, "to": to })).unwrap();
    let mail = smtp.last();
    let card = s.call(A, None, "invoice_card", &json!({ "invoiceId": inv })).unwrap();
    let url = card["link_url"].as_str().unwrap().to_string();
    assert!(url.contains("/pay/plink_") && mail.contains("Pay by card online"), "{mail}");
    assert_eq!(s.call(A, None, "make_payment_link", &json!({ "invoiceId": inv })).unwrap().as_str().unwrap(), url, "the same balance keeps its link");
    assert!(lk(&stripe.state).requests.iter().any(|r| r.starts_with("POST /v1/payment_links")));
    // The client pays by card at Stripe; the next check records it with the fee.
    let plink = url.rsplit('/').next().unwrap().to_string();
    let summary = |s: &Server| s.call(A, None, "invoices", &json!({ "clientId": null, "state": "finalized" })).unwrap().as_array().unwrap().iter().find(|i| i["summary"]["id"] == inv).unwrap()["summary"].clone();
    let owed = summary(&s)["total"].as_i64().unwrap();
    let pi = lk(&stripe.state).pay(&plink, Some(1_234), now()).unwrap();
    let said = s.call(A, None, "integration_check_now", &json!({ "id": "stripe" })).unwrap();
    assert!(said.as_str().unwrap().starts_with("1 card payment"), "{said}");
    let card = s.call(A, None, "invoice_card", &json!({ "invoiceId": inv })).unwrap();
    assert_eq!(card["payments"][0]["fee"], "$12.34");
    assert_eq!(card["payments"][0]["reference"], pi);
    assert_eq!(card["link_url"], "", "a paid link is gone");
    assert_eq!(summary(&s)["paid"].as_i64(), Some(owed));
    // Checked again: nothing doubles.
    s.call(A, None, "integration_check_now", &json!({ "id": "stripe" })).unwrap();
    assert_eq!(s.call(A, None, "invoice_card", &json!({ "invoiceId": inv })).unwrap()["payments"].as_array().unwrap().len(), 1);
    // A refund in Stripe is recorded once.
    lk(&stripe.state).refunds.push(json!({ "id": "re_standin_1", "object": "refund", "amount": 500, "payment_intent": pi, "status": "succeeded", "created": now() }));
    s.call(A, None, "integration_check_now", &json!({ "id": "stripe" })).unwrap();
    s.call(A, None, "integration_check_now", &json!({ "id": "stripe" })).unwrap();
    let card = s.call(A, None, "invoice_card", &json!({ "invoiceId": inv })).unwrap();
    assert_eq!(card["payments"][0]["refunds"].as_array().unwrap().len(), 1);
    assert!(card["payments"][0]["refunds"][0].as_str().unwrap().starts_with("Refunded $5.00"));
    // The refund reopened the balance: owed up by $5.00, shown as its own entry, the payment untouched.
    let after = summary(&s);
    assert_eq!(after["paid"].as_i64(), Some(owed - 500), "{after}");
    let pays = s.call(A, None, "invoice_payments", &json!({ "invoiceId": inv })).unwrap();
    assert_eq!(pays["balance"], "$5.00");
    assert_eq!(pays["refunded"], "$5.00");
    assert_eq!(pays["refunds"][0]["amount"], "-$5.00");
    assert!(pays["refunds"][0]["method"].as_str().unwrap().contains("re_standin_1"));
    assert_eq!(pays["payments"].as_array().unwrap().len(), 1);
    // A technician sees no invoices and makes no links.
    assert!(s.call(B, None, "make_payment_link", &json!({ "invoiceId": inv })).is_err());
    assert!(s.call(B, None, "invoice_card", &json!({ "invoiceId": inv })).is_err());
    // No card data anywhere in the PSA's answers.
    assert!(!card.to_string().contains("4242"));
}
