//! Ticket assignment history (#93): every assignee and team change is kept (who, when, from, to)
//! whatever path made it, shown in the timeline, read by the report (every figure equals its
//! list), told to watchers in the digest, and a layout 64 file starts with its current
//! assignees as the first entries.

use super::tests_charges::{fix, DAY, NOW};
use super::*;

fn day(s: &str) -> NaiveDate {
    parse_date(s).unwrap()
}

#[test]
fn every_path_that_changes_an_assignee_or_team_is_recorded_with_who_and_when() {
    let mut f = fix();
    let (tech, t) = (f.tech, f.t_acme);
    let blair = f.d.add_tech("Blair").unwrap();
    let support = f.d.add_team("Support").unwrap();
    f.d.set_team_members(support, &[tech, blair]).unwrap();
    let d = &mut f.d;
    let start = d.assignment_log(t).unwrap().len();
    d.assign_by(t, Some(tech), Some(blair), NOW).unwrap();
    d.assign_by(t, Some(blair), Some(tech), NOW + 60).unwrap();
    d.set_ticket_team_by(t, Some(support), Some(tech), NOW + 120).unwrap();
    d.assign_by(t, Some(blair), Some(tech), NOW + 130).unwrap(); // no change: nothing written
    d.set_ticket_team_by(t, None, Some(blair), NOW + 180).unwrap();
    d.assign_by(t, None, Some(blair), NOW + 240).unwrap();
    // A path nobody named (an automation) is recorded without a person.
    d.assign(t, Some(tech), NOW + 300).unwrap();
    let log = d.assignment_log(t).unwrap();
    let texts: Vec<(String, Option<Id>, Ts)> = log[start..].iter().map(|c| (c.text(), c.by_id, c.at)).collect();
    assert_eq!(
        texts,
        vec![
            ("Assigned to Avery (was unassigned)".to_string(), Some(blair), NOW),
            ("Assigned to Blair (was Avery)".to_string(), Some(tech), NOW + 60),
            ("Moved to team Support (was no team)".to_string(), Some(tech), NOW + 120),
            ("Taken out of team Support".to_string(), Some(blair), NOW + 180),
            ("Unassigned (was Blair)".to_string(), Some(blair), NOW + 240),
            ("Assigned to Avery (was unassigned)".to_string(), None, NOW + 300),
        ],
        "{log:?}"
    );
    // The names are kept as they were.
    d.rename_team(support, "Helpdesk").unwrap();
    assert!(d.assignment_log(t).unwrap().iter().any(|c| c.text() == "Moved to team Support (was no team)"));
    // A refused change writes nothing.
    let n = d.assignment_log(t).unwrap().len();
    assert!(d.assign_by(t, Some(9999), None, NOW + 400).is_err());
    assert_eq!(d.assignment_log(t).unwrap().len(), n);
    // History cannot be changed.
    assert!(d.conn.execute("UPDATE ticket_assignment_log SET by_id=NULL", []).unwrap_err().to_string().contains("history"));
    assert!(d.conn.execute("DELETE FROM ticket_assignment_log", []).unwrap_err().to_string().contains("history"));
}

#[test]
fn a_ticket_made_with_an_assignee_starts_with_that_entry_and_the_timeline_shows_each_change() {
    let mut f = fix();
    let (tech, acme) = (f.tech, f.acme);
    let blair = f.d.add_tech("Blair").unwrap();
    let id = f.d.create_ticket(&NewTicket { client_id: acme, title: "Scanner".into(), assign: Assign::Tech(tech), ..Default::default() }, None, NOW).unwrap();
    f.d.assign_by(id, Some(blair), Some(tech), NOW + 600).unwrap();
    let det = f.d.ticket_detail(id, None, NOW + 700).unwrap();
    let items: Vec<(&str, Option<&str>)> = det.timeline.iter().filter_map(|i| match i { TimelineItem::Assignment { text, by, .. } => Some((text.as_str(), by.as_deref())), _ => None }).collect();
    assert_eq!(items, vec![("Assigned to Avery (was unassigned)", None), ("Assigned to Blair (was Avery)", Some("Avery"))]);
    // Items of a ticket merged in come along.
    let other = f.d.create_ticket(&NewTicket { client_id: acme, title: "Scanner again".into(), ..Default::default() }, None, NOW + 800).unwrap();
    f.d.assign_by(other, Some(tech), Some(blair), NOW + 810).unwrap();
    f.d.merge_tickets(other, id, Some(tech), NOW + 900).unwrap();
    let det = f.d.ticket_detail(id, None, NOW + 1000).unwrap();
    assert!(det.timeline.iter().any(|i| matches!(i, TimelineItem::FromMerged { item, .. } if matches!(&**item, TimelineItem::Assignment { text, .. } if text == "Assigned to Avery (was unassigned)"))));
}

#[test]
fn the_report_lists_the_changes_in_range_and_every_figure_equals_the_list_and_the_log() {
    let mut f = fix();
    let (tech, t, tb) = (f.tech, f.t_acme, f.t_bolt);
    let blair = f.d.add_tech("Blair").unwrap();
    let team = f.d.add_team("Support").unwrap();
    f.d.set_team_members(team, &[tech, blair]).unwrap();
    let d = &mut f.d;
    d.assign_by(t, Some(blair), Some(tech), NOW - 2 * DAY).unwrap();
    d.assign_by(t, Some(tech), Some(blair), NOW - DAY).unwrap();
    d.set_ticket_team_by(tb, Some(team), Some(tech), NOW - DAY).unwrap();
    d.assign_by(tb, None, Some(tech), NOW - 40 * DAY + 1).ok(); // before the range, whatever it did
    let (a, b) = (day("2026-12-01"), day("2026-12-14"));
    let rows = d.report_assignments(a, b).unwrap();
    let v = assignments_view(&rows, a, b, &|ts| ts.to_string());
    let fg = |id: &str| v.figures.iter().find(|x| x.id == id).unwrap().value.parse::<i64>().unwrap();
    let (lo, hi) = d.report_bounds(a, b).unwrap();
    let in_range = |sql: &str| -> i64 { d.conn.query_row(&format!("SELECT COUNT(*) FROM ticket_assignment_log WHERE starting=0 AND at >= ?1 AND at < ?2 {sql}"), params![lo, hi], |r| r.get(0)).unwrap() };
    assert_eq!(fg("changes"), in_range(""));
    assert_eq!(fg("assignee_changes"), in_range("AND field='assignee'"));
    assert_eq!(fg("team_changes"), in_range("AND field='team'"));
    assert_eq!(fg("handed_on"), in_range("AND field='assignee' AND from_id IS NOT NULL AND to_id IS NOT NULL"));
    assert_eq!(fg("tickets"), d.conn.query_row("SELECT COUNT(DISTINCT ticket_id) FROM ticket_assignment_log WHERE starting=0 AND at >= ?1 AND at < ?2", params![lo, hi], |r| r.get::<_, i64>(0)).unwrap());
    let list = v.tables.iter().find(|x| x.id == "changes").unwrap();
    assert_eq!(list.rows.len() as i64, fg("changes"));
    assert!(list.rows.iter().all(|r| r[6] == "Avery" || r[6] == "Blair"), "{:?}", list.rows);
    let by = v.tables.iter().find(|x| x.id == "by_person").unwrap();
    let total: i64 = by.rows.iter().map(|r| r[1].parse::<i64>().unwrap()).sum();
    assert_eq!(by.total.as_ref().unwrap()[1], total.to_string());
    // A range with none.
    assert!(d.report_assignments(day("2026-01-01"), day("2026-01-02")).unwrap().is_empty());
}

#[test]
fn the_sample_has_reassigned_tickets_and_the_report_equals_its_log() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let a = day("2026-01-01");
    let b = day("2026-12-14");
    let rows = d.report_assignments(a, b).unwrap();
    assert!(rows.iter().any(|r| r.field == AssignField::Assignee && r.from.is_some() && r.to.is_some()), "the sample has a hand-over");
    assert!(rows.iter().any(|r| r.field == AssignField::Team), "and a team move");
    let (lo, hi) = d.report_bounds(a, b).unwrap();
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM ticket_assignment_log WHERE starting=0 AND at >= ?1 AND at < ?2", params![lo, hi], |r| r.get(0)).unwrap();
    assert_eq!(rows.len() as i64, n);
}

#[test]
fn the_watcher_digest_includes_assignment_changes_but_not_to_the_person_who_made_them() {
    let mut f = fix();
    let (tech, t) = (f.tech, f.t_acme);
    let blair = f.d.add_tech("Blair").unwrap();
    let d = &mut f.d;
    d.set_own_email(blair, "blair@example.com", NOW).unwrap();
    d.set_own_email(tech, "avery@example.com", NOW).unwrap();
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, from_address: "desk@example.com".into(), ..MailSettings::default() }, None).unwrap();
    d.watch_ticket(t, blair, Some(blair), NOW).unwrap();
    d.watch_ticket(t, tech, Some(tech), NOW).unwrap();
    assert_eq!(d.run_watch_mail(NOW + 1).unwrap(), 0);
    d.assign_by(t, Some(blair), Some(tech), NOW + 10).unwrap();
    assert_eq!(d.run_watch_mail(NOW + 20).unwrap(), 1, "Blair is told; Avery made the change");
    let m = d.mail_log(5).unwrap().into_iter().find(|m| m.kind == MailKind::TicketWatch).unwrap();
    assert_eq!(m.to, "blair@example.com");
    assert!(m.body.contains("Avery: Assigned to Blair (was unassigned)"), "{}", m.body);
    assert_eq!(d.run_watch_mail(NOW + 30).unwrap(), 0, "never twice");
}

#[test]
fn a_layout_64_file_upgrades_with_its_assignees_as_the_starting_entries_and_sends_no_mail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..63] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name) VALUES (1, 'Acme');
             INSERT INTO techs(id, name, username) VALUES (1, 'Avery', 'avery'), (2, 'Blair', 'blair');
             INSERT INTO teams(id, name) VALUES (1, 'Support');
             INSERT INTO team_members(team_id, tech_id) VALUES (1, 1), (1, 2);
             INSERT INTO tickets(id, number, client_id, title, status, priority, prio_rank, created_at, updated_at, status_id, priority_id, assignee_id, team_id) VALUES
               (1, 1, 1, 'Printer', 'open', 'normal', -3, 1000, 2000, 2, 2, 1, 1),
               (2, 2, 1, 'Laptop', 'open', 'normal', -3, 1100, 1100, 2, 2, NULL, NULL);
             INSERT INTO ticket_watchers(ticket_id, tech_id, by_id, at) VALUES (1, 2, 2, 1200);
             PRAGMA user_version=64;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout64-backup").exists());
    let old = rusqlite::Connection::open(dir.path().join("psa.db.layout64-backup")).unwrap();
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 64, "the backup is the file as it was");
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    let log = d.assignment_log(1).unwrap();
    assert_eq!(log.iter().map(|c| (c.text(), c.starting, c.by_id, c.at)).collect::<Vec<_>>(), vec![("Started with Avery as assignee".to_string(), true, None, 1000), ("Started in team Support".to_string(), true, None, 1000)]);
    assert!(d.assignment_log(2).unwrap().is_empty(), "an unassigned ticket has nothing to start with");
    // The starting entries are not changes, and they are not mailed.
    assert!(d.report_assignments(day("1970-01-01"), day("1970-01-02")).unwrap().is_empty());
    d.set_own_email(2, "blair@example.com", 5000).unwrap();
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, from_address: "desk@example.com".into(), ..MailSettings::default() }, None).unwrap();
    assert_eq!(d.run_watch_mail(6000).unwrap(), 0);
    d.assign_by(1, Some(2), Some(1), 6100).unwrap();
    assert_eq!(d.run_watch_mail(6200).unwrap(), 1, "Blair watches; Avery made the change");
}
