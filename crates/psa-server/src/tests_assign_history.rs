//! Ticket assignment history (#93) through the server: the person behind each change, the
//! timeline event, the report and who may read it.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "tttttttttttttttttttttttttttttta";
const B: &str = "ttttttttttttttttttttttttttttttb";
const C: &str = "ttttttttttttttttttttttttttttttc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

#[test]
fn a_technicians_assignment_is_kept_with_their_name_and_shows_in_the_timeline_and_report() {
    let s = sample_server();
    sign_in(&s, A, "jamie"); // manager
    sign_in(&s, C, "robin"); // technician
    sign_in(&s, B, "skyler"); // finance
    let people = s.call(A, None, "teams", &json!({})).unwrap()["people"].clone();
    let id_of = |n: &str| people.as_array().unwrap().iter().find(|p| p["name"] == n).unwrap()["id"].as_i64().unwrap();
    let (avery, robin) = (id_of("Avery Tech"), id_of("Robin Tech"));
    let ticket = {
        let mut d = lk(&s.desk);
        let c = d.list_clients("").unwrap()[0].id;
        d.create_ticket(&NewTicket { client_id: c, title: "Hand me over".into(), ..Default::default() }, Some(avery), now()).unwrap()
    };
    s.call(C, None, "assign", &json!({ "ticketId": ticket, "assignee": avery })).unwrap();
    s.call(C, None, "assign", &json!({ "ticketId": ticket, "assignee": robin })).unwrap();
    let d = s.call(C, None, "ticket_detail", &json!({ "id": ticket })).unwrap();
    let ev: Vec<(String, String)> = d["events"].as_array().unwrap_or(&vec![]).iter().filter(|e| e["kind"] == "assignment").map(|e| (e["who"].as_str().unwrap().to_string(), e["title"].as_str().unwrap().to_string())).collect();
    assert_eq!(ev, vec![("Robin Tech".to_string(), "Assignee: Assigned to Avery Tech (was unassigned)".to_string()), ("Robin Tech".to_string(), "Assignee: Assigned to Robin Tech (was Avery Tech)".to_string())], "{d}");
    // The report: managers read it; its figures equal its list; Finance (no Tickets: view) is refused.
    let today = s.call(A, None, "report_picks", &json!({})).unwrap()[0]["to"].as_str().unwrap().to_string();
    let v = s.call(A, None, "report", &json!({ "kind": "assignments", "from": "2026-01-01", "to": today })).unwrap();
    let figure = |id: &str| v["figures"].as_array().unwrap().iter().find(|f| f["id"] == id).unwrap()["value"].as_str().unwrap().parse::<usize>().unwrap();
    let list = v["tables"].as_array().unwrap().iter().find(|t| t["id"] == "changes").unwrap()["rows"].as_array().unwrap().len();
    assert_eq!(figure("changes"), list);
    assert!(figure("handed_on") >= 1 && list >= 2);
    let r = s.call(B, None, "report", &json!({ "kind": "assignments", "from": "2026-01-01", "to": today }));
    assert!(matches!(&r, Err(m) if m.contains("Tickets: view")), "{r:?}");
    // The catalogue lists it for the screen.
    assert!(ReportKind::ALL.iter().any(|k| k.key() == "assignments"));
}
