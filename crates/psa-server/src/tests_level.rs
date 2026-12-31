//! Level.io (#24) against the stand-in Level (`psa-standin`): never the real Level.

use super::*;
use crate::integrations::level_hook::{level_signature, level_signature_ok};
use psa_standin::level::FakeLevel;
use serde_json::json;
use std::io::{Read, Write};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const KEY: &str = "standin-level-key-1";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": crate::tests::PW })).unwrap();
}

fn settings(base: &str, resolve: bool) -> Value {
    json!({ "base_url": base, "poll_minutes": 2, "resolve_tickets": resolve, "webhook_enabled": false, "webhook_listen": "0.0.0.0:47321" })
}

/// A Level with two client groups (one nested), three devices and nothing else yet.
fn fake() -> FakeLevel {
    let l = FakeLevel::start(KEY);
    l.with(|s| {
        s.add_group("grp-acme", "Acme Dental", None);
        s.add_group("grp-acme-hq", "Head office", Some("grp-acme"));
        s.add_group("grp-other", "Someone else", None);
        s.add_device("dev-1", "ACME-WS-01", Some("grp-acme-hq"), "SN-WS-01", Some("workstation"));
        s.add_device("dev-2", "ACME-DC", Some("grp-acme"), "SN-DC", Some("domain_controller"));
        s.add_device("dev-3", "OTHER-PC", Some("grp-other"), "", Some("workstation"));
    });
    l
}

fn client_id(s: &Server, name: &str) -> Id {
    s.call(A, None, "list_clients", &json!({ "text": name })).unwrap()[0]["id"].as_i64().unwrap()
}

fn ticket_count(s: &Server) -> i64 {
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 1 });
    s.call(A, None, "list_tickets", &q).unwrap()["total"].as_i64().unwrap()
}

#[test]
fn the_key_stays_on_the_server_and_only_settings_people_change_it() {
    let l = fake();
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    s.call(A, None, "save_level_settings", &json!({ "settings": settings(&l.base_url(), false), "apiKey": KEY, "webhookSecret": null })).unwrap();
    let v = s.call(A, None, "level_settings", &json!({})).unwrap();
    assert_eq!(v["key_set"], true);
    assert!(!v.to_string().contains(KEY), "the key is never sent to a desktop");
    assert_eq!(v["status"], "Not checked yet.");
    let msg = s.call(A, None, "level_test", &json!({})).unwrap();
    assert!(msg.as_str().unwrap().contains("the key works") && msg.as_str().unwrap().contains("3 groups"), "{msg}");
    // A technician may not see or change it; the refusal names the permission.
    assert!(s.call(B, None, "save_level_settings", &json!({ "settings": settings(&l.base_url(), false), "apiKey": "x", "webhookSecret": null })).unwrap_err().contains("Change settings"));
    assert!(s.call(B, None, "level_check_now", &json!({})).unwrap_err().contains("Change settings"));
    // Webhooks are refused when the PSA does not serve a team.
    let mut on = settings(&l.base_url(), false);
    on["webhook_enabled"] = json!(true);
    assert!(s.call(A, None, "save_level_settings", &json!({ "settings": on, "apiKey": null, "webhookSecret": "whsec" })).unwrap_err().contains("team server"));
}

#[test]
fn a_check_brings_devices_in_and_opens_one_ticket_per_alert() {
    let l = fake();
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    s.call(A, None, "save_level_settings", &json!({ "settings": settings(&l.base_url(), true), "apiKey": KEY, "webhookSecret": null })).unwrap();
    l.with(|x| x.add_alert("al-1", "dev-1", "Low disk space", "critical"));
    // Nothing is given to a client yet: the groups come in, devices and the alert wait.
    let first = s.call(A, None, "level_check_now", &json!({})).unwrap();
    assert!(first.as_str().unwrap().contains("3 in groups not given to a client yet") && first.as_str().unwrap().contains("1 waiting"), "{first}");
    let before = ticket_count(&s);
    let acme = client_id(&s, "Acme Dental");
    s.call(A, None, "set_level_group_client", &json!({ "groupId": "grp-acme", "clientId": acme })).unwrap();
    let v = s.call(A, None, "level_settings", &json!({})).unwrap();
    let hq = v["groups"].as_array().unwrap().iter().find(|g| g["id"] == "grp-acme-hq").unwrap();
    assert_eq!((hq["path"].as_str(), hq["effective_client"].as_str()), (Some("Acme Dental / Head office"), Some("Acme Dental")));
    let second = s.call(A, None, "level_check_now", &json!({})).unwrap();
    assert!(second.as_str().unwrap().contains("1 ticket opened"), "{second}");
    assert_eq!(ticket_count(&s), before + 1);
    // The devices are Acme's assets, the domain controller a Server; the other group's is not.
    let assets = s.call(A, None, "client_assets", &json!({ "clientId": acme, "retired": false, "text": "ACME-" })).unwrap();
    let names: Vec<&str> = assets.as_array().unwrap().iter().map(|a| a["asset"]["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"ACME-WS-01") && names.contains(&"ACME-DC"), "{names:?}");
    // The ticket: Alerts board, High for critical, the device linked.
    let q = json!({ "query": { "status_ids": [], "client_id": acme, "assignee": "anyone", "text": "Low disk space", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 5 });
    let rows = s.call(A, None, "list_tickets", &q).unwrap();
    let t = rows["rows"].as_array().unwrap().iter().find(|r| r["title"] == "ACME-WS-01: Low disk space").expect("the alert's ticket").clone();
    let id = t["id"].as_i64().unwrap();
    let det = s.call(A, None, "ticket_detail", &json!({ "id": id })).unwrap();
    assert_eq!(det["ticket"]["priority_id"], 3);
    assert_eq!(s.call(A, None, "ticket_assets", &json!({ "ticketId": id })).unwrap().as_array().unwrap().len(), 1);
    // Checked again: nothing doubled.
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    assert_eq!(ticket_count(&s), before + 1, "one ticket per alert");
    // Resolved in Level: a note and (setting on) Resolved.
    l.with(|x| x.resolve_alert("al-1"));
    let third = s.call(A, None, "level_check_now", &json!({})).unwrap();
    assert!(third.as_str().unwrap().contains("1 alert resolved"), "{third}");
    let det = s.call(A, None, "ticket_detail", &json!({ "id": id })).unwrap();
    assert_eq!(det["ticket"]["status"], "resolved");
    assert!(det.to_string().contains("Level says the alert"));
    // Paging: 250 more devices are read page by page with the cursor.
    l.with(|x| {
        for i in 0..250 {
            x.add_device(&format!("bulk-{i:03}"), &format!("BULK-{i:03}"), Some("grp-acme-hq"), "", None);
        }
    });
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    let reqs = l.requests();
    assert!(reqs.iter().any(|r| r.starts_with("GET /v2/devices?limit=100&starting_after=")), "{:?}", &reqs[reqs.len().saturating_sub(5)..]);
    assert!(reqs.iter().all(|r| !r.contains("limit=") || r.contains("limit=100")), "never more than 100 a page");
    let n = s.call(A, None, "client_assets", &json!({ "clientId": acme, "retired": false, "text": "BULK-" })).unwrap().as_array().unwrap().len();
    assert_eq!(n, 250);
}

#[test]
fn failures_are_sentences_with_the_last_success_and_the_schedule_keeps_its_interval() {
    let l = fake();
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    s.call(A, None, "save_level_settings", &json!({ "settings": settings(&l.base_url(), false), "apiKey": KEY, "webhookSecret": null })).unwrap();
    let t0 = now();
    s.tick(t0);
    let polls = |l: &FakeLevel| l.requests().iter().filter(|r| r.starts_with("GET /v2/groups")).count();
    assert_eq!(polls(&l), 1, "the schedule checks a new key at once");
    s.tick(t0 + 30);
    assert_eq!(polls(&l), 1, "not again before 2 minutes");
    s.tick(t0 + 120);
    assert_eq!(polls(&l), 2);
    // Level down: a sentence, the last success kept.
    l.with(|x| x.fail = Some(503));
    s.tick(t0 + 240);
    let v = s.call(A, None, "level_settings", &json!({})).unwrap();
    let st = v["status"].as_str().unwrap();
    assert!(v["failing"] == true && st.contains("problem on its side (503)") && st.contains("last success:") && !st.contains("never"), "{st}");
    // A wrong key, saved: refused in a sentence; the history starts again.
    l.with(|x| x.fail = None);
    s.call(A, None, "save_level_settings", &json!({ "settings": settings(&l.base_url(), false), "apiKey": "wrong-key", "webhookSecret": null })).unwrap();
    let e = s.call(A, None, "level_check_now", &json!({})).unwrap_err();
    assert!(e.contains("refused the API key") && e.contains("Access denied"), "{e}");
    assert!(s.call(A, None, "level_test", &json!({})).unwrap_err().contains("refused the API key"));
    // Not reachable at all.
    s.call(A, None, "save_level_settings", &json!({ "settings": settings("http://127.0.0.1:9/v2", false), "apiKey": KEY, "webhookSecret": null })).unwrap();
    assert!(s.call(A, None, "level_check_now", &json!({})).unwrap_err().contains("could not be reached at http://127.0.0.1:9/v2"));
}

fn post(port: u16, body: &[u8], sig: Option<&str>) -> (u16, String) {
    let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut head = format!("POST /level/webhook HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", body.len());
    if let Some(s) = sig {
        head.push_str(&format!("X-Level-Signature: {s}\r\n"));
    }
    head.push_str("\r\n");
    c.write_all(head.as_bytes()).unwrap();
    c.write_all(body).unwrap();
    let mut out = String::new();
    c.read_to_string(&mut out).unwrap();
    let code = out.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
    (code, out)
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

#[test]
fn signatures_are_checked() {
    let body = br#"{"event_id":"e1"}"#;
    let sig = level_signature("whsec", body);
    assert!(sig.starts_with("sha256=") && sig.len() == 71);
    assert!(level_signature_ok("whsec", body, Some(&sig)));
    assert!(!level_signature_ok("other", body, Some(&sig)), "another secret");
    assert!(!level_signature_ok("whsec", br#"{"event_id":"e2"}"#, Some(&sig)), "another body");
    assert!(!level_signature_ok("whsec", body, None));
    assert!(!level_signature_ok("whsec", body, Some(&sig[7..])), "without sha256=");
    assert!(!level_signature_ok("whsec", body, Some("sha256=zz")));
    assert!(!level_signature_ok("", body, Some(&level_signature("", body))), "no secret, no trust");
}

/// The signature against a published value (RFC 4231, test case 2), not only against itself.
#[test]
fn signatures_match_the_standard() {
    let want = "sha256=5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843";
    assert_eq!(level_signature("Jefe", b"what do ya want for nothing?"), want);
    assert!(level_signature_ok("Jefe", b"what do ya want for nothing?", Some(want)));
}

#[test]
fn webhooks_only_on_a_team_server_signed_and_once() {
    let l = fake();
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    let acme = client_id(&s, "Acme Dental");
    s.call(A, None, "save_level_settings", &json!({ "settings": settings(&l.base_url(), false), "apiKey": KEY, "webhookSecret": null })).unwrap();
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    s.call(A, None, "set_level_group_client", &json!({ "groupId": "grp-acme", "clientId": acme })).unwrap();
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    // Serving a team: webhooks may be turned on.
    s.serving.store(true, Ordering::Relaxed);
    let port = free_port();
    let mut on = settings(&l.base_url(), true);
    on["webhook_enabled"] = json!(true);
    on["webhook_listen"] = json!(format!("127.0.0.1:{port}"));
    assert!(s.call(A, None, "save_level_settings", &json!({ "settings": on.clone(), "apiKey": null, "webhookSecret": null })).unwrap_err().contains("signing secret"));
    s.call(A, None, "save_level_settings", &json!({ "settings": on, "apiKey": null, "webhookSecret": "whsec-test" })).unwrap();
    s.tick(now());
    let v = s.call(A, None, "level_settings", &json!({})).unwrap();
    assert!(v["webhook"].as_str().unwrap().contains(&format!("127.0.0.1:{port}/level/webhook")), "{}", v["webhook"]);
    let before = ticket_count(&s);
    let ev = json!({ "event_type": "alert_active", "event_id": "evt-1", "occurred_at": "2026-12-14T12:00:00.000Z",
        "data": { "id": "al-w1", "device_id": "dev-2", "device_hostname": "ACME-DC", "name": "Service stopped", "description": "DNS", "payload": null, "severity": "emergency", "is_resolved": false } });
    let body = ev.to_string().into_bytes();
    // Unsigned or wrongly signed: refused, nothing done.
    assert_eq!(post(port, &body, None).0, 401);
    assert_eq!(post(port, &body, Some(&level_signature("not-the-secret", &body))).0, 401);
    assert_eq!(ticket_count(&s), before);
    let (code, out) = post(port, &body, Some(&level_signature("whsec-test", &body)));
    assert!(code == 200 && out.contains("Opened"), "{out}");
    assert_eq!(ticket_count(&s), before + 1);
    // Level retries the same event: answered, not done twice.
    let (code, out) = post(port, &body, Some(&level_signature("whsec-test", &body)));
    assert!(code == 200 && out.contains("Taken already"), "{out}");
    // The same alert seen by polling: still one ticket.
    l.with(|x| x.add_alert("al-w1", "dev-2", "Service stopped", "emergency"));
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    assert_eq!(ticket_count(&s), before + 1);
    // Resolved by webhook: resolves the ticket (setting on).
    let res = json!({ "event_type": "alert_resolved", "event_id": "evt-2", "occurred_at": "2026-12-14T12:05:00.000Z", "data": { "id": "al-w1", "device_id": "dev-2", "name": "Service stopped", "severity": "emergency", "is_resolved": true } });
    let rb = res.to_string().into_bytes();
    assert!(post(port, &rb, Some(&level_signature("whsec-test", &rb))).1.contains("Resolved"));
    // Not JSON, a wrong path: refused.
    let junk = b"not json".to_vec();
    assert_eq!(post(port, &junk, Some(&level_signature("whsec-test", &junk))).0, 400);
    // No longer serving: the receiver closes.
    s.serving.store(false, Ordering::Relaxed);
    s.tick(now());
    std::thread::sleep(Duration::from_millis(200));
    let closed = std::net::TcpStream::connect(("127.0.0.1", port)).map(|mut c| {
        let _ = c.write_all(b"POST /level/webhook HTTP/1.1\r\nContent-Length: 0\r\n\r\n");
        let mut o = String::new();
        let _ = c.read_to_string(&mut o);
        o.is_empty()
    });
    assert!(closed.unwrap_or(true), "nothing answers once the team server stops");
}

/// #89: the hostname is stored in the asset's hostname field, the nickname is the name when set,
/// and `last_seen_at` is read the way the real API sends it: an online device reports the time of
/// the request (the published description), an offline one its stored time, null is unknown and
/// never "now".
#[test]
fn hostname_and_last_check_in_come_from_levels_real_fields() {
    let l = fake();
    l.with(|s| {
        s.set_device_seen("dev-1", false, Some("2026-12-10T08:15:30.000Z"));
        s.set_device_seen("dev-2", true, Some("2020-01-01T00:00:00.000Z")); // online: the API ignores this and says now
        s.add_device("dev-4", "ACME-MAC-01", Some("grp-acme"), "SN-MAC", None);
        s.set_device_seen("dev-4", false, None);
        s.set_device_platform("dev-4", Some("Mac"), Some("Reception iMac"));
    });
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    s.call(A, None, "save_level_settings", &json!({ "settings": settings(&l.base_url(), false), "apiKey": KEY, "webhookSecret": null })).unwrap();
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    let acme = client_id(&s, "Acme Dental");
    s.call(A, None, "set_level_group_client", &json!({ "groupId": "grp-acme", "clientId": acme })).unwrap();
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    let mut got = std::collections::BTreeMap::new();
    for a in s.call(A, None, "client_assets", &json!({ "clientId": acme, "retired": false, "text": "" })).unwrap().as_array().unwrap() {
        let a = &a["asset"];
        got.insert(a["name"].as_str().unwrap().to_string(), (a["hostname"].as_str().unwrap_or("?").to_string(), a["last_seen_at"].as_i64()));
    }
    let want = psa_store::psa_core::parse_seen("2026-12-10T08:15:30.000Z");
    assert_eq!(got["ACME-WS-01"], ("ACME-WS-01".into(), want), "offline: its own last_seen_at, not the import time: {got:?}");
    let (host, seen) = &got["ACME-DC"];
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    assert_eq!(host, "ACME-DC");
    assert!(seen.is_some_and(|t| (now - t).abs() < 120), "online: Level says the current time: {seen:?}");
    // The nickname is the name, the hostname still stored; no last_seen_at is unknown, not now.
    assert_eq!(got["Reception iMac"], ("ACME-MAC-01".into(), None), "{got:?}");
}

#[test]
fn an_information_alert_opens_no_ticket_until_it_rises_to_the_minimum_severity() {
    let l = fake();
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    s.call(A, None, "save_level_settings", &json!({ "settings": settings(&l.base_url(), false), "apiKey": KEY, "webhookSecret": null })).unwrap();
    let v = s.call(A, None, "level_settings", &json!({})).unwrap();
    assert!(v.to_string().contains("warning"), "default minimum shown: {v}");
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    let acme = client_id(&s, "Acme Dental");
    s.call(A, None, "set_level_group_client", &json!({ "groupId": "grp-acme", "clientId": acme })).unwrap();
    l.with(|x| x.add_alert("al-1", "dev-1", "Uptime Exceeds 30 Days", "information"));
    let before = ticket_count(&s);
    let first = s.call(A, None, "level_check_now", &json!({})).unwrap();
    assert!(first.as_str().unwrap().contains("0 tickets opened") && first.as_str().unwrap().contains("below the minimum severity"), "{first}");
    assert_eq!(ticket_count(&s), before, "recorded, no ticket");
    l.with(|x| x.alerts[0]["severity"] = json!("warning"));
    let second = s.call(A, None, "level_check_now", &json!({})).unwrap();
    assert!(second.as_str().unwrap().contains("1 ticket opened"), "{second}");
    s.call(A, None, "level_check_now", &json!({})).unwrap();
    assert_eq!(ticket_count(&s), before + 1, "once");
}
