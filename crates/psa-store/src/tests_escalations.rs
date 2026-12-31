//! Per-status SLA pause and escalation levels (#30).

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
const MIN: Ts = 60;

/// A ticket on the first board under a 24/7 policy: response 100 minutes, resolution 1000.
fn setup() -> (Desk, Id, Id, Id) {
    let mut d = Desk::open_in_memory().unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    let boss = d.add_tech("Jamie Manager").unwrap();
    let board = d.boards().unwrap()[0].id;
    let p = d
        .add_policy(&SlaPolicy {
            id: 0,
            name: "Tight".into(),
            calendar_id: 1,
            targets: Priority::ALL.iter().map(|x| SlaTarget { priority_id: x.builtin_id(), response_min: 100, resolution_min: 1000 }).collect(),
            retired: false,
        })
        .unwrap();
    d.set_board_policy(board, Some(p)).unwrap();
    let t = d
        .create_ticket(&NewTicket { client_id: c, contact_id: None, title: "Printer offline".into(), priority_id: None, assign: Assign::default(), description: String::new(), board_id: Some(board), category_id: None }, None, NOW)
        .unwrap();
    (d, boss, board, t)
}

#[test]
fn escalations_at_70_90_110_percent_once_each_to_the_boards_manager() {
    let (mut d, boss, board, t) = setup();
    assert!(d.set_board_manager(&BoardManager { board_id: board, manager_id: Some(boss), email: "not an address".into() }).is_err());
    d.set_board_manager(&BoardManager { board_id: board, manager_id: Some(boss), email: String::new() }).unwrap();
    assert_eq!(d.escalate_due(NOW + 69 * MIN).unwrap(), 0);
    assert_eq!(d.escalate_due(NOW + 70 * MIN).unwrap(), 1);
    assert_eq!(d.escalate_due(NOW + 75 * MIN).unwrap(), 0, "once per level");
    // The server was off from 80 to 120 minutes: both later levels are recorded on return.
    assert_eq!(d.escalate_due(NOW + 120 * MIN).unwrap(), 2);
    let mine = d.my_escalations(boss).unwrap();
    assert_eq!(mine.iter().map(|x| (x.clock, x.level)).collect::<Vec<_>>(), vec![(SlaKind::Response, 3), (SlaKind::Response, 2), (SlaKind::Response, 1)]);
    assert!(mine[0].note.contains("No email"), "{}", mine[0].note);
    assert!(mine[1].note.contains("higher level"));
    assert_eq!(d.unseen_escalations(boss).unwrap(), 3);
    assert_eq!(d.mark_escalations_seen(boss, NOW).unwrap(), 3);
    assert_eq!(d.unseen_escalations(boss).unwrap(), 0);
    assert!(d.conn.execute("DELETE FROM sla_escalations", []).is_err());
    assert!(d.conn.execute("UPDATE sla_escalations SET level=1", []).is_err());
    // A reply meets the response clock: it escalates no further; resolution goes on.
    d.add_note(t, Some(boss), "On it", false, NOW + 121 * MIN).unwrap();
    // ...and the reply waits on the client, which pauses the resolution clock: no escalation.
    assert_eq!(d.escalate_due(NOW + 900 * MIN).unwrap(), 0);
    assert_eq!(d.ticket_escalations(t).unwrap().len(), 3);
}

#[test]
fn an_escalation_email_goes_once_for_the_highest_new_level() {
    let (mut d, boss, board, _t) = setup();
    d.set_board_manager(&BoardManager { board_id: board, manager_id: Some(boss), email: "jamie@example.com".into() }).unwrap();
    // Email not set up: recorded, with why.
    d.escalate_due(NOW + 70 * MIN).unwrap();
    assert!(d.my_escalations(boss).unwrap()[0].note.contains("not set up"));
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, username: String::new(), from_address: "help@example.com".into(), from_name: "Help".into(), reply_to: String::new() }, None).unwrap();
    d.escalate_due(NOW + 115 * MIN).unwrap();
    let log = d.mail_log(50).unwrap();
    assert_eq!(log.len(), 1, "one email for levels 2 and 3");
    assert!(log[0].subject.starts_with("SLA 110%: T-") && log[0].to == "jamie@example.com", "{}", log[0].subject);
}

#[test]
fn which_statuses_pause_the_clock_is_a_setting() {
    let (mut d, _boss, _board, t) = setup();
    d.add_note(t, None, "Looking", true, NOW).unwrap();
    d.move_status(t, Status::Open, None, NOW + MIN).unwrap();
    d.move_status(t, Status::WaitingOnVendor, None, NOW + 2 * MIN).unwrap();
    let due = |d: &Desk| d.ticket(t).unwrap().resolution_due_at;
    assert_eq!(due(&d), None, "waiting on a vendor pauses by default");
    assert_eq!(d.sla_pause().unwrap(), SlaPause::default());
    d.set_sla_pause(&SlaPause { statuses: vec![Status::WaitingOnClient] }).unwrap();
    assert!(due(&d).is_some(), "now vendor time counts: a running deadline");
    assert!(d.set_sla_pause(&SlaPause { statuses: vec![Status::New] }).unwrap_err().contains("New always runs"));
}

#[test]
fn layout33_file_gets_the_escalation_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..32] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=33;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout33-backup").exists());
    assert_eq!(d.sla_pause().unwrap(), SlaPause::default());
    assert!(d.board_managers().unwrap().iter().all(|m| m.manager_id.is_none()));
}

#[test]
fn the_sample_escalates_late_tickets_to_jamie() {
    // Made at several hours of the week (Projects works office hours): always a handful.
    for later in [8 * 3600, 3 * 86_400 + 5 * 3600, 5 * 86_400 + 2 * 3600] {
        let mut d = Desk::open_in_memory().unwrap();
        d.seed_demo(5000, NOW + later).unwrap();
        let n = d.escalate_due(NOW + later).unwrap();
        let jamie = d.unseen_escalations(2).unwrap();
        assert!(n > 0 && (1..=15).contains(&jamie), "{jamie} of {n} escalations for Jamie, made {later} s later");
    }
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(5000, NOW).unwrap();
    let m = d.board_managers().unwrap();
    let n = d.escalate_due(NOW).unwrap();
    let late: i64 = d.conn.query_row("SELECT COUNT(*) FROM tickets WHERE status NOT IN ('resolved','closed') AND (response_due_at < ?1 OR resolution_due_at < ?1)", [NOW], |r| r.get(0)).unwrap();
    assert!(n > 0 && d.unseen_escalations(2).unwrap() > 0, "{n} escalations, {late} late tickets, managers {m:?}");
    // #62: a handful, not hundreds: Jamie manages the small Projects board.
    let jamie = d.unseen_escalations(2).unwrap();
    assert!(jamie <= 15, "{jamie} escalations for Jamie in the sample");
    assert_eq!(m.iter().find(|x| x.manager_id.is_some()).map(|x| x.board_id), Some(2));
    // Nobody in the sample has an address and the board has none: the sample never emails.
    assert!(d.mail_log(500).unwrap().iter().all(|x| x.kind != MailKind::Escalation));
}

fn mail_on(d: &mut Desk) {
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, username: String::new(), from_address: "help@example.com".into(), from_name: "Help".into(), reply_to: String::new() }, None).unwrap();
}

/// #62: the escalation email goes to the manager's own address, else the board's escalation
/// email, else nowhere (said on the escalation); the send log calls it an Escalation.
#[test]
fn escalation_email_goes_to_the_managers_own_address_then_the_boards() {
    let (mut d, boss, board, _t) = setup();
    mail_on(&mut d);
    let admin = d.add_tech("Avery Admin").unwrap();
    d.conn.execute("INSERT INTO user_roles(user_id, role_id) VALUES (?1, ?2)", params![admin, ADMIN_ROLE]).unwrap();
    assert!(d.set_own_email(boss, "not an address", NOW).is_err());
    assert!(d.set_user_email(boss, admin, "x@example.com", NOW).is_err(), "needs manage users");
    d.set_board_manager(&BoardManager { board_id: board, manager_id: Some(boss), email: "desk@example.com".into() }).unwrap();
    d.set_own_email(boss, " jamie@example.com ", NOW).unwrap();
    assert_eq!(d.user_email(boss).unwrap(), "jamie@example.com");
    assert_eq!(d.users().unwrap().iter().find(|u| u.id == boss).unwrap().email, "jamie@example.com");
    d.escalate_due(NOW + 70 * MIN).unwrap();
    let log = d.mail_log(50).unwrap();
    assert_eq!((log.len(), log[0].to.as_str(), log[0].kind), (1, "jamie@example.com", MailKind::Escalation));
    // The manager has no address now: the board's escalation email.
    d.set_user_email(admin, boss, "", NOW).unwrap();
    d.escalate_due(NOW + 95 * MIN).unwrap();
    let log = d.mail_log(50).unwrap();
    assert_eq!((log.len(), log[0].to.as_str(), log[0].kind), (2, "desk@example.com", MailKind::Escalation));
    // Neither: recorded, nothing emailed, and the escalation says why.
    d.set_board_manager(&BoardManager { board_id: board, manager_id: Some(boss), email: String::new() }).unwrap();
    d.escalate_due(NOW + 115 * MIN).unwrap();
    assert_eq!(d.mail_log(50).unwrap().len(), 2);
    assert!(d.my_escalations(boss).unwrap()[0].note.contains("neither the manager nor the board"));
}

/// #62: a layout-35 file refuses the kind escalation; opened, it is backed up first, its send log
/// and people are intact, every kind is accepted, an unknown kind is still refused, and people
/// have an (empty) email address.
#[test]
fn layout35_file_gets_people_emails_and_the_escalation_kind() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..34] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=35;").unwrap();
        tx.execute("INSERT INTO techs(name, username) VALUES ('Pat', 'pat')", []).unwrap();
        tx.execute("INSERT INTO mail_log(kind, to_address, subject, body, next_try_at, created_at) VALUES ('reminder','a@example.com','Old','x',0,0)", []).unwrap();
        assert!(tx.execute("INSERT INTO mail_log(kind, to_address, subject, body, next_try_at, created_at) VALUES ('escalation','a@example.com','New','x',0,0)", []).is_err());
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout35-backup").exists());
    let ok: String = d.conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(ok, "ok");
    assert_eq!(d.mail_log(10).unwrap().iter().map(|m| (m.kind, m.subject.clone())).collect::<Vec<_>>(), vec![(MailKind::Reminder, "Old".to_string())]);
    for k in ["invoice", "reply", "reminder", "test", "escalation"] {
        d.conn.execute("INSERT INTO mail_log(kind, to_address, subject, body, next_try_at, created_at) VALUES (?1,'a@example.com','k','x',0,0)", [k]).unwrap();
    }
    assert!(d.conn.execute("INSERT INTO mail_log(kind, to_address, subject, body, next_try_at, created_at) VALUES ('other','a@example.com','k','x',0,0)", []).is_err());
    assert!(d.conn.execute("UPDATE mail_log SET subject='changed'", []).is_err(), "the send log's triggers stay");
    let pat = d.users().unwrap().into_iter().find(|u| u.username == "pat").unwrap();
    assert_eq!(pat.email, "");
    d.set_own_email(pat.id, "pat@example.com", NOW).unwrap();
}
