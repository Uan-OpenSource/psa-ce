//! Labour-type time requirements (#84) through the server: Manager sets the rules, a technician's
//! time follows them, the preview says what saving does, and the guard classifies every command.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "tttttttttttttttttttttttttttttta";
const B: &str = "ttttttttttttttttttttttttttttttb";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

#[test]
fn a_manager_sets_a_rule_and_a_technicians_time_and_preview_follow_it() {
    let s = sample_server();
    sign_in(&s, A, "jamie"); // manager
    sign_in(&s, B, "robin"); // technician
    let v = s.call(A, None, "time_rules", &json!({})).unwrap();
    assert!(v["rules"].as_array().unwrap().iter().any(|r| r["target"] == "Project" && r["kind"] == "work_type"), "the sample's rule: {v}");
    let onsite = v["work_types"].as_array().unwrap().iter().find(|w| w["name"] == "Onsite").unwrap()["id"].as_i64().unwrap();
    assert!(!v["items"].as_array().unwrap().is_empty(), "labour items without a rule are offered");
    // A technician cannot set one; the manager can.
    let rule = json!({ "rule": { "id": 0, "work_type_id": onsite, "charge_item_id": null, "min_minutes": 0, "round_minutes": 15, "round_up": true, "min_visit_minutes": 60, "require_note": true } });
    assert!(s.call(B, None, "save_time_rule", &rule).is_err());
    let id = s.call(A, None, "save_time_rule", &rule).unwrap().as_i64().unwrap();
    let bad = s.call(A, None, "save_time_rule", &json!({ "rule": { "id": 0, "work_type_id": onsite, "charge_item_id": 1, "min_minutes": 5, "round_minutes": 0, "round_up": true, "min_visit_minutes": 0, "require_note": false } }));
    assert!(matches!(&bad, Err(m) if m.contains("one work type or one charge item")), "{bad:?}");
    // The technician previews, is refused without a note, then logs and gets what was previewed.
    let ticket = {
        let mut d = lk(&s.desk);
        let c = d.list_clients("").unwrap()[0].id;
        d.create_ticket(&NewTicket { client_id: c, title: "Rack the switch".into(), ..Default::default() }, None, now()).unwrap()
    };
    let p = s.call(B, None, "time_preview", &json!({ "ticketId": ticket, "minutes": 20, "workTypeId": onsite, "chargeItemId": null, "note": "" })).unwrap();
    assert_eq!((p["worked"].as_i64(), p["billed"].as_i64(), p["note_required"].as_bool()), (Some(20), Some(60), Some(true)), "{p}");
    assert!(p["note_problem"].as_str().unwrap().contains("Onsite time needs a note"));
    let r = s.call(B, None, "log_time", &json!({ "ticketId": ticket, "minutes": 20, "billable": null, "note": "", "workTypeId": onsite }));
    assert!(matches!(&r, Err(m) if m.contains("Onsite time needs a note")), "{r:?}");
    s.call(B, None, "log_time", &json!({ "ticketId": ticket, "minutes": 20, "billable": null, "note": "Racked it", "workTypeId": onsite })).unwrap();
    let d = s.call(B, None, "ticket_detail", &json!({ "id": ticket })).unwrap();
    assert_eq!(d["minutes_logged"], 60, "{d}");
    s.call(A, None, "delete_time_rule", &json!({ "id": id })).unwrap();
}
