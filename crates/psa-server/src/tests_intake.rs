//! Email intake (#23) against the stand-in mailbox (`psa-standin`): never a real mailbox.

use super::*;
use psa_standin::imap::FakeImap;
use serde_json::json;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";
const USER: &str = "help@standin.example";
const PASS: &str = "standin-mailbox-pass";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": crate::tests::PW })).unwrap();
}

fn settings(port: u16, enabled: bool) -> Value {
    json!({ "enabled": enabled, "host": "127.0.0.1", "port": port, "security": "plain", "username": USER, "folder": "INBOX", "poll_minutes": 2 })
}

fn mail(from: &str, subject: &str, id: &str, body: &str) -> Vec<u8> {
    format!("From: {from}\r\nTo: {USER}\r\nSubject: {subject}\r\nMessage-ID: <{id}>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n").into_bytes()
}

fn ticket_count(s: &Server) -> i64 {
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 1 });
    s.call(A, None, "list_tickets", &q).unwrap()["total"].as_i64().unwrap()
}

/// A sample client with a contact whose address the tests send from.
fn contact(s: &Server) -> (Id, String) {
    let c = &s.call(A, None, "list_clients", &json!({ "text": "Acme Dental" })).unwrap()[0];
    let id = c["id"].as_i64().unwrap();
    s.call(A, None, "add_contact", &json!({ "clientId": id, "name": "Morgan Intake", "email": "morgan@acme-dental.example", "phone": "" })).unwrap();
    (id, "morgan@acme-dental.example".into())
}

#[test]
fn the_mailbox_is_read_from_now_once_per_message_and_replies_thread() {
    let m = FakeImap::start(USER, PASS);
    m.with(|x| {
        x.add(&mail("old@somewhere.example", "Old newsletter", "old1@x", "old"));
        x.add(&mail("old@somewhere.example", "Older", "old2@x", "old"));
    });
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    sign_in(&s, C, "skyler");
    let (acme, addr) = contact(&s);
    s.call(A, None, "save_intake_settings", &json!({ "settings": settings(m.port(), true), "password": PASS })).unwrap();
    let v = s.call(A, None, "intake_settings", &json!({})).unwrap();
    assert!(v["password_set"] == true && !v.to_string().contains(PASS), "the password never reaches a desktop");
    assert!(s.call(A, None, "intake_test", &json!({})).unwrap().as_str().unwrap().contains("holds 2 messages"));
    // The first check starts from now: the two old messages are left alone.
    let before = ticket_count(&s);
    let first = s.call(A, None, "intake_check_now", &json!({})).unwrap();
    assert!(first.as_str().unwrap().contains("2 messages already in the folder are left alone"), "{first}");
    assert_eq!(ticket_count(&s), before);
    // New mail: a known contact, an unknown sender, an HTML one with a script and a tracker.
    m.with(|x| {
        x.add(&mail(&format!("Morgan <{addr}>"), "Scanner not working", "n1@acme", "The scanner shows error 5."));
        x.add(&mail("stranger@new.example", "Quote please", "n2@new", "Can you quote for 3 laptops?"));
    });
    let second = s.call(A, None, "intake_check_now", &json!({})).unwrap();
    assert!(second.as_str().unwrap().starts_with("1 new ticket, 0 replies, 1 to sort"), "{second}");
    assert_eq!(ticket_count(&s), before + 1);
    let q = json!({ "query": { "status_ids": [], "client_id": acme, "assignee": "anyone", "text": "Scanner not working", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 5 });
    let row = s.call(A, None, "list_tickets", &q).unwrap()["rows"][0].clone();
    let (tid, r) = (row["id"].as_i64().unwrap(), row["reference"].as_str().unwrap().to_string());
    // The reply threads onto the ticket; the same message seen again (copied back) is not taken twice.
    let reply = mail(&addr, &format!("Re: Scanner not working [{r}]"), "n3@acme", "It works after a restart.\r\n\r\nOn Mon, Help wrote:\r\n> old");
    m.with(|x| {
        x.add(&reply);
        x.add(&reply);
    });
    let third = s.call(A, None, "intake_check_now", &json!({})).unwrap();
    assert!(third.as_str().unwrap().starts_with("0 new tickets, 1 reply, 0 to sort, 1 skipped"), "{third}");
    let det = s.call(A, None, "ticket_detail", &json!({ "id": tid })).unwrap();
    assert!(det.to_string().contains("It works after a restart.") && !det.to_string().contains("> old"));
    // Read-only: nothing but reading went to the mailbox.
    let cmds = m.with(|x| x.commands.clone());
    assert!(cmds.iter().all(|c| { let u = c.to_ascii_uppercase(); ["LOGIN", "EXAMINE", "UID SEARCH", "UID FETCH", "LOGOUT"].iter().any(|k| u.contains(k)) }), "{cmds:?}");
    assert!(cmds.iter().filter(|c| c.contains("FETCH")).all(|c| c.contains("BODY.PEEK[]")), "messages stay unread");
    assert!(!cmds.iter().any(|c| c.contains(PASS)));
    // The Unsorted list: in the header for people who may sort it; assign opens a ticket.
    assert_eq!(s.call(A, None, "header", &json!({})).unwrap()["unsorted_mail"], 1);
    assert_eq!(s.call(C, None, "header", &json!({})).unwrap()["unsorted_mail"], 0, "finance does not sort mail");
    let u = s.call(B, None, "unsorted_mail", &json!({})).unwrap();
    assert!(u[0]["why"].as_str().unwrap().contains("stranger@new.example is not a contact"));
    let t2 = s.call(B, None, "assign_mail", &json!({ "id": u[0]["id"], "clientId": acme })).unwrap();
    assert!(t2.as_i64().is_some());
    assert_eq!(ticket_count(&s), before + 2);
    assert!(s.call(C, None, "assign_mail", &json!({ "id": 1, "clientId": acme })).unwrap_err().contains("Tickets: create"));
    // UIDs renumbered by the server: read again from the start, nothing doubled.
    m.with(|x| x.uidvalidity += 1);
    let fourth = s.call(A, None, "intake_check_now", &json!({})).unwrap();
    assert!(fourth.as_str().unwrap().starts_with("0 new tickets, 0 replies, 2 to sort"), "the two old ones are new to the PSA now: {fourth}");
    assert_eq!(ticket_count(&s), before + 2);
}

#[test]
fn attachments_are_kept_and_saved_from_their_ticket() {
    let m = FakeImap::start(USER, PASS);
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    let (_, addr) = contact(&s);
    s.call(A, None, "save_intake_settings", &json!({ "settings": settings(m.port(), true), "password": PASS })).unwrap();
    s.call(A, None, "intake_check_now", &json!({})).unwrap();
    let raw = format!(
        "From: {addr}\r\nSubject: Error log\r\nMessage-ID: <att@acme>\r\nContent-Type: multipart/mixed; boundary=Z\r\n\r\n--Z\r\nContent-Type: text/html\r\n\r\n<p>See the log</p><script>alert(1)</script><img src=\"http://track.example/o.gif\">\r\n--Z\r\nContent-Type: text/plain; name=\"error.log\"\r\nContent-Disposition: attachment; filename=\"error.log\"\r\nContent-Transfer-Encoding: base64\r\n\r\nRVJST1IgNQ==\r\n--Z--\r\n"
    );
    m.with(|x| x.add(raw.as_bytes()));
    s.call(A, None, "intake_check_now", &json!({})).unwrap();
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "Error log", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 5 });
    let tid = s.call(A, None, "list_tickets", &q).unwrap()["rows"][0]["id"].as_i64().unwrap();
    let det = s.call(A, None, "ticket_detail", &json!({ "id": tid })).unwrap().to_string();
    assert!(det.contains("See the log") && !det.contains("alert(1)") && det.contains("1 remote image in the email was not loaded"), "{det}");
    let atts = s.call(A, None, "ticket_attachments", &json!({ "ticketId": tid })).unwrap();
    assert_eq!((atts[0]["filename"].as_str(), atts[0]["size"].as_str()), (Some("error.log"), Some("7 bytes")));
    let f = s.call(A, None, "save_attachment", &json!({ "id": atts[0]["id"] })).unwrap();
    assert_eq!(f["folder"], "Attachments");
    assert!(f["name"].as_str().unwrap().ends_with(" error.log"));
    assert_eq!(unbase64(f["data"].as_str().unwrap()).unwrap(), b"ERROR 5");
}

#[test]
fn failures_are_sentences_and_the_schedule_keeps_its_interval() {
    let m = FakeImap::start(USER, PASS);
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    // Plain IMAP to another computer is refused.
    let mut far = settings(m.port(), false);
    far["host"] = json!("imap.example.com");
    assert!(s.call(A, None, "save_intake_settings", &json!({ "settings": far, "password": PASS })).unwrap_err().contains("only allowed to this computer"));
    // A wrong password: a sentence.
    s.call(A, None, "save_intake_settings", &json!({ "settings": settings(m.port(), true), "password": "wrong" })).unwrap();
    let e = s.call(A, None, "intake_check_now", &json!({})).unwrap_err();
    assert!(e.contains("refused the user name or password") && e.contains("AUTHENTICATIONFAILED"), "{e}");
    // Right password; then the mailbox refuses: the last success is kept.
    s.call(A, None, "save_intake_settings", &json!({ "settings": settings(m.port(), true), "password": PASS })).unwrap();
    s.call(A, None, "intake_check_now", &json!({})).unwrap();
    m.with(|x| x.refuse = true);
    assert!(s.call(A, None, "intake_check_now", &json!({})).is_err());
    let st = s.call(A, None, "intake_settings", &json!({})).unwrap();
    assert!(st["failing"] == true && st["status"].as_str().unwrap().contains("last success:") && !st["status"].as_str().unwrap().contains("never"), "{st}");
    m.with(|x| x.refuse = false);
    // Nothing listening.
    s.call(A, None, "save_intake_settings", &json!({ "settings": settings(9, true), "password": null })).unwrap();
    assert!(s.call(A, None, "intake_check_now", &json!({})).unwrap_err().contains("could not be reached"));
    // The schedule: every 2 minutes, and not at all when turned off.
    s.call(A, None, "save_intake_settings", &json!({ "settings": settings(m.port(), true), "password": null })).unwrap();
    let logins = |m: &FakeImap| m.with(|x| x.commands.iter().filter(|c| c.contains("LOGIN")).count());
    let t0 = now() + 3600;
    let n = logins(&m);
    s.tick(t0);
    assert_eq!(logins(&m), n + 1);
    s.tick(t0 + 30);
    assert_eq!(logins(&m), n + 1, "not again within 2 minutes");
    s.tick(t0 + 120);
    assert_eq!(logins(&m), n + 2);
    s.call(A, None, "save_intake_settings", &json!({ "settings": settings(m.port(), false), "password": null })).unwrap();
    s.tick(t0 + 600);
    assert_eq!(logins(&m), n + 2, "off means off");
}
