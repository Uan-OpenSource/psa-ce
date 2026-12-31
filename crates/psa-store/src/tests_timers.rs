//! Active timers (#60).

use super::tests_charges::NOW;
use super::*;

#[test]
fn everyones_timers_are_listed_long_ones_flagged_and_a_stop_is_logged() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let techs = d.techs().unwrap();
    let (lead, a, b) = (techs[0].id, techs[1].id, techs[2].id);
    let before = d.active_timers(NOW).unwrap().len();
    assert!(d.active_timers(NOW).unwrap().iter().any(|t| t.tech == "Skyler Tech" && t.long), "the sample has a long timer");
    let rows = d.list_tickets(&TicketFilter::default(), Sort::default(), 0, 2, NOW).unwrap().rows;
    let wt = Some(d.work_types().unwrap()[0].id);
    d.start_timer(rows[0].id, a, wt, NOW - 9 * 3600).unwrap();
    d.start_timer(rows[1].id, b, wt, NOW - 600).unwrap();
    let list = d.active_timers(NOW).unwrap();
    assert_eq!(list.len(), before + 2);
    let ta = list.iter().find(|t| t.tech_id == a).unwrap();
    let tb = list.iter().find(|t| t.tech_id == b).unwrap();
    assert!(ta.long && !tb.long, "9 hours is over the 8-hour limit");
    assert_eq!((ta.minutes, tb.minutes), (540, 10));
    assert!(!ta.work_type.is_empty() && ta.reference.starts_with("T-"));
    // The limit is a setting.
    assert!(d.set_long_timer_hours(0).unwrap_err().contains("1 to 24"));
    d.set_long_timer_hours(10).unwrap();
    assert!(!d.active_timers(NOW).unwrap().iter().find(|t| t.tech_id == a).unwrap().long);
    // Stopping someone else's: a note, the time kept, logged, an internal note on the ticket.
    assert!(d.stop_timer_for(a, Some(lead), " ", NOW).unwrap_err().contains("Say why"));
    assert!(d.stop_timer_for(lead, Some(lead), "x", NOW).unwrap_err().contains("your own"));
    let e = d.stop_timer_for(a, Some(lead), "Left running overnight", NOW).unwrap();
    assert_eq!(e.ended_at, Some(NOW));
    assert!(d.running_timer(a).unwrap().is_none());
    let log = d.timer_stops().unwrap();
    assert_eq!((log[0].tech_id, log[0].stopped_by, log[0].note.as_str()), (a, Some(lead), "Left running overnight"));
    let note: String = d.conn.query_row("SELECT body FROM notes WHERE ticket_id=?1 AND internal=1 ORDER BY id DESC LIMIT 1", [rows[0].id], |r| r.get(0)).unwrap();
    assert!(note.contains("stopped") && note.contains("9h 00m") && note.contains("Left running overnight"), "{note}");
    assert!(d.stop_timer_for(a, Some(lead), "again", NOW).unwrap_err().contains("No timer"));
    assert!(d.conn.execute("DELETE FROM timer_stops", []).is_err());
}

#[test]
fn layout29_manager_gets_manage_timers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..28] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=29;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout29-backup").exists());
    let has = |role: Id| -> i64 { d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE role_id=?1 AND permission='action.manage_timers'", [role], |r| r.get(0)).unwrap() };
    assert_eq!((has(2), has(3), has(4)), (1, 0, 0));
    assert_eq!(d.long_timer_hours().unwrap(), 8);
}
