//! Recurring tickets (#53).

use super::tests_charges::NOW;
use super::*;

const DAY: Ts = 86_400;

fn plan(d: &Desk, client: Id, repeat: Repeat, day: u32, start: &str) -> RecurringTicket {
    let board = d.boards().unwrap()[0].id;
    RecurringTicket {
        id: 0,
        client_id: client,
        title: "Monthly patching".into(),
        description: "Patch the servers and reboot after hours.".into(),
        board_id: Some(board),
        category_id: None,
        priority_id: Some(Priority::High.builtin_id()),
        assignee_id: Some(d.techs().unwrap()[0].id),
        repeat,
        day,
        start_on: start.into(),
        enabled: true,
        checklist_id: None,
    }
}

fn opened(d: &Desk, id: Id) -> Vec<Id> {
    d.recurring_ticket_runs(id).unwrap().iter().filter_map(|r| r.ticket_id).collect()
}

#[test]
fn a_schedule_opens_its_ticket_on_the_day_once() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(50, NOW).unwrap();
    let client = d.list_clients("").unwrap()[0].id;
    // NOW is Dec 14, 2026 (New York). Monthly on the 14th from Dec 1.
    let id = d.save_recurring_ticket(&plan(&d, client, Repeat::Monthly, 14, "2026-12-01")).unwrap();
    let before = d.recurring_ticket_runs(id).unwrap().len();
    assert_eq!(before, 0);
    let made = d.run_recurring_tickets_due(NOW).unwrap();
    assert_eq!(made.len(), 1);
    let t = d.ticket(made[0]).unwrap();
    assert_eq!((t.title.as_str(), t.client_id, t.priority_id), ("Monthly patching", client, Priority::High.builtin_id()));
    assert_eq!(t.assignee_id, Some(d.techs().unwrap()[0].id));
    let first: String = d.conn.query_row("SELECT body FROM notes WHERE ticket_id=?1 ORDER BY id LIMIT 1", [made[0]], |r| r.get(0)).unwrap();
    assert!(first.contains("Patch the servers"), "the description is the first note");
    // Once: the next beats, and the rest of the month, open nothing.
    assert!(d.run_recurring_tickets_due(NOW + 30).unwrap().is_empty());
    assert!(d.run_recurring_tickets_due(NOW + 10 * DAY).unwrap().is_empty());
    // January 14th opens the next.
    d.run_recurring_tickets_due(NOW + 31 * DAY).unwrap();
    assert_eq!(opened(&d, id).len(), 2);
    // Runs are history.
    assert!(d.conn.execute("DELETE FROM recurring_ticket_runs", []).is_err());
    assert!(d.conn.execute("INSERT INTO recurring_ticket_runs(recurring_id, occurs_on, at) VALUES (?1, '2026-12-14', 0)", [id]).is_err(), "once per occurrence");
}

#[test]
fn a_server_that_was_off_opens_only_the_latest_and_records_the_rest() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(50, NOW).unwrap();
    let client = d.list_clients("").unwrap()[1].id;
    // Weekly on Mondays from Nov 1: Nov 2 ... Dec 14 are all due on first sight.
    let id = d.save_recurring_ticket(&plan(&d, client, Repeat::Weekly, 1, "2026-11-01")).unwrap();
    assert_eq!(d.run_recurring_tickets_due(NOW).unwrap().len(), 1);
    let runs = d.recurring_ticket_runs(id).unwrap();
    assert_eq!(runs[0].occurs_on, "2026-12-14");
    assert!(runs[0].note.starts_with("Opened T-"));
    assert_eq!(runs.len(), 7, "six Mondays skipped and recorded");
    assert!(runs[1..].iter().all(|r| r.ticket_id.is_none() && r.note.starts_with("Skipped")));
    // Turned off: nothing; deleted: gone from the list, its tickets stay.
    let mut r = d.recurring_ticket(id).unwrap();
    r.enabled = false;
    d.save_recurring_ticket(&r).unwrap();
    assert!(d.run_recurring_tickets_due(NOW + 7 * DAY).unwrap().is_empty());
    let t = opened(&d, id)[0];
    d.delete_recurring_ticket(id).unwrap();
    assert!(d.recurring_tickets(Some(client)).unwrap().iter().all(|x| x.id != id));
    assert!(d.ticket(t).is_ok());
}

#[test]
fn checks_are_kept_and_layout26_roles_get_ticket_setup() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(50, NOW).unwrap();
    let client = d.list_clients("").unwrap()[0].id;
    let mut p = plan(&d, client, Repeat::Monthly, 31, "2026-12-01");
    assert!(d.save_recurring_ticket(&p).unwrap_err().contains("1 to 28"));
    p.day = 1;
    p.assignee_id = Some(9_999);
    assert!(d.save_recurring_ticket(&p).unwrap_err().contains("not a tech"));
    p.assignee_id = None;
    let id = d.save_recurring_ticket(&p).unwrap();
    let mut moved = d.recurring_ticket(id).unwrap();
    moved.client_id = d.list_clients("").unwrap()[1].id;
    assert!(d.save_recurring_ticket(&moved).unwrap_err().contains("stays with its client"));
    assert!(d.recurring_tickets(None).unwrap().len() >= 3, "the sample has recurring tickets");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..25] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=26;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout26-backup").exists());
    let perms = |role: Id| -> Vec<String> {
        let mut st = d.conn.prepare("SELECT permission FROM role_grants WHERE role_id=?1 AND permission LIKE 'ticket_setup.%' ORDER BY permission").unwrap();
        let v = st.query_map([role], |r| r.get(0)).unwrap().collect::<Result<Vec<String>, _>>().unwrap();
        v
    };
    assert_eq!(perms(2).len(), 4, "Manager");
    assert_eq!(perms(3), vec!["ticket_setup.view"], "Technician");
    assert!(perms(4).is_empty(), "Finance");
}
