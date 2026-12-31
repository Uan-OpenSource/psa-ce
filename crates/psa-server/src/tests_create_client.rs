//! Create a client from an outside group (#88), through the Level and Action1 stand-ins (never
//! the real services): one row, a match suggestion that prevents a duplicate, bulk with a preview,
//! a child group following its parent, the history line, and the two permissions it needs.

use super::*;
use psa_standin::action1::FakeAction1;
use psa_standin::level::FakeLevel;
use serde_json::json;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const KEY: &str = "standin-level-key-1";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": crate::tests::PW })).unwrap();
}

fn level_settings(base: &str) -> Value {
    json!({ "base_url": base, "poll_minutes": 2, "resolve_tickets": false, "webhook_enabled": false, "webhook_listen": "0.0.0.0:47321" })
}

fn clients(s: &Server, text: &str) -> Vec<String> {
    s.call(A, None, "list_clients", &json!({ "text": text })).unwrap().as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect()
}

fn page(s: &Server, id: &str) -> Value {
    s.call(A, None, "integration", &json!({ "id": id })).unwrap()
}

fn level() -> (FakeLevel, Arc<Server>) {
    let l = FakeLevel::start(KEY);
    l.with(|x| {
        x.add_group("g-hex", "Hartwell", None);
        x.add_group("g-hq", "Head office", Some("g-hex"));
        x.add_group("g-lab", "Lab", Some("g-hq"));
        x.add_group("g-acme", "ACME Dental, Inc.", None);
        x.add_group("g-zed", "Zed Ltd", None);
        x.add_device("dev-1", "HEX-WS-01", Some("g-hq"), "SN-1", Some("workstation"));
    });
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    s.call(A, None, "save_level_settings", &json!({ "settings": level_settings(&l.base_url()), "apiKey": KEY, "webhookSecret": null })).unwrap();
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    (l, s)
}

#[test]
fn one_row_makes_a_client_maps_it_and_records_where_it_came_from() {
    let (_l, s) = level();
    assert!(clients(&s, "Zed").is_empty());
    let msg = s.call(A, None, "create_client_from_outside", &json!({ "id": "level", "outsideId": "g-zed", "name": "Zed Ltd", "phone": "555-0199", "email": "it@zed.example", "allowDuplicate": false })).unwrap();
    assert!(msg.as_str().unwrap().contains("Zed Ltd created"), "{msg}");
    assert_eq!(clients(&s, "Zed"), vec!["Zed Ltd"]);
    let p = page(&s, "level");
    let row = p["mappings"].as_array().unwrap().iter().find(|m| m["outside_id"] == "g-zed").unwrap().clone();
    let cid = row["client_id"].as_i64().expect("the group is mapped in the same step");
    let d = lk(&s.desk);
    let (events, _) = d.client_timeline(cid, psa_store::TimelineParts { tickets: false, invoices: false, payments: false }, None, 5).unwrap();
    assert!(format!("{:?}", events).contains("Created from Level group Zed Ltd"), "{events:?}");
    assert_eq!(d.contacts(cid).unwrap()[0].email, "it@zed.example");
    drop(d);
    // Already mapped: refused.
    assert!(s.call(A, None, "create_client_from_outside", &json!({ "id": "level", "outsideId": "g-zed", "name": "Zed Two", "phone": "", "email": "", "allowDuplicate": false })).unwrap_err().contains("already has a client"));
}

#[test]
fn a_matching_client_is_suggested_and_no_duplicate_is_made() {
    let (_l, s) = level();
    let sug = s.call(A, None, "integration_client_suggestion", &json!({ "id": "level", "name": "acme dental" })).unwrap();
    assert_eq!(sug["name"], "Acme Dental", "case and punctuation ignored: {sug}");
    assert!(s.call(A, None, "integration_client_suggestion", &json!({ "id": "level", "name": "Nobody Like This" })).unwrap().is_null());
    let before = clients(&s, "");
    let why = s.call(A, None, "create_client_from_outside", &json!({ "id": "level", "outsideId": "g-acme", "name": "ACME Dental, Inc.", "phone": "", "email": "", "allowDuplicate": false })).unwrap_err();
    assert!(why.contains("already exists") && why.contains("Acme Dental"), "{why}");
    assert_eq!(clients(&s, ""), before, "nothing was made");
    // The person can still choose to make another.
    s.call(A, None, "create_client_from_outside", &json!({ "id": "level", "outsideId": "g-acme", "name": "ACME Dental, Inc.", "phone": "", "email": "", "allowDuplicate": true })).unwrap();
    assert_eq!(clients(&s, "").len(), before.len() + 1);
}

#[test]
fn bulk_create_previews_first_and_a_child_group_follows_its_parent() {
    let (_l, s) = level();
    let before = clients(&s, "");
    let pv = s.call(A, None, "integration_create_clients_preview", &json!({ "id": "level", "withParent": true })).unwrap();
    let by = |id: &str| pv["rows"].as_array().unwrap().iter().find(|r| r["outside_id"] == id).unwrap().clone();
    assert_eq!((pv["create"].as_i64(), pv["existing"].as_i64(), pv["with_parent"].as_i64()), (Some(2), Some(1), Some(2)), "{pv}");
    assert_eq!((by("g-hex")["action"].as_str(), by("g-hq")["action"].as_str(), by("g-lab")["action"].as_str()), (Some("create"), Some("with_parent"), Some("with_parent")));
    assert_eq!((by("g-acme")["action"].as_str(), by("g-acme")["client_name"].as_str()), (Some("existing"), Some("Acme Dental")));
    assert_eq!(clients(&s, ""), before, "a preview writes nothing");
    // Without the option every group is its own client.
    let flat = s.call(A, None, "integration_create_clients_preview", &json!({ "id": "level", "withParent": false })).unwrap();
    assert_eq!((flat["create"].as_i64(), flat["with_parent"].as_i64()), (Some(4), Some(0)));
    // The counts must match the preview.
    assert!(s.call(A, None, "integration_create_clients", &json!({ "id": "level", "withParent": true, "expectCreate": 5, "expectExisting": 1 })).unwrap_err().contains("changed since the preview"));
    assert_eq!(clients(&s, ""), before);
    let done = s.call(A, None, "integration_create_clients", &json!({ "id": "level", "withParent": true, "expectCreate": 2, "expectExisting": 1 })).unwrap();
    assert!(done.as_str().unwrap().contains("2 clients created") && done.as_str().unwrap().contains("2 sub-groups follow"), "{done}");
    let after = clients(&s, "");
    assert_eq!(after.len(), before.len() + 2);
    assert!(after.contains(&"Hartwell".to_string()) && after.contains(&"Zed Ltd".to_string()) && !after.contains(&"Head office".to_string()));
    // Everything is mapped or goes with its parent; Acme Dental was used, not duplicated.
    let p = page(&s, "level");
    let row = |id: &str| p["mappings"].as_array().unwrap().iter().find(|m| m["outside_id"] == id).unwrap().clone();
    assert!(row("g-hex")["client_id"].is_i64() && row("g-zed")["client_id"].is_i64() && row("g-acme")["client_id"].is_i64());
    assert!(row("g-hq")["client_id"].is_null() && row("g-hq")["detail"].as_str().unwrap().contains("go to Hartwell"), "{}", row("g-hq"));
    assert!(row("g-lab")["detail"].as_str().unwrap().contains("go to Hartwell"));
    // The device in the child group is brought in under the parent's client.
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    let hex = s.call(A, None, "list_clients", &json!({ "text": "Hartwell" })).unwrap()[0]["id"].as_i64().unwrap();
    let assets = s.call(A, None, "client_assets", &json!({ "clientId": hex, "retired": false, "text": "HEX-" })).unwrap();
    assert_eq!(assets.as_array().unwrap().len(), 1);
    // Nothing left to do.
    assert!(s.call(A, None, "integration_create_clients", &json!({ "id": "level", "withParent": true, "expectCreate": 0, "expectExisting": 0 })).unwrap_err().contains("Nothing to do"));
}

#[test]
fn it_needs_clients_create_as_well_as_the_connectors_change_permission() {
    let (_l, s) = level();
    let change = psa_store::psa_core::Permission::Integration("level", psa_store::psa_core::IntegrationVerb::Change).key();
    let view = psa_store::psa_core::Permission::Integration("level", psa_store::psa_core::IntegrationVerb::View).key();
    let role = s.call(A, None, "save_role", &json!({ "id": null, "name": "Level admin", "permissions": [change.clone(), view.clone(), "clients.view"] })).unwrap().as_i64().unwrap();
    s.call(A, None, "add_user", &json!({ "name": "Lee Level", "username": "lee", "password": crate::tests::PW, "roleIds": [role], "email": "" })).unwrap();
    sign_in(&s, B, "lee");
    let args = json!({ "id": "level", "outsideId": "g-zed", "name": "Zed Ltd", "phone": "", "email": "", "allowDuplicate": false });
    let why = s.call(B, None, "create_client_from_outside", &args).unwrap_err();
    assert!(why.contains("Clients and contacts: create"), "{why}");
    assert!(s.call(B, None, "integration_create_clients", &json!({ "id": "level", "withParent": true, "expectCreate": 2, "expectExisting": 1 })).unwrap_err().contains("Clients and contacts: create"));
    // And a technician, who has Clients: create but not the connector's change permission, is refused by the guard.
    sign_in(&s, "cccccccccccccccccccccccccccccccc", "robin");
    assert!(s.call("cccccccccccccccccccccccccccccccc", None, "create_client_from_outside", &args).unwrap_err().to_lowercase().contains("change settings"), "robin");
    // With both, it works.
    let role2 = s.call(A, None, "save_role", &json!({ "id": null, "name": "Level and clients", "permissions": [change, view, "clients.view", "clients.create"] })).unwrap().as_i64().unwrap();
    s.call(A, None, "add_user", &json!({ "name": "Lou Both", "username": "lou", "password": crate::tests::PW, "roleIds": [role2], "email": "" })).unwrap();
    sign_in(&s, "dddddddddddddddddddddddddddddddd", "lou");
    assert!(s.call("dddddddddddddddddddddddddddddddd", None, "create_client_from_outside", &args).is_ok());
}

#[test]
fn action1_organizations_get_it_too() {
    let a = FakeAction1::start("standin-api-client", "standin-api-secret");
    a.with(|x| {
        x.add_org("org-new", "Brand New Dental");
        x.add_org("org-acme", "Acme Dental");
        x.add_org("org-dup", "brand new dental llc");
    });
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    s.call(A, None, "save_action1_settings", &json!({ "settings": { "region": "custom", "custom_url": a.base_url(), "client_id": "standin-api-client", "poll_minutes": 60 }, "clientSecret": "standin-api-secret" })).unwrap();
    s.call(A, None, "action1_check_now", &json!({})).unwrap();
    let pv = s.call(A, None, "integration_create_clients_preview", &json!({ "id": "action1", "withParent": true })).unwrap();
    assert_eq!((pv["create"].as_i64(), pv["existing"].as_i64()), (Some(1), Some(1)), "the two Brand New rows share one client, Acme maps to the existing one: {pv}");
    let acts: Vec<(&str, &str)> = pv["rows"].as_array().unwrap().iter().map(|r| (r["outside_id"].as_str().unwrap(), r["action"].as_str().unwrap())).collect();
    assert!(acts.contains(&("org-dup", "same_as_row")) && acts.contains(&("org-acme", "existing")), "{acts:?}");
    s.call(A, None, "integration_create_clients", &json!({ "id": "action1", "withParent": true, "expectCreate": 1, "expectExisting": 1 })).unwrap();
    assert_eq!(clients(&s, "Brand New"), vec!["Brand New Dental"], "one client, not two");
    let p = page(&s, "action1");
    let ids: Vec<Option<i64>> = ["org-new", "org-dup"].iter().map(|id| p["mappings"].as_array().unwrap().iter().find(|m| m["outside_id"] == *id).unwrap()["client_id"].as_i64()).collect();
    assert!(ids[0].is_some() && ids[0] == ids[1], "{ids:?}");
}
