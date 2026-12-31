//! Teams and watchers (#79): the team rules (assignee in the team, retired teams, leaving a team
//! with tickets), the queue's team and watching filters and Team column, watchers with their log,
//! merging carrying watchers, the beat's one email per ticket per watcher, and a layout 63 file
//! upgraded.

use super::tests_charges::{fix, Fix, NOW};
use super::*;

fn mail_on(d: &mut Desk) {
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, from_address: "desk@example.com".into(), ..MailSettings::default() }, None).unwrap();
}

fn rows(d: &Desk, f: TicketFilter) -> Vec<TicketRow> {
    d.list_tickets(&f, Sort::default(), 0, 1000, NOW).unwrap().rows
}

fn all() -> TicketFilter {
    TicketFilter { status_ids: (1..=6).collect(), ..Default::default() }
}

/// Avery (the fixture's tech), Blair and Casey, a Support team of Avery and Blair, and Acme's
/// printer ticket in it, held by Avery.
struct T {
    f: Fix,
    blair: Id,
    casey: Id,
    support: Id,
}

fn teams_fix() -> T {
    let mut f = fix();
    let blair = f.d.add_tech("Blair").unwrap();
    let casey = f.d.add_tech("Casey").unwrap();
    let support = f.d.add_team("Support").unwrap();
    f.d.set_team_members(support, &[f.tech, blair]).unwrap();
    f.d.assign(f.t_acme, Some(f.tech), NOW).unwrap();
    f.d.set_ticket_team(f.t_acme, Some(support), NOW).unwrap();
    T { f, blair, casey, support }
}

#[test]
fn teams_are_named_once_renamed_retired_and_brought_back() {
    let mut f = fix();
    let d = &mut f.d;
    let a = d.add_team("  Support ").unwrap();
    let b = d.add_team("Projects").unwrap();
    assert!(d.add_team("support").unwrap_err().contains("There is a team called support already"));
    assert!(d.add_team("   ").unwrap_err().contains("needs a name"));
    assert!(d.rename_team(b, "SUPPORT").unwrap_err().contains("already"));
    d.rename_team(b, "Projects and installs").unwrap();
    d.rename_team(a, "Support").unwrap();
    d.set_team_retired(b, true).unwrap();
    let names: Vec<(String, bool)> = d.teams().unwrap().into_iter().map(|t| (t.name, t.retired)).collect();
    assert_eq!(names, vec![("Support".to_string(), false), ("Projects and installs".to_string(), true)], "active teams first");
    d.set_team_retired(b, false).unwrap();
    assert!(d.teams().unwrap().iter().all(|t| !t.retired));
    assert!(d.rename_team(999, "x").unwrap_err().contains("does not exist"));
}

#[test]
fn the_assignee_of_a_team_ticket_is_in_the_team_whatever_path_sets_it() {
    let T { mut f, blair, casey, support } = teams_fix();
    let (tech, t) = (f.tech, f.t_acme);
    let d = &mut f.d;
    assert_eq!(d.ticket_team(t).unwrap().unwrap().name, "Support");
    // Assigning someone outside the team is refused by name; inside, allowed.
    assert_eq!(d.assign(t, Some(casey), NOW).unwrap_err(), "Casey is not in Support. Choose someone in the team, or take the ticket out of the team first.");
    d.assign(t, Some(blair), NOW).unwrap();
    assert_eq!(d.ticket(t).unwrap().assignee_id, Some(blair));
    // Moving a ticket to a team its assignee is not in.
    let other = d.add_team("Projects").unwrap();
    d.set_team_members(other, &[tech]).unwrap();
    assert_eq!(d.set_ticket_team(t, Some(other), NOW).unwrap_err(), "Blair is not in Projects. Choose someone in the team, or take the ticket out of the team first.");
    d.assign(t, None, NOW).unwrap();
    d.set_ticket_team(t, Some(other), NOW).unwrap();
    d.assign(t, Some(tech), NOW).unwrap();
    // The schema holds the same rule for any other path (an automation, a connector).
    assert!(d.conn.execute("UPDATE tickets SET assignee_id=?2 WHERE id=?1", params![t, casey]).unwrap_err().to_string().contains("ASSIGNEE_NOT_IN_TEAM"));
    assert!(d.conn.execute("UPDATE tickets SET team_id=?2 WHERE id=?1", params![t, support]).is_ok(), "Avery is in Support too");
    d.assign(t, None, NOW).unwrap();
    d.assign(t, Some(blair), NOW).unwrap();
    assert!(d.conn.execute("UPDATE tickets SET team_id=?2 WHERE id=?1", params![t, other]).unwrap_err().to_string().contains("ASSIGNEE_NOT_IN_TEAM"));
    // A ticket with no team takes anyone; taking it out of the team keeps the assignee.
    d.set_ticket_team(t, None, NOW).unwrap();
    d.assign(t, Some(casey), NOW).unwrap();
    assert_eq!(d.ticket_team(t).unwrap(), None);
}

#[test]
fn a_retired_team_takes_no_new_tickets_and_a_person_cannot_leave_with_open_tickets() {
    let T { mut f, blair, support, .. } = teams_fix();
    let (tech, t, bolt_t) = (f.tech, f.t_acme, f.t_bolt);
    let d = &mut f.d;
    // Leaving while holding an open ticket of the team: refused by name, nothing changes.
    assert_eq!(d.set_team_members(support, &[blair]).unwrap_err(), "Avery holds 1 ticket of Support that is not closed; reassign it first.");
    assert_eq!(d.teams().unwrap()[0].members.len(), 2);
    assert!(d.conn.execute("DELETE FROM team_members WHERE team_id=?1 AND tech_id=?2", params![support, tech]).unwrap_err().to_string().contains("MEMBER_HOLDS_TICKETS"));
    // Once the ticket is closed, they can leave.
    d.resolve_and_close(t, Some(tech), "Done", NOW).unwrap();
    d.set_team_members(support, &[blair]).unwrap();
    assert_eq!(d.teams().unwrap()[0].members, vec![blair]);
    assert_eq!(d.teams().unwrap()[0].open_tickets, 0, "closed tickets are not counted");
    // Only active, existing people can be added.
    assert!(d.set_team_members(support, &[blair, 999]).unwrap_err().contains("does not exist"));
    // A retired team takes no new tickets; the ones it has keep it.
    d.set_team_retired(support, true).unwrap();
    d.assign(bolt_t, None, NOW).unwrap();
    assert!(d.set_ticket_team(bolt_t, Some(support), NOW).unwrap_err().contains("is retired and takes no new tickets"));
    assert!(d.conn.execute("UPDATE tickets SET team_id=?2 WHERE id=?1", params![bolt_t, support]).unwrap_err().to_string().contains("TEAM_RETIRED"));
    assert_eq!(d.ticket_team(t).unwrap().unwrap().name, "Support");
    assert_eq!(d.teams_of(blair).unwrap(), vec![support], "retired teams still list their people");
}

#[test]
fn the_queue_filters_by_team_my_teams_no_team_and_watching_and_sorts_by_team() {
    let T { mut f, blair, casey, support } = teams_fix();
    let (tech, t, bolt_t) = (f.tech, f.t_acme, f.t_bolt);
    let d = &mut f.d;
    let projects = d.add_team("Projects").unwrap();
    d.set_team_members(projects, &[casey]).unwrap();
    d.assign(bolt_t, Some(casey), NOW).unwrap();
    d.set_ticket_team(bolt_t, Some(projects), NOW).unwrap();
    let third = d.create_ticket(&NewTicket { client_id: f.acme, title: "No team".into(), ..Default::default() }, Some(tech), NOW).unwrap();
    let ids = |v: Vec<TicketRow>| -> Vec<Id> { let mut x: Vec<Id> = v.into_iter().map(|r| r.id).collect(); x.sort(); x };
    assert_eq!(ids(rows(d, TicketFilter { team: Some(TeamSel::Team(support)), ..all() })), vec![t]);
    assert_eq!(ids(rows(d, TicketFilter { team: Some(TeamSel::Team(projects)), ..all() })), vec![bolt_t]);
    assert_eq!(ids(rows(d, TicketFilter { team: Some(TeamSel::Teams(d.teams_of(blair).unwrap())), ..all() })), vec![t], "Blair's teams");
    assert_eq!(ids(rows(d, TicketFilter { team: Some(TeamSel::Teams(vec![])), ..all() })), Vec::<Id>::new(), "in no team: nothing");
    let none = ids(rows(d, TicketFilter { team: Some(TeamSel::NoTeam), ..all() }));
    assert!(none.contains(&third) && !none.contains(&t) && !none.contains(&bolt_t));
    // The Team column names it, and sorts (teamless last either way round).
    let r = rows(d, all());
    assert_eq!(r.iter().find(|x| x.id == t).unwrap().team.as_deref(), Some("Support"));
    assert_eq!(r.iter().find(|x| x.id == third).unwrap().team, None);
    for desc in [false, true] {
        let sorted = d.list_tickets(&all(), Sort { column: SortColumn::Team, descending: desc }, 0, 1000, NOW).unwrap().rows;
        let teams: Vec<Option<String>> = sorted.iter().map(|x| x.team.clone()).collect();
        let named: Vec<&String> = teams.iter().flatten().collect();
        assert_eq!(teams.iter().position(|x| x.is_none()).unwrap_or(teams.len()), named.len(), "no team goes last");
        assert_eq!(named.windows(2).all(|w| if desc { w[0] >= w[1] } else { w[0] <= w[1] }), true, "{teams:?}");
    }
    // Watching.
    d.watch_ticket(bolt_t, tech, Some(tech), NOW).unwrap();
    assert_eq!(ids(rows(d, TicketFilter { watching: Some(tech), ..all() })), vec![bolt_t]);
    assert_eq!(ids(rows(d, TicketFilter { watching: Some(blair), ..all() })), Vec::<Id>::new());
}

#[test]
fn watchers_are_added_once_removed_and_every_change_is_logged() {
    let T { mut f, blair, casey, .. } = teams_fix();
    let (tech, t) = (f.tech, f.t_acme);
    let d = &mut f.d;
    assert!(d.watch_ticket(t, blair, Some(tech), NOW).unwrap());
    assert!(!d.watch_ticket(t, blair, Some(blair), NOW + 5).unwrap(), "already watching: nothing changes, nothing logged");
    assert!(d.watch_ticket(t, casey, Some(casey), NOW + 10).unwrap());
    let w = d.watchers(t).unwrap();
    assert_eq!(w.iter().map(|x| (x.name.as_str(), x.added_by.as_str())).collect::<Vec<_>>(), vec![("Blair", "Avery"), ("Casey", "Casey")]);
    assert!(d.unwatch_ticket(t, blair, Some(blair), NOW + 20).unwrap());
    assert!(!d.unwatch_ticket(t, blair, Some(blair), NOW + 21).unwrap());
    assert_eq!(d.watchers(t).unwrap().len(), 1);
    let log: Vec<(i64, i64)> = { let mut st = d.conn.prepare("SELECT tech_id, added FROM ticket_watch_log ORDER BY id").unwrap(); st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap() };
    assert_eq!(log, vec![(blair, 1), (casey, 1), (blair, 0)]);
    assert!(d.conn.execute("DELETE FROM ticket_watch_log", []).is_err() && d.conn.execute("UPDATE ticket_watch_log SET added=0", []).is_err(), "the log is history");
    assert!(d.watch_ticket(t, 999, None, NOW).unwrap_err().contains("does not exist"));
    assert!(d.watch_ticket(999, blair, None, NOW).is_err());
}

#[test]
fn merging_adds_the_merged_tickets_watchers_to_the_survivor() {
    let T { mut f, blair, casey, .. } = teams_fix();
    let (tech, dup) = (f.tech, f.t_acme);
    let keep = f.d.create_ticket(&NewTicket { client_id: f.acme, title: "Printer still jammed".into(), ..Default::default() }, Some(tech), NOW).unwrap();
    let d = &mut f.d;
    d.watch_ticket(dup, blair, Some(blair), NOW).unwrap();
    d.watch_ticket(dup, casey, Some(casey), NOW).unwrap();
    d.watch_ticket(keep, casey, Some(casey), NOW).unwrap();
    d.merge_tickets(dup, keep, Some(tech), NOW + 60).unwrap();
    let names: Vec<String> = d.watchers(keep).unwrap().into_iter().map(|w| w.name).collect();
    assert_eq!(names, vec!["Casey".to_string(), "Blair".to_string()], "Casey already followed it; Blair is added once");
    assert_eq!(d.watchers(dup).unwrap().len(), 2, "the merged ticket's own list is history");
    assert!(d.watch_ticket(dup, tech, Some(tech), NOW + 120).unwrap_err().contains("merged into another ticket"), "a merged ticket takes no new watchers");
    assert_eq!(d.ticket_detail(keep, None, NOW + 120).unwrap().watchers.len(), 2);
}

#[test]
fn the_beat_sends_each_watcher_one_email_per_ticket_never_to_the_author_and_never_twice() {
    let T { mut f, blair, casey, .. } = teams_fix();
    let (tech, t) = (f.tech, f.t_acme);
    let d = &mut f.d;
    d.run_watch_mail(NOW).unwrap(); // the fixture's own assignment changes are looked at before anyone watches
    d.set_own_email(blair, "blair@example.com", NOW).unwrap();
    d.set_own_email(tech, "avery@example.com", NOW).unwrap();
    d.watch_ticket(t, blair, Some(blair), NOW).unwrap();
    d.watch_ticket(t, tech, Some(tech), NOW).unwrap();
    d.watch_ticket(t, casey, Some(casey), NOW).unwrap();
    // Email not set up: nothing queued, each skip recorded, the place is kept.
    d.add_note(t, Some(tech), "Swapped the tray", true, NOW + 10).unwrap();
    assert_eq!(d.run_watch_mail(NOW + 20).unwrap(), 0);
    let notes: Vec<String> = d.watch_mail_rows().unwrap().into_iter().map(|r| r.note).collect();
    assert_eq!(notes, vec!["Not sent: email is not set up.".to_string(), "Not sent: Casey has no email address (Settings > Users).".to_string()], "Avery wrote it, so Avery is not told; Blair and Casey are: {notes:?}");
    // Mail on: two updates by Avery and a status change by Blair; one email each to the others.
    mail_on(d);
    d.add_note(t, Some(tech), "Ordered a roller", false, NOW + 30).unwrap();
    d.add_note(t, Some(tech), "Roller arrives Friday", true, NOW + 31).unwrap();
    d.move_status(t, Status::Open, Some(blair), NOW + 40).unwrap();
    assert_eq!(d.run_watch_mail(NOW + 60).unwrap(), 2, "Blair (two updates) and Avery (the status change); Casey has no address");
    let log = d.mail_log(10).unwrap();
    let to: Vec<String> = log.iter().filter(|m| m.kind == MailKind::TicketWatch).map(|m| m.to.clone()).collect();
    assert_eq!({ let mut x = to.clone(); x.sort(); x }, vec!["avery@example.com", "blair@example.com"]);
    let blair_mail = log.iter().find(|m| m.to == "blair@example.com").unwrap();
    assert!(blair_mail.subject.starts_with("T-"), "{}", blair_mail.subject);
    let body = blair_mail.body.clone();
    assert!(body.contains("Ordered a roller") && body.contains("Roller arrives Friday") && !body.contains("moved it from"), "Blair made the status change: {body}");
    assert!(blair_mail.subject.contains("2 update"), "{}", blair_mail.subject);
    let avery_body = log.iter().find(|m| m.to == "avery@example.com").unwrap().body.clone();
    assert!(avery_body.contains("Blair moved it from") && !avery_body.contains("Ordered a roller"), "{avery_body}");
    // The same updates are never sent again, and new ones are.
    assert_eq!(d.run_watch_mail(NOW + 120).unwrap(), 0);
    d.add_client_reply(t, "Thanks, it works now", NOW + 130).unwrap();
    assert_eq!(d.run_watch_mail(NOW + 140).unwrap(), 2, "a client reply is told to Blair and Avery");
    assert_eq!(d.run_watch_mail(NOW + 150).unwrap(), 0);
    // A ticket nobody watches costs nothing.
    d.add_note(f.t_bolt, Some(tech), "Quiet", true, NOW + 160).unwrap();
    assert_eq!(d.run_watch_mail(NOW + 170).unwrap(), 0);
    // The template is the company's to change.
    d.save_template("mail.ticket_watch", &serde_json::to_string(&MailTemplate { subject: "Watch {reference}".into(), body: "{tech}: {count}\n{updates}".into() }).unwrap(), Some(tech), NOW).unwrap();
    d.add_note(t, Some(blair), "One more", true, NOW + 180).unwrap();
    assert_eq!(d.run_watch_mail(NOW + 190).unwrap(), 1);
    let last = d.mail_log(1).unwrap().remove(0);
    assert!(last.subject.starts_with("Watch T-"), "{}", last.subject);
}

#[test]
fn a_layout_63_file_upgrades_with_a_backup_and_old_updates_send_no_mail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..62] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name) VALUES (1, 'Acme');
             INSERT INTO techs(id, name, username) VALUES (1, 'Avery', 'avery'), (2, 'Blair', 'blair');
             INSERT INTO tickets(id, number, client_id, title, status, priority, prio_rank, created_at, updated_at, status_id, priority_id, assignee_id) VALUES
               (1, 1, 1, 'Printer', 'open', 'normal', -3, 1000, 1000, 2, 2, 1);
             INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (1, 1, 'Checked the tray', 1, 1100);
             PRAGMA user_version=63;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout63-backup").exists());
    let old = rusqlite::Connection::open(dir.path().join("psa.db.layout63-backup")).unwrap();
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 63, "the backup is the file as it was");
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert_eq!(d.teams().unwrap().len(), 0);
    let has = |role: Id| -> bool { d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE role_id=?1 AND permission='action.manage_teams'", [role], |r| r.get::<_, i64>(0)).unwrap() == 1 };
    assert!(has(2) && !has(3) && !has(4), "Manager only (Admin holds everything)");
    d.set_own_email(2, "blair@example.com", 5000).unwrap();
    d.watch_ticket(1, 2, Some(2), 5000).unwrap();
    mail_on(&mut d);
    assert_eq!(d.run_watch_mail(6000).unwrap(), 0, "the note from before the upgrade is not mailed");
    assert!(d.watch_mail_rows().unwrap().is_empty());
    d.add_note(1, Some(1), "After the upgrade", true, 6100).unwrap();
    assert_eq!(d.run_watch_mail(6200).unwrap(), 1);
    let t = d.add_team("Support").unwrap();
    d.set_team_members(t, &[1, 2]).unwrap();
    d.set_ticket_team(1, Some(t), 6300).unwrap();
    drop(d);
    let d = Desk::open(&path).unwrap();
    assert_eq!(d.ticket_team(1).unwrap().unwrap().name, "Support", "opening again changes nothing");
}
