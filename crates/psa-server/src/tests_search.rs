//! Global search (#98) through the server: role checks decide which kinds come back, and the
//! menu choice is kept per person.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "sssssssssssssssssssssssssssssss1";
const B: &str = "sssssssssssssssssssssssssssssss2";
const C: &str = "sssssssssssssssssssssssssssssss3";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn kinds(v: &Value) -> Vec<String> {
    let mut k: Vec<String> = v.as_array().unwrap().iter().map(|h| h["kind"].as_str().unwrap().to_string()).collect();
    k.dedup();
    k
}

#[test]
fn the_scope_follows_the_role() {
    let s = sample_server();
    sign_in(&s, A, "jamie");
    sign_in(&s, B, "robin");
    sign_in(&s, C, "skyler");
    let scope = |c: &str| {
        let id = s.call(c, None, "auth_state", &json!({})).unwrap()["me"]["user"]["id"].as_i64().unwrap();
        scope_of(&s.desk.lock().unwrap().access_of(id).unwrap())
    };
    let m = scope(A);
    assert!(m.tickets && m.clients && m.invoices && m.quotes && m.assets, "manager");
    let t = scope(B);
    assert!(t.tickets && t.clients && t.assets && !t.invoices && !t.quotes, "technician: no invoices or quotes");
    let f = scope(C);
    assert!(!f.tickets && f.clients && f.invoices && f.quotes && f.assets, "finance: no tickets");
}

#[test]
fn search_returns_only_what_the_role_may_open() {
    let s = sample_server();
    sign_in(&s, A, "jamie");
    sign_in(&s, B, "robin");
    sign_in(&s, C, "skyler");
    // A word every sample ticket title and client share is hard to guess: take a real ticket's title.
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null, "team": "any" }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 1 });
    let row = s.call(A, None, "list_tickets", &q).unwrap()["rows"][0].clone();
    let title = row["title"].as_str().unwrap().to_string();
    let mine = s.call(A, None, "search", &json!({ "text": title })).unwrap();
    assert!(kinds(&mine).contains(&"ticket".to_string()), "{mine}");
    assert!(mine.as_array().unwrap().iter().any(|h| h["id"] == row["id"] && h["title"].as_str().unwrap().contains(&title)));
    let tech = s.call(B, None, "search", &json!({ "text": title })).unwrap();
    assert!(kinds(&tech).contains(&"ticket".to_string()), "technicians see tickets");
    let fin = s.call(C, None, "search", &json!({ "text": title })).unwrap();
    assert!(!kinds(&fin).contains(&"ticket".to_string()), "finance cannot open tickets, so none come back: {fin}");
    // A client's name finds the client for everyone who may see clients.
    let name = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["name"].as_str().unwrap().to_string();
    for c in [A, B, C] {
        let r = s.call(c, None, "search", &json!({ "text": name })).unwrap();
        assert!(kinds(&r).contains(&"client".to_string()), "{name}: {r}");
    }
    // Too short: nothing.
    assert_eq!(s.call(A, None, "search", &json!({ "text": "x" })).unwrap(), json!([]));
}

#[test]
fn search_needs_a_signed_in_person() {
    let s = sample_server();
    assert!(s.call(A, None, "search", &json!({ "text": "acme" })).is_err());
    assert!(s.call(A, None, "set_menu_collapsed", &json!({ "collapsed": true })).is_err());
}

#[test]
fn the_menu_choice_is_per_person_and_comes_with_the_sign_in() {
    let s = sample_server();
    sign_in(&s, A, "jamie");
    sign_in(&s, B, "robin");
    let again = |c: &str, u: &str| s.call(c, None, "sign_in", &json!({ "username": u, "password": PW })).unwrap()["menu_collapsed"].clone();
    assert_eq!(again(A, "jamie"), json!(false), "expanded until chosen");
    s.call(A, None, "set_menu_collapsed", &json!({ "collapsed": true })).unwrap();
    assert_eq!(again(A, "jamie"), json!(true));
    assert_eq!(again(B, "robin"), json!(false), "not shared with anyone else");
}
