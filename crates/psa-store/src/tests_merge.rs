//! Queue columns and merging tickets (#80): a person's saved columns, a merge that keeps both
//! timelines, time and charges, the refusals, the read-only merged ticket, and a layout 62
//! file upgraded.

use super::tests_charges::{fix, four_items, Fix, DAY, NOW};
use super::*;

fn ticket(d: &mut Desk, client: Id, title: &str, by: Id) -> Id {
    d.create_ticket(&NewTicket { client_id: client, title: title.into(), ..Default::default() }, Some(by), NOW - 4 * DAY).unwrap()
}

fn queue(d: &Desk, f: TicketFilter) -> Vec<TicketRow> {
    d.list_tickets(&f, Sort::default(), 0, 1000, NOW).unwrap().rows
}

/// Acme's printer ticket with a note, an hour logged and a $85 trip charge, and a second ticket
/// of the same client (the duplicate's survivor) with its own half hour.
struct Pair {
    f: Fix,
    dup: Id,
    keep: Id,
    entry: Id,
    rush: Id,
    trip: Id,
}

fn pair() -> Pair {
    let mut f = fix();
    let (_, rush, _, trip) = four_items(&f.d);
    let tech = f.tech;
    let dup = f.t_acme;
    let keep = ticket(&mut f.d, f.acme, "Printer is jammed again", tech);
    f.d.add_note(dup, Some(tech), "Paper tray checked", false, NOW - 3 * DAY).unwrap();
    f.d.log_time(dup, tech, 60, Some(true), "On site", Some(2), NOW - 3 * DAY).unwrap();
    f.d.log_time(keep, tech, 30, Some(true), "Remote", Some(1), NOW - 2 * DAY).unwrap();
    f.d.add_charge(&NewCharge { ticket_id: Some(dup), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW - 3 * DAY).unwrap();
    let entry = f.d.conn.query_row("SELECT id FROM time_entries WHERE ticket_id=?1", [dup], |r| r.get(0)).unwrap();
    Pair { f, dup, keep, entry, rush, trip }
}

#[test]
fn a_person_chooses_and_orders_their_columns_and_nobody_elses_change() {
    let mut f = fix();
    let d = &mut f.d;
    let other = d.add_tech("Jamie").unwrap();
    assert_eq!(d.queue_columns(Some(f.tech)).unwrap(), standard_queue_columns());
    assert_eq!(d.queue_columns(None).unwrap(), standard_queue_columns());
    let mine: Vec<String> = ["ref", "title", "status", "client", "age"].iter().map(|s| s.to_string()).collect();
    assert_eq!(d.set_queue_columns(f.tech, &mine, NOW).unwrap(), mine);
    assert_eq!(d.queue_columns(Some(f.tech)).unwrap(), mine);
    assert_eq!(d.queue_columns(Some(other)).unwrap(), standard_queue_columns(), "another person's queue is the standard one");
    let bad: Vec<String> = ["ref", "client"].iter().map(|s| s.to_string()).collect();
    assert!(d.set_queue_columns(f.tech, &bad, NOW).unwrap_err().contains("Title column cannot be hidden"));
    assert_eq!(d.queue_columns(Some(f.tech)).unwrap(), mine, "a refused save changes nothing");
    // A saved list that no longer reads right is made right when read.
    d.conn.execute("UPDATE queue_columns SET columns='client,gone,ref,title,client' WHERE tech_id=?1", [f.tech]).unwrap();
    assert_eq!(d.queue_columns(Some(f.tech)).unwrap(), vec!["ref", "client", "title"]);
    assert_eq!(d.reset_queue_columns(f.tech).unwrap(), standard_queue_columns());
    assert_eq!(d.queue_columns(Some(f.tech)).unwrap(), standard_queue_columns());
}

#[test]
fn a_merge_closes_the_duplicate_keeps_everything_where_it_was_and_the_survivor_shows_it_all() {
    let Pair { mut f, dup, keep, entry, .. } = pair();
    let tech = f.tech;
    let d = &mut f.d;
    let before = d.merge_counts(dup).unwrap();
    assert_eq!((before.notes, before.minutes, before.charges, before.charge_total), (1, 60, 1, 8_500));
    let (refusal, counts) = d.merge_preview(dup, keep).unwrap();
    assert_eq!((refusal, counts.clone()), (None, before.clone()));
    d.add_tag(dup, "printer", NOW).unwrap();
    let got = d.merge_tickets(dup, keep, Some(tech), NOW).unwrap();
    assert_eq!(got, before);
    // The duplicate is closed and points at the survivor; both have a note saying so.
    let a = d.ticket_detail(dup, None, NOW).unwrap();
    assert_eq!(a.status.name, "Closed");
    let (aref, bref) = (a.reference.clone(), d.ticket_detail(keep, None, NOW).unwrap().reference);
    assert_eq!(a.merged_into.as_ref().map(|m| (m.id, m.reference.as_str())), Some((keep, bref.as_str())));
    assert!(a.timeline.iter().any(|i| matches!(i, TimelineItem::Note { body, internal: true, .. } if body.starts_with(&format!("Merged into {bref} by Avery: Printer is jammed again")))));
    let b = d.ticket_detail(keep, None, NOW).unwrap();
    assert_eq!(b.merged_from.iter().map(|m| m.id).collect::<Vec<_>>(), vec![dup]);
    assert!(b.timeline.iter().any(|i| matches!(i, TimelineItem::Note { body, .. } if body == &format!("{aref} was merged into this ticket by Avery: Printer"))));
    // Its timeline, time and charges are the survivor's too, labelled with where they came from.
    let from: Vec<&TimelineItem> = b.timeline.iter().filter(|i| matches!(i, TimelineItem::FromMerged { reference, .. } if reference == &aref)).collect();
    assert!(from.iter().any(|i| matches!(i, TimelineItem::FromMerged { item, .. } if matches!(&**item, TimelineItem::Note { body, .. } if body == "Paper tray checked"))));
    assert!(from.iter().any(|i| matches!(i, TimelineItem::FromMerged { item, .. } if matches!(&**item, TimelineItem::Time { minutes: 60, .. }))));
    assert!(b.timeline.windows(2).all(|w| w[0].at() <= w[1].at()), "one timeline, oldest first");
    assert_eq!((b.minutes_logged, b.billable_minutes), (90, 90));
    assert_eq!(b.charges.len(), 1);
    assert_eq!(b.tags, vec!["printer".to_string()], "the duplicate's tags are added");
    // The queue: the survivor's Logged and Charges include it; the duplicate is Closed and no longer active.
    let rows = queue(d, TicketFilter { status_ids: vec![2, 5, 6, 1, 3, 4], ..Default::default() });
    let kept = rows.iter().find(|r| r.id == keep).unwrap();
    assert_eq!((kept.minutes_logged, kept.charges_total), (90, 8_500));
    assert!(queue(d, TicketFilter::default()).iter().all(|r| r.id != dup), "closed: not in the active queue");
    // Nothing was moved or rewritten.
    let on_dup: i64 = d.conn.query_row("SELECT (SELECT COUNT(*) FROM notes WHERE ticket_id=?1) + (SELECT COUNT(*) FROM time_entries WHERE ticket_id=?1) + (SELECT COUNT(*) FROM charges WHERE ticket_id=?1)", [dup], |r| r.get(0)).unwrap();
    assert_eq!(on_dup, 1 + 1 + 1 + 1, "its own note, the merge note, its time and its charge are still on it");
    assert_eq!(d.conn.query_row("SELECT ticket_id FROM time_entries WHERE id=?1", [entry], |r| r.get::<_, Id>(0)).unwrap(), dup);
    // The merge is on record and permanent.
    let (src, surv, notes): (Id, Id, i64) = d.conn.query_row("SELECT source_id, survivor_id, notes FROM ticket_merges", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!((src, surv, notes), (dup, keep, 1));
    assert!(d.conn.execute("DELETE FROM ticket_merges", []).is_err());
    assert!(d.conn.execute("UPDATE ticket_merges SET survivor_id=1", []).is_err());
    assert!(d.conn.execute("UPDATE tickets SET merged_into=NULL WHERE id=?1", [dup]).is_err(), "no unmerge");
}

#[test]
fn each_refusal_says_why_and_changes_nothing() {
    let Pair { mut f, dup, keep, .. } = pair();
    let (tech, bolt_ticket) = (f.tech, f.t_bolt);
    let d = &mut f.d;
    assert!(d.merge_tickets(dup, dup, Some(tech), NOW).unwrap_err().contains("itself"));
    assert!(d.merge_tickets(dup, bolt_ticket, Some(tech), NOW).unwrap_err().contains("same client"));
    // A timer running on the duplicate.
    d.start_timer(dup, tech, Some(1), NOW).unwrap();
    assert!(d.merge_tickets(dup, keep, Some(tech), NOW + 60).unwrap_err().contains("Stop it first"));
    d.stop_timer(tech, NOW + 120, None, None).unwrap();
    // A closed target.
    let closed = ticket(d, f.acme, "Old and closed", tech);
    d.resolve_and_close(closed, Some(tech), "Done", NOW).unwrap();
    assert!(d.merge_tickets(dup, closed, Some(tech), NOW).unwrap_err().contains("Reopen it first"));
    assert_eq!(d.merge_counts(dup).unwrap().notes, 1, "nothing was written by the refusals");
    assert_eq!(d.ticket_detail(dup, None, NOW).unwrap().merged_into, None);
    // Merge, then the rules about what has been merged.
    d.merge_tickets(dup, keep, Some(tech), NOW + 200).unwrap();
    assert!(d.merge_tickets(dup, keep, Some(tech), NOW + 201).unwrap_err().contains("merged into another ticket already"));
    let third = ticket(d, f.acme, "Third", tech);
    assert!(d.merge_tickets(third, dup, Some(tech), NOW + 202).unwrap_err().contains("merge into the one it points to"));
    assert!(d.merge_tickets(keep, third, Some(tech), NOW + 203).unwrap_err().contains("Merge the other ticket into"), "a survivor takes more, it is not merged away");
    d.merge_tickets(third, keep, Some(tech), NOW + 204).unwrap();
    assert_eq!(d.ticket_detail(keep, None, NOW + 300).unwrap().merged_from.len(), 2, "a survivor takes more tickets");
    // The schema refuses what the rules do.
    assert!(d.conn.execute("UPDATE tickets SET merged_into=?2 WHERE id=?1", params![keep, bolt_ticket]).is_err(), "not another client's");
}

#[test]
fn a_merged_ticket_is_read_only_and_the_candidates_are_the_clients_open_tickets() {
    let Pair { mut f, dup, keep, trip, .. } = pair();
    let (tech, bolt_ticket) = (f.tech, f.t_bolt);
    let d = &mut f.d;
    let c = d.merge_candidates(dup, "", 10).unwrap();
    assert_eq!(c.iter().map(|x| x.id).collect::<Vec<_>>(), vec![keep], "same client, not itself, not another client's");
    assert_eq!(d.merge_candidates(dup, "jammed", 10).unwrap().len(), 1);
    assert_eq!(d.merge_candidates(dup, "nothing like it", 10).unwrap().len(), 0);
    assert_eq!(d.merge_candidates(dup, &c[0].reference.to_lowercase(), 10).unwrap().len(), 1, "by reference");
    let _ = bolt_ticket;
    d.merge_tickets(dup, keep, Some(tech), NOW).unwrap();
    assert!(d.merge_candidates(keep, "", 10).unwrap().is_empty(), "the merged one is no candidate");
    let sentence = "merged into another ticket";
    assert!(d.add_note(dup, Some(tech), "more", false, NOW + 60).unwrap_err().contains(sentence));
    assert!(d.add_note(dup, Some(tech), "more", true, NOW + 60).unwrap_err().contains(sentence));
    assert!(d.log_time(dup, tech, 10, Some(true), "x", Some(1), NOW + 60).unwrap_err().contains(sentence));
    assert!(d.start_timer(dup, tech, Some(1), NOW + 60).is_err(), "no timer on a merged (closed) ticket");
    assert!(d.add_charge(&NewCharge { ticket_id: Some(dup), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW + 60).unwrap_err().contains(sentence));
    assert!(d.assign(dup, Some(tech), NOW + 60).unwrap_err().contains(sentence));
    assert!(d.set_priority(dup, 4, NOW + 60).unwrap_err().contains(sentence));
    assert!(d.add_tag(dup, "x", NOW + 60).unwrap_err().contains(sentence));
    let now_reply = d.ticket(dup).unwrap().reply;
    let other = if now_reply == ReplyStatus::WaitingOnUs { ReplyStatus::WaitingOnClient } else { ReplyStatus::WaitingOnUs };
    assert!(d.set_reply(dup, other, Some(tech), NOW + 60).unwrap_err().contains(sentence));
    assert!(d.move_status(dup, Status::Open, Some(tech), NOW + 60).is_err(), "no reopening");
    // The survivor works on as before.
    d.add_note(keep, Some(tech), "Still working", false, NOW + 60).unwrap();
}

#[test]
fn time_on_a_merged_ticket_is_charged_on_the_survivor_and_the_billing_status_counts_the_group() {
    let Pair { mut f, dup, keep, entry, rush, .. } = pair();
    let tech = f.tech;
    let d = &mut f.d;
    d.merge_tickets(dup, keep, Some(tech), NOW).unwrap();
    // Its one hour of onsite time is not covered by the contract: uncharged, and the warning is on the survivor.
    let det = d.ticket_detail(keep, None, NOW).unwrap();
    assert!(det.uncharged.iter().any(|(id, _)| *id == entry), "{:?}", det.uncharged);
    assert_eq!(det.billing, BillingStatus::NotCharged, "time not charged, in the group");
    assert!(d.add_charge(&NewCharge { ticket_id: Some(dup), item_id: rush, time_entry_id: Some(entry), ..Default::default() }, None, NOW).unwrap_err().contains("merged into another"));
    d.add_charge(&NewCharge { ticket_id: Some(keep), item_id: rush, time_entry_id: Some(entry), ..Default::default() }, None, NOW).unwrap();
    let det = d.ticket_detail(keep, None, NOW).unwrap();
    assert!(det.uncharged.iter().all(|(id, _)| *id != entry));
    assert_eq!(det.charges.len(), 2, "the duplicate's trip charge and the new one");
    assert_ne!(det.billing, BillingStatus::NotCharged);
    let rows = queue(d, TicketFilter::default());
    assert_eq!(rows.iter().find(|r| r.id == keep).unwrap().billing, det.billing, "the queue and the ticket agree");
}

#[test]
fn a_layout_62_file_upgrades_with_a_backup_and_merging_works_on_its_tickets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..61] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name) VALUES (1, 'Acme');
             INSERT INTO techs(id, name, username) VALUES (1, 'Avery', 'avery');
             INSERT INTO tickets(id, number, client_id, title, status, priority, prio_rank, created_at, updated_at, status_id, priority_id) VALUES
               (1, 1, 1, 'Printer', 'open', 'normal', -3, 1000, 1000, 2, 2), (2, 2, 1, 'Printer again', 'open', 'normal', -3, 2000, 2000, 2, 2);
             INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (1, 1, 'Checked the tray', 0, 1100);
             INSERT INTO time_entries(ticket_id, tech_id, started_at, ended_at, billable, note) VALUES (1, 1, 1200, 4800, 1, 'on site');
             PRAGMA user_version=62;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout62-backup").exists());
    let old = rusqlite::Connection::open(dir.path().join("psa.db.layout62-backup")).unwrap();
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 62, "the backup is the file as it was");
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert_eq!(d.queue_columns(Some(1)).unwrap(), standard_queue_columns());
    let has = |role: Id| -> bool { d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE role_id=?1 AND permission='action.merge_tickets'", [role], |r| r.get::<_, i64>(0)).unwrap() == 1 };
    assert!(has(2) && has(3) && !has(4), "Manager and Technician, not Finance");
    let counts = d.merge_tickets(1, 2, Some(1), 5000).unwrap();
    assert_eq!((counts.notes, counts.minutes), (1, 60));
    assert_eq!(d.ticket_detail(2, None, 5000).unwrap().minutes_logged, 60);
    drop(d);
    let d = Desk::open(&path).unwrap();
    assert_eq!(d.merged_sources(2).unwrap(), vec![1], "opening again changes nothing");
}
