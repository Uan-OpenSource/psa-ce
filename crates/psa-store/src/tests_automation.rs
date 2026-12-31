//! Automations (#76): rules kept, events queued where changes are made, processed once, actions
//! carried out as the system, loop protection, the log, the dry run and the daily rule.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC = 05:38 New York

fn setup() -> (Desk, Id, Id) {
    let d = Desk::open_in_memory().unwrap();
    d.set_company(&Company { name: "Example IT".into(), time_zone: "America/New_York".into(), ..Company::default() }).unwrap();
    let a = d.add_client("Acme", "555-0100").unwrap();
    let tech = d.add_tech("Avery").unwrap();
    (d, a, tech)
}

fn ticket(d: &mut Desk, client: Id, title: &str) -> Id {
    d.create_ticket(&NewTicket { client_id: client, contact_id: None, title: title.into(), priority_id: Some(Priority::Normal.builtin_id()), assign: Assign::default(), description: String::new(), board_id: None, category_id: None }, None, NOW).unwrap()
}

fn rule(name: &str, trigger: Trigger, conditions: Vec<Condition>, actions: Vec<AutoAction>) -> Rule {
    Rule { id: 0, name: name.into(), enabled: true, trigger, board_id: None, position: 0, stop_after: false, conditions, actions }
}

fn cond(field: CondField, op: CondOp, v: &str) -> Condition {
    Condition { field, op, value: v.into() }
}

#[test]
fn a_rule_is_saved_checked_ordered_switched_and_deleted() {
    let (mut d, _, tech) = setup();
    assert!(d.save_automation(&rule(" ", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("x".into())]), NOW).is_err());
    assert!(d.save_automation(&rule("Bad", Trigger::TicketCreated, vec![], vec![AutoAction::Assign("99".into())]), NOW).unwrap_err().contains("does not exist"));
    assert!(d.save_automation(&rule("Bad", Trigger::TicketCreated, vec![], vec![AutoAction::SetBoard("99".into())]), NOW).unwrap_err().contains("board"));
    let a = d.save_automation(&rule("A", Trigger::TicketCreated, vec![], vec![AutoAction::Assign(tech.to_string())]), NOW).unwrap();
    let b = d.save_automation(&rule("B", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("b".into())]), NOW).unwrap();
    let c = d.save_automation(&rule("C", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("c".into())]), NOW).unwrap();
    let names = |d: &Desk| d.automation_rules().unwrap().iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&d), ["A", "B", "C"], "ties by id");
    d.move_automation(c, true, NOW).unwrap();
    assert_eq!(names(&d), ["A", "C", "B"]);
    d.move_automation(a, true, NOW).unwrap();
    assert_eq!(names(&d), ["A", "C", "B"], "the first stays first");
    d.move_automation(a, false, NOW).unwrap();
    assert_eq!(names(&d), ["C", "A", "B"]);
    d.set_automation_enabled(b, false, NOW).unwrap();
    assert!(!d.automation_rule(b).unwrap().enabled);
    let mut edit = d.automation_rule(b).unwrap();
    edit.name = "B2".into();
    d.save_automation(&edit, NOW).unwrap();
    assert_eq!(d.automation_rule(b).unwrap().name, "B2");
    d.delete_automation(b).unwrap();
    assert!(d.automation_rule(b).is_err());
    assert!(d.delete_automation(b).is_err());
}

#[test]
fn a_created_ticket_runs_the_matching_rules_in_order_and_logs_why() {
    let (mut d, acme, tech) = setup();
    d.save_automation(&rule("Tag printers", Trigger::TicketCreated, vec![cond(CondField::TitleContains, CondOp::Contains, "printer")], vec![AutoAction::AddTag("printer".into()), AutoAction::AddNote("Printer ticket.".into())]), NOW).unwrap();
    d.save_automation(&rule("Urgent only", Trigger::TicketCreated, vec![cond(CondField::Priority, CondOp::Is, "urgent")], vec![AutoAction::Assign(tech.to_string())]), NOW).unwrap();
    let off = d.save_automation(&Rule { enabled: false, ..rule("Off", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("off".into())]) }, NOW).unwrap();
    let t = ticket(&mut d, acme, "Printer jams");
    assert_eq!(d.automation_pending().unwrap(), 1);
    assert_eq!(d.process_automations(NOW).unwrap(), 1);
    assert_eq!(d.automation_pending().unwrap(), 0);
    assert_eq!(d.tags_of(t).unwrap(), vec!["printer".to_string()]);
    assert_eq!(d.ticket(t).unwrap().assignee_id, None);
    let log = d.automation_log(None, 50).unwrap();
    let by = |n: &str| log.iter().find(|l| l.rule_name == n).unwrap().clone();
    assert_eq!(by("Tag printers").outcome, "ran");
    assert!(by("Tag printers").done.contains("add the tag printer"), "{}", by("Tag printers").done);
    assert!(by("Tag printers").why.contains("Title contains printer"));
    assert_eq!(by("Urgent only").outcome, "no_match");
    assert!(by("Urgent only").why.contains("Priority is Urgent, ticket has Normal: no"), "{}", by("Urgent only").why);
    assert!(log.iter().all(|l| l.rule_id != off), "a switched-off rule is not logged in a real run");
    // The note is on the ticket, internal and from the rule.
    let note: String = d.conn.query_row("SELECT body FROM notes WHERE ticket_id=?1 AND internal=1", [t], |r| r.get(0)).unwrap();
    assert_eq!(note, "Automation \"Tag printers\": Printer ticket.");
    // Processed once: another pass does nothing, and the log does not grow.
    assert_eq!(d.process_automations(NOW + 60).unwrap(), 0);
    assert_eq!(d.automation_log(None, 50).unwrap().len(), log.len());
}

#[test]
fn nothing_is_queued_when_no_switched_on_rule_listens() {
    let (mut d, acme, _) = setup();
    d.save_automation(&Rule { enabled: false, ..rule("Off", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("x".into())]) }, NOW).unwrap();
    d.save_automation(&rule("Other trigger", Trigger::StatusChanged, vec![], vec![AutoAction::AddTag("x".into())]), NOW).unwrap();
    ticket(&mut d, acme, "One");
    assert_eq!(d.automation_pending().unwrap(), 0);
}

#[test]
fn each_trigger_fires_from_the_change_that_makes_it() {
    let (mut d, acme, tech) = setup();
    for (name, trigger) in [("created", Trigger::TicketCreated), ("updated", Trigger::TicketUpdated), ("status", Trigger::StatusChanged), ("reply", Trigger::ReplyReceived)] {
        d.save_automation(&rule(name, trigger, vec![], vec![AutoAction::AddTag(name.into())]), NOW).unwrap();
    }
    let t = ticket(&mut d, acme, "T");
    d.process_automations(NOW).unwrap();
    assert_eq!(d.tags_of(t).unwrap(), ["created"]);
    // add_tag itself is not a trigger; priority, board, assignee are.
    d.set_priority(t, Priority::High.builtin_id(), NOW).unwrap();
    d.process_automations(NOW).unwrap();
    d.assign(t, Some(tech), NOW).unwrap();
    d.process_automations(NOW).unwrap();
    assert_eq!(d.tags_of(t).unwrap(), ["created", "updated"]);
    assert_eq!(d.automation_log(None, 50).unwrap().iter().filter(|l| l.rule_name == "updated" && l.outcome == "ran").count(), 2);
    d.move_status(t, Status::Open, None, NOW).unwrap();
    d.process_automations(NOW).unwrap();
    assert!(d.tags_of(t).unwrap().contains(&"status".to_string()));
    d.add_client_reply(t, "Still broken", NOW).unwrap();
    d.process_automations(NOW).unwrap();
    assert!(d.tags_of(t).unwrap().contains(&"reply".to_string()));
    // A tech's note is not a client reply.
    let before = d.automation_log(None, 500).unwrap().len();
    d.add_note(t, None, "Looking", true, NOW).unwrap();
    assert_eq!(d.automation_pending().unwrap(), 0);
    assert_eq!(d.automation_log(None, 500).unwrap().len(), before);
}

#[test]
fn a_status_change_knows_where_it_came_from_and_resolve_and_close_counts() {
    let (mut d, acme, _) = setup();
    d.save_automation(&rule("From new", Trigger::StatusChanged, vec![cond(CondField::FromStatus, CondOp::Is, "new"), cond(CondField::Status, CondOp::Is, "open")], vec![AutoAction::AddTag("started".into())]), NOW).unwrap();
    d.save_automation(&rule("Closed", Trigger::StatusChanged, vec![cond(CondField::Status, CondOp::Is, "closed")], vec![AutoAction::AddTag("done".into())]), NOW).unwrap();
    let t = ticket(&mut d, acme, "T");
    d.move_status(t, Status::Open, None, NOW).unwrap();
    d.process_automations(NOW).unwrap();
    d.resolve_and_close(t, None, "Fixed", NOW).unwrap();
    d.process_automations(NOW).unwrap();
    assert_eq!(d.tags_of(t).unwrap(), ["done", "started"]);
}

#[test]
fn a_rule_never_runs_itself_and_a_chain_stops_at_the_depth() {
    let (mut d, acme, _) = setup();
    // Its own action changes the priority, which is the very event it listens to.
    let r = d.save_automation(&rule("Escalator", Trigger::TicketUpdated, vec![cond(CondField::Priority, CondOp::AtLeast, "low")], vec![AutoAction::SetPriority("high".into()), AutoAction::AddTag("seen".into())]), NOW).unwrap();
    let t = ticket(&mut d, acme, "T");
    d.set_priority(t, Priority::Low.builtin_id(), NOW).unwrap();
    assert_eq!(d.process_automations(NOW).unwrap(), 1, "ran once for the person's change");
    assert_eq!(d.ticket(t).unwrap().priority_id, Priority::High.builtin_id());
    let log = d.automation_log(Some(r), 50).unwrap();
    let skipped: Vec<_> = log.iter().filter(|l| l.outcome == "skipped").collect();
    assert_eq!(skipped.len(), 1, "its own action's event: {log:?}");
    assert!(skipped[0].why.contains("run itself"), "{}", skipped[0].why);
    assert_eq!(d.automation_pending().unwrap(), 0);
}

#[test]
fn two_rules_that_trigger_each_other_stop_after_one_round() {
    let (mut d, acme, _) = setup();
    // A raises priority on status change; B changes status on priority change: A -> B -> A would loop.
    let a = d.save_automation(&rule("A", Trigger::StatusChanged, vec![], vec![AutoAction::SetPriority("urgent".into())]), NOW).unwrap();
    let b = d.save_automation(&Rule { position: 10, ..rule("B", Trigger::TicketUpdated, vec![], vec![AutoAction::SetStatus("waiting_on_client".into())]) }, NOW).unwrap();
    let t = ticket(&mut d, acme, "T");
    d.move_status(t, Status::Open, None, NOW).unwrap();
    d.process_automations(NOW).unwrap();
    let ran = |id: Id| d.automation_log(Some(id), 50).unwrap().iter().filter(|l| l.outcome == "ran").count();
    let skipped = |id: Id| d.automation_log(Some(id), 50).unwrap().iter().filter(|l| l.outcome == "skipped").count();
    assert_eq!((ran(a), ran(b)), (1, 1));
    assert_eq!(skipped(a), 1, "A would run itself through B");
    assert_eq!(d.ticket(t).unwrap().status, Status::WaitingOnClient);
    assert_eq!(d.automation_pending().unwrap(), 0);
}

#[test]
fn stop_after_ends_the_list_for_that_event() {
    let (mut d, acme, _) = setup();
    d.save_automation(&Rule { stop_after: true, position: 1, ..rule("First", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("first".into())]) }, NOW).unwrap();
    d.save_automation(&Rule { position: 2, ..rule("Second", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("second".into())]) }, NOW).unwrap();
    let t = ticket(&mut d, acme, "T");
    d.process_automations(NOW).unwrap();
    assert_eq!(d.tags_of(t).unwrap(), ["first"]);
}

#[test]
fn a_board_rule_only_sees_its_boards_tickets_and_a_failed_action_is_an_error_line() {
    let (mut d, acme, _) = setup();
    let other = d.add_board("Other", Priority::Normal.builtin_id(), None).unwrap();
    d.save_automation(&Rule { board_id: Some(other), ..rule("Other only", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("other".into())]) }, NOW).unwrap();
    let t = ticket(&mut d, acme, "On the first board");
    d.process_automations(NOW).unwrap();
    assert!(d.tags_of(t).unwrap().is_empty());
    assert!(d.automation_log(None, 10).unwrap().is_empty(), "not for this: no line");
    // A board retired after the rule was saved: the action fails, the error is logged, the actions after it do not run.
    let gone = d.add_board("Gone", Priority::Normal.builtin_id(), None).unwrap();
    d.save_automation(&rule("Bad move", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("before".into()), AutoAction::SetBoard(gone.to_string()), AutoAction::AddTag("after".into())]), NOW).unwrap();
    d.set_board_retired(gone, true).unwrap();
    let t2 = ticket(&mut d, acme, "Second");
    d.process_automations(NOW).unwrap();
    let l = d.automation_log(None, 10).unwrap();
    assert_eq!(l[0].outcome, "error");
    assert!(l[0].done.contains("add the tag before") && l[0].done.contains("could not move it to the Gone board"), "{}", l[0].done);
    assert_eq!(d.tags_of(t2).unwrap(), ["before"], "stopped at the failing action");
}

#[test]
fn a_linked_ticket_is_opened_for_the_same_client() {
    let (mut d, acme, _) = setup();
    d.save_automation(&rule("Follow up", Trigger::TicketCreated, vec![cond(CondField::TitleContains, CondOp::Contains, "new hire")], vec![AutoAction::OpenLinkedTicket("Order the laptop".into())]), NOW).unwrap();
    let t = ticket(&mut d, acme, "New hire Pat");
    d.process_automations(NOW).unwrap();
    let all = d.list_tickets(&TicketFilter::default(), Sort::default(), 0, 50, NOW).unwrap();
    assert_eq!(all.total, 2);
    let child = all.rows.iter().find(|r| r.title == "Order the laptop").expect("the linked ticket");
    assert_eq!(child.client_name, "Acme");
    assert_eq!(d.ticket_links(t).unwrap().parent.unwrap().id, child.id, "the new ticket is the parent, so the old one can still be finished");
}

#[test]
fn the_dry_run_changes_nothing_and_says_what_would_happen_and_why() {
    let (mut d, acme, _) = setup();
    let t1 = ticket(&mut d, acme, "Printer jams");
    let t2 = ticket(&mut d, acme, "Email down");
    let r = Rule { enabled: false, ..rule("Printers", Trigger::TicketCreated, vec![cond(CondField::TitleContains, CondOp::Contains, "printer")], vec![AutoAction::SetPriority("urgent".into()), AutoAction::AddTag("printer".into())]) };
    let log_before = d.automation_log(None, 50).unwrap().len();
    let rows = d.automation_dry_run(&r, NOW).unwrap();
    assert_eq!(rows.len(), 2);
    let a = rows.iter().find(|x| x.ticket_id == t1).unwrap();
    let b = rows.iter().find(|x| x.ticket_id == t2).unwrap();
    assert!(a.fires && a.would == ["set the priority to Urgent", "add the tag printer"], "{a:?}");
    assert!(!b.fires && b.would.is_empty() && b.why.contains("no"), "{b:?}");
    assert_eq!(d.ticket(t1).unwrap().priority_id, Priority::Normal.builtin_id());
    assert!(d.tags_of(t1).unwrap().is_empty());
    assert_eq!(d.automation_log(None, 50).unwrap().len(), log_before, "a dry run logs nothing");
    assert_eq!(d.automation_pending().unwrap(), 0);
    // A bad form is refused, as when saving.
    assert!(d.automation_dry_run(&Rule { actions: vec![], ..r.clone() }, NOW).is_err());
    // Only 25 tickets are looked at.
    for i in 0..30 {
        ticket(&mut d, acme, &format!("Extra {i}"));
    }
    assert_eq!(d.automation_dry_run(&r, NOW).unwrap().len(), 25);
}

#[test]
fn a_daily_rule_runs_once_a_day_in_its_hour_for_open_tickets_only() {
    let (mut d, acme, _) = setup();
    // 05:38 in New York on Monday: the rule's hour is 5 to 7.
    d.save_automation(&rule("Morning sweep", Trigger::Schedule, vec![cond(CondField::Hour, CondOp::Between, "5-7"), cond(CondField::Priority, CondOp::Is, "normal")], vec![AutoAction::AddTag("morning".into())]), NOW).unwrap();
    let open = ticket(&mut d, acme, "Open one");
    let done = ticket(&mut d, acme, "Done one");
    d.move_status(done, Status::Open, None, NOW).unwrap();
    d.resolve_and_close(done, None, "ok", NOW).unwrap();
    // Outside the hour (09:38 New York): nothing.
    assert_eq!(d.queue_scheduled_automations(NOW + 4 * 3600).unwrap(), 0);
    assert_eq!(d.queue_scheduled_automations(NOW).unwrap(), 1);
    assert_eq!(d.queue_scheduled_automations(NOW + 60).unwrap(), 0, "once a day");
    d.process_automations(NOW).unwrap();
    assert_eq!(d.tags_of(open).unwrap(), ["morning"]);
    assert!(d.tags_of(done).unwrap().is_empty());
    // The next day it runs again.
    assert_eq!(d.queue_scheduled_automations(NOW + 86_400).unwrap(), 1);
}

#[test]
fn events_and_the_log_are_history() {
    let (mut d, acme, _) = setup();
    d.save_automation(&rule("R", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("x".into())]), NOW).unwrap();
    ticket(&mut d, acme, "T");
    d.process_automations(NOW).unwrap();
    for sql in ["DELETE FROM automation_log", "UPDATE automation_log SET why='x'", "UPDATE automation_events SET ticket_id=1", "UPDATE automation_events SET processed_at=5"] {
        assert!(d.conn.execute(sql, []).is_err(), "{sql}");
    }
}

#[test]
fn the_sample_has_five_switched_off_example_rules_and_a_layout_57_file_upgrades() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(40, NOW).unwrap();
    let rules = d.automation_rules().unwrap();
    assert_eq!(rules.len(), 5);
    assert!(rules.iter().all(|r| !r.enabled));
    let triggers: Vec<Trigger> = rules.iter().map(|r| r.trigger).collect();
    for t in [Trigger::TicketUpdated, Trigger::AssetAlert, Trigger::ReplyReceived, Trigger::SlaAtRisk, Trigger::TicketCreated] {
        assert!(triggers.contains(&t), "{t:?}");
    }
    for r in &rules {
        assert!(validate_rule(r).is_ok(), "{}", r.name);
        assert!(d.automation_dry_run(r, NOW).is_ok());
    }
    // A file at layout 57 gets the tables, empty.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..56] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=57;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout57-backup").exists());
    assert!(d.automation_rules().unwrap().is_empty());
    assert_eq!(d.automation_pending().unwrap(), 0);
}

#[test]
fn a_daily_rule_whose_hour_passed_while_the_server_was_down_runs_once_when_it_returns() {
    let (mut d, acme, _) = setup();
    // Made the day before, so it existed at 5:00 today. Hour window 5-7 New York.
    let id = d.save_automation(&rule("Morning sweep", Trigger::Schedule, vec![cond(CondField::Hour, CondOp::Between, "5-7")], vec![AutoAction::AddTag("morning".into())]), NOW - 86_400).unwrap();
    let t = ticket(&mut d, acme, "Open one");
    // The server comes back at 09:38 (after the window): one catch-up run, not one per missed day.
    assert_eq!(d.queue_scheduled_automations(NOW + 4 * 3600).unwrap(), 1);
    assert_eq!(d.queue_scheduled_automations(NOW + 4 * 3600 + 60).unwrap(), 0, "once");
    d.process_automations(NOW + 4 * 3600).unwrap();
    assert_eq!(d.tags_of(t).unwrap(), ["morning"]);
    let log = d.automation_log(Some(id), 10).unwrap();
    assert_eq!(log.len(), 1);
    assert!(log[0].caught_up);
    assert_eq!(log[0].outcome, "ran");
    assert!(log[0].why.to_lowercase().contains("caught up"), "{}", log[0].why);
    // Three days down: still one run, then the normal run in its hour on the next day.
    let later = NOW + 4 * 3600 + 3 * 86_400;
    assert_eq!(d.queue_scheduled_automations(later).unwrap(), 1);
    assert_eq!(d.queue_scheduled_automations(later + 60).unwrap(), 0);
}

#[test]
fn a_rule_made_or_changed_after_its_hour_waits_for_tomorrow() {
    let (mut d, acme, _) = setup();
    ticket(&mut d, acme, "Open one");
    // Saved at 08:38 local, after the 5-7 window began: not owed today.
    d.save_automation(&rule("Late rule", Trigger::Schedule, vec![cond(CondField::Hour, CondOp::Between, "5-7")], vec![AutoAction::AddTag("x".into())]), NOW + 3 * 3600).unwrap();
    assert_eq!(d.queue_scheduled_automations(NOW + 4 * 3600).unwrap(), 0);
    // Tomorrow in its hour it runs.
    assert_eq!(d.queue_scheduled_automations(NOW + 86_400).unwrap(), 1);
}

#[test]
fn the_log_keeps_the_ticket_values_the_conditions_saw() {
    let (mut d, acme, _) = setup();
    let id = d.save_automation(&rule("Normal ones", Trigger::TicketCreated, vec![cond(CondField::Priority, CondOp::Is, "normal")], vec![AutoAction::AddTag("seen".into())]), NOW).unwrap();
    let t = ticket(&mut d, acme, "Printer jams");
    d.process_automations(NOW).unwrap();
    d.set_priority(t, Priority::Urgent.builtin_id(), NOW + 5).unwrap();
    let log = d.automation_log(Some(id), 10).unwrap();
    assert_eq!(log.len(), 1);
    assert!(log[0].facts.contains("priority Normal"), "{}", log[0].facts);
    assert!(log[0].facts.contains("Printer jams") && log[0].facts.contains("client Acme"), "{}", log[0].facts);
    assert_eq!(d.ticket(t).unwrap().priority_id, Priority::Urgent.builtin_id(), "the ticket moved on, the log did not");
}

#[test]
fn the_log_is_pruned_to_its_window_and_stays_append_only_inside_it() {
    let (mut d, acme, _) = setup();
    let id = d.save_automation(&rule("R", Trigger::TicketCreated, vec![], vec![AutoAction::AddTag("x".into())]), NOW).unwrap();
    ticket(&mut d, acme, "Old");
    d.process_automations(NOW).unwrap();
    ticket(&mut d, acme, "New");
    d.process_automations(NOW + 100 * 86_400).unwrap();
    assert_eq!(d.automation_log(Some(id), 10).unwrap().len(), 2);
    assert_eq!(d.automation_keep_days().unwrap(), 90);
    // 100 days on, the first line is older than 90 days.
    assert_eq!(d.prune_automation_log(NOW + 100 * 86_400).unwrap(), 1);
    let left = d.automation_log(Some(id), 10).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].at, NOW + 100 * 86_400);
    assert_eq!(d.prune_automation_log(NOW + 100 * 86_400).unwrap(), 0);
    // Only the pruning can delete, and only old lines.
    assert!(d.conn.execute("DELETE FROM automation_log", []).is_err());
    assert!(d.conn.execute("UPDATE automation_log SET why='x'", []).is_err());
    // The window is a setting: 30 to 3650 days.
    assert!(d.set_automation_keep_days(29).is_err());
    assert!(d.set_automation_keep_days(3651).is_err());
    d.set_automation_keep_days(30).unwrap();
    assert_eq!(d.automation_keep_days().unwrap(), 30);
    assert_eq!(d.prune_automation_log(NOW + 135 * 86_400).unwrap(), 1);
}

#[test]
fn a_layout_58_file_upgrades_keeping_rules_and_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..57] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO automation_rules(name, enabled, trigger, conditions, actions, created_at, updated_at) VALUES ('Old rule',1,'ticket_created','[]','[{\"kind\":\"add_tag\",\"value\":\"x\"}]',5,5);
             INSERT INTO automation_log(at, rule_id, rule_name, trigger, outcome, why, done) VALUES (7,1,'Old rule','ticket_created','ran','no conditions','added the tag x');
             PRAGMA user_version=58;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout58-backup").exists());
    assert_eq!(d.automation_rules().unwrap().len(), 1);
    let log = d.automation_log(None, 10).unwrap();
    assert_eq!((log.len(), log[0].facts.as_str(), log[0].caught_up), (1, "", false));
    assert_eq!(d.automation_keep_days().unwrap(), 90);
}
