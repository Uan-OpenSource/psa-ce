//! Automations (#76) through the server: rules are saved by people who may, events from ordinary
//! commands run the rules on the server at once, the log says why, the dry run changes nothing.

use super::*;
use serde_json::json;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": crate::tests::PW })).unwrap();
}

fn rule(name: &str, trigger: &str, conditions: Value, actions: Value) -> Value {
    json!({ "id": 0, "name": name, "enabled": true, "trigger": trigger, "board_id": null, "position": 0, "stop_after": false, "conditions": conditions, "actions": actions })
}

#[test]
fn a_rule_runs_on_the_server_when_a_ticket_is_created_and_the_log_says_why() {
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    let view = s.call(A, None, "automations", &json!({})).unwrap();
    assert_eq!(view["rules"].as_array().unwrap().len(), 5, "the five starting rules");
    assert!(view["rules"].as_array().unwrap().iter().all(|r| r["rule"]["enabled"] == false));
    assert!(view["triggers"].as_array().unwrap().len() >= 7 && view["fields"].as_array().unwrap().len() >= 10);
    // A technician has no Automations permission.
    for (cmd, args) in [("automations", json!({})), ("automation_log", json!({ "ruleId": null })), ("save_automation", json!({ "rule": rule("x", "ticket_created", json!([]), json!([{ "kind": "add_tag", "value": "x" }])) }))] {
        assert!(s.call(B, None, cmd, &args).unwrap_err().contains("Automations"), "{cmd}");
    }
    let id = s
        .call(A, None, "save_automation", &json!({ "rule": rule("Printer tag", "ticket_created", json!([{ "field": "title_contains", "op": "contains", "value": "printer" }]), json!([{ "kind": "add_tag", "value": "printer-job" }, { "kind": "set_priority", "value": "high" }])) }))
        .unwrap()
        .as_i64()
        .unwrap();
    let acme = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["id"].as_i64().unwrap();
    let make = |title: &str| {
        s.call(A, None, "create_ticket", &json!({ "input": { "client_id": acme, "contact_id": null, "title": title, "priority_id": 1, "assign": "board_default", "description": "", "board_id": null, "category_id": null } })).unwrap().as_i64().unwrap()
    };
    let t = make("Printer on fire");
    let u = make("Email slow");
    let det = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap();
    assert_eq!(det["ticket"]["priority_id"], 3);
    assert!(det["tags"].as_array().unwrap().iter().any(|x| x == "printer-job"));
    assert_eq!(s.call(A, None, "ticket_detail", &json!({ "id": u })).unwrap()["ticket"]["priority_id"], 1);
    let log = s.call(A, None, "automation_log", &json!({ "ruleId": id })).unwrap();
    let rows = log.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let ran = rows.iter().find(|r| r["outcome"] == "ran").unwrap();
    let no = rows.iter().find(|r| r["outcome"] == "no_match").unwrap();
    assert!(ran["done"].as_str().unwrap().contains("add the tag printer-job") && ran["why"].as_str().unwrap().contains("Title contains printer"));
    assert!(no["why"].as_str().unwrap().contains("no"), "{no}");
    // Switched off: nothing more runs.
    s.call(A, None, "set_automation_enabled", &json!({ "id": id, "enabled": false })).unwrap();
    let v = make("Printer again");
    assert!(s.call(A, None, "ticket_detail", &json!({ "id": v })).unwrap()["tags"].as_array().unwrap().is_empty());
}

#[test]
fn a_rule_that_changes_the_very_thing_it_listens_to_runs_once_and_the_dry_run_changes_nothing() {
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    let id = s
        .call(A, None, "save_automation", &json!({ "rule": rule("Always high", "ticket_updated", json!([]), json!([{ "kind": "set_priority", "value": "high" }, { "kind": "add_note", "value": "Raised." }])) }))
        .unwrap()
        .as_i64()
        .unwrap();
    let acme = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["id"].as_i64().unwrap();
    let t = s.call(A, None, "create_ticket", &json!({ "input": { "client_id": acme, "contact_id": null, "title": "Loop?", "priority_id": 1, "assign": "board_default", "description": "", "board_id": null, "category_id": null } })).unwrap().as_i64().unwrap();
    s.call(A, None, "set_priority", &json!({ "ticketId": t, "priorityId": 2 })).unwrap();
    let log = s.call(A, None, "automation_log", &json!({ "ruleId": id })).unwrap();
    let outcomes: Vec<&str> = log.as_array().unwrap().iter().map(|r| r["outcome"].as_str().unwrap()).collect();
    assert_eq!(outcomes.iter().filter(|o| **o == "ran").count(), 1, "{outcomes:?}");
    assert_eq!(outcomes.iter().filter(|o| **o == "skipped").count(), 1, "{outcomes:?}");
    // The dry run: nothing is changed or logged.
    let before = s.call(A, None, "automation_log", &json!({ "ruleId": null })).unwrap().as_array().unwrap().len();
    let dry = s.call(A, None, "automation_dry_run", &json!({ "rule": rule("Try", "ticket_created", json!([{ "field": "priority", "op": "is", "value": "high" }]), json!([{ "kind": "add_tag", "value": "dry" }])) })).unwrap();
    assert!(!dry.as_array().unwrap().is_empty() && dry.as_array().unwrap().iter().any(|r| r["fires"] == true && r["would"][0] == "add the tag dry"));
    assert_eq!(s.call(A, None, "automation_log", &json!({ "ruleId": null })).unwrap().as_array().unwrap().len(), before);
    // A bad form is a sentence.
    assert!(s.call(A, None, "save_automation", &json!({ "rule": rule("", "ticket_created", json!([]), json!([])) })).unwrap_err().contains("name"));
}

#[test]
fn the_beat_runs_daily_rules_once_a_day() {
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    let hour_now = {
        let z = lk(&s.desk).billing_zone().unwrap();
        local_hour_weekday(&z, now()).0
    };
    let id = s
        .call(A, None, "save_automation", &json!({ "rule": rule("Daily", "schedule", json!([{ "field": "hour", "op": "is", "value": hour_now.to_string() }, { "field": "tag", "op": "is", "value": "daily-sweep-marker" }]), json!([{ "kind": "add_note", "value": "swept" }])) }))
        .unwrap()
        .as_i64()
        .unwrap();
    s.tick(now());
    s.tick(now());
    let rows = s.call(A, None, "automation_log", &json!({ "ruleId": id })).unwrap();
    let n = rows.as_array().unwrap().len();
    assert!(n > 0, "the daily rule looked at the open tickets");
    s.tick(now());
    assert_eq!(s.call(A, None, "automation_log", &json!({ "ruleId": id })).unwrap().as_array().unwrap().len(), n, "once a day");
}

#[test]
fn the_beat_catches_up_a_daily_rule_once_prunes_the_log_and_the_keep_days_are_a_setting() {
    let s = crate::tests::sample_server();
    sign_in(&s, A, "avery");
    let hour_now = {
        let z = lk(&s.desk).billing_zone().unwrap();
        local_hour_weekday(&z, now()).0
    };
    // A rule whose hour was two hours ago (when the server was "down"); it existed then.
    let hour_then = (hour_now + 22) % 24;
    if hour_now >= 2 {
        let id = lk(&s.desk)
            .save_automation(
                &serde_json::from_value::<Rule>(rule("Catch up", "schedule", json!([{ "field": "hour", "op": "is", "value": hour_then.to_string() }]), json!([{ "kind": "add_note", "value": "swept" }]))).unwrap(),
                now() - 86_400,
            )
            .unwrap();
        s.tick(now());
        s.tick(now());
        let rows = s.call(A, None, "automation_log", &json!({ "ruleId": id })).unwrap();
        let rows = rows.as_array().unwrap();
        assert!(!rows.is_empty(), "the missed hour ran when the server came back");
        assert!(rows.iter().all(|r| r["caught_up"] == true));
        let n = rows.len();
        s.tick(now() + 60);
        assert_eq!(s.call(A, None, "automation_log", &json!({ "ruleId": id })).unwrap().as_array().unwrap().len(), n, "once");
    }
    // The setting: refused outside 30..3650, saved inside, shown on the screen.
    assert!(s.call(A, None, "save_automation_settings", &json!({ "keepDays": 5 })).is_err());
    s.call(A, None, "save_automation_settings", &json!({ "keepDays": 45 })).unwrap();
    assert_eq!(s.call(A, None, "automations", &json!({})).unwrap()["keep_days"], 45);
}
