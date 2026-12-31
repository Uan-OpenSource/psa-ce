//! Teams and watchers (#79) through the server's commands, its guard and its beat.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "tttttttttttttttttttttttttttttta";
const B: &str = "ttttttttttttttttttttttttttttttb";
const C: &str = "ttttttttttttttttttttttttttttttc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(m) if m.contains(words))
}

fn queue(s: &Server, who: &str, assignee: &str, team: Value) -> Value {
    queue_with(s, who, assignee, team, json!([1, 2, 3, 4, 5, 6]))
}

fn queue_with(s: &Server, who: &str, assignee: &str, team: Value, statuses: Value) -> Value {
    let q = json!({ "status_ids": statuses, "client_id": null, "assignee": assignee, "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null, "team": team });
    s.call(who, None, "list_tickets", &json!({ "query": q, "sort": { "column": "team", "descending": false }, "offset": 0, "limit": 1000 })).unwrap()
}

fn ids(v: &Value) -> Vec<i64> {
    v["rows"].as_array().unwrap().iter().map(|r| r["id"].as_i64().unwrap()).collect()
}

#[test]
fn the_sample_has_teams_watched_tickets_and_a_team_column_that_sorts() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let t = s.call(A, None, "teams", &json!({})).unwrap();
    let names: Vec<&str> = t["teams"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Projects", "Support"]);
    assert_eq!(t["mine"].as_array().unwrap().len(), 1, "Avery is in Support");
    let all = queue(&s, A, "anyone", json!("any"));
    let support = t["teams"].as_array().unwrap().iter().find(|x| x["name"] == "Support").unwrap()["id"].as_i64().unwrap();
    let in_support = queue(&s, A, "anyone", json!({ "team": support }));
    assert!(!ids(&in_support).is_empty() && ids(&in_support).len() < ids(&all).len());
    assert!(in_support["rows"].as_array().unwrap().iter().all(|r| r["team"] == "Support"));
    assert_eq!(ids(&queue(&s, A, "anyone", json!("mine"))), ids(&in_support), "Avery's teams are Support");
    let none = queue(&s, A, "anyone", json!("no_team"));
    assert!(none["rows"].as_array().unwrap().iter().all(|r| r["team"].is_null()));
    assert_eq!(ids(&none).len() + ids(&queue(&s, A, "anyone", json!({ "team": t["teams"][0]["id"] }))).len() + ids(&in_support).len(), ids(&all).len());
    // The sort puts teamless tickets last.
    let teams: Vec<Option<String>> = all["rows"].as_array().unwrap().iter().map(|r| r["team"].as_str().map(String::from)).collect();
    let first_none = teams.iter().position(|x| x.is_none()).unwrap();
    assert!(teams[first_none..].iter().all(|x| x.is_none()) && teams[..first_none].windows(2).all(|w| w[0] <= w[1]));
    // Watching.
    let watching = queue(&s, A, "watching", json!("any"));
    assert!(!ids(&watching).is_empty() && ids(&watching).len() < ids(&all).len());
}

#[test]
fn managing_teams_is_a_permission_and_the_ticket_rules_are_plain_sentences() {
    let s = sample_server();
    sign_in(&s, A, "avery"); // admin
    sign_in(&s, B, "jamie"); // manager
    sign_in(&s, C, "robin"); // technician
    // Manager makes a team; a technician cannot.
    assert!(s.call(C, None, "add_team", &json!({ "name": "Network" })).is_err());
    let id = s.call(B, None, "add_team", &json!({ "name": "Network" })).unwrap().as_i64().unwrap();
    assert!(refused(s.call(B, None, "add_team", &json!({ "name": "network" })), "There is a team called network already"));
    let people = s.call(B, None, "teams", &json!({})).unwrap()["people"].clone();
    let robin = people.as_array().unwrap().iter().find(|p| p["name"] == "Robin Tech").unwrap()["id"].as_i64().unwrap();
    let avery = people.as_array().unwrap().iter().find(|p| p["name"] == "Avery Tech").unwrap()["id"].as_i64().unwrap();
    s.call(B, None, "set_team_members", &json!({ "id": id, "members": [robin] })).unwrap();
    // A technician puts a ticket in the team (Robin is the only member); Avery's ticket is refused by name.
    let make = |title: &str| {
        let mut d = lk(&s.desk);
        let c = d.list_clients("").unwrap()[0].id;
        d.create_ticket(&NewTicket { client_id: c, title: title.into(), assign: Assign::Tech(robin), ..Default::default() }, Some(robin), now()).unwrap()
    };
    let mine = make("Network ticket");
    s.call(C, None, "set_ticket_team", &json!({ "ticketId": mine, "teamId": id })).unwrap();
    let d = s.call(C, None, "ticket_detail", &json!({ "id": mine })).unwrap();
    assert_eq!(d["team"]["name"], "Network");
    assert!(refused(s.call(C, None, "assign", &json!({ "ticketId": mine, "assignee": avery })), "Avery Tech is not in Network"), "{:?}", s.call(C, None, "assign", &json!({ "ticketId": mine, "assignee": avery })));
    // Leaving the team while holding its ticket is refused; retiring keeps the ticket.
    let r = s.call(B, None, "set_team_members", &json!({ "id": id, "members": [] }));
    assert!(refused(r.clone(), "holds 1 ticket of Network"), "{r:?}");
    s.call(B, None, "set_team_retired", &json!({ "id": id, "retired": true })).unwrap();
    assert_eq!(s.call(C, None, "ticket_detail", &json!({ "id": mine })).unwrap()["team"]["name"], "Network");
    let other = s.call(C, None, "teams", &json!({})).unwrap();
    assert!(other["teams"].as_array().unwrap().iter().any(|t| t["name"] == "Network" && t["retired"] == true));
    let ticket2 = make("Another one");
    assert!(refused(s.call(C, None, "set_ticket_team", &json!({ "ticketId": ticket2, "teamId": id })), "is retired and takes no new tickets"));
}

#[test]
fn watching_is_yours_or_added_for_someone_and_the_beat_mails_the_other_watchers_once() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, C, "robin");
    // Avery's and Robin's own addresses; the mail server is the stand-in (nothing is sent in tests).
    let people = s.call(A, None, "teams", &json!({})).unwrap()["people"].clone();
    let id_of = |n: &str| people.as_array().unwrap().iter().find(|p| p["name"] == n).unwrap()["id"].as_i64().unwrap();
    let (avery, robin) = (id_of("Avery Tech"), id_of("Robin Tech"));
    {
        let mut d = lk(&s.desk);
        d.set_own_email(robin, "robin@example.com", now()).unwrap();
        d.set_own_email(avery, "avery@example.com", now()).unwrap();
        d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, from_address: "desk@example.com".into(), ..MailSettings::default() }, None).unwrap();
    }
    let ticket = {
        let mut d = lk(&s.desk);
        let c = d.list_clients("").unwrap()[0].id;
        d.create_ticket(&NewTicket { client_id: c, title: "Watch me".into(), ..Default::default() }, Some(avery), now()).unwrap()
    };
    // Robin watches it; Avery adds herself; the detail says so.
    s.call(C, None, "watch_ticket", &json!({ "ticketId": ticket, "techId": null })).unwrap();
    s.call(A, None, "watch_ticket", &json!({ "ticketId": ticket, "techId": avery })).unwrap();
    let d = s.call(C, None, "ticket_detail", &json!({ "id": ticket })).unwrap();
    assert_eq!((d["watching"].clone(), d["watchers"].as_array().unwrap().len()), (json!(true), 2));
    // Avery writes a note: only Robin is told, once.
    s.call(A, None, "add_note", &json!({ "ticketId": ticket, "body": "Looking at it now", "internal": true })).unwrap();
    assert_eq!(s.watchers_due(now() + 5), 1);
    assert_eq!(s.watchers_due(now() + 10), 0, "the same update is never mailed twice");
    let log = s.call(A, None, "mail_log", &json!({})).unwrap();
    let rows = log.as_array().cloned().unwrap_or_default();
    let mine: Vec<&Value> = rows.iter().filter(|m| m["entry"]["to"] == "robin@example.com" && m["entry"]["kind"] == "ticket_watch").collect();
    assert_eq!(mine.len(), 1, "{log}");
    // Stopping, for yourself or by someone else; a technician cannot be added to a team's screens, but can watch.
    s.call(C, None, "unwatch_ticket", &json!({ "ticketId": ticket, "techId": null })).unwrap();
    s.call(C, None, "add_note", &json!({ "ticketId": ticket, "body": "No longer watching", "internal": true })).unwrap();
    assert_eq!(s.watchers_due(now() + 20), 1, "Avery still watches and Robin wrote it");
    assert!(refused(s.call(C, None, "watch_ticket", &json!({ "ticketId": ticket, "techId": 9999 })), "does not exist"));
}
