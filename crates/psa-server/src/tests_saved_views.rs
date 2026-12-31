//! Saved views (#97) through the server: each signed-in person keeps their own views of a list,
//! pins and shares them; a shared view is the team's to use and only its owner changes it.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "tttttttttttttttttttttttttttttta";
const B: &str = "ttttttttttttttttttttttttttttttb";
const C: &str = "ttttttttttttttttttttttttttttttc";
const CFG: &str = r#"{"filters":{"text":"acme"},"sort":{"column":"name","descending":true},"columns":null}"#;

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

#[test]
fn views_are_each_persons_own_until_shared_and_only_the_owner_changes_them() {
    let s = sample_server();
    sign_in(&s, A, "jamie"); // manager
    sign_in(&s, B, "robin"); // technician
    sign_in(&s, C, "skyler"); // finance
    // Every role may keep views, including a Technician and Finance.
    let id = s.call(B, None, "save_view", &json!({ "screen": "clients", "name": "Acme", "config": CFG, "shared": false })).unwrap().as_i64().unwrap();
    assert!(s.call(A, None, "saved_views", &json!({ "screen": "clients" })).unwrap().as_array().unwrap().is_empty(), "private to Robin");
    s.call(B, None, "set_view_pinned", &json!({ "id": id, "pinned": true })).unwrap();
    s.call(B, None, "set_view_shared", &json!({ "id": id, "shared": true })).unwrap();
    for who in [A, C] {
        let v = s.call(who, None, "saved_views", &json!({ "screen": "clients" })).unwrap();
        let v = v.as_array().unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!((v[0]["name"].as_str(), v[0]["mine"].as_bool(), v[0]["shared"].as_bool(), v[0]["pinned"].as_bool()), (Some("Acme"), Some(false), Some(true), Some(true)));
        assert_eq!(v[0]["config"], CFG);
        assert_eq!(v[0]["owner"], "Robin Tech");
    }
    for (cmd, args) in [("update_view", json!({ "id": id, "config": "{}" })), ("set_view_pinned", json!({ "id": id, "pinned": false })), ("set_view_shared", json!({ "id": id, "shared": false })), ("delete_view", json!({ "id": id }))] {
        let r = s.call(A, None, cmd, &args);
        assert!(matches!(&r, Err(m) if m.contains("Only the person who made a view")), "{cmd}: {r:?}");
    }
    // The team member keeps a copy under the same name.
    s.call(A, None, "save_view", &json!({ "screen": "clients", "name": "Acme", "config": CFG, "shared": false })).unwrap();
    let r = s.call(A, None, "save_view", &json!({ "screen": "clients", "name": "Acme", "config": CFG, "shared": false }));
    assert!(matches!(&r, Err(m) if m.contains("already have a view")), "{r:?}");
    let r = s.call(A, None, "save_view", &json!({ "screen": "clients", "name": "Broken", "config": "{oops", "shared": false }));
    assert!(r.is_err());
    s.call(B, None, "delete_view", &json!({ "id": id })).unwrap();
    assert_eq!(s.call(A, None, "saved_views", &json!({ "screen": "clients" })).unwrap().as_array().unwrap().len(), 1, "only Jamie's copy is left");
}

#[test]
fn views_need_a_signed_in_person() {
    let s = sample_server();
    let r = s.call(A, None, "saved_views", &json!({ "screen": "clients" }));
    assert!(r.is_err(), "{r:?}");
    let r = s.call(A, None, "save_view", &json!({ "screen": "clients", "name": "x", "config": "{}", "shared": false }));
    assert!(r.is_err(), "{r:?}");
}
