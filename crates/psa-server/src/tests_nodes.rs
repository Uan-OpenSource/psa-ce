//! Per-node billing (#67) through the server's commands and the role guard.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnna";
const B: &str = "nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnb";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(m) if m.contains(words))
}

/// The sample per-node client (Orchard Veterinary): its Managed nodes line, this month's
/// count by type, the change since last month; Finance types a count with a note, a technician
/// is refused; the draft's node lines and their snapshot are explained before finalizing.
#[test]
fn a_per_node_client_is_counted_explained_and_typed_by_billing_only() {
    let s = sample_server();
    sign_in(&s, A, "skyler");
    sign_in(&s, B, "robin");
    let client = s.call(A, None, "list_clients", &json!({ "text": "Orchard" })).unwrap()[0]["id"].as_i64().unwrap();
    assert!(refused(s.call(B, None, "client_nodes", &json!({ "clientId": client })), "Node billing: view"));
    let v = s.call(A, None, "client_nodes", &json!({ "clientId": client })).unwrap();
    let line = &v.as_array().unwrap()[0];
    let types: Vec<(String, i64)> = line["bills"].as_array().unwrap().iter().map(|b| (b["bill"]["type_name"].as_str().unwrap().to_string(), b["bill"]["units"].as_i64().unwrap())).collect();
    assert!(types.contains(&("PC".into(), 5)) && types.contains(&("Switch".into(), 2)) && types.contains(&("Server".into(), 1)), "{types:?}");
    assert!(line["bills"].as_array().unwrap().iter().any(|b| b["bill"]["type_name"] == "Printer" && b["rate_text"] == "No rate (not billed)"));
    let changes = line["changes"].as_array().unwrap();
    assert!(changes.iter().any(|c| c["type_name"] == "PC" && c["added"][0] == "OV-PC-05"), "{changes:?}");
    assert!(changes.iter().any(|c| c["type_name"] == "Laptop" && c["removed"][0] == "OV-LT-02"), "{changes:?}");
    assert!(line["compared_with"].as_str().unwrap().starts_with("Since "));
    // A typed count: billing only, a note required.
    let id = line["line_id"].as_i64().unwrap();
    let server = line["types"].as_array().unwrap().iter().find(|t| t["name"] == "Server").unwrap()["id"].as_i64().unwrap();
    let month = line["next_month"].as_str().unwrap().to_string();
    let args = |note: &str| json!({ "lineId": id, "typeId": server, "month": month, "units": "2", "note": note });
    assert!(refused(s.call(B, None, "record_node_count", &args("x")), "Node billing: edit"));
    assert!(refused(s.call(A, None, "record_node_count", &args(" ")), "Say why"));
    let said = s.call(A, None, "record_node_count", &args("A second host not in Level yet")).unwrap();
    assert!(said.as_str().unwrap().starts_with("Recorded 2 Server for"), "{said}");
    let v = s.call(A, None, "client_nodes", &json!({ "clientId": client })).unwrap();
    assert_eq!(v[0]["counts"][0]["by"], "Skyler Tech");
    // The draft: one line per type; the explanation lists the assets and the changes.
    let made = s.call(A, None, "generate_invoice", &json!({ "clientId": client, "on": format!("{month}-01") })).unwrap();
    let inv = made.as_i64().unwrap();
    let lines = s.call(A, None, "invoice", &json!({ "id": inv })).unwrap();
    let descs: Vec<String> = lines["lines"].as_array().unwrap().iter().map(|l| l["line"]["description"].as_str().unwrap().to_string()).collect();
    assert!(descs.iter().any(|d| d.starts_with("Managed nodes: Server, ")), "{descs:?}");
    assert!(!descs.iter().any(|d| d.contains("Printer")), "no rate: not billed");
    let n = s.call(A, None, "invoice_nodes", &json!({ "invoiceId": inv })).unwrap();
    let m = &n[0];
    let srv = m["bills"].as_array().unwrap().iter().find(|b| b["bill"]["type_name"] == "Server").unwrap();
    assert_eq!((srv["bill"]["units"].as_i64(), srv["bill"]["assets"].as_i64()), (Some(2), Some(1)), "the typed count wins, the asset count is kept");
    assert!(srv["typed_text"].as_str().unwrap().contains("A second host not in Level yet"));
    assert!(m["counted"].as_array().unwrap().iter().any(|t| t["type_name"] == "PC" && t["names"].as_array().unwrap().len() == 5));
    assert!(m["compared_with"].as_str().unwrap().starts_with("Changes since "));
    assert!(refused(s.call(B, None, "invoice_nodes", &json!({ "invoiceId": inv })), "Invoices: view"));
}

/// Settings > Node types: billing changes the mapping; a technician may only send an asset's
/// type back to the RMM's.
#[test]
fn node_types_and_the_mapping_are_set_by_node_billing() {
    let s = sample_server();
    sign_in(&s, A, "jamie");
    sign_in(&s, B, "robin");
    assert!(refused(s.call(B, None, "node_settings", &json!({})), "Node billing: view"));
    let v = s.call(A, None, "node_settings", &json!({})).unwrap();
    let pc = v["types"].as_array().unwrap().iter().find(|t| t["name"] == "PC").unwrap();
    assert!(pc["billable"].as_bool().unwrap() && pc["assets"].as_i64().unwrap() > 0);
    let net = v["types"].as_array().unwrap().iter().find(|t| t["name"] == "Network device").unwrap()["id"].as_i64().unwrap();
    assert!(!v["rules"].as_array().unwrap().is_empty());
    assert!(v["kinds"].as_array().unwrap().iter().any(|k| k["kind"] == "workstation" && k["type_name"] == "PC"), "{}", v["kinds"]);
    let rule = json!({ "rule": { "id": 0, "source": "level", "pattern": "kiosk", "type_id": pc["id"] } });
    assert!(refused(s.call(B, None, "save_node_rule", &rule), "Node billing: edit"));
    s.call(A, None, "save_node_rule", &rule).unwrap();
    assert!(refused(s.call(A, None, "save_node_rule", &rule), "already a rule"));
    s.call(A, None, "set_node_type_billable", &json!({ "typeId": net, "billable": true })).unwrap();
    assert!(s.call(A, None, "node_types", &json!({})).unwrap().as_array().unwrap().iter().any(|t| t["id"].as_i64() == Some(net)));
    let said = s.call(A, None, "apply_node_rules", &json!({})).unwrap();
    assert!(said.as_str().unwrap().contains("Types chosen by hand were kept") || said.as_str().unwrap().starts_with("Every RMM asset"), "{said}");
    s.call(A, None, "set_node_default_type", &json!({ "typeId": null })).unwrap();
    assert_eq!(s.call(A, None, "node_settings", &json!({})).unwrap()["default_type_id"], Value::Null);
    // The per-asset override is released by anyone who edits assets.
    let client = s.call(A, None, "list_clients", &json!({ "text": "Orchard" })).unwrap()[0]["id"].as_i64().unwrap();
    let assets = s.call(B, None, "client_assets", &json!({ "clientId": client, "retired": false, "text": "OV-PC-01" })).unwrap();
    let a = assets[0]["asset"]["id"].as_i64().unwrap();
    let said = s.call(B, None, "follow_rmm_type", &json!({ "assetId": a })).unwrap();
    assert_eq!(said, "The type follows the RMM again: PC now.");
}
