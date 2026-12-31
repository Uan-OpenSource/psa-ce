//! Custom statuses and priorities (#77) through the server: everyone signed in reads the rows,
//! only the ticket settings permission changes them, and a ticket moves by status id.

use super::*;
use serde_json::json;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": crate::tests::PW })).unwrap();
}

#[test]
fn rows_are_read_by_everyone_changed_by_settings_and_a_ticket_moves_by_id() {
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    // Everyone reads the rows and the boot lists carry them.
    for who in [A, B] {
        let w = s.call(who, None, "workflow", &json!({})).unwrap();
        assert_eq!(w["statuses"].as_array().unwrap().len(), 6);
        assert_eq!(w["priorities"].as_array().unwrap().len(), 4);
    }
    let boot = s.call(B, None, "boot", &json!({})).unwrap();
    assert_eq!(boot["statuses"][2]["name"], "Waiting on client");
    assert_eq!(boot["priorities"][0]["name"], "Urgent");
    // A technician cannot change them; every writing command says why.
    let status = json!({ "input": { "name": "Triage", "colour": "teal", "kind": "open", "pauses_sla": false, "board_id": null } });
    let prio = json!({ "input": { "name": "Critical", "colour": "red" }, "likeId": 4 });
    for (cmd, args) in [
        ("add_status", status.clone()),
        ("update_status", json!({ "id": 1, "input": status["input"] })),
        ("set_status_retired", json!({ "id": 2, "retired": true, "replacementId": 1 })),
        ("delete_status", json!({ "id": 1 })),
        ("move_status_row", json!({ "id": 2, "delta": -1 })),
        ("add_priority", prio.clone()),
        ("update_priority", json!({ "id": 1, "input": prio["input"] })),
        ("set_priority_retired", json!({ "id": 1, "retired": true, "replacementId": 2 })),
        ("delete_priority", json!({ "id": 1 })),
        ("move_priority_row", json!({ "id": 1, "delta": -1 })),
        ("set_level_priority_map", json!({ "map": { "ids": [1, 2, 3, 4] } })),
    ] {
        assert!(s.call(B, None, cmd, &args).unwrap_err().contains("Change settings"), "{cmd}");
    }
    // An administrator adds rows; a ticket takes them by id and the queue says their names.
    let triage = s.call(A, None, "add_status", &status).unwrap().as_i64().unwrap();
    let critical = s.call(A, None, "add_priority", &prio).unwrap().as_i64().unwrap();
    assert!(s.call(A, None, "add_status", &status).unwrap_err().contains("already a status"));
    let client = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["id"].as_i64().unwrap();
    let t = s.call(A, None, "create_ticket", &json!({ "input": { "client_id": client, "contact_id": null, "title": "Printer", "priority_id": critical, "assign": "board_default", "description": "", "board_id": null, "category_id": null } })).unwrap().as_i64().unwrap();
    s.call(B, None, "move_status", &json!({ "ticketId": t, "statusId": triage })).unwrap();
    let det = s.call(B, None, "ticket_detail", &json!({ "id": t })).unwrap();
    assert_eq!((det["status_label"].as_str(), det["priority_label"].as_str()), (Some("Triage"), Some("Critical")));
    assert!(det["allowed"].as_array().unwrap().iter().all(|c| c["key"].as_i64() != Some(triage)), "not offered the row it is in");
    let q = json!({ "query": { "status_ids": [triage], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": critical, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 5 });
    let rows = s.call(B, None, "list_tickets", &q).unwrap();
    assert_eq!(rows["total"], 1);
    assert_eq!((rows["rows"][0]["status_label"].as_str(), rows["rows"][0]["status"]["colour"].as_str()), (Some("Triage"), Some("teal")));
    // Retiring needs the replacement; the ticket moves with its history line.
    assert!(s.call(A, None, "set_status_retired", &json!({ "id": triage, "retired": true, "replacementId": null })).unwrap_err().contains("replacement"));
    s.call(A, None, "set_status_retired", &json!({ "id": triage, "retired": true, "replacementId": 2 })).unwrap();
    assert_eq!(s.call(B, None, "ticket_detail", &json!({ "id": t })).unwrap()["status_label"], "Open");
    // The Level map is a setting: readable by those who view settings, changed by those who change them.
    assert!(s.call(B, None, "level_priority_map", &json!({})).is_err());
    s.call(A, None, "set_level_priority_map", &json!({ "map": { "ids": [1, 2, 3, critical] } })).unwrap();
    assert_eq!(s.call(A, None, "level_priority_map", &json!({})).unwrap()["ids"][3], critical);
}
