//! Agents (#131) on the server alone: reads only, as their own user, within their role.
//! `tests/agents.rs` does it over a real connection.

use super::*;
use crate::tests::{sample_server, PW};
use serde_json::json;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BOT: &str = "cccccccccccccccccccccccccccccccc";

/// A server with Avery (Admin) signed in and an agent of `role` connected as `BOT`.
fn with_agent(role: Id) -> Arc<Server> {
    let s = sample_server();
    s.call(ADMIN, None, "sign_in", &json!({ "username": "avery", "password": PW })).unwrap();
    let code = s.call(ADMIN, None, "agent_code", &json!({ "name": "Claude Code", "roleId": role })).unwrap();
    let d = devices::redeem(&s.config, code.as_str().unwrap(), "FP1").unwrap();
    s.bind_device(BOT, &d.name, "FP1").unwrap();
    s.bind_agent(BOT, d.agent.as_ref().unwrap());
    s
}

/// Arguments every listed read can find its own in.
fn args_for(cmd: &str) -> Value {
    let mut a = json!({ "id": 1, "clientId": 1, "ticketId": 1, "invoiceId": 1, "assetId": 1, "text": "a", "offset": 0, "limit": 5, "period": "week", "kind": "tickets",
        "from": "2026-01-01", "to": "2026-12-31", "closed": true, "retired": false, "techs": [], "days": 7 });
    match cmd {
        "asset_list" => {
            a["query"] = json!({ "text": "", "client_id": null, "type_id": null, "billable": null, "source": null, "state": "active", "warranty_days": null });
            a["sort"] = json!({ "column": "default", "descending": false });
        }
        "list_tickets" => {
            a["query"] = json!({ "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null });
            a["sort"] = json!({ "column": "queue", "descending": false });
        }
        _ => {}
    }
    a
}

#[test]
fn every_command_open_to_agents_answers_and_changes_nothing() {
    let s = with_agent(1);
    for cmd in guard::AGENT_READS {
        assert!(COMMANDS.contains(cmd), "{cmd} is not a command");
        let before = s.changes();
        let r = s.call(BOT, None, cmd, &args_for(cmd));
        assert!(r.is_ok(), "{cmd}: {r:?}");
        assert_eq!(s.changes(), before, "{cmd} changed the data file: it is not a read");
    }
}

#[test]
fn everything_else_is_refused_even_to_an_admin_agent() {
    let s = with_agent(1);
    let before = s.changes();
    for cmd in COMMANDS.iter().filter(|c| !guard::AGENT_READS.contains(c)) {
        let r = s.call(BOT, None, cmd, &args_for(cmd));
        assert!(matches!(&r, Err(e) if e.contains("Agents can only read")), "{cmd}: {r:?}");
    }
    assert!(s.call(BOT, None, "sign_in", &json!({ "username": "avery", "password": PW })).is_err(), "it cannot become a person");
    assert_eq!(s.changes(), before);
}

#[test]
fn an_agent_sees_only_what_its_role_may() {
    let s = with_agent(3); // Technician
    assert!(s.call(BOT, None, "ticket_detail", &json!({ "id": 1 })).is_ok());
    for c in ["invoices", "money_owed", "contracts", "dashboard_mrr"] {
        assert!(matches!(s.call(BOT, None, c, &args_for(c)), Err(e) if e.contains("Your role does not allow this")), "{c}");
    }
    let me = s.call(BOT, None, "auth_state", &Value::Null).unwrap();
    assert_eq!(me["me"]["user"]["username"], "agent-claude-code");
}

#[test]
fn removing_the_agent_or_its_user_stops_it_and_the_same_name_can_come_back() {
    let s = with_agent(1);
    let list = s.call(ADMIN, None, "agents", &Value::Null).unwrap();
    assert_eq!((list[0]["name"].as_str(), list[0]["active"].as_bool()), (Some("Claude Code"), Some(true)), "{list}");
    assert_eq!(s.call(ADMIN, None, "computers", &Value::Null).unwrap(), json!([]), "an agent is not listed as a computer");
    let users = || lk(&s.desk).users().unwrap().into_iter().find(|u| u.username == "agent-claude-code").unwrap();
    assert!(!users().has_password, "nobody can sign in as it");
    s.call(ADMIN, None, "set_user_active", &json!({ "id": users().id, "active": false })).unwrap();
    assert!(matches!(s.call(BOT, None, "today", &Value::Null), Err(e) if e.contains("deactivated")));
    s.call(ADMIN, None, "set_user_active", &json!({ "id": users().id, "active": true })).unwrap();
    assert!(s.call(BOT, None, "today", &Value::Null).is_ok());
    s.call(ADMIN, None, "remove_agent", &json!({ "fingerprint": "FP1" })).unwrap();
    assert!(devices::find(&s.config, "FP1").is_none() && !users().active);
    // Set up again: the same user, with the role chosen now.
    s.call(ADMIN, None, "agent_code", &json!({ "name": "Claude Code", "roleId": 3 })).unwrap();
    assert!(users().active && users().role_ids == [3]);
    // A name a person signs in with is refused.
    s.call(ADMIN, None, "set_user_password", &json!({ "id": users().id, "password": PW })).unwrap();
    assert!(matches!(s.call(ADMIN, None, "agent_code", &json!({ "name": "Claude Code", "roleId": 3 })), Err(e) if e.contains("has a password")));
}

#[test]
fn an_enrolment_from_another_data_file_gives_nothing() {
    let s = with_agent(1);
    s.bind_agent(BOT, &devices::AgentUser { user_id: 1, username: "agent-claude-code".into() }); // id 1 is Avery here
    assert!(s.call(BOT, None, "today", &Value::Null).is_err());
}

#[test]
fn what_an_agent_asked_for_is_logged() {
    let s = with_agent(1);
    s.call(BOT, None, "search", &json!({ "text": "printer" })).unwrap();
    let _ = s.call(BOT, None, "add_client", &json!({ "name": "X" }));
    let log = std::fs::read_to_string(s.config.join("agent-log.jsonl")).unwrap();
    let rows: Vec<Value> = log.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0]["agent"].as_str(), rows[0]["cmd"].as_str()), (Some("Claude Code"), Some("search")));
    assert!(rows[0]["args"].as_str().unwrap().contains("printer") && rows[0]["refused"].is_null());
    assert!(rows[1]["refused"].as_str().unwrap().contains("only read"));
}
