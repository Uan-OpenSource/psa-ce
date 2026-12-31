//! Ticket update tests (#49): one step writes the note, its time and its charge, or nothing.

use super::tests_charges::{fix, four_items, NOW};
use super::*;

const REMOTE: Id = 1;

fn upd(ticket: Id, body: &str) -> NewUpdate {
    NewUpdate {
        ticket_id: ticket,
        body: body.into(),
        kind: UpdateKind::Update,
        visibility: UpdateVisibility::Internal,
        minutes: None,
        use_timer: false,
        work_type_id: Some(REMOTE),
        billable: None,
        charge_item_id: None,
    }
}

fn count(d: &Desk, sql: &str) -> i64 {
    d.conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn an_update_writes_note_time_and_charge_together() {
    let mut f = fix();
    let (labor, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    let p = d.post_update(&NewUpdate { kind: UpdateKind::Diagnosis, minutes: Some(45), charge_item_id: Some(labor), ..upd(f.t_bolt, "Replaced the drive") }, Some(f.tech), NOW).unwrap();
    let det = d.ticket_detail(f.t_bolt, None, NOW).unwrap();
    let (kind, internal): (Option<String>, bool) = d.conn.query_row("SELECT kind, internal FROM notes WHERE id=?1", [p.note_id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((kind.as_deref(), internal), (Some("diagnosis"), true));
    let (note_id, mins): (Option<Id>, i64) = d.conn.query_row("SELECT note_id, (ended_at-started_at)/60 FROM time_entries WHERE id=?1", [p.time_entry_id.unwrap()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((note_id, mins), (Some(p.note_id), 45));
    let c = d.charge(p.charge_id.unwrap()).unwrap();
    assert_eq!((c.time_entry_id, c.amount), (p.time_entry_id, 9_375));
    assert_eq!(det.billing, BillingStatus::Pending);
    assert!(det.timeline.iter().any(|i| matches!(i, TimelineItem::Note { update_kind: Some(k), .. } if k == "Diagnosis")));
    // A failing charge writes nothing at all (a trip charge is not hourly).
    let before = (count(d, "SELECT COUNT(*) FROM notes"), count(d, "SELECT COUNT(*) FROM time_entries"));
    let err = d.post_update(&NewUpdate { minutes: Some(30), charge_item_id: Some(trip), ..upd(f.t_bolt, "Drove out") }, Some(f.tech), NOW).unwrap_err();
    assert!(err.contains("not by the hour"), "{err}");
    assert_eq!(before, (count(d, "SELECT COUNT(*) FROM notes"), count(d, "SELECT COUNT(*) FROM time_entries")), "all or nothing");
    // A charge without time is refused before anything is written.
    assert!(d.post_update(&NewUpdate { charge_item_id: Some(labor), ..upd(f.t_bolt, "x") }, Some(f.tech), NOW).unwrap_err().contains("Add the time"));
}

#[test]
fn an_update_can_take_the_running_timer() {
    let mut f = fix();
    let (labor, _, _, _) = four_items(&f.d);
    let d = &mut f.d;
    assert!(d.post_update(&NewUpdate { use_timer: true, ..upd(f.t_bolt, "x") }, Some(f.tech), NOW).unwrap_err().contains("not running on this ticket"));
    d.start_timer(f.t_bolt, f.tech, Some(REMOTE), NOW - 1_200).unwrap();
    assert!(d.post_update(&NewUpdate { use_timer: true, ..upd(f.t_acme, "x") }, Some(f.tech), NOW).unwrap_err().contains("not running on this ticket"));
    let p = d.post_update(&NewUpdate { use_timer: true, visibility: UpdateVisibility::Public, charge_item_id: Some(labor), ..upd(f.t_bolt, "Fixed it; please test") }, Some(f.tech), NOW).unwrap();
    assert_eq!(p.minutes, 20);
    assert!(d.running_timer(f.tech).unwrap().is_none(), "the timer stopped");
    let t = d.ticket(f.t_bolt).unwrap();
    assert_eq!((t.reply, t.first_response_at), (ReplyStatus::WaitingOnClient, Some(NOW)), "a public update is a reply");
    assert_eq!(d.charge(p.charge_id.unwrap()).unwrap().quantity, 20);
    // The client's reply typed in has no author and hands the ticket back.
    d.post_update(&NewUpdate { visibility: UpdateVisibility::Client, ..upd(f.t_bolt, "Works now, thanks") }, Some(f.tech), NOW + 60).unwrap();
    assert_eq!(d.ticket(f.t_bolt).unwrap().reply, ReplyStatus::WaitingOnUs);
}

#[test]
fn canned_responses_are_named_texts() {
    let f = fix();
    let d = &f.d;
    let c = CannedResponse { id: 0, name: "Rebooted".into(), body: "We restarted the machine.".into(), retired: false };
    let id = d.add_canned_response(&c).unwrap();
    assert!(d.add_canned_response(&CannedResponse { name: "rebooted".into(), ..c.clone() }).unwrap_err().contains("already a canned response"));
    d.update_canned_response(&CannedResponse { id, body: "We restarted it.".into(), ..c.clone() }).unwrap();
    d.set_canned_retired(id, true).unwrap();
    let all = d.canned_responses().unwrap();
    assert_eq!((all[0].body.as_str(), all[0].retired), ("We restarted it.", true));
    assert!(d.conn.execute("INSERT INTO canned_responses(name, body) VALUES ('x', ' ')", []).is_err(), "the table refuses an empty text");
}

#[test]
fn sample_data_has_canned_responses() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    assert!(d.canned_responses().unwrap().len() >= 4);
}
