//! Projects and tasks (#39) through the server's commands and the role guard.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "pppppppppppppppppppppppppppppppa";
const B: &str = "pppppppppppppppppppppppppppppppb";
const C: &str = "pppppppppppppppppppppppppppppppc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(m) if m.contains(words))
}

/// A manager makes a project from the sample template, a technician works a task as a ticket and
/// finishes it, the manager invoices the finished phase's milestone; Finance looks but cannot
/// change; an accepted sample quote becomes a project.
#[test]
fn a_project_from_a_template_is_worked_and_its_milestone_invoiced() {
    let s = sample_server();
    sign_in(&s, A, "jamie");
    sign_in(&s, B, "robin");
    sign_in(&s, C, "skyler");
    let list = s.call(C, None, "projects", &json!({ "clientId": null, "closed": false })).unwrap();
    let names: Vec<&str> = list.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Office move") && names.contains(&"Server migration") && !names.contains(&"Firewall replacement"), "{names:?}");
    let mv = list.as_array().unwrap().iter().find(|p| p["name"] == "Office move").unwrap()["id"].as_i64().unwrap();
    let v = s.call(C, None, "project", &json!({ "id": mv })).unwrap();
    assert_eq!(v["phases"][0]["may_invoice"], true, "planning is done and ready to invoice");
    assert!(v["phases"][1]["tasks"][0]["actual"].as_str().unwrap().ends_with(" h"), "time logged on the task's ticket");
    let tpl = s.call(A, None, "project_templates", &json!({})).unwrap()[0]["id"].as_i64().unwrap();
    let client = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["id"].as_i64().unwrap();
    assert!(refused(s.call(B, None, "project_from_template", &json!({ "templateId": tpl, "clientId": client, "name": "Move", "startOn": "" })), "Projects: create"));
    let p = s.call(A, None, "project_from_template", &json!({ "templateId": tpl, "clientId": client, "name": "Second floor move", "startOn": "2027-01-04" })).unwrap().as_i64().unwrap();
    let v = s.call(B, None, "project", &json!({ "id": p })).unwrap();
    assert_eq!(v["head"]["billing"], "fixed_fee");
    assert_eq!(v["fee"], "$5,000.00");
    let first = v["phases"][0]["tasks"][0]["task"]["id"].as_i64().unwrap();
    let phase = v["phases"][0]["id"].as_i64().unwrap();
    // The technician takes the first task, works it as a ticket, finishes both.
    let robin = s.call(B, None, "dispatch_view", &json!({ "techs": [], "from": "2027-01-04", "days": 1 })).unwrap()["me"].as_i64().unwrap();
    s.call(B, None, "save_task", &json!({ "form": { "id": first, "phase_id": phase, "title": "Walk the new floor", "assignee_id": robin, "estimate": "2.5", "status": "doing", "due_on": "" } })).unwrap();
    let t = s.call(B, None, "task_ticket", &json!({ "id": first })).unwrap().as_i64().unwrap();
    assert_eq!(s.call(B, None, "ticket_detail", &json!({ "id": t })).unwrap()["ticket"]["assignee_id"].as_i64(), Some(robin));
    assert!(refused(s.call(B, None, "save_task", &json!({ "form": { "id": null, "phase_id": phase, "title": "x", "assignee_id": null, "estimate": "abc", "status": "todo", "due_on": "" } })), "hours"));
    for task in s.call(B, None, "project", &json!({ "id": p })).unwrap()["phases"][0]["tasks"].as_array().unwrap() {
        s.call(B, None, "set_task_status", &json!({ "id": task["task"]["id"], "status": "done" })).unwrap();
    }
    assert!(refused(s.call(B, None, "invoice_milestone", &json!({ "phaseId": phase })), "Invoices: create"));
    assert!(refused(s.call(C, None, "set_task_status", &json!({ "id": first, "status": "todo" })), "Projects: edit"));
    let v = s.call(A, None, "project", &json!({ "id": p })).unwrap();
    assert_eq!(v["phases"][0]["may_invoice"], true);
    let inv = s.call(A, None, "invoice_milestone", &json!({ "phaseId": phase })).unwrap().as_i64().unwrap();
    let iv = s.call(A, None, "invoice", &json!({ "id": inv })).unwrap();
    assert_eq!(iv["project"], "Second floor move: Planning");
    assert_eq!(iv["invoice"]["totals"]["subtotal"], 150_000);
    // An accepted sample quote becomes a project.
    let quotes = s.call(A, None, "quotes", &json!({ "clientId": null })).unwrap();
    let acc = quotes.as_array().unwrap().iter().find(|q| q["state"] == "accepted" && q["became"] == "").unwrap()["id"].as_i64().unwrap();
    assert!(s.call(A, None, "quote", &json!({ "id": acc })).unwrap()["may_convert"].as_array().unwrap().contains(&json!("project")));
    let qp = s.call(A, None, "convert_quote", &json!({ "id": acc, "target": "project", "startOn": "", "lineIds": [], "billing": "fixed_fee" })).unwrap().as_i64().unwrap();
    let v = s.call(A, None, "project", &json!({ "id": qp })).unwrap();
    assert_eq!(v["head"]["billing"], "fixed_fee");
    // Billed through the project only: the quote's lines cannot also be invoiced.
    let again = s.call(A, None, "convert_quote", &json!({ "id": acc, "target": "invoice", "startOn": "", "lineIds": [], "billing": "" }));
    assert!(again.unwrap_err().to_string().contains("already used"));
    assert!(v["quote_ref"].as_str().unwrap().starts_with("Q-"));
}
