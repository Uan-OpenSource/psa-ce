//! Action1 (#25) against the stand-in Action1 (`psa-standin`): never the real Action1.

use super::*;
use psa_standin::action1::FakeAction1;
use psa_standin::level::FakeLevel;
use serde_json::json;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";
const ID: &str = "standin-api-client";
const SECRET: &str = "standin-api-secret";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": crate::tests::PW })).unwrap();
}

fn settings(base: &str, id: &str) -> Value {
    json!({ "region": "custom", "custom_url": base, "client_id": id, "poll_minutes": 60 })
}

fn client_id(s: &Server, name: &str) -> Id {
    s.call(A, None, "list_clients", &json!({ "text": name })).unwrap()[0]["id"].as_i64().unwrap()
}

/// An Action1 with one organization for Acme Dental: a workstation Level also knows (same
/// serial, another name), a server known by hostname only, and a laptop nobody knows.
fn fake() -> FakeAction1 {
    let a = FakeAction1::start(ID, SECRET);
    a.with(|s| {
        s.add_org("org-acme", "Acme Dental");
        s.add_org("org-other", "Someone else");
        s.add_endpoint("org-acme", "ep-1", "FRONTDESK", "SN-WS-01", 2, 3);
        s.add_endpoint("org-acme", "ep-2", "acme-dc.acme.local", "", 0, 1);
        s.add_endpoint("org-acme", "ep-3", "ACME-LAPTOP-7", "SN-LAP-7", 1, 0);
        s.add_missing("ep-1", "2026-12 Cumulative Update for Windows 11", "KB5049999", "Critical");
        s.add_missing("ep-1", "Google Chrome", "131.0", "Critical");
        s.add_missing("ep-1", "7-Zip", "24.09", "Important");
        s.add_missing("ep-3", "Microsoft Edge", "131.0", "Critical");
        s.add_vuln("org-acme", "CVE-2026-1111", "7.5", "Google Chrome", 1, "New");
        s.add_vuln("org-acme", "CVE-2026-2222", "9.8", "Windows 11", 2, "New");
        s.add_vuln("org-acme", "CVE-2025-0001", "8.1", "Old thing", 1, "Remediated");
        // More than one page of organizations.
        for i in 0..60 {
            s.add_org(&format!("org-x{i:02}"), &format!("Extra {i:02}"));
        }
    });
    a
}

/// Acme Dental's Level devices first, as #24 would bring them in.
fn with_level_assets(s: &Server) -> Id {
    let acme = client_id(s, "Acme Dental");
    let l = FakeLevel::start("lk");
    l.with(|x| {
        x.add_group("g", "Acme Dental", None);
        x.add_device("dev-1", "ACME-WS-01", Some("g"), "SN-WS-01", Some("workstation"));
        x.add_device("dev-2", "ACME-DC", Some("g"), "", Some("domain_controller"));
    });
    s.call(A, None, "save_level_settings", &json!({ "settings": { "base_url": l.base_url(), "poll_minutes": 2, "resolve_tickets": false, "webhook_enabled": false, "webhook_listen": "0.0.0.0:47321" }, "apiKey": "lk", "webhookSecret": null })).unwrap();
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    s.call(A, None, "set_level_group_client", &json!({ "groupId": "g", "clientId": acme })).unwrap();
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    // Level stops being asked from here on.
    s.call(A, None, "save_level_settings", &json!({ "settings": { "base_url": l.base_url(), "poll_minutes": 2, "resolve_tickets": false, "webhook_enabled": false, "webhook_listen": "0.0.0.0:47321" }, "apiKey": "", "webhookSecret": null })).unwrap();
    acme
}

#[test]
fn a_check_ties_endpoints_to_level_assets_and_fills_the_patch_panel() {
    let a = fake();
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    sign_in(&s, C, "skyler");
    let acme = with_level_assets(&s);
    s.call(A, None, "save_action1_settings", &json!({ "settings": settings(&a.base_url(), ID), "clientSecret": SECRET })).unwrap();
    let v = s.call(A, None, "action1_settings", &json!({})).unwrap();
    assert!(v["secret_set"] == true && !v.to_string().contains(SECRET), "the secret never reaches a desktop");
    assert!(s.call(A, None, "action1_test", &json!({})).unwrap().as_str().unwrap().contains("62 organizations"), "paged by next_page");
    // Organizations first; nothing else until one is given to a client.
    let first = s.call(A, None, "action1_check_now", &json!({})).unwrap();
    assert!(first.as_str().unwrap().contains("62 organizations (0 given to clients)"), "{first}");
    s.call(A, None, "set_action1_org_client", &json!({ "orgId": "org-acme", "clientId": acme })).unwrap();
    let assets_before = s.call(A, None, "client_assets", &json!({ "clientId": acme, "retired": false, "text": "" })).unwrap().as_array().unwrap().len();
    let second = s.call(A, None, "action1_check_now", &json!({})).unwrap();
    assert!(second.as_str().unwrap().contains("3 endpoints (1 new asset); 3 critical updates missing; 2 open vulnerabilities"), "{second}");
    let assets = s.call(A, None, "client_assets", &json!({ "clientId": acme, "retired": false, "text": "" })).unwrap();
    assert_eq!(assets.as_array().unwrap().len(), assets_before + 1, "the two Level devices are matched, only the laptop is new");
    // The Patch panel (Technician and up).
    let p = s.call(B, None, "client_patch", &json!({ "clientId": acme })).unwrap();
    assert_eq!((p["linked"].as_bool(), p["endpoints"].as_i64()), (Some(true), Some(3)));
    assert!(p["checked"].as_str().unwrap().starts_with("Checked "));
    let crit: Vec<(&str, &str)> = p["critical"].as_array().unwrap().iter().map(|c| (c["endpoint"].as_str().unwrap(), c["update"].as_str().unwrap())).collect();
    assert_eq!(crit.len(), 3, "{crit:?}");
    assert!(crit.iter().all(|c| c.1 != "7-Zip"), "an Important update is not in the critical list");
    let ws = assets.as_array().unwrap().iter().find(|x| x["asset"]["name"] == "ACME-WS-01").unwrap()["asset"]["id"].as_i64().unwrap();
    assert!(p["critical"].as_array().unwrap().iter().filter(|c| c["endpoint"] == "FRONTDESK").all(|c| c["asset_id"] == ws), "FRONTDESK is Level's ACME-WS-01 by serial");
    assert_eq!(p["vulns"].as_array().unwrap().iter().map(|v| v["cve"].as_str().unwrap()).collect::<Vec<_>>(), vec!["CVE-2026-2222", "CVE-2026-1111"], "open ones, worst first");
    assert!(s.call(C, None, "client_patch", &json!({ "clientId": acme })).unwrap_err().contains("Patch status: view"), "Finance has no Patch panel");
    let other = client_id(&s, "Brightline");
    assert_eq!(s.call(B, None, "client_patch", &json!({ "clientId": other })).unwrap()["linked"], false);
    // Updates installed: the next check empties the list.
    a.with(|x| {
        x.missing.clear();
        for e in x.endpoints.values_mut().flatten() {
            e["missing_critical_updates"] = json!(0);
        }
    });
    s.call(A, None, "action1_check_now", &json!({})).unwrap();
    assert!(s.call(B, None, "client_patch", &json!({ "clientId": acme })).unwrap()["critical"].as_array().unwrap().is_empty());
    // Read-only: nothing but the token request and GETs went to Action1.
    assert!(a.requests().iter().all(|r| r.starts_with("GET ") || r.starts_with("POST /api/3.0/oauth2/token")));
    assert!(s.call(B, None, "action1_check_now", &json!({})).unwrap_err().contains("Change settings"));
}

#[test]
fn the_token_is_reused_renewed_and_a_refused_credential_is_a_sentence() {
    let a = fake();
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    s.call(A, None, "save_action1_settings", &json!({ "settings": settings(&a.base_url(), ID), "clientSecret": SECRET })).unwrap();
    s.call(A, None, "action1_check_now", &json!({})).unwrap();
    s.call(A, None, "action1_check_now", &json!({})).unwrap();
    assert_eq!(a.with(|x| x.tokens_issued), 1, "one token while it lasts");
    // A token that runs out within the minute is renewed before use.
    a.with(|x| x.token_life = 30);
    *lk(&s.action1_token) = None;
    s.call(A, None, "action1_check_now", &json!({})).unwrap();
    s.call(A, None, "action1_check_now", &json!({})).unwrap();
    assert!(a.with(|x| x.tokens_issued) >= 3, "renewed when about to run out");
    // A token Action1 refuses (revoked) is replaced once and the call made again.
    a.with(|x| x.token_life = 3600);
    *lk(&s.action1_token) = Some((format!("{}|{ID}", a.base_url()), "revoked-token".into(), Instant::now() + Duration::from_secs(3000)));
    assert!(s.call(A, None, "action1_check_now", &json!({})).is_ok());
    // A wrong secret: a sentence, the last success kept.
    s.call(A, None, "save_action1_settings", &json!({ "settings": settings(&a.base_url(), ID), "clientSecret": "wrong" })).unwrap();
    let e = s.call(A, None, "action1_check_now", &json!({})).unwrap_err();
    assert!(e.contains("refused the client id or secret"), "{e}");
    let st = s.call(A, None, "action1_settings", &json!({})).unwrap();
    assert_eq!(st["failing"], true);
    // Action1 down.
    s.call(A, None, "save_action1_settings", &json!({ "settings": settings(&a.base_url(), ID), "clientSecret": SECRET })).unwrap();
    s.call(A, None, "action1_check_now", &json!({})).unwrap();
    a.with(|x| x.fail = Some(503));
    let e = s.call(A, None, "action1_check_now", &json!({})).unwrap_err();
    assert!(e.contains("problem on its side (503)"), "{e}");
    let st = s.call(A, None, "action1_settings", &json!({})).unwrap()["status"].as_str().unwrap().to_string();
    assert!(st.contains("last success:") && !st.contains("never"), "{st}");
    // The schedule: once an hour by default.
    a.with(|x| x.fail = None);
    let t0 = now() + 7200;
    s.tick(t0);
    let n = a.requests().len();
    s.tick(t0 + 600);
    assert_eq!(a.requests().len(), n, "not again within the hour");
    s.tick(t0 + 3600);
    assert!(a.requests().len() > n);
}
