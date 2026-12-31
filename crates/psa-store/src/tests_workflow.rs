//! Custom statuses per board and custom priorities (#77): rows, moves, the SLA pause, the queue,
//! retiring and deleting, the dashboard and the sorts, and a layout 60 file upgraded.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
const MIN: Ts = 60;

fn setup() -> (Desk, Id, Id) {
    let d = Desk::open_in_memory().unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    let board = d.boards().unwrap()[0].id;
    (d, c, board)
}

fn ticket_on(d: &mut Desk, c: Id, board: Id, title: &str, priority: Option<Id>) -> Id {
    d.create_ticket(&NewTicket { client_id: c, contact_id: None, title: title.into(), priority_id: priority, assign: Assign::default(), description: String::new(), board_id: Some(board), category_id: None }, None, NOW).unwrap()
}

fn sinput(name: &str, kind: StatusKind, pauses: bool, board: Option<Id>) -> StatusInput {
    StatusInput { name: name.into(), colour: "teal".into(), kind, pauses_sla: pauses, board_id: board }
}

fn pinput(name: &str) -> PriorityInput {
    PriorityInput { name: name.into(), colour: "pink".into() }
}

fn queue(d: &Desk, f: TicketFilter) -> Vec<Id> {
    d.list_tickets(&f, Sort::default(), 0, 1000, NOW).unwrap().rows.iter().map(|r| r.id).collect()
}

fn rule(name: &str, trigger: Trigger, conditions: Vec<Condition>, actions: Vec<AutoAction>) -> Rule {
    Rule { id: 0, name: name.into(), enabled: true, trigger, board_id: None, position: 0, stop_after: false, conditions, actions }
}

#[test]
fn a_new_file_holds_the_six_statuses_and_four_priorities_with_fixed_ids() {
    let d = Desk::open_in_memory().unwrap();
    let s = d.status_defs().unwrap();
    assert_eq!(s.iter().map(|x| (x.id, x.name.as_str(), x.kind)).collect::<Vec<_>>(), vec![
        (1, "New", StatusKind::Open), (2, "Open", StatusKind::Open), (3, "Waiting on client", StatusKind::Waiting),
        (4, "Waiting on vendor", StatusKind::Waiting), (5, "Resolved", StatusKind::Resolved), (6, "Closed", StatusKind::Closed)]);
    assert_eq!(s.iter().filter(|x| x.pauses_sla).map(|x| x.id).collect::<Vec<_>>(), vec![3, 4], "the #30 default");
    assert!(s.iter().all(|x| x.builtin && x.board_id.is_none() && !x.retired));
    let p = d.priority_defs().unwrap();
    assert_eq!(p.iter().map(|x| (x.id, x.name.as_str(), x.position)).collect::<Vec<_>>(), vec![(4, "Urgent", 1), (3, "High", 2), (2, "Normal", 3), (1, "Low", 4)]);
    assert_eq!(d.level_map().unwrap(), LevelPriorityMap::default());
}

#[test]
fn a_layout_60_file_upgrades_with_a_backup_and_maps_every_status_and_priority() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..59] {
            step(&tx).unwrap();
        }
        // Real data in the layout 60 shape: a ticket in every status and priority, an SLA policy,
        // a changed pause setting, a board default, a template, a recurring ticket and a rule.
        tx.execute_batch(
            "INSERT INTO clients(id, name) VALUES (1, 'Acme');
             UPDATE boards SET default_priority='high' WHERE id=1;
             INSERT INTO settings(key, value) VALUES ('sla_pause', 'open,waiting_on_client') ON CONFLICT(key) DO UPDATE SET value=excluded.value;
             INSERT INTO tickets(id, number, client_id, title, status, priority, prio_rank, created_at, updated_at) VALUES
               (1, 1, 1, 'a', 'new', 'low', 0, 1000, 1000), (2, 2, 1, 'b', 'open', 'normal', 1, 1000, 1000),
               (3, 3, 1, 'c', 'waiting_on_client', 'high', 2, 1000, 1000), (4, 4, 1, 'd', 'waiting_on_vendor', 'urgent', 3, 1000, 1000),
               (5, 5, 1, 'e', 'resolved', 'normal', 1, 1000, 1000), (6, 6, 1, 'f', 'closed', 'high', 2, 1000, 1000);
             INSERT INTO status_changes(ticket_id, by_id, from_status, to_status, at) VALUES (4, NULL, 'new', 'waiting_on_vendor', 1100);
             INSERT INTO ticket_templates(id, name, priority) VALUES (1, 'New starter', 'urgent');
             INSERT INTO recurring_tickets(id, client_id, title, priority, repeat, day, start_on) VALUES (1, 1, 'Patching', 'low', 'monthly', 1, '2026-01-01');
             INSERT INTO automation_rules(id, name, enabled, trigger, conditions, actions, created_at, updated_at) VALUES
               (1, 'Raise vip', 1, 'status_changed',
                '[{\"field\":\"priority\",\"op\":\"at_least\",\"value\":\"high\"},{\"field\":\"status\",\"op\":\"is\",\"value\":\"resolved\"},{\"field\":\"from_status\",\"op\":\"is\",\"value\":\"new\"},{\"field\":\"tag\",\"op\":\"is\",\"value\":\"vip\"}]',
                '[{\"kind\":\"set_priority\",\"value\":\"urgent\"},{\"kind\":\"set_status\",\"value\":\"open\"},{\"kind\":\"add_tag\",\"value\":\"high\"}]', 5, 5);
             PRAGMA user_version=60;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout60-backup").exists());
    let old = rusqlite::Connection::open(dir.path().join("psa.db.layout60-backup")).unwrap();
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 60, "the backup is the file as it was");
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    // Every ticket is in the row of its old status and priority; the queue rank follows the order.
    let t: Vec<(Id, Id, Id, i64)> = (1..=6).map(|i| { let x = d.ticket(i).unwrap(); let r: i64 = d.conn.query_row("SELECT prio_rank FROM tickets WHERE id=?1", [i], |r| r.get(0)).unwrap(); (i, x.status_id, x.priority_id, r) }).collect();
    assert_eq!(t, vec![(1, 1, 1, -4), (2, 2, 2, -3), (3, 3, 3, -2), (4, 4, 4, -1), (5, 5, 2, -3), (6, 6, 3, -2)]);
    // The #30 setting is now the built-in rows' flag (Open pauses, waiting on a vendor does not).
    assert_eq!(d.sla_pause().unwrap(), SlaPause { statuses: vec![Status::Open, Status::WaitingOnClient] });
    assert_eq!(d.status_defs().unwrap().iter().filter(|s| s.pauses_sla).map(|s| s.id).collect::<Vec<_>>(), vec![2, 3]);
    // The policy's targets moved onto the priority ids with the same minutes.
    let targets = d.sla_policy(1).unwrap().targets;
    assert_eq!(targets.iter().map(|x| x.priority_id).collect::<Vec<_>>(), vec![4, 3, 2, 1]);
    for p in Priority::ALL {
        let want = default_target(p);
        let got = targets.iter().find(|x| x.priority_id == p.builtin_id()).unwrap();
        assert_eq!((got.response_min, got.resolution_min), (want.response_min, want.resolution_min));
    }
    assert_eq!(d.board(1).unwrap().default_priority_id, 3);
    assert_eq!(d.ticket_template(1).unwrap().priority_id, Some(4));
    assert_eq!(d.recurring_ticket(1).unwrap().priority_id, Some(1));
    // The rule names rows by id now; the tag value that happens to be a key is untouched.
    let r = d.automation_rule(1).unwrap();
    assert_eq!(r.conditions.iter().map(|c| c.value.as_str()).collect::<Vec<_>>(), ["3", "5", "1", "vip"]);
    assert_eq!(r.actions, vec![AutoAction::SetPriority("4".into()), AutoAction::SetStatus("2".into()), AutoAction::AddTag("high".into())]);
    // Old history lines read as the built-in names, and the file is usable at once.
    let det = d.ticket_detail(4, None, NOW).unwrap();
    assert_eq!(det.status.name, "Waiting on vendor");
    assert!(det.timeline.iter().any(|i| matches!(i, TimelineItem::Status { from, to, .. } if from.name == "New" && to.name == "Waiting on vendor")));
    assert_eq!(queue(&d, TicketFilter::default()), vec![4, 3, 2, 1], "urgent, high, normal, low");
    drop(d);
    // Opening again changes nothing and makes no second backup.
    let d = Desk::open(&path).unwrap();
    assert_eq!(d.status_defs().unwrap().len(), 6);
}

#[test]
fn a_status_is_added_checked_and_offered_only_on_its_board() {
    let (mut d, c, board) = setup();
    let other = d.add_board("Projects2", Priority::Normal.builtin_id(), None).unwrap();
    assert!(d.add_status(&sinput("", StatusKind::Open, false, None)).is_err());
    assert!(d.add_status(&sinput("open", StatusKind::Open, false, None)).unwrap_err().contains("already a status"));
    assert!(d.add_status(&sinput("Parked", StatusKind::Closed, true, None)).unwrap_err().contains("Only open and waiting"));
    let triage = d.add_status(&sinput("Triage", StatusKind::Open, false, Some(board))).unwrap();
    let both = d.add_status(&sinput("In progress", StatusKind::Open, false, None)).unwrap();
    // Placed after the last open-kind row, before the waiting ones.
    let names: Vec<String> = d.status_defs().unwrap().into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["New", "Open", "Triage", "In progress", "Waiting on client", "Waiting on vendor", "Resolved", "Closed"]);
    let t = ticket_on(&mut d, c, board, "Printer", None);
    let on_board: Vec<Id> = d.ticket_detail(t, None, NOW).unwrap().allowed_next.iter().map(|s| s.id).collect();
    assert!(on_board.contains(&triage) && on_board.contains(&both));
    let u = ticket_on(&mut d, c, other, "Scanner", None);
    let elsewhere: Vec<Id> = d.ticket_detail(u, None, NOW).unwrap().allowed_next.iter().map(|s| s.id).collect();
    assert!(!elsewhere.contains(&triage) && elsewhere.contains(&both));
    assert!(d.move_to_status(u, triage, None, NOW).unwrap_err().contains("another board"));
    d.move_to_status(t, triage, None, NOW + MIN).unwrap();
    let row = d.ticket(t).unwrap();
    assert_eq!((row.status_id, row.status), (triage, Status::Open), "the old column keeps the base");
    // The queue, its filter and its row follow the row.
    let only = queue(&d, TicketFilter { status_ids: vec![triage], ..Default::default() });
    assert_eq!(only, vec![t]);
    let r = &d.list_tickets(&TicketFilter::default(), Sort::default(), 0, 10, NOW).unwrap().rows.iter().find(|r| r.id == t).unwrap().clone();
    assert_eq!((r.status.name.as_str(), r.status.colour.as_str(), r.status_kind), ("Triage", "teal", StatusKind::Open));
    assert!(d.update_status(triage, &sinput("Triage", StatusKind::Waiting, false, Some(board))).unwrap_err().contains("kind cannot change"));
    assert!(d.update_status(triage, &sinput("Triage", StatusKind::Open, false, Some(other))).unwrap_err().contains("other boards") || d.update_status(triage, &sinput("Triage", StatusKind::Open, false, Some(other))).is_err());
    d.update_status(triage, &sinput("Sorting", StatusKind::Open, false, Some(board))).unwrap();
    assert_eq!(d.status_def(triage).unwrap().name, "Sorting");
    // A built-in row can be renamed and recoloured, not changed in kind.
    d.update_status(1, &sinput("Fresh", StatusKind::Open, false, None)).unwrap();
    assert_eq!(d.status_def(1).unwrap().name, "Fresh");
    assert!(d.update_status(1, &sinput("Fresh", StatusKind::Closed, false, None)).unwrap_err().contains("built in"));
    assert!(d.update_status(1, &sinput("Fresh", StatusKind::Open, true, None)).unwrap_err().contains("always runs"));
}

#[test]
fn moves_resolve_and_close_and_a_board_change_follow_the_rows() {
    let (mut d, c, board) = setup();
    let other = d.add_board("Other", Priority::Normal.builtin_id(), None).unwrap();
    let done = d.add_status(&sinput("Done", StatusKind::Resolved, false, Some(board))).unwrap();
    let doing = d.add_status(&sinput("Doing", StatusKind::Open, false, Some(board))).unwrap();
    d.move_status_row(done, -1).unwrap(); // above the built-in Resolved
    let t = ticket_on(&mut d, c, board, "x", None);
    d.move_to_status(t, doing, None, NOW + MIN).unwrap();
    assert!(d.move_to_status(t, doing, None, NOW + 2 * MIN).unwrap_err().contains("already doing"));
    // Resolve and close goes through the board's first resolved row, then Closed; two history lines.
    d.resolve_and_close(t, None, "Fixed it.", NOW + 5 * MIN).unwrap();
    let x = d.ticket(t).unwrap();
    assert_eq!((x.status_id, x.status), (6, Status::Closed));
    let det = d.ticket_detail(t, None, NOW + 6 * MIN).unwrap();
    let steps: Vec<(String, String)> = det.timeline.iter().filter_map(|i| match i { TimelineItem::Status { from, to, .. } => Some((from.name.clone(), to.name.clone())), _ => None }).collect();
    assert_eq!(steps, vec![("New".into(), "Doing".into()), ("Doing".into(), "Done".into()), ("Done".into(), "Closed".into())]);
    // Reopening a closed ticket goes to an open row only.
    assert!(d.move_to_status(t, 3, None, NOW + 7 * MIN).is_err());
    d.move_to_status(t, doing, None, NOW + 7 * MIN).unwrap();
    // A board change: Doing belongs to the first board, so the ticket takes the first open row of the other board.
    d.set_board(t, other, None, NOW + 8 * MIN).unwrap();
    let x = d.ticket(t).unwrap();
    assert_eq!(x.status_id, 1, "New is the first active global open row");
    assert_eq!(d.status_def(x.status_id).unwrap().kind, StatusKind::Open);
    // A retired row is not offered for a move.
    let spare = d.add_status(&sinput("Spare", StatusKind::Open, false, None)).unwrap();
    d.set_status_retired(spare, true, None, None, NOW).unwrap();
    assert!(d.move_to_status(t, spare, None, NOW + 9 * MIN).unwrap_err().contains("retired"));
}

#[test]
fn a_status_that_pauses_stops_the_sla_clock_and_one_that_does_not_runs_it() {
    let (mut d, c, board) = setup();
    let parts = d.add_status(&sinput("Parts on order", StatusKind::Waiting, true, None)).unwrap();
    let working = d.add_status(&sinput("Working", StatusKind::Open, false, None)).unwrap();
    let t = ticket_on(&mut d, c, board, "Printer", Some(Priority::Urgent.builtin_id()));
    d.add_note(t, None, "On it", true, NOW).unwrap();
    d.move_to_status(t, working, None, NOW + MIN).unwrap();
    let due = |d: &Desk| d.ticket(t).unwrap().resolution_due_at;
    assert!(due(&d).is_some(), "an open row that does not pause: the clock runs");
    d.move_to_status(t, parts, None, NOW + 10 * MIN).unwrap();
    assert_eq!(due(&d), None, "a waiting row that pauses stops it");
    d.move_to_status(t, working, None, NOW + 70 * MIN).unwrap();
    assert!(due(&d).is_some());
    // Turning the flag off makes the same history run: the deadline comes back.
    let mut edit = sinput("Parts on order", StatusKind::Waiting, false, None);
    d.move_to_status(t, parts, None, NOW + 80 * MIN).unwrap();
    assert_eq!(due(&d), None);
    d.update_status(parts, &edit).unwrap();
    assert!(due(&d).is_some(), "the flag is read from the row, not stored with the history");
    edit.pauses_sla = true;
    d.update_status(parts, &edit).unwrap();
    assert_eq!(due(&d), None);
    // The #30 setting edits the built-in rows.
    d.set_sla_pause(&SlaPause { statuses: vec![Status::Open] }).unwrap();
    assert_eq!(d.status_def(2).unwrap().pauses_sla, true);
    assert_eq!(d.status_def(4).unwrap().pauses_sla, false);
}

#[test]
fn retiring_a_status_moves_open_tickets_keeps_history_and_deleting_needs_it_unused() {
    let (mut d, c, board) = setup();
    let triage = d.add_status(&sinput("Triage", StatusKind::Open, false, None)).unwrap();
    let t1 = ticket_on(&mut d, c, board, "one", None);
    let t2 = ticket_on(&mut d, c, board, "two", None);
    for t in [t1, t2] {
        d.move_to_status(t, triage, None, NOW + MIN).unwrap();
    }
    d.resolve_and_close(t2, None, "done", NOW + 2 * MIN).unwrap();
    let t3 = ticket_on(&mut d, c, board, "three", None);
    d.move_to_status(t3, triage, None, NOW + 3 * MIN).unwrap();
    d.move_to_status(t3, 5, None, NOW + 4 * MIN).unwrap(); // resolved
    assert!(d.set_status_retired(triage, true, None, None, NOW + 9 * MIN).unwrap_err().contains("choose a replacement"));
    assert!(d.set_status_retired(triage, true, Some(5), None, NOW + 9 * MIN).is_err(), "a resolved row is no replacement for open tickets");
    d.set_status_retired(triage, true, Some(2), None, NOW + 9 * MIN).unwrap();
    assert!(d.status_def(triage).unwrap().retired);
    let moved = d.ticket(t1).unwrap();
    assert_eq!(moved.status_id, 2);
    let tl = d.ticket_detail(t1, None, NOW + 10 * MIN).unwrap().timeline;
    assert!(tl.iter().any(|i| matches!(i, TimelineItem::Status { from, to, at, .. } if from.name == "Triage" && to.name == "Open" && *at == NOW + 9 * MIN)), "an ordinary status change line");
    assert_eq!(d.ticket(t3).unwrap().status_id, 5, "finished tickets are not touched");
    // The name is free again and the row can come back (when its name is free).
    d.add_status(&sinput("Triage", StatusKind::Open, false, None)).unwrap();
    assert!(d.set_status_retired(triage, false, None, None, NOW).unwrap_err().contains("already a status"));
    // Delete: refused when used by a ticket or its history, built-ins never, an unused one goes.
    assert!(d.delete_status(triage).unwrap_err().contains("retire it instead"));
    assert!(d.delete_status(2).unwrap_err().contains("built in"));
    let spare = d.add_status(&sinput("Spare", StatusKind::Waiting, false, Some(board))).unwrap();
    d.delete_status(spare).unwrap();
    assert!(d.status_def(spare).is_err());
    // The last active row of a kind cannot be retired.
    assert!(d.set_status_retired(6, true, None, None, NOW).unwrap_err().contains("last active closed"));
    // Reorder: up and down, stable at the ends.
    let order = |d: &Desk| d.status_defs().unwrap().into_iter().map(|s| s.id).collect::<Vec<_>>();
    let before = order(&d);
    d.move_status_row(before[1], -1).unwrap();
    assert_eq!(&order(&d)[..2], &[before[1], before[0]]);
    d.move_status_row(before[1], -1).unwrap();
    assert_eq!(&order(&d)[..2], &[before[1], before[0]], "already first");
}

#[test]
fn priorities_rank_the_queue_copy_sla_targets_and_follow_a_new_order() {
    let (mut d, c, board) = setup();
    assert!(d.add_priority(&pinput("high"), None).unwrap_err().contains("already a priority"));
    let critical = d.add_priority(&pinput("Critical"), Some(Priority::Urgent.builtin_id())).unwrap();
    let names: Vec<String> = d.priority_defs().unwrap().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["Urgent", "Critical", "High", "Normal", "Low"], "just below the one it copies");
    // Targets copied in every policy.
    for p in d.sla_policies().unwrap() {
        let urgent = p.targets.iter().find(|t| t.priority_id == 4).unwrap();
        let crit = p.targets.iter().find(|t| t.priority_id == critical).unwrap();
        assert_eq!((crit.response_min, crit.resolution_min), (urgent.response_min, urgent.resolution_min));
    }
    let a = ticket_on(&mut d, c, board, "normal", Some(2));
    let b = ticket_on(&mut d, c, board, "critical", Some(critical));
    let u = ticket_on(&mut d, c, board, "urgent", Some(4));
    let h = ticket_on(&mut d, c, board, "high", Some(3));
    assert_eq!(queue(&d, TicketFilter::default()), vec![u, b, h, a], "queue order is the priority order");
    assert_eq!(queue(&d, TicketFilter { priority_id: Some(critical), ..Default::default() }), vec![b]);
    // Moving Critical to the top reorders every ticket at once.
    d.move_priority_row(critical, -1).unwrap();
    assert_eq!(queue(&d, TicketFilter::default()), vec![b, u, h, a]);
    // The sort column and its direction follow the same order.
    let by = |desc| d.list_tickets(&TicketFilter::default(), Sort { column: SortColumn::Priority, descending: desc }, 0, 10, NOW).unwrap().rows.iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(by(true), vec![b, u, h, a]);
    assert_eq!(by(false), vec![a, h, u, b]);
    // A policy saved without the new priority is refused; a priority added later borrows the nearest target.
    let mut pol = d.sla_policy(1).unwrap();
    pol.targets.retain(|t| t.priority_id != critical);
    assert!(d.update_policy(&pol).unwrap_err().contains("Critical"));
    // Changing a ticket's priority changes its deadline by the new row's targets.
    d.update_policy(&SlaPolicy { targets: d.sla_policy(1).unwrap().targets.into_iter().map(|t| if t.priority_id == critical { SlaTarget { response_min: 10, resolution_min: 20, ..t } } else { t }).collect(), ..d.sla_policy(1).unwrap() }).unwrap();
    d.set_priority(a, critical, NOW + MIN).unwrap();
    assert_eq!(d.ticket(a).unwrap().response_due_at, Some(NOW + 10 * MIN));
    // Rename and recolour.
    d.update_priority(critical, &PriorityInput { name: "Critical!".into(), colour: "red".into() }).unwrap();
    let r = d.list_tickets(&TicketFilter::default(), Sort::default(), 0, 10, NOW).unwrap().rows.into_iter().find(|r| r.id == a).unwrap();
    assert_eq!((r.priority.name.as_str(), r.priority.colour.as_str()), ("Critical!", "red"));
}

#[test]
fn retiring_a_priority_moves_open_tickets_board_defaults_templates_rules_and_the_level_map() {
    let (mut d, c, board) = setup();
    let sev = d.add_priority(&pinput("Sev 1"), None).unwrap();
    d.update_board(board, "Helpdesk", sev, None).unwrap();
    d.set_level_map(&LevelPriorityMap { ids: [1, 2, sev, 4] }).unwrap();
    d.save_ticket_template(&TicketTemplate { id: 0, name: "T".into(), title: "x".into(), description: String::new(), board_id: None, category_id: None, priority_id: Some(sev), checklist_ids: vec![], retired: false }).unwrap();
    let rid = d.save_automation(&rule("Escalate", Trigger::TicketCreated, vec![Condition { field: CondField::Priority, op: CondOp::Is, value: sev.to_string() }], vec![AutoAction::AddTag("sev".into())]), NOW).unwrap();
    let open = ticket_on(&mut d, c, board, "open one", None);
    assert_eq!(d.ticket(open).unwrap().priority_id, sev, "the board default");
    let done = ticket_on(&mut d, c, board, "done one", None);
    d.resolve_and_close(done, None, "ok", NOW + MIN).unwrap();
    assert!(d.set_priority_retired(sev, true, None, NOW + 2 * MIN).unwrap_err().contains("choose a replacement"));
    assert!(d.delete_priority(sev).unwrap_err().contains("retire it instead"));
    d.set_priority_retired(sev, true, Some(3), NOW + 2 * MIN).unwrap();
    assert_eq!(d.ticket(open).unwrap().priority_id, 3);
    assert_eq!(d.ticket(done).unwrap().priority_id, sev, "a finished ticket keeps its priority");
    assert_eq!(d.board(board).unwrap().default_priority_id, 3);
    assert_eq!(d.ticket_templates().unwrap()[0].priority_id, Some(3));
    assert_eq!(d.level_map().unwrap().ids, [1, 2, 3, 4]);
    assert_eq!(d.automation_rule(rid).unwrap().conditions[0].value, "3");
    // A retired priority is not offered, not usable for a new ticket or a board default.
    assert!(d.set_priority(open, sev, NOW + 3 * MIN).unwrap_err().contains("retired"));
    assert!(d.update_board(board, "Helpdesk", sev, None).unwrap_err().contains("retired"));
    assert!(d.save_automation(&rule("Bad", Trigger::TicketCreated, vec![], vec![AutoAction::SetPriority(sev.to_string())]), NOW).unwrap_err().contains("retired"));
    // The last active priority cannot go; the built-in ones cannot be deleted.
    for p in [4, 3, 2] {
        d.set_priority_retired(p, true, Some(1), NOW + 4 * MIN).unwrap();
    }
    assert!(d.set_priority_retired(1, true, None, NOW).unwrap_err().contains("at least one"));
    assert!(d.delete_priority(1).unwrap_err().contains("built in"));
    // Unused custom rows can be deleted, and the order closes up.
    let tmp = d.add_priority(&pinput("Temp"), None).unwrap();
    d.delete_priority(tmp).unwrap();
    assert!(d.priority_def(tmp).is_err());
    assert_eq!(d.priority_defs().unwrap().iter().map(|p| p.position).collect::<Vec<_>>(), (1..=d.priority_defs().unwrap().len() as i64).collect::<Vec<_>>());
}

#[test]
fn rules_read_old_keys_as_the_built_in_rows_and_compare_by_the_priority_order() {
    let (mut d, c, board) = setup();
    let rid = d.save_automation(&rule("Old keys", Trigger::TicketCreated, vec![Condition { field: CondField::Priority, op: CondOp::AtLeast, value: "high".into() }], vec![AutoAction::AddTag("hot".into())]), NOW).unwrap();
    assert_eq!(d.automation_rule(rid).unwrap().conditions[0].value, "3", "saved as the row id");
    let sev = d.add_priority(&pinput("Sev"), Some(3)).unwrap(); // just below High
    let t1 = ticket_on(&mut d, c, board, "sev", Some(sev));
    let t2 = ticket_on(&mut d, c, board, "high", Some(3));
    d.process_automations(NOW).unwrap();
    assert!(d.tags_of(t1).unwrap().is_empty(), "Sev is below High");
    assert_eq!(d.tags_of(t2).unwrap(), vec!["hot".to_string()]);
    d.move_priority_row(sev, -1).unwrap(); // above High now
    let t3 = ticket_on(&mut d, c, board, "sev again", Some(sev));
    d.process_automations(NOW).unwrap();
    assert_eq!(d.tags_of(t3).unwrap(), vec!["hot".to_string()], "at least High follows the new order");
    // A status condition on a custom row, and the action sentence uses names.
    let parked = d.add_status(&sinput("Parked", StatusKind::Waiting, true, None)).unwrap();
    let r2 = d.save_automation(&rule("Parked", Trigger::StatusChanged, vec![Condition { field: CondField::Status, op: CondOp::Is, value: parked.to_string() }], vec![AutoAction::SetPriority("low".into())]), NOW).unwrap();
    d.move_to_status(t2, parked, None, NOW + MIN).unwrap();
    d.process_automations(NOW + MIN).unwrap();
    assert_eq!(d.ticket(t2).unwrap().priority_id, 1);
    let log = d.automation_log(Some(r2), 10).unwrap();
    assert!(log.iter().any(|l| l.why.contains("Parked")), "{log:?}");
    // An action may set a custom status; a retired row is refused.
    d.save_automation(&rule("Set", Trigger::TicketUpdated, vec![], vec![AutoAction::SetStatus(parked.to_string())]), NOW).unwrap();
    assert!(d.save_automation(&rule("Bad", Trigger::TicketUpdated, vec![], vec![AutoAction::SetStatus("99".into())]), NOW).is_err());
}

#[test]
fn level_alerts_open_with_the_priority_the_map_names() {
    let (mut d, acme, _) = setup();
    let (_asset, _) = d.import_asset("level", "dev-1", acme, "workstation", "WS-01", "", None, NOW).unwrap();
    let sev = d.add_priority(&pinput("Sev 1"), None).unwrap();
    d.set_level_map(&LevelPriorityMap { ids: [1, 2, 3, sev] }).unwrap();
    let a = LevelAlert { id: "a1".into(), device_id: "dev-1".into(), device_hostname: "WS-01".into(), name: "Disk".into(), description: String::new(), payload: String::new(), severity: "emergency".into(), is_resolved: false };
    let (t, _) = d.level_open_alert(&a, acme, false, NOW).unwrap();
    assert_eq!(d.ticket(t.unwrap()).unwrap().priority_id, sev);
    assert!(d.set_level_map(&LevelPriorityMap { ids: [1, 2, 3, 99] }).is_err());
    let b = LevelAlert { id: "a2".into(), severity: "critical".into(), ..a.clone() };
    let (t2, _) = d.level_open_alert(&b, acme, false, NOW + MIN).unwrap();
    assert_eq!(d.ticket(t2.unwrap()).unwrap().priority_id, 3);
}

#[test]
fn custom_rows_keep_every_dashboard_figure_equal_to_its_list_and_every_sort_whole() {
    let (mut d, c, board) = setup();
    let sev = d.add_priority(&pinput("Sev"), Some(3)).unwrap();
    let doing = d.add_status(&sinput("Doing", StatusKind::Open, false, None)).unwrap();
    let parked = d.add_status(&sinput("Parked", StatusKind::Waiting, true, None)).unwrap();
    let mut ids = vec![];
    for i in 0..30 {
        let p = [1, 2, 3, 4, sev][i % 5];
        let t = ticket_on(&mut d, c, board, &format!("t{i}"), Some(p));
        match i % 6 {
            0 => d.move_to_status(t, doing, None, NOW + MIN).unwrap(),
            1 => d.move_to_status(t, parked, None, NOW + MIN).unwrap(),
            2 => d.resolve_and_close(t, None, "done", NOW + MIN).unwrap(),
            _ => {}
        }
        ids.push(t);
    }
    let h = d.dashboard_health(NOW + 5 * MIN).unwrap();
    assert_eq!(h.priorities.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Urgent", "High", "Sev", "Normal", "Low"]);
    for b in &h.boards {
        for (i, p) in h.priorities.iter().enumerate() {
            let n = d.list_tickets(&TicketFilter { board_id: Some(b.board_id), priority_id: Some(p.id), ..Default::default() }, Sort::default(), 0, 1, NOW).unwrap().total;
            assert_eq!(b.by_priority[i], n, "{} {}", b.board_name, p.name);
        }
    }
    let all = TicketFilter { status_ids: d.status_defs().unwrap().iter().map(|s| s.id).collect(), ..Default::default() };
    for col in SortColumn::ALL {
        for desc in [false, true] {
            let rows = d.list_tickets(&all, Sort { column: col, descending: desc }, 0, 1000, NOW).unwrap().rows;
            let mut seen: Vec<Id> = rows.iter().map(|r| r.id).collect();
            seen.sort();
            let mut want = ids.clone();
            want.sort();
            assert_eq!(seen, want, "{col:?} desc={desc}");
        }
    }
    // The Status column sorts by the statuses' order, not alphabetically.
    let rows = d.list_tickets(&all, Sort { column: SortColumn::Status, descending: false }, 0, 1000, NOW).unwrap().rows;
    let pos: Vec<i64> = rows.iter().map(|r| d.status_def(r.status.id).unwrap().position).collect();
    assert!(pos.windows(2).all(|w| w[0] <= w[1]));
    // The SLA report's by-priority table lists the rows in order.
    let now = NOW + 5 * MIN;
    let (f, t) = (parse_date("2026-12-01").unwrap(), parse_date("2026-12-31").unwrap());
    let rows = d.report_sla(f, t, now).unwrap();
    let v = sla_view(&rows, &d.priority_defs().unwrap(), f, t, &|_| String::new());
    let prio = v.tables.iter().find(|x| x.id == "by_priority").unwrap();
    assert_eq!(prio.rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Urgent", "High", "Sev", "Normal", "Low"]);
    assert_eq!(prio.rows.iter().map(|r| r[1].parse::<i64>().unwrap()).sum::<i64>(), 30);
}

#[test]
fn the_status_and_priority_placeholders_say_the_rows_current_names() {
    let (mut d, acme, board) = setup();
    d.set_company(&Company { name: "Example IT".into(), time_zone: "America/New_York".into(), ..Company::default() }).unwrap();
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, from_address: "help@example.com".into(), ..MailSettings::default() }, None).unwrap();
    let tech = d.add_tech("Avery").unwrap();
    let contact = d.add_contact(acme, "Pat Lee", "pat@acme.example.com", "").unwrap();
    let key = d.new_custom_template("Status", Some(tech), NOW).unwrap();
    d.save_template(&key, &serde_json::to_string(&MailTemplate { subject: "{reference}".into(), body: "{status} / {priority}".into() }).unwrap(), Some(tech), NOW).unwrap();
    let sev = d.add_priority(&pinput("Sev 1"), None).unwrap();
    let doing = d.add_status(&sinput("Doing", StatusKind::Open, false, None)).unwrap();
    d.save_automation(&rule("Tell", Trigger::StatusChanged, vec![Condition { field: CondField::Status, op: CondOp::Is, value: doing.to_string() }], vec![AutoAction::SendEmail("1".into())]), NOW).unwrap();
    let t = d.create_ticket(&NewTicket { client_id: acme, contact_id: Some(contact), title: "Printer".into(), priority_id: Some(sev), assign: Assign::default(), description: String::new(), board_id: Some(board), category_id: None }, None, NOW).unwrap();
    d.move_to_status(t, doing, None, NOW + MIN).unwrap();
    d.process_automations(NOW + MIN).unwrap();
    let body: String = d.conn.query_row("SELECT body FROM mail_log WHERE kind='automation' ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!(body.contains("Doing / Sev 1"), "{body}");
}
