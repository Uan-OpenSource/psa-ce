//! Schedule and dispatch (#40): entries, conflicts against working hours, removal and the
//! unscheduled list.

use super::*;

const MON9: Ts = 1_797_238_800; // Monday 2026-12-14 09:00 UTC
const H: Ts = 3600;

fn setup() -> (Desk, Id, Id, Id) {
    let mut d = Desk::open_in_memory().unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    let a = d.add_tech("Robin Tech").unwrap();
    let b = d.add_tech("Jamie Tech").unwrap();
    // Office hours in UTC so the test reads plainly.
    let cal = d.calendars().unwrap()[0].clone();
    d.update_calendar(&Calendar { time_zone: "UTC".into(), week: (0..7).map(|i| (i < 5).then_some(WorkDay { start_min: 9 * 60, end_min: 17 * 60 })).collect(), holidays: vec![], ..cal }).unwrap();
    let _ = c;
    (d, a, b, c)
}

fn ticket(d: &mut Desk, client: Id, title: &str, assignee: Option<Id>) -> Id {
    let id = d.create_ticket(&NewTicket { client_id: client, title: title.into(), assign: Assign::Unassigned, ..Default::default() }, None, MON9 - 86_400).unwrap();
    if let Some(a) = assignee {
        d.assign(id, Some(a), MON9 - 86_400).unwrap();
    }
    id
}

fn entry(tech: Id, kind: EntryKind, start: Ts, hours: i64) -> ScheduleEntry {
    ScheduleEntry { id: 0, tech_id: tech, kind, ticket_id: None, title: "x".into(), start, end: start + hours * H, travel_before_min: 0, travel_after_min: 0, note: String::new() }
}

#[test]
fn entries_are_saved_moved_and_removed_but_kept() {
    let (mut d, a, b, c) = setup();
    let t = ticket(&mut d, c, "Printer offline", Some(a));
    let id = d.save_schedule_entry(&ScheduleEntry { ticket_id: Some(t), title: String::new(), ..entry(a, EntryKind::Work, MON9, 1) }, None, MON9).unwrap();
    assert_eq!(d.ticket_schedule(t).unwrap().len(), 1);
    // Moved to the other tech and an hour later.
    let mut en = d.schedule_entry(id).unwrap();
    en.tech_id = b;
    en.start += H;
    en.end += H;
    d.save_schedule_entry(&en, None, MON9 + 60).unwrap();
    let day = d.schedule_entries(&[b], MON9, MON9 + 9 * H).unwrap();
    assert_eq!((day.len(), day[0].0.start, day[0].1), (1, MON9 + H, MON9 + 60));
    assert!(d.schedule_entries(&[a], MON9, MON9 + 9 * H).unwrap().is_empty());
    d.remove_schedule_entry(id, None, MON9 + 120).unwrap();
    assert!(d.schedule_entries(&[], MON9, MON9 + 9 * H).unwrap().is_empty());
    assert!(d.schedule_entry(id).is_err());
    assert!(d.conn.execute("DELETE FROM schedule_entries WHERE id=?1", [id]).is_err(), "never deleted");
    assert!(d.conn.execute("UPDATE schedule_entries SET title='y' WHERE id=?1", [id]).is_err(), "a removed entry is kept as it was");
    // Refusals in sentences; the table refuses time off on a ticket too.
    assert!(d.save_schedule_entry(&entry(999, EntryKind::Work, MON9, 1), None, MON9).unwrap_err().contains("active"));
    assert!(d.save_schedule_entry(&ScheduleEntry { ticket_id: Some(t), ..entry(a, EntryKind::TimeOff, MON9, 1) }, None, MON9).is_err());
    assert!(d.conn.execute("INSERT INTO schedule_entries(tech_id, kind, ticket_id, start_at, end_at, created_at, updated_at) VALUES (?1,'time_off',?2,0,60,0,0)", params![a, t]).is_err());
}

#[test]
fn conflicts_follow_the_techs_hours_travel_and_time_off() {
    let (mut d, a, b, _) = setup();
    let visit = d.save_schedule_entry(&ScheduleEntry { travel_before_min: 60, travel_after_min: 30, ..entry(a, EntryKind::OnSite, MON9 + H, 2) }, None, MON9).unwrap(); // busy 9:00-12:30
    let desk = d.save_schedule_entry(&entry(a, EntryKind::Work, MON9 + 3 * H, 1), None, MON9).unwrap(); // 12:00-13:00
    let off = d.save_schedule_entry(&entry(a, EntryKind::TimeOff, MON9 + 6 * H, 4), None, MON9).unwrap(); // 15:00-19:00
    let late = d.save_schedule_entry(&entry(b, EntryKind::Work, MON9 + 8 * H, 2), None, MON9).unwrap(); // 17:00-19:00
    let c = d.schedule_conflicts(&[], MON9 - 9 * H, MON9 + 15 * H).unwrap();
    let kinds = |id: Id| c.iter().filter(|x| x.entry_id == id).map(|x| x.kind).collect::<Vec<_>>();
    assert_eq!(kinds(visit), vec![ConflictKind::Overlap]);
    assert_eq!(kinds(desk), vec![ConflictKind::Overlap]);
    assert!(kinds(off).is_empty());
    assert_eq!(kinds(late), vec![ConflictKind::OutsideHours]);
    // A tech on a 24-hour calendar is never outside hours.
    let always = d.add_calendar(&Calendar::always(0, "Around the clock")).unwrap();
    d.set_tech_calendar(b, Some(always)).unwrap();
    assert_eq!(d.tech_calendar(b).unwrap().name, "Around the clock");
    assert!(d.schedule_conflicts(&[b], MON9, MON9 + 15 * H).unwrap().is_empty());
    d.set_tech_calendar(b, None).unwrap();
    assert_eq!(d.tech_calendar_choice(b).unwrap(), None);
    assert_eq!(d.schedule_conflicts(&[b], MON9, MON9 + 15 * H).unwrap().len(), 1);
}

#[test]
fn the_unscheduled_list_puts_the_techs_own_first_and_drops_booked_and_finished_tickets() {
    let (mut d, a, b, c) = setup();
    let mine = ticket(&mut d, c, "Mine", Some(a));
    let theirs = ticket(&mut d, c, "Theirs", Some(b));
    let nobody = ticket(&mut d, c, "Nobody's", None);
    let booked = ticket(&mut d, c, "Booked", Some(a));
    let done = ticket(&mut d, c, "Done", Some(a));
    d.move_status(done, Status::Resolved, Some(a), MON9 - 3600).unwrap();
    d.save_schedule_entry(&ScheduleEntry { ticket_id: Some(booked), ..entry(a, EntryKind::Work, MON9 + H, 1) }, None, MON9).unwrap();
    let ids: Vec<Id> = d.unscheduled_tickets(Some(a), MON9, 50).unwrap().iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![mine, nobody, theirs]);
    // Once the booked time is over the ticket is unscheduled again.
    assert!(d.unscheduled_tickets(Some(a), MON9 + 3 * H, 50).unwrap().iter().any(|t| t.id == booked));
}

#[test]
fn layout47_file_gets_the_schedule_and_the_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..46] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=47;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout47-backup").exists());
    let role = |id: Id| d.roles().unwrap().into_iter().find(|r| r.id == id).unwrap().permissions;
    assert!(role(2).contains(&"schedule.delete".to_string()));
    assert!(role(3).contains(&"schedule.edit".to_string()) && !role(3).contains(&"schedule.delete".to_string()));
    assert!(!role(4).iter().any(|p| p.starts_with("schedule.")));
    assert!(d.schedule_entries(&[], 0, i64::MAX / 2).unwrap().is_empty());
}

#[test]
fn the_sample_has_a_day_of_bookings() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(60, MON9).unwrap();
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM schedule_entries", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 5);
    let robin = d.techs().unwrap().into_iter().find(|t| t.name.starts_with("Robin")).unwrap().id;
    assert_eq!(d.tech_calendar(robin).unwrap().name, "Office hours");
}
