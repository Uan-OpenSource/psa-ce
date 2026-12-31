use super::*;

const NOW: Ts = 1_797_244_680;

fn desk() -> Desk {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(5000, NOW).unwrap();
    d
}

fn small() -> (Desk, Id, Id) {
    let d = Desk::open_in_memory().unwrap();
    let tech = d.add_tech("Avery").unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    (d, tech, c)
}

#[test]
fn seed_is_deterministic_and_sized() {
    let mut a = desk();
    let b = desk();
    let pa = a.list_tickets(&TicketFilter::default(), Sort::default(), 0, 50, NOW).unwrap();
    let pb = b.list_tickets(&TicketFilter::default(), Sort::default(), 0, 50, NOW).unwrap();
    assert_eq!(pa, pb);
    let all = TicketFilter { status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    assert_eq!(a.list_tickets(&all, Sort::default(), 0, 1, NOW).unwrap().total, 5000);
    assert!(pa.total > 50, "too few active tickets: {}", pa.total);
    assert!(a.seed_demo(10, NOW).is_err(), "seeding a full file must refuse");
}

#[test]
fn stored_deadlines_match_the_core_clocks() {
    let d = desk();
    let all = TicketFilter { status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    let mut overdue = 0;
    let mut checked = 0;
    let mut off = 0;
    loop {
        let p = d.list_tickets(&all, Sort::default(), off, 1000, NOW).unwrap();
        if p.rows.is_empty() {
            break;
        }
        for r in &p.rows {
            overdue += (r.overdue && r.status_kind.is_active()) as i64;
            if !r.status_kind.is_active() {
                assert_eq!(r.sla_due_at, None, "{} finished but has a deadline", r.reference);
                continue;
            }
            let det = d.ticket_detail(r.id, None, NOW).unwrap();
            let run = |c: &SlaClock| if c.state == ClockState::Running { c.due_at } else { None };
            assert_eq!((det.ticket.response_due_at, det.ticket.resolution_due_at), (run(&det.sla.response), run(&det.sla.resolution)), "{}", r.reference);
            assert_eq!(r.overdue, det.overdue, "{}", r.reference);
            checked += 1;
        }
        off += 1000;
    }
    assert!(checked > 100);
    assert_eq!(d.counts(None, NOW).unwrap().overdue, overdue);
    assert!(overdue > 0);
}

#[test]
fn queue_order_is_priority_then_oldest() {
    let d = desk();
    let p = d.list_tickets(&TicketFilter::default(), Sort::default(), 0, 1000, NOW).unwrap();
    for w in p.rows.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        assert!(Priority::from_builtin_id(a.priority.id).unwrap().rank() >= Priority::from_builtin_id(b.priority.id).unwrap().rank());
        if a.priority == b.priority {
            assert!(a.age_min >= b.age_min);
        }
    }
}

#[test]
fn every_sort_both_ways_pages_without_loss_or_repeat() {
    let d = desk();
    let cols = SortColumn::ALL;
    let all = TicketFilter { status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    for c in cols {
        for desc in [false, true] {
            let mut seen = std::collections::HashSet::new();
            let mut off = 0;
            loop {
                let p = d.list_tickets(&all, Sort { column: c, descending: desc }, off, 700, NOW).unwrap();
                if p.rows.is_empty() {
                    break;
                }
                for r in p.rows {
                    assert!(seen.insert(r.id), "{c:?} desc={desc} repeated {}", r.reference);
                }
                off += 700;
            }
            assert_eq!(seen.len(), 5000, "{c:?} desc={desc}");
        }
    }
}

#[test]
fn filters_and_search() {
    let d = desk();
    let f = TicketFilter { text: "printer".into(), status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    let p = d.list_tickets(&f, Sort::default(), 0, 1000, NOW).unwrap();
    assert!(p.total > 0);
    assert!(p.rows.iter().all(|r| r.title.to_lowercase().contains("printer") || r.client_name.to_lowercase().contains("printer")));
    let by_ref = TicketFilter { text: "T-000042".into(), status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    let p = d.list_tickets(&by_ref, Sort::default(), 0, 10, NOW).unwrap();
    assert!(p.rows.iter().any(|r| r.reference == "T-000042"));
    let unassigned = TicketFilter { assignee: Some(None), ..Default::default() };
    let p = d.list_tickets(&unassigned, Sort::default(), 0, 1000, NOW).unwrap();
    assert_eq!(p.total, d.counts(None, NOW).unwrap().unassigned);
    assert!(p.rows.iter().all(|r| r.assignee_name.is_none()));
    // LIKE wildcards are taken literally.
    let pct = TicketFilter { text: "%".into(), status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    assert_eq!(d.list_tickets(&pct, Sort::default(), 0, 10, NOW).unwrap().total, 0);
}

#[test]
fn ticket_lifecycle_and_timeline() {
    let (mut d, tech, c) = small();
    let contact = d.add_contact(c, "Dana Diaz", "dana@example.com", "555-0199").unwrap();
    let id = d
        .create_ticket(
            &NewTicket { client_id: c, contact_id: Some(contact), title: "  Printer offline ".into(), description: "It's jammed".into(), ..Default::default() },
            Some(tech),
            1000,
        )
        .unwrap();
    let t = d.ticket(id).unwrap();
    assert_eq!(t.title, "Printer offline");
    assert_eq!(t.number, 1);
    assert_eq!(t.status, Status::New);
    assert!(d.move_status(id, Status::New, Some(tech), 1100).is_err());
    d.move_status(id, Status::Open, Some(tech), 1100).unwrap();
    assert_eq!(d.ticket(id).unwrap().first_response_at, Some(1100));
    d.add_note(id, Some(tech), "Checked it", true, 1200).unwrap();
    assert!(d.add_note(id, Some(tech), "   ", true, 1200).is_err());
    d.move_status(id, Status::Resolved, Some(tech), 1300).unwrap();
    d.move_status(id, Status::Closed, Some(tech), 1400).unwrap();
    assert!(d.move_status(id, Status::Resolved, Some(tech), 1500).is_err());
    let det = d.ticket_detail(id, Some(tech), 1500).unwrap();
    assert_eq!(det.allowed_next.iter().map(|s| s.base).collect::<Vec<_>>(), vec![Status::Open]);
    assert_eq!(det.contact.unwrap().name, "Dana Diaz");
    let kinds: Vec<&str> = det
        .timeline
        .iter()
        .map(|i| match i {
            TimelineItem::Created { .. } => "created",
            TimelineItem::Note { .. } => "note",
            TimelineItem::Status { .. } => "status",
            TimelineItem::Time { .. } => "time",
            TimelineItem::Reply { .. } => "reply",
            TimelineItem::Assignment { .. } => "assignment",
            TimelineItem::FromMerged { .. } => "merged",
        })
        .collect();
    assert_eq!(kinds, vec!["created", "note", "status", "note", "status", "status"]);
}

#[test]
fn new_sorts_order_correctly() {
    let d = desk();
    let get = |c, desc| d.list_tickets(&TicketFilter::default(), Sort { column: c, descending: desc }, 0, 1000, NOW).unwrap().rows;
    let age = get(SortColumn::Age, false);
    assert!(age.windows(2).all(|w| w[0].age_min <= w[1].age_min));
    let logged = get(SortColumn::Logged, true);
    assert!(logged.windows(2).all(|w| w[0].minutes_logged >= w[1].minutes_logged));
    let resp = get(SortColumn::Sla, false);
    let first_none = resp.iter().position(|r| r.sla_due_at.is_none()).unwrap_or(resp.len());
    assert!(resp[first_none..].iter().all(|r| r.sla_due_at.is_none()), "clockless tickets must go last");
    assert!(resp[..first_none].windows(2).all(|w| w[0].sla_due_at <= w[1].sla_due_at));
    assert!(first_none > 0);
}

#[test]
fn ticket_number_search_ignores_status_filter() {
    let d = desk();
    let all = TicketFilter { status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    let closed = d
        .list_tickets(&TicketFilter { status_ids: vec![Status::Closed.builtin_id()], ..Default::default() }, Sort::default(), 0, 1, NOW)
        .unwrap()
        .rows
        .remove(0);
    let f = TicketFilter { text: closed.reference.clone(), ..Default::default() };
    let p = d.list_tickets(&f, Sort::default(), 0, 10, NOW).unwrap();
    assert_eq!(p.total, 1);
    assert_eq!(p.rows[0].id, closed.id);
    assert!(d.list_tickets(&all, Sort::default(), 0, 1, NOW).unwrap().total == 5000);
}

#[test]
fn log_time_refuses_unknown_tech_with_a_sentence() {
    let (mut d, tech, c) = small();
    let a = d.create_ticket(&NewTicket { client_id: c, title: "A".into(), ..Default::default() }, Some(tech), 0).unwrap();
    assert!(d.log_time(a, 999, 10, None, "", Some(1), 100).unwrap_err().contains("Choose who you are"));
}

#[test]
fn contact_must_belong_to_client() {
    let (mut d, tech, c) = small();
    let other = d.add_client("Other", "").unwrap();
    let k = d.add_contact(other, "Eli", "", "").unwrap();
    let r = d.create_ticket(&NewTicket { client_id: c, contact_id: Some(k), title: "x".into(), ..Default::default() }, Some(tech), 1);
    assert!(r.unwrap_err().contains("does not belong"));
}

#[test]
fn one_running_timer_per_tech() {
    let (mut d, tech, c) = small();
    let a = d.create_ticket(&NewTicket { client_id: c, title: "A".into(), ..Default::default() }, Some(tech), 0).unwrap();
    let b = d.create_ticket(&NewTicket { client_id: c, title: "B".into(), ..Default::default() }, Some(tech), 0).unwrap();
    assert_eq!(d.start_timer(a, tech, Some(1), 100).unwrap(), None);
    assert!(d.start_timer(a, tech, Some(1), 110).unwrap_err().contains("already"));
    // Starting on B stops A.
    assert_eq!(d.start_timer(b, tech, Some(1), 100 + 600).unwrap(), Some("T-000001".into()));
    assert_eq!(d.ticket_detail(a, Some(tech), 2000).unwrap().minutes_logged, 10);
    let stopped = d.stop_timer(tech, 700 + 120, Some("call"), Some(false)).unwrap();
    assert_eq!(stopped.minutes(0), 2);
    let det = d.ticket_detail(b, Some(tech), 5000).unwrap();
    assert_eq!(det.minutes_logged, 2);
    assert_eq!(det.billable_minutes, 0);
    assert!(det.running_timer.is_none());
    assert!(d.stop_timer(tech, 900, None, None).is_err());
    d.log_time(a, tech, 45, Some(true), "phone", Some(1), 3000).unwrap();
    assert!(d.log_time(a, tech, 0, Some(true), "", Some(1), 3000).is_err());
    assert_eq!(d.ticket_detail(a, Some(tech), 3000).unwrap().minutes_logged, 55);
}

#[test]
fn closed_ticket_refuses_timer() {
    let (mut d, tech, c) = small();
    let a = d.create_ticket(&NewTicket { client_id: c, title: "A".into(), ..Default::default() }, Some(tech), 0).unwrap();
    d.move_status(a, Status::Closed, Some(tech), 1).unwrap();
    assert!(d.start_timer(a, tech, Some(1), 2).unwrap_err().contains("Reopen"));
}

#[test]
fn history_cannot_be_rewritten() {
    let (mut d, tech, c) = small();
    let a = d.create_ticket(&NewTicket { client_id: c, title: "A".into(), description: "d".into(), ..Default::default() }, Some(tech), 0).unwrap();
    assert!(d.conn.execute("DELETE FROM notes WHERE ticket_id=?1", [a]).is_err());
    assert!(d.conn.execute("UPDATE notes SET body='x'", []).is_err());
}

#[test]
fn file_reopens_and_refuses_newer_layout() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut d = Desk::open_dir(dir.path()).unwrap();
        d.seed_demo(20, NOW).unwrap();
    }
    let d = Desk::open_dir(dir.path()).unwrap();
    assert!(!d.is_empty().unwrap());
    d.conn.execute_batch("PRAGMA user_version=99").unwrap();
    drop(d);
    assert!(Desk::open_dir(dir.path()).err().unwrap().contains("newer"));
}

#[test]
fn queue_page_is_fast_enough() {
    let d = desk();
    let t = std::time::Instant::now();
    for _ in 0..20 {
        d.list_tickets(&TicketFilter::default(), Sort::default(), 0, 200, NOW).unwrap();
        d.counts(Some(1), NOW).unwrap();
    }
    let per = t.elapsed() / 20;
    eprintln!("queue page + counts: {per:?}");
    // Generous bound for debug builds; release is far faster.
    assert!(per.as_millis() < 500, "{per:?}");
}

/// A real layout-1 file as the first version wrote it, with a few rows.
fn layout1_file(path: &std::path::Path) {
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute_batch(SCHEMA_V1).unwrap();
    c.execute_batch(
        "INSERT INTO techs(id, name) VALUES (1, 'Avery');
         INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '555-0100');
         INSERT INTO tickets(id, number, client_id, title, status, priority, prio_rank, assignee_id, created_at, updated_at, first_response_at)
           VALUES (1, 1, 1, 'Printer offline', 'open', 'high', 2, 1, 1000, 2000, 1500),
                  (2, 2, 1, 'New laptop', 'new', 'normal', 1, NULL, 3000, 3000, NULL);
         INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (1, NULL, 'It is jammed', 0, 1000);
         INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (2, 1, 'Which model?', 0, 3100);
         INSERT INTO status_changes(ticket_id, by_id, from_status, to_status, at) VALUES (1, 1, 'new', 'open', 1500);
         INSERT INTO time_entries(ticket_id, tech_id, started_at, ended_at, billable, note) VALUES (1, 1, 1500, 2100, 1, 'call');
         PRAGMA user_version=1;",
    )
    .unwrap();
}

#[test]
fn layout1_file_upgrades_with_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    layout1_file(&path);
    let d = Desk::open(&path).unwrap();
    let v: i64 = d.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(v, LAYOUT);
    // Rows survive, unchanged.
    let t = d.ticket(1).unwrap();
    assert_eq!((t.title.as_str(), t.status, t.priority_id, t.first_response_at), ("Printer offline", Status::Open, Priority::High.builtin_id(), Some(1500)));
    let det = d.ticket_detail(1, Some(1), 5000).unwrap();
    assert_eq!(det.minutes_logged, 10);
    assert_eq!(det.timeline.len(), 5, "created, a note, a status change, a reply change and (#93) the starting assignee entry");
    assert_eq!(d.ticket(2).unwrap().reply, ReplyStatus::WaitingOnClient, "a tech's public note was newest");
    // Layout 18: the tech is a Technician user with no password; the wizard comes first.
    let u = &d.users().unwrap()[0];
    assert_eq!((u.username.as_str(), u.has_password, u.role_ids.clone()), ("avery", false, vec![TECHNICIAN_ROLE]));
    assert!(d.needs_setup().unwrap());
    // Layout 16: no locations.
    assert!(d.locations(1).unwrap().is_empty());
    // Layout 15: no payments.
    assert!(d.client_payments(1).unwrap().is_empty());
    assert_eq!(d.ageing_by_client(NOW).unwrap().1, Ageing::default());
    // Layout 14: no invoices; numbering starts at INV-00001.
    assert!(d.invoices(None, None).unwrap().is_empty());
    let next: i64 = d.conn.query_row("SELECT next FROM invoice_counter", [], |r| r.get(0)).unwrap();
    assert_eq!(next, 1);
    // Layout 17: the default invoice numbering, nothing issued.
    assert_eq!(d.invoice_numbering().unwrap(), InvoiceNumbering::default());
    assert_eq!(d.last_invoice_number().unwrap(), 0);
    // Layout 13: an empty company record, billed in New York time, net 30, no logo.
    let co = d.company().unwrap();
    assert_eq!((co.name.as_str(), co.terms_days, co.time_zone.as_str()), ("", 30, "America/New_York"));
    assert!(d.logo().unwrap().is_none());
    // Layout 12: no tax regions, no client has one.
    assert!(d.tax_regions().unwrap().is_empty());
    assert_eq!(d.client_tax_region(1).unwrap(), None);
    // Layout 11: every client is billed monthly on the 1st.
    assert_eq!(d.billing_schedule(1).unwrap(), BillingSchedule::default());
    // Layout 10: no contract templates.
    assert!(d.templates().unwrap().is_empty());
    // Layout 9: no contracts.
    assert!(d.contracts(None).unwrap().is_empty());
    // Layout 8: an empty service catalog.
    assert!(d.services().unwrap().is_empty());
    // Layout 7: work types; the old entry has none and counts as "No type".
    assert_eq!(d.work_types().unwrap().len(), 5);
    assert_eq!(det.time_by_type.iter().map(|x| (x.name.as_str(), x.minutes)).collect::<Vec<_>>(), vec![("No type", 10)]);
    // Layout 6: the Standard policy applies, and the open ticket's deadlines are stored.
    assert_eq!(det.policy.name, "Standard");
    assert_eq!(det.sla.response.state, ClockState::Met);
    assert_eq!(det.sla.resolution.state, ClockState::Running);
    assert_eq!(t.resolution_due_at, Some(1000 + 24 * 3600), "high: resolve within a day on 24/7");
    assert_eq!(d.ticket(2).unwrap().resolution_due_at, None, "waiting on the client: paused");
    let t2 = d.ticket_detail(2, None, 5000).unwrap();
    assert_eq!(t2.sla.resolution.state, ClockState::Paused);
    // Layout 5: the two starting calendars.
    let cals = d.calendars().unwrap();
    assert_eq!(cals.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["Always (24/7)", "Office hours"]);
    assert_eq!(cals[0].weekly_minutes(), 7 * 1440);
    // Layout 4: the reply status comes from the newest public note: the client's on ticket 1.
    assert_eq!(t.reply, ReplyStatus::WaitingOnUs);
    // Layout 3: no due date, no tags.
    assert_eq!(t.due_at, None);
    assert!(det.tags.is_empty());
    // Layout 2: every old ticket is on Helpdesk, no category.
    assert_eq!(det.board.name, "Helpdesk");
    assert_eq!(t.board_id, 1);
    assert_eq!(t.category_id, None);
    // The backup is a whole copy at the old layout, and reopening does not back up again.
    let backup = dir.path().join("psa.db.layout1-backup");
    let b = rusqlite::Connection::open(&backup).unwrap();
    assert_eq!(b.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    assert_eq!(b.query_row("SELECT COUNT(*) FROM tickets", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
    drop(d);
    Desk::open(&path).unwrap();
    assert!(!dir.path().join("psa.db.layout1-backup-2").exists());
    // History guards still hold after the upgrade.
    let d = Desk::open(&path).unwrap();
    assert!(d.conn.execute("DELETE FROM notes", []).is_err());
}

#[test]
fn fresh_file_has_every_layout() {
    let d = Desk::open_in_memory().unwrap();
    let v: i64 = d.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(v, LAYOUT);
    assert_eq!(d.boards().unwrap().len(), 1, "Helpdesk comes with every file");
}

#[test]
fn boards_add_rename_retire_and_defaults() {
    let (mut d, tech, c) = small();
    let help = d.boards().unwrap()[0].id;
    assert!(d.add_board("  ", Priority::Normal.builtin_id(), None).unwrap_err().contains("Give the board a name"));
    assert!(d.add_board("helpdesk", Priority::Normal.builtin_id(), None).unwrap_err().contains("already a board"));
    assert!(d.add_board("Alerts", Priority::Normal.builtin_id(), Some(999)).unwrap_err().contains("tech does not exist"));
    let alerts = d.add_board("Alerts", Priority::Urgent.builtin_id(), Some(tech)).unwrap();
    d.update_board(alerts, "Monitoring alerts", Priority::High.builtin_id(), Some(tech)).unwrap();
    assert_eq!(d.board(alerts).unwrap().name, "Monitoring alerts");
    // A new ticket on the board takes its priority and tech unless the form gives them.
    let a = d.create_ticket(&NewTicket { client_id: c, title: "Disk full".into(), board_id: Some(alerts), ..Default::default() }, Some(tech), 10).unwrap();
    let t = d.ticket(a).unwrap();
    assert_eq!((t.priority_id, t.assignee_id, t.board_id), (Priority::High.builtin_id(), Some(tech), alerts));
    let b = d
        .create_ticket(&NewTicket { client_id: c, title: "x".into(), board_id: Some(alerts), priority_id: Some(Priority::Low.builtin_id()), ..Default::default() }, Some(tech), 10)
        .unwrap();
    assert_eq!(d.ticket(b).unwrap().priority_id, Priority::Low.builtin_id());
    // No board given: the first active board.
    let h = d.create_ticket(&NewTicket { client_id: c, title: "y".into(), ..Default::default() }, Some(tech), 10).unwrap();
    assert_eq!(d.ticket(h).unwrap().board_id, help);
    // Retire: keeps its tickets, takes no new ones; the last active board cannot go.
    d.set_board_retired(alerts, true).unwrap();
    assert_eq!(d.ticket(a).unwrap().board_id, alerts);
    let r = d.create_ticket(&NewTicket { client_id: c, title: "z".into(), board_id: Some(alerts), ..Default::default() }, Some(tech), 10);
    assert!(r.unwrap_err().contains("retired"));
    assert!(d.set_board_retired(help, true).unwrap_err().contains("only active board"));
    d.set_board_retired(alerts, false).unwrap();
    d.set_board_retired(help, true).unwrap();
    let n = d.create_ticket(&NewTicket { client_id: c, title: "w".into(), ..Default::default() }, Some(tech), 10).unwrap();
    assert_eq!(d.ticket(n).unwrap().board_id, alerts, "the first ACTIVE board");
}

#[test]
fn categories_belong_to_a_board_and_filter_the_queue() {
    let (mut d, tech, c) = small();
    let help = d.boards().unwrap()[0].id;
    let other = d.add_board("Projects", Priority::Normal.builtin_id(), None).unwrap();
    let hw = d.add_category(help, None, "Hardware").unwrap();
    let printer = d.add_category(help, Some(hw), "Printer").unwrap();
    assert!(d.add_category(help, Some(printer), "Toner").unwrap_err().contains("one level"));
    assert!(d.add_category(other, Some(hw), "X").unwrap_err().contains("another board"));
    assert!(d.add_category(help, None, "hardware").unwrap_err().contains("already a category"));
    d.add_category(help, Some(hw), "Laptop").unwrap();
    d.rename_category(printer, "Printers").unwrap();
    let proj = d.add_category(other, None, "Rollout").unwrap();
    // A ticket's category must be on its board.
    let bad = d.create_ticket(&NewTicket { client_id: c, title: "x".into(), board_id: Some(help), category_id: Some(proj), ..Default::default() }, Some(tech), 1);
    assert!(bad.unwrap_err().contains("not on the Helpdesk board"));
    let p1 = d.create_ticket(&NewTicket { client_id: c, title: "Jam".into(), board_id: Some(help), category_id: Some(printer), ..Default::default() }, Some(tech), 1).unwrap();
    let p2 = d.create_ticket(&NewTicket { client_id: c, title: "Fan".into(), board_id: Some(help), category_id: Some(hw), ..Default::default() }, Some(tech), 2).unwrap();
    let p3 = d.create_ticket(&NewTicket { client_id: c, title: "Roll".into(), board_id: Some(other), category_id: Some(proj), ..Default::default() }, Some(tech), 3).unwrap();
    assert_eq!(d.ticket_detail(p1, None, 5).unwrap().category_label.as_deref(), Some("Hardware \u{203A} Printers"));
    let ids = |f: TicketFilter| -> Vec<Id> { d.list_tickets(&f, Sort::default(), 0, 100, 10).unwrap().rows.iter().map(|r| r.id).collect() };
    let mut by_hw = ids(TicketFilter { category_id: Some(hw), ..Default::default() });
    by_hw.sort();
    assert_eq!(by_hw, vec![p1, p2], "a top-level category finds its subcategories");
    assert_eq!(ids(TicketFilter { category_id: Some(printer), ..Default::default() }), vec![p1]);
    assert_eq!(ids(TicketFilter { board_id: Some(other), ..Default::default() }), vec![p3]);
    let row = d.list_tickets(&TicketFilter { board_id: Some(other), ..Default::default() }, Sort::default(), 0, 1, 10).unwrap().rows.remove(0);
    assert_eq!(row.board_name, "Projects");
    // Moving board: category must fit; none is fine.
    assert!(d.set_board(p1, other, Some(printer), 20).is_err());
    d.set_board(p1, other, None, 20).unwrap();
    assert_eq!(d.ticket(p1).unwrap().board_id, other);
    // Retired categories (and their children) are refused for new tickets.
    d.set_category_retired(hw, true).unwrap();
    let r = d.create_ticket(&NewTicket { client_id: c, title: "x".into(), board_id: Some(help), category_id: Some(printer), ..Default::default() }, Some(tech), 1);
    assert!(r.unwrap_err().contains("retired"));
    assert_eq!(d.ticket(p2).unwrap().category_id, Some(hw), "old tickets keep a retired category");
}

#[test]
fn seed_spreads_tickets_over_boards() {
    let d = desk();
    let all = TicketFilter { status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    let mut total = 0;
    for b in d.boards().unwrap() {
        let n = d.list_tickets(&TicketFilter { board_id: Some(b.id), ..all.clone() }, Sort::default(), 0, 1, NOW).unwrap().total;
        assert!(n > 0, "{} has no tickets", b.name);
        total += n;
    }
    assert_eq!(total, 5000);
}

#[test]
fn numbering_setting_changes_every_reference_and_search_finds_any_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = Desk::open_dir(dir.path()).unwrap();
    d.seed_demo(60, NOW).unwrap();
    assert_eq!(d.next_number().unwrap(), 61);
    assert!(d.set_numbering(&TicketNumbering { prefix: "TIC 1".into(), digits: 4 }).is_err());
    assert_eq!(d.reference(42), "T-000042", "a refused setting changes nothing");
    d.set_numbering(&TicketNumbering { prefix: "TIC-".into(), digits: 4 }).unwrap();
    let all = TicketFilter { status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    let rows = d.list_tickets(&all, Sort { column: SortColumn::Number, descending: false }, 0, 100, NOW).unwrap().rows;
    assert_eq!(rows[41].reference, "TIC-0042");
    let id42 = rows[41].id;
    assert_eq!(d.ticket_detail(id42, None, NOW).unwrap().reference, "TIC-0042");
    for form in ["TIC-0042", "tic42", "T-000042", "42", "#42"] {
        let p = d.list_tickets(&TicketFilter { text: form.into(), ..Default::default() }, Sort::default(), 0, 10, NOW).unwrap();
        assert!(p.rows.iter().any(|r| r.id == id42), "{form} did not find the ticket");
    }
    // Kept in the file; the sequence carries on.
    drop(d);
    let mut d = Desk::open_dir(dir.path()).unwrap();
    assert_eq!(d.numbering().prefix, "TIC-");
    let c = d.add_client("New", "").unwrap();
    let id = d.create_ticket(&NewTicket { client_id: c, title: "x".into(), ..Default::default() }, None, NOW).unwrap();
    assert_eq!(d.ticket_detail(id, None, NOW).unwrap().reference, "TIC-0061");
}

#[test]
fn due_dates_set_clear_sort_and_go_red() {
    let (mut d, tech, c) = small();
    let mk = |d: &mut Desk, title: &str| d.create_ticket(&NewTicket { client_id: c, title: title.into(), ..Default::default() }, Some(tech), 1000).unwrap();
    let a = mk(&mut d, "A");
    let b = mk(&mut d, "B");
    let n = mk(&mut d, "None");
    assert!(d.set_due(a, Some(500), 1100).unwrap_err().contains("before the ticket was opened"));
    d.set_due(a, Some(9000), 1100).unwrap();
    d.set_due(b, Some(5000), 1100).unwrap();
    let order = |desc| -> Vec<Id> {
        d.list_tickets(&TicketFilter::default(), Sort { column: SortColumn::Due, descending: desc }, 0, 10, 6000).unwrap().rows.iter().map(|r| r.id).collect()
    };
    assert_eq!(order(false), vec![b, a, n]);
    assert_eq!(order(true), vec![a, b, n], "no due date goes last both ways");
    let rows = d.list_tickets(&TicketFilter::default(), Sort { column: SortColumn::Due, descending: false }, 0, 10, 6000).unwrap().rows;
    assert!(rows[0].due_overdue && !rows[1].due_overdue && !rows[2].due_overdue);
    assert_eq!(rows[0].due_at, Some(5000));
    assert!(d.ticket_detail(b, None, 6000).unwrap().due_overdue);
    d.set_due(b, None, 6100).unwrap();
    assert_eq!(d.ticket(b).unwrap().due_at, None);
    assert!(!d.ticket_detail(b, None, 6200).unwrap().due_overdue);
}

#[test]
fn tags_add_remove_and_filter() {
    let (mut d, tech, c) = small();
    let a = d.create_ticket(&NewTicket { client_id: c, title: "A".into(), ..Default::default() }, Some(tech), 1).unwrap();
    let b = d.create_ticket(&NewTicket { client_id: c, title: "B".into(), ..Default::default() }, Some(tech), 1).unwrap();
    assert_eq!(d.add_tag(a, " #VIP ", 2).unwrap(), "vip");
    d.add_tag(a, "vip", 2).unwrap();
    d.add_tag(a, "Printer", 2).unwrap();
    d.add_tag(b, "printer", 2).unwrap();
    assert!(d.add_tag(a, " ", 2).unwrap_err().contains("Type a tag"));
    assert_eq!(d.tags_of(a).unwrap(), vec!["printer", "vip"]);
    let ids = |d: &Desk, tag: &str| -> Vec<Id> {
        let mut v: Vec<Id> = d.list_tickets(&TicketFilter { tag: Some(tag.into()), ..Default::default() }, Sort::default(), 0, 10, 5).unwrap().rows.iter().map(|r| r.id).collect();
        v.sort();
        v
    };
    assert_eq!(ids(&d, "PRINTER"), vec![a, b], "filter matches in any case");
    assert_eq!(ids(&d, "vip"), vec![a]);
    let row = d.list_tickets(&TicketFilter { tag: Some("vip".into()), ..Default::default() }, Sort::default(), 0, 10, 5).unwrap().rows.remove(0);
    assert_eq!(row.tags, vec!["printer", "vip"]);
    assert_eq!(d.all_tags().unwrap(), vec![TagCount { tag: "printer".into(), tickets: 2 }, TagCount { tag: "vip".into(), tickets: 1 }]);
    d.remove_tag(a, "VIP", 3).unwrap();
    assert!(d.remove_tag(a, "vip", 3).unwrap_err().contains("no tag"));
    assert!(ids(&d, "vip").is_empty());
}

#[test]
fn reply_status_follows_replies_and_pauses_the_response_clock() {
    let (mut d, tech, c) = small();
    let a = d.create_ticket(&NewTicket { client_id: c, title: "A".into(), priority_id: Some(Priority::Urgent.builtin_id()), ..Default::default() }, Some(tech), 0).unwrap();
    assert_eq!(d.ticket(a).unwrap().reply, ReplyStatus::WaitingOnUs);
    d.add_note(a, Some(tech), "looking", true, 60).unwrap();
    assert_eq!(d.ticket(a).unwrap().reply, ReplyStatus::WaitingOnUs, "internal notes change nothing");
    // Waiting on the client by hand: the response clock pauses, the overdue count drops it.
    d.set_reply(a, ReplyStatus::WaitingOnClient, Some(tech), 120).unwrap();
    assert!(d.set_reply(a, ReplyStatus::WaitingOnClient, Some(tech), 130).unwrap_err().contains("already waiting on client"));
    let late = 3 * 3600;
    assert_eq!(d.ticket_detail(a, None, late).unwrap().sla.response.state, ClockState::Paused);
    assert_eq!(d.counts(None, late).unwrap().overdue, 0);
    // The client answers: back to us, the clock runs (and is late).
    d.add_client_reply(a, "Here are the details", 200).unwrap();
    let t = d.ticket(a).unwrap();
    assert_eq!(t.reply, ReplyStatus::WaitingOnUs);
    assert_eq!(t.first_response_at, None, "a client's reply is not our response");
    assert_eq!(d.counts(None, late).unwrap().overdue, 1);
    // A tech's public reply hands it to the client and is the first response.
    d.add_note(a, Some(tech), "Try this", false, 300).unwrap();
    let t = d.ticket(a).unwrap();
    assert_eq!((t.reply, t.first_response_at), (ReplyStatus::WaitingOnClient, Some(300)));
    let row = d.list_tickets(&TicketFilter::default(), Sort { column: SortColumn::Reply, descending: false }, 0, 10, late).unwrap().rows.remove(0);
    assert_eq!(row.reply, ReplyStatus::WaitingOnClient);
    // Every change is in the timeline, and the history cannot be rewritten.
    let det = d.ticket_detail(a, None, late).unwrap();
    let replies: Vec<(ReplyStatus, Option<String>)> = det
        .timeline
        .iter()
        .filter_map(|i| match i {
            TimelineItem::Reply { to, by, .. } => Some((*to, by.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        replies,
        vec![
            (ReplyStatus::WaitingOnClient, Some("Avery".into())),
            (ReplyStatus::WaitingOnUs, None),
            (ReplyStatus::WaitingOnClient, Some("Avery".into())),
        ]
    );
    assert!(d.conn.execute("DELETE FROM reply_changes", []).is_err());
    assert!(d.conn.execute("UPDATE reply_changes SET at=0", []).is_err());
}

#[test]
fn resolve_and_close_in_one_step() {
    let (mut d, tech, c) = small();
    let a = d.create_ticket(&NewTicket { client_id: c, title: "A".into(), ..Default::default() }, Some(tech), 0).unwrap();
    assert!(d.resolve_and_close(a, Some(tech), "  ", 10).unwrap_err().contains("closing note"));
    assert_eq!(d.ticket(a).unwrap().status, Status::New, "a refusal changes nothing");
    d.resolve_and_close(a, Some(tech), "Replaced the toner; printing again.", 100).unwrap();
    let det = d.ticket_detail(a, Some(tech), 200).unwrap();
    assert_eq!(det.ticket.status, Status::Closed);
    assert_eq!(det.ticket.first_response_at, Some(100));
    let tail: Vec<String> = det
        .timeline
        .iter()
        .filter(|i| i.at() == 100)
        .map(|i| match i {
            TimelineItem::Note { body, internal, .. } => format!("note {body} internal={internal}"),
            TimelineItem::Status { from, to, .. } => format!("{} -> {}", from.name.to_lowercase().replace(' ', "_"), to.name.to_lowercase().replace(' ', "_")),
            TimelineItem::Reply { to, .. } => format!("reply {}", to.key()),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        tail,
        vec!["new -> resolved", "resolved -> closed", "note Replaced the toner; printing again. internal=false", "reply waiting_on_client"]
    );
    assert!(d.resolve_and_close(a, Some(tech), "again", 300).unwrap_err().contains("already closed"));
    // From Resolved only the close is added.
    let b = d.create_ticket(&NewTicket { client_id: c, title: "B".into(), ..Default::default() }, Some(tech), 0).unwrap();
    d.move_status(b, Status::Resolved, Some(tech), 10).unwrap();
    d.resolve_and_close(b, Some(tech), "Confirmed with the client.", 20).unwrap();
    let moves = d.ticket_detail(b, None, 30).unwrap().timeline.iter().filter(|i| matches!(i, TimelineItem::Status { .. })).count();
    assert_eq!(moves, 2, "new->resolved by hand, then resolved->closed");
}

#[test]
fn calendars_add_edit_retire_and_count_business_time() {
    let (mut d, _tech, _c) = small();
    let office = d.calendar(2).unwrap();
    assert_eq!(office.time_zone, "America/New_York");
    assert_eq!(office.weekly_minutes(), 5 * 9 * 60);
    let mut c = Calendar { name: "London office".into(), time_zone: "Europe/London".into(), holidays: vec!["2026-12-25".into(), "2026-12-25".into(), "2026-12-24".into()], ..office.clone() };
    assert!(d.add_calendar(&Calendar { name: "office HOURS".into(), ..c.clone() }).unwrap_err().contains("already a calendar"));
    assert!(d.add_calendar(&Calendar { time_zone: "Europe/Atlantis".into(), ..c.clone() }).unwrap_err().contains("not a time zone"));
    let id = d.add_calendar(&c).unwrap();
    let saved = d.calendar(id).unwrap();
    assert_eq!(saved.holidays, vec!["2026-12-24", "2026-12-25"], "sorted, no repeats");
    assert_eq!(saved.week, office.week);
    c.id = id;
    c.week[5] = Some(WorkDay { start_min: 600, end_min: 720 });
    d.update_calendar(&c).unwrap();
    assert_eq!(d.calendar(id).unwrap().weekly_minutes(), 5 * 9 * 60 + 120);
    // London Saturday 10:00-12:00 is 10:00-12:00 UTC in December.
    let sat = 1_797_674_400; // Saturday 2026-12-19 10:00 UTC
    assert_eq!(d.calendar(id).unwrap().business_minutes(sat, sat + 4 * 3600), 120);
    d.set_calendar_retired(id, true).unwrap();
    assert!(d.calendar(id).unwrap().retired);
    // Survives a reopen.
    assert_eq!(d.calendars().unwrap().len(), 3);
}

fn office_policy(d: &mut Desk, name: &str) -> Id {
    let targets = Priority::ALL.iter().map(|p| SlaTarget { priority_id: p.builtin_id(), response_min: 60, resolution_min: 8 * 60 }).collect();
    d.add_policy(&SlaPolicy { id: 0, name: name.into(), calendar_id: 2, targets, retired: false }).unwrap()
}

#[test]
fn policies_apply_board_then_default_and_move_deadlines() {
    let (mut d, tech, c) = small();
    // Monday 2026-12-14 14:00 UTC is 09:00 in New York, where the office calendar is.
    let mon9 = 1_797_206_400 + 14 * 3600;
    let help = d.boards().unwrap()[0].id;
    let a = d.create_ticket(&NewTicket { client_id: c, title: "A".into(), priority_id: Some(Priority::Urgent.builtin_id()), ..Default::default() }, Some(tech), mon9).unwrap();
    // Standard, 24/7: urgent response 1h, resolution 4h.
    let t = d.ticket(a).unwrap();
    assert_eq!((t.response_due_at, t.resolution_due_at), (Some(mon9 + 3600), Some(mon9 + 4 * 3600)));
    // The board's own policy (office hours, 08:00-17:00 New York): resolution 8 business hours.
    let gold = office_policy(&mut d, "Gold");
    d.set_board_policy(help, Some(gold)).unwrap();
    let det = d.ticket_detail(a, None, mon9).unwrap();
    assert_eq!(det.policy.name, "Gold");
    assert_eq!(det.calendar_name, "Office hours");
    let t = d.ticket(a).unwrap();
    assert_eq!(t.resolution_due_at, Some(mon9 + 8 * 3600), "8 business hours from 09:00 Monday: 17:00 Monday");
    // Back to the company default; then a new default moves it again.
    d.set_board_policy(help, None).unwrap();
    assert_eq!(d.ticket(a).unwrap().resolution_due_at, Some(mon9 + 4 * 3600));
    d.set_default_policy(gold).unwrap();
    assert_eq!(d.ticket_detail(a, None, mon9).unwrap().policy.name, "Gold");
    // Editing the policy moves running deadlines.
    let mut g = d.sla_policy(gold).unwrap();
    for t in g.targets.iter_mut() {
        t.resolution_min = 2 * 60;
    }
    d.update_policy(&g).unwrap();
    assert_eq!(d.ticket(a).unwrap().resolution_due_at, Some(mon9 + 2 * 3600));
    // A calendar change moves them too: open the office from 10:00.
    let mut cal = d.calendar(2).unwrap();
    cal.week[0] = Some(WorkDay { start_min: 600, end_min: 1020 });
    d.update_calendar(&cal).unwrap();
    assert_eq!(d.ticket(a).unwrap().resolution_due_at, Some(mon9 + 3 * 3600));
    // The header's overdue count follows the policy's deadlines.
    assert_eq!(d.counts(None, mon9 + 3 * 3600 - 60).unwrap().overdue, 1, "response (1h) is late");
    d.add_note(a, Some(tech), "On it", false, mon9 + 3 * 3600 - 30).unwrap();
    d.add_client_reply(a, "thanks", mon9 + 3 * 3600 - 20).unwrap();
    assert_eq!(d.counts(None, mon9 + 3 * 3600 - 10).unwrap().overdue, 0, "responded; resolution still due");
    assert_eq!(d.counts(None, mon9 + 3 * 3600 + 3600).unwrap().overdue, 1, "resolution now late");
    // Retiring: not the default, not a board's policy, not a policy's calendar.
    assert!(d.set_policy_retired(gold, true).unwrap_err().contains("company default"));
    d.set_default_policy(1).unwrap();
    d.set_board_policy(help, Some(gold)).unwrap();
    assert!(d.set_policy_retired(gold, true).unwrap_err().contains("Helpdesk"));
    assert!(d.set_calendar_retired(2, true).unwrap_err().contains("Gold"));
    d.set_board_policy(help, None).unwrap();
    d.set_policy_retired(gold, true).unwrap();
    assert!(d.set_default_policy(gold).unwrap_err().contains("retired"));
    let std = d.sla_policy(1).unwrap();
    assert!(d.add_policy(&SlaPolicy { name: "standard".into(), ..std }).unwrap_err().contains("already a policy"));
}

#[test]
fn work_types_on_timers_and_logged_time() {
    let (mut d, tech, c) = small();
    let a = d.create_ticket(&NewTicket { client_id: c, title: "A".into(), ..Default::default() }, Some(tech), 0).unwrap();
    let types = d.work_types().unwrap();
    let id = |n: &str| types.iter().find(|t| t.name == n).unwrap().id;
    let (remote, travel) = (id("Remote support"), id("Travel"));
    // A work type is required; the billable flag defaults from it.
    assert!(d.log_time(a, tech, 30, None, "", None, 100).unwrap_err().contains("Choose a work type"));
    assert!(d.start_timer(a, tech, None, 100).unwrap_err().contains("Choose a work type"));
    d.log_time(a, tech, 30, None, "drive", Some(travel), 1000).unwrap();
    d.log_time(a, tech, 20, None, "fix", Some(remote), 2000).unwrap();
    d.log_time(a, tech, 15, Some(true), "billed drive", Some(travel), 3000).unwrap();
    d.start_timer(a, tech, Some(remote), 4000).unwrap();
    d.stop_timer(tech, 4000 + 600, None, None).unwrap();
    let det = d.ticket_detail(a, Some(tech), 5000).unwrap();
    let split: Vec<(&str, i64, i64)> = det.time_by_type.iter().map(|t| (t.name.as_str(), t.minutes, t.billable_minutes)).collect();
    assert_eq!(split, vec![("Remote support", 30, 30), ("Travel", 45, 15)]);
    assert_eq!((det.minutes_logged, det.billable_minutes), (75, 45));
    let named: Vec<Option<String>> = det
        .timeline
        .iter()
        .filter_map(|i| match i {
            TimelineItem::Time { work_type, .. } => Some(work_type.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(named, vec![Some("Travel".into()), Some("Remote support".into()), Some("Travel".into()), Some("Remote support".into())]);
    // Settings: add, rename, change default, retire (not the last one).
    assert!(d.add_work_type("onsite", true).unwrap_err().contains("already a work type"));
    let w = d.add_work_type("After hours", true).unwrap();
    d.update_work_type(w, "After-hours support", false).unwrap();
    assert!(!d.work_types().unwrap().iter().find(|t| t.id == w).unwrap().billable);
    d.set_work_type_retired(w, true).unwrap();
    assert!(d.log_time(a, tech, 5, None, "", Some(w), 6000).unwrap_err().contains("retired"));
    for t in d.work_types().unwrap() {
        if !t.retired && t.id != remote {
            d.set_work_type_retired(t.id, true).unwrap();
        }
    }
    assert!(d.set_work_type_retired(remote, true).unwrap_err().contains("only active work type"));
}

#[test]
fn new_ticket_unassigned_on_purpose_ignores_the_board_default() {
    let (mut d, tech, c) = small();
    let alerts = d.add_board("Alerts", Priority::Normal.builtin_id(), Some(tech)).unwrap();
    let mk = |d: &mut Desk, assign: Assign| {
        let id = d.create_ticket(&NewTicket { client_id: c, title: "Disk full".into(), board_id: Some(alerts), assign, ..Default::default() }, Some(tech), 10).unwrap();
        d.ticket(id).unwrap().assignee_id
    };
    assert_eq!(mk(&mut d, Assign::BoardDefault), Some(tech), "not chosen: the board's default tech");
    assert_eq!(mk(&mut d, Assign::Unassigned), None, "unassigned on purpose");
    let other = d.add_tech("Blake").unwrap();
    assert_eq!(mk(&mut d, Assign::Tech(other)), Some(other));
    assert!(d
        .create_ticket(&NewTicket { client_id: c, title: "x".into(), assign: Assign::Tech(999), ..Default::default() }, Some(tech), 10)
        .unwrap_err()
        .contains("tech does not exist"));
    // The unassigned ticket counts as unassigned in the queue.
    let f = TicketFilter { assignee: Some(None), ..Default::default() };
    assert_eq!(d.list_tickets(&f, Sort::default(), 0, 50, 20).unwrap().total, 1);
}

/// #66: Charges sorts by the ticket's charge total (highest first descending); Billing by the
/// billing status in a fixed order (time not charged, pending, on a draft, invoiced, covered,
/// non-billable); ties go by ticket number, so pages never lose or repeat a row.
#[test]
fn charges_and_billing_sort_in_their_order() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(600, NOW).unwrap();
    let all = TicketFilter { status_ids: Status::ALL.iter().map(|s| s.builtin_id()).collect(), ..Default::default() };
    let get = |c: SortColumn, desc: bool| d.list_tickets(&all, Sort { column: c, descending: desc }, 0, 1000, NOW).unwrap().rows;
    let rank = |b: BillingStatus| [BillingStatus::NotCharged, BillingStatus::Pending, BillingStatus::OnDraft, BillingStatus::Invoiced, BillingStatus::Covered, BillingStatus::NonBillable].iter().position(|x| *x == b).unwrap();
    let down = get(SortColumn::Charges, true);
    assert!(down[0].charges_total > 0, "the sample has charges");
    for w in down.windows(2) {
        assert!(w[0].charges_total > w[1].charges_total || (w[0].charges_total == w[1].charges_total && w[0].reference < w[1].reference), "{} {}", w[0].reference, w[1].reference);
    }
    let up = get(SortColumn::Charges, false);
    assert!(up.windows(2).all(|w| w[0].charges_total <= w[1].charges_total));
    let b = get(SortColumn::Billing, false);
    let kinds: std::collections::BTreeSet<usize> = b.iter().map(|r| rank(r.billing)).collect();
    assert!(kinds.len() >= 3, "the sample has several billing states: {kinds:?}");
    for w in b.windows(2) {
        let (x, y) = (rank(w[0].billing), rank(w[1].billing));
        assert!(x < y || (x == y && w[0].reference < w[1].reference), "{} {:?} before {} {:?}", w[0].reference, w[0].billing, w[1].reference, w[1].billing);
    }
    let bd = get(SortColumn::Billing, true);
    assert!(bd.windows(2).all(|w| rank(w[0].billing) >= rank(w[1].billing)));
    assert_eq!(rank(b[0].billing), 0, "time not charged first");
}
