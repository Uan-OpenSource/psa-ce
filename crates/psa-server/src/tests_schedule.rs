//! Schedule and dispatch (#40) through the server's commands and the role guard.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "sssssssssssssssssssssssssssssssa";
const B: &str = "sssssssssssssssssssssssssssssssb";
const C: &str = "sssssssssssssssssssssssssssssssc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(m) if m.contains(words))
}

/// A technician drops an unscheduled ticket on a slot (assigned to them when it was nobody's),
/// books a visit with travel that clashes and sees the clash, exports their iCal; the dashboard's
/// My schedule lists the day; Finance has no schedule; only a manager removes an entry.
#[test]
fn tickets_are_booked_clashes_shown_and_exported() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    sign_in(&s, B, "skyler");
    sign_in(&s, C, "jamie");
    let today = s.call(A, None, "today", &json!({})).unwrap().as_str().unwrap().to_string();
    let v = s.call(A, None, "dispatch_view", &json!({ "techs": [], "from": today, "days": 1 })).unwrap();
    let me = v["me"].as_i64().unwrap();
    assert!(v["people"].as_array().unwrap().len() >= 4);
    assert!(v["entries"].as_array().unwrap().len() >= 3, "the sample has a day of bookings: {}", v["entries"]);
    // A new unassigned ticket is unscheduled.
    let client = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["id"].as_i64().unwrap();
    let tid = s.call(C, None, "create_ticket", &json!({ "input": { "client_id": client, "contact_id": null, "title": "Scanner jams", "priority": null, "assign": "unassigned", "description": "", "board_id": null, "category_id": null } })).unwrap().as_i64().unwrap();
    let v = s.call(A, None, "dispatch_view", &json!({ "techs": [], "from": today, "days": 1 })).unwrap();
    let un = v["unscheduled"].as_array().unwrap();
    let nobodys = un.iter().find(|u| u["id"] == tid).expect("the new ticket is unscheduled").clone();
    assert_eq!(nobodys["assignee"], "");
    // Tomorrow, so the sample's bookings today do not get in the way.
    let tomorrow = (chrono::NaiveDate::parse_from_str(&today, "%Y-%m-%d").unwrap() + chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
    let said = s.call(A, None, "book_ticket", &json!({ "ticketId": tid, "techId": me, "start": format!("{tomorrow}T10:00"), "minutes": 60 })).unwrap();
    assert!(said.as_str().unwrap().contains("is now theirs"), "{said}");
    assert_eq!(s.call(A, None, "ticket_detail", &json!({ "id": tid })).unwrap()["ticket"]["assignee_id"].as_i64(), Some(me));
    // A visit at 10:30 with 30 minutes' travel clashes with it.
    let form = json!({ "id": null, "tech_id": me, "kind": "on_site", "ticket": nobodys["reference"], "title": "", "start": format!("{tomorrow}T11:00"), "end": format!("{tomorrow}T12:00"), "travel_before": "45", "travel_after": "30", "note": "Bring a spare toner" });
    let visit = s.call(A, None, "save_schedule_entry", &json!({ "form": form })).unwrap().as_i64().unwrap();
    let v = s.call(A, None, "dispatch_view", &json!({ "techs": [me], "from": tomorrow, "days": 1 })).unwrap();
    let ev = v["entries"].as_array().unwrap().iter().find(|e| e["entry"]["id"] == visit).unwrap().clone();
    assert!(ev["conflicts"][0].as_str().unwrap().starts_with("Overlaps"), "{ev}");
    assert_eq!(ev["blocks"][0]["from_min"], 10 * 60 + 15, "travel included on the grid");
    assert!(refused(s.call(A, None, "save_schedule_entry", &json!({ "form": { "id": null, "tech_id": me, "kind": "time_off", "ticket": "", "title": "Out", "start": format!("{tomorrow}T15:00"), "end": format!("{tomorrow}T14:00"), "travel_before": "", "travel_after": "", "note": "" } })), "after the start"));
    // iCal: the tech's entries, travel folded in.
    let f = s.call(A, None, "export_schedule_ics", &json!({ "techId": me })).unwrap();
    let ics = String::from_utf8(unbase64(f["data"].as_str().unwrap()).unwrap()).unwrap();
    assert!(f["name"].as_str().unwrap().ends_with(".ics") && f["folder"] == "Exports");
    assert!(ics.starts_with("BEGIN:VCALENDAR\r\n") && ics.contains(&format!("UID:psa-schedule-{visit}@psa.local")) && ics.replace("\r\n ", "").contains("Bring a spare toner"), "{ics}");
    // Roles: a technician cannot remove; Finance has no schedule; a manager removes.
    assert!(refused(s.call(A, None, "remove_schedule_entry", &json!({ "id": visit })), "Schedule: delete"));
    assert!(refused(s.call(B, None, "dispatch_view", &json!({ "techs": [], "from": today, "days": 1 })), "Schedule: view"));
    s.call(C, None, "remove_schedule_entry", &json!({ "id": visit })).unwrap();
    let v = s.call(A, None, "dispatch_view", &json!({ "techs": [me], "from": tomorrow, "days": 1 })).unwrap();
    assert!(!v["entries"].as_array().unwrap().iter().any(|e| e["entry"]["id"] == visit));
    // My schedule: what is booked for me from now to the end of tomorrow.
    let mine = s.call(A, None, "my_schedule", &json!({})).unwrap();
    assert!(mine.as_array().unwrap().iter().any(|e| e["entry"]["ticket_id"] == tid), "{mine}");
}
