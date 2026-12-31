//! The theme choice (#128) through the server: each signed-in person has their own, whatever the role.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "tttttttttttttttttttttttttttttta";
const B: &str = "ttttttttttttttttttttttttttttttb";
const C: &str = "ttttttttttttttttttttttttttttttc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

#[test]
fn each_person_keeps_their_own_theme_and_every_role_may() {
    let s = sample_server();
    sign_in(&s, A, "jamie");
    sign_in(&s, B, "robin");
    sign_in(&s, C, "skyler");
    assert_eq!(s.call(A, None, "my_theme", &json!({})).unwrap(), json!(null), "none until chosen");
    s.call(A, None, "set_my_theme", &json!({ "theme": "light" })).unwrap();
    s.call(B, None, "set_my_theme", &json!({ "theme": "system" })).unwrap();
    s.call(C, None, "set_my_theme", &json!({ "theme": "dark" })).unwrap();
    assert_eq!(s.call(A, None, "my_theme", &json!({})).unwrap(), json!("light"));
    assert_eq!(s.call(B, None, "my_theme", &json!({})).unwrap(), json!("system"));
    assert_eq!(s.call(C, None, "my_theme", &json!({})).unwrap(), json!("dark"));
    let r = s.call(A, None, "set_my_theme", &json!({ "theme": "Not A Theme" }));
    assert!(matches!(&r, Err(m) if m.contains("cannot be kept")), "{r:?}");
    // The sign-in answer carries it, so the screen applies it before the first screen shows.
    let again = s.call(B, None, "sign_in", &json!({ "username": "robin", "password": PW })).unwrap();
    assert_eq!(again["theme"], json!("system"), "{again}");
}

#[test]
fn the_theme_needs_a_signed_in_person() {
    let s = sample_server();
    assert!(s.call(A, None, "my_theme", &json!({})).is_err());
    assert!(s.call(A, None, "set_my_theme", &json!({ "theme": "dark" })).is_err());
}
