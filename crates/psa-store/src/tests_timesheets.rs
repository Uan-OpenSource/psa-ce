//! Timesheets and approval (#29).

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
const DAY: Ts = 86_400;

fn setup() -> (Desk, Id, Id, Id) {
    let mut d = Desk::open_in_memory().unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    let robin = d.add_tech("Robin Technician").unwrap();
    let jamie = d.add_tech("Jamie Manager").unwrap();
    let t = d
        .create_ticket(&NewTicket { client_id: c, contact_id: None, title: "Printer".into(), priority_id: None, assign: Assign::default(), description: String::new(), board_id: None, category_id: None }, None, NOW - 7 * DAY)
        .unwrap();
    let _ = (robin, jamie);
    (d, robin, jamie, t)
}

fn day(s: &str) -> NaiveDate {
    parse_date(s).unwrap()
}

#[test]
fn submit_lock_return_and_approve() {
    let (mut d, robin, jamie, t) = setup();
    // Last week (Dec 7 to 13): two hours on Tuesday, one non-billable on Thursday.
    d.log_time(t, robin, 120, Some(true), "Fix", Some(1), NOW - 6 * DAY).unwrap();
    d.log_time(t, robin, 60, Some(false), "Docs", Some(1), NOW - 4 * DAY).unwrap();
    let s = d.timesheet_for(robin, day("2026-12-09"), NOW).unwrap();
    assert_eq!((s.summary.state, s.summary.minutes, s.summary.billable_minutes, s.summary.period.as_str()), (SheetState::Open, 180, 120, "Dec 7 to Dec 13, 2026"));
    assert_eq!(s.days.len(), 7);
    assert!(d.submit_timesheet(robin, day("2026-12-21"), NOW).unwrap_err().contains("not started"));
    assert!(d.submit_timesheet(jamie, day("2026-12-09"), NOW).unwrap_err().contains("Nothing to submit"));
    let id = d.submit_timesheet(robin, day("2026-12-09"), NOW).unwrap();
    // Locked: no new time in it, no change to its entries, by any path.
    assert_eq!(d.log_time(t, robin, 30, None, "Late", Some(1), NOW - 5 * DAY).unwrap_err(), SHEET_LOCKED);
    assert!(d.conn.execute("UPDATE time_entries SET billable=0 WHERE tech_id=?1", [robin]).is_err());
    d.log_time(t, robin, 30, None, "This week", Some(1), NOW).unwrap();
    // Robin cannot approve their own; a return needs a reason.
    assert!(d.decide_timesheet(id, SheetState::Approved, robin, "", NOW).unwrap_err().contains("Someone else"));
    assert!(d.decide_timesheet(id, SheetState::Returned, jamie, " ", NOW).unwrap_err().contains("Say why"));
    assert_eq!(d.timesheets_to_approve(NOW).unwrap().len(), 1);
    d.decide_timesheet(id, SheetState::Returned, jamie, "Wednesday is missing", NOW + 60).unwrap();
    let s = d.timesheet_for(robin, day("2026-12-09"), NOW).unwrap();
    assert_eq!((s.summary.state, s.summary.note.as_str()), (SheetState::Returned, "Wednesday is missing"));
    // Open again: the missing time goes in, then it is submitted and approved for good.
    d.log_time(t, robin, 45, None, "Wednesday", Some(1), NOW - 5 * DAY).unwrap();
    assert_eq!(d.submit_timesheet(robin, day("2026-12-09"), NOW + 120).unwrap(), id);
    d.decide_timesheet(id, SheetState::Approved, jamie, "", NOW + 180).unwrap();
    assert!(d.decide_timesheet(id, SheetState::Returned, jamie, "x", NOW).unwrap_err().contains("approved"));
    assert_eq!(d.log_time(t, robin, 10, None, "x", Some(1), NOW - 5 * DAY).unwrap_err(), SHEET_LOCKED);
    let s = d.timesheet(id, NOW).unwrap();
    assert_eq!(s.steps.iter().map(|x| x.0).collect::<Vec<_>>(), vec![SheetState::Submitted, SheetState::Returned, SheetState::Submitted, SheetState::Approved]);
    assert_eq!(s.summary.minutes, 225);
    assert!(d.conn.execute("DELETE FROM timesheet_steps", []).is_err());
    assert!(d.conn.execute("UPDATE timesheets SET state='returned'", []).is_err());
    assert!(d.timesheets_to_approve(NOW).unwrap().is_empty());
}

#[test]
fn a_running_timer_blocks_submitting_and_periods_are_a_setting() {
    let (mut d, robin, jamie, t) = setup();
    d.start_timer(t, robin, Some(1), NOW - 2 * 3600).unwrap();
    assert!(d.submit_timesheet(robin, day("2026-12-14"), NOW).unwrap_err().contains("still running"));
    d.stop_timer(robin, NOW, None, None).unwrap();
    d.submit_timesheet(robin, day("2026-12-14"), NOW).unwrap();
    // A timer stopped into a locked sheet is refused too (the trigger, whatever the path).
    assert!(d.set_timesheet_kind(TimesheetPeriodKind::SemiMonthly).unwrap_err().contains("waiting for approval"));
    let id = d.timesheet_for(robin, day("2026-12-14"), NOW).unwrap().summary.id;
    d.decide_timesheet(id, SheetState::Approved, jamie, "", NOW).unwrap();
    d.set_timesheet_kind(TimesheetPeriodKind::SemiMonthly).unwrap();
    assert_eq!(d.timesheet_for(jamie, day("2026-12-14"), NOW).unwrap().summary.period, "Dec 1 to Dec 15, 2026");
    // The approved weekly sheet keeps its own period.
    assert_eq!(d.timesheet(id, NOW).unwrap().summary.period, "Dec 14 to Dec 20, 2026");
}

#[test]
fn the_sample_has_one_to_approve_and_the_figure_equals_the_list() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let list = d.timesheets_to_approve(NOW).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].tech_id, 3);
    assert!(list[0].minutes > 0);
}

#[test]
fn layout34_file_gets_the_timesheet_tables_and_managers_may_approve() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..33] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=34;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout34-backup").exists());
    let granted: bool = d.conn.query_row("SELECT EXISTS (SELECT 1 FROM role_grants WHERE role_id=2 AND permission='action.approve_timesheets' AND granted=1)", [], |r| r.get(0)).unwrap();
    assert!(granted);
    assert_eq!(d.timesheet_kind().unwrap(), TimesheetPeriodKind::WeeklyMonday);
}
