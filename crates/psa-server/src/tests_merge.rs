//! Queue columns and merging tickets (#80) through the server's commands and its guard.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "mmmmmmmmmmmmmmmmmmmmmmmmmmmmmma";
const B: &str = "mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmb";
const C: &str = "mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(m) if m.contains(words))
}

fn queue(s: &Server, who: &str, column: &str, descending: bool, offset: i64, limit: i64) -> Value {
    let q = json!({ "status_ids": [1, 2, 3, 4, 5, 6], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null });
    s.call(who, None, "list_tickets", &json!({ "query": q, "sort": { "column": column, "descending": descending }, "offset": offset, "limit": limit })).unwrap()
}

/// #66, now from the catalog: every column the queue can show sorts, both ways, and the sort
/// loses and repeats nothing.
#[test]
fn every_queue_column_sorts_both_ways_and_the_screen_draws_each() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let cat = queue_column_catalog();
    assert!(cat.len() >= 15, "{}", cat.len());
    let all = queue(&s, A, "queue", false, 0, 100)["total"].as_i64().unwrap();
    let ids = |v: &Value| v["rows"].as_array().unwrap().iter().map(|r| r["id"].as_i64().unwrap()).collect::<Vec<_>>();
    for c in &cat {
        let col = serde_json::to_value(c.sort).unwrap();
        assert!(col != json!("queue"), "the queue column {} has no sort of its own", c.label);
        for desc in [false, true] {
            let (p1, p2) = (queue(&s, A, col.as_str().unwrap(), desc, 0, 40), queue(&s, A, col.as_str().unwrap(), desc, 40, 40));
            assert_eq!(p1["total"].as_i64().unwrap(), all, "{} total", c.label);
            let mut seen: Vec<i64> = ids(&p1);
            seen.extend(ids(&p2));
            let n = seen.len() as i64;
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len() as i64, n, "{} {} repeats a ticket", c.label, desc);
            assert_eq!(n, all.min(80), "{} {} loses a ticket", c.label, desc);
        }
    }
}

#[test]
fn columns_are_each_persons_own_and_refusals_are_sentences() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    sign_in(&s, B, "jamie");
    let v = s.call(A, None, "queue_columns", &json!({})).unwrap();
    assert_eq!(v["mine"], v["standard"]);
    assert_eq!(v["catalog"].as_array().unwrap().len(), queue_column_catalog().len());
    let mine = json!(["ref", "title", "status", "assignee"]);
    let saved = s.call(A, None, "set_queue_columns", &json!({ "columns": mine })).unwrap();
    assert_eq!(saved["mine"], mine);
    assert_eq!(s.call(A, None, "queue_columns", &json!({})).unwrap()["mine"], mine);
    assert_eq!(s.call(B, None, "queue_columns", &json!({})).unwrap()["mine"], v["standard"], "Jamie's queue is untouched");
    assert!(refused(s.call(A, None, "set_queue_columns", &json!({ "columns": ["ref", "nope", "title"] })), "not a queue column"));
    assert!(refused(s.call(A, None, "set_queue_columns", &json!({ "columns": ["ref", "client"] })), "Title column cannot be hidden"));
    assert_eq!(s.call(A, None, "queue_columns", &json!({})).unwrap()["mine"], mine, "a refusal changes nothing");
    let back = s.call(A, None, "reset_queue_columns", &json!({})).unwrap();
    assert_eq!(back["mine"], back["standard"]);
}

fn two_tickets_of_one_client(s: &Server) -> (Id, Id) {
    let mut d = lk(&s.desk);
    let tech = d.add_tech("Mergey").unwrap();
    let client = d.list_clients("").unwrap()[0].id;
    let mk = |d: &mut Desk, title: &str| d.create_ticket(&NewTicket { client_id: client, title: title.into(), ..Default::default() }, Some(tech), now()).unwrap();
    let a = mk(&mut d, "Wifi drops in the meeting room");
    let b = mk(&mut d, "Meeting room wifi keeps dropping");
    d.add_note(a, Some(tech), "Seen on two laptops", false, now()).unwrap();
    d.log_time(a, tech, 45, Some(true), "Site visit", Some(2), now()).unwrap();
    (a, b)
}

#[test]
fn merging_is_a_permission_previewed_refused_in_sentences_and_leaves_a_read_only_pointer() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "skyler");
    sign_in(&s, C, "robin");
    let (dup, keep) = two_tickets_of_one_client(&s);
    // Finance cannot merge; a technician can.
    assert!(s.call(B, None, "merge_ticket", &json!({ "ticketId": dup, "intoId": keep })).is_err());
    let cands = s.call(C, None, "merge_targets", &json!({ "ticketId": dup, "text": "meeting room" })).unwrap();
    assert!(cands.as_array().unwrap().iter().any(|c| c["id"] == json!(keep)));
    assert!(cands.as_array().unwrap().iter().all(|c| c["id"] != json!(dup)));
    let p = s.call(C, None, "merge_preview", &json!({ "ticketId": dup, "intoId": keep })).unwrap();
    assert_eq!((p["refusal"].as_str().unwrap(), p["notes"].as_i64().unwrap(), p["time"].as_str().unwrap()), ("", 1, "45m"), "{p}");
    let other_client = lk(&s.desk).list_clients("").unwrap()[1].id;
    let stranger = { let mut d = lk(&s.desk); d.create_ticket(&NewTicket { client_id: other_client, title: "Elsewhere".into(), ..Default::default() }, None, now()).unwrap() };
    let p2 = s.call(C, None, "merge_preview", &json!({ "ticketId": dup, "intoId": stranger })).unwrap();
    assert!(p2["refusal"].as_str().unwrap().contains("same client"), "{p2}");
    assert!(refused(s.call(C, None, "merge_ticket", &json!({ "ticketId": dup, "intoId": stranger })), "same client"));
    let said = s.call(C, None, "merge_ticket", &json!({ "ticketId": dup, "intoId": keep })).unwrap();
    assert!(said.as_str().unwrap().contains("was merged into") && said.as_str().unwrap().contains("45m"), "{said}");
    // The merged ticket points at the survivor and offers nothing to do.
    let a = s.call(C, None, "ticket_detail", &json!({ "id": dup })).unwrap();
    assert!(a["merged_into"]["reference"].as_str().unwrap().starts_with("T-"), "{}", a["merged_into"]);
    assert_eq!((a["can_resolve_close"].clone(), a["allowed"].as_array().unwrap().len()), (json!(false), 0));
    assert!(refused(s.call(C, None, "add_note", &json!({ "ticketId": dup, "body": "hi", "internal": false })), "merged into another ticket"));
    // The survivor shows both timelines, labelled, and the time.
    let b = s.call(C, None, "ticket_detail", &json!({ "id": keep })).unwrap();
    assert_eq!(b["logged"], json!("45m"));
    assert_eq!(b["merged_from"].as_array().unwrap().len(), 1);
    let ev = b["events"].as_array().unwrap();
    assert!(ev.iter().any(|e| e["from"] == a["reference"] && e["body"] == "Seen on two laptops"), "{ev:?}");
    assert!(ev.iter().any(|e| e["from"] == json!("") && e["body"].as_str().unwrap_or("").contains("was merged into this ticket")));
    // The queue marks it.
    let q = queue(&s, A, "queue", false, 0, 100);
    let row = q["rows"].as_array().unwrap().iter().find(|r| r["id"] == json!(dup)).unwrap();
    assert_eq!(row["merged_into"], b["reference"]);
    assert_eq!(row["status_label"], json!("Closed"));
}
