//! Contract renewals and notice periods (#35).

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
const DAY: Ts = 86_400;

fn contract_on(d: &mut Desk, start: &str, end: Option<&str>) -> (Id, Id) {
    let c = d.add_client("Acme", "555-0100").unwrap();
    let k = d.add_contract(&Contract { id: 0, client_id: c, name: "Care".into(), start_on: start.into(), end_on: end.map(Into::into), currency: String::new(), lines: vec![] }, NOW).unwrap();
    (c, k)
}

#[test]
fn a_renewing_contract_is_listed_and_gets_one_ticket_a_month_before() {
    let mut d = Desk::open_in_memory().unwrap();
    let (c, k) = contract_on(&mut d, "2025-03-01", None);
    assert_eq!(d.renewal_terms(k).unwrap(), RenewalTerms::default());
    assert!(d.upcoming_renewals(NOW).unwrap().is_empty(), "ends on its end date, and it has none");
    assert!(d.set_renewal_terms(k, &RenewalTerms { kind: RenewalKind::Auto, term_months: 0, notice_days: 30 }).unwrap_err().contains("1 to 60"));
    d.set_renewal_terms(k, &RenewalTerms { kind: RenewalKind::Auto, term_months: 12, notice_days: 45 }).unwrap();
    let up = d.upcoming_renewals(NOW).unwrap();
    assert_eq!(up.len(), 1);
    assert_eq!((up[0].renewal_on.as_str(), up[0].notice_by.as_str(), up[0].days_left, up[0].notice_passed, up[0].client_id), ("2027-03-01", "2027-01-15", 77, false, c));
    // Not yet: the ticket opens 30 days before.
    assert!(d.open_renewal_tickets_due(NOW).unwrap().is_empty());
    let feb = NOW + 50 * DAY; // 2027-02-02
    let opened = d.open_renewal_tickets_due(feb).unwrap();
    assert_eq!(opened.len(), 1);
    let t = d.ticket(opened[0]).unwrap();
    assert_eq!((t.client_id, t.title.as_str()), (c, "Contract renewal: Care, renews Mar 1, 2027"));
    assert!(d.open_renewal_tickets_due(feb + DAY).unwrap().is_empty(), "once per renewal date");
    let up = d.upcoming_renewals(feb).unwrap();
    assert!(up[0].ticket.as_deref().is_some_and(|r| r.starts_with("T-")) && up[0].notice_passed, "the notice date passed on Jan 15");
    assert!(d.conn.execute("DELETE FROM renewal_tickets", []).is_err());
    // After the date the next term is a year off: nothing opens late.
    assert!(d.open_renewal_tickets_due(NOW + 79 * DAY).unwrap().is_empty());
    // Recurring invoice runs never open renewal tickets (one place only).
    let before: i64 = d.conn.query_row("SELECT COUNT(*) FROM renewal_tickets", [], |r| r.get(0)).unwrap();
    d.run_recurring_due(feb).unwrap();
    assert_eq!(d.conn.query_row("SELECT COUNT(*) FROM renewal_tickets", [], |r| r.get::<_, i64>(0)).unwrap(), before);
}

#[test]
fn an_ending_contract_is_listed_by_its_end_date_and_a_renewing_one_given_an_end_is_ending() {
    let mut d = Desk::open_in_memory().unwrap();
    let (_, k) = contract_on(&mut d, "2026-01-01", Some("2027-01-31"));
    let up = d.upcoming_renewals(NOW).unwrap();
    assert_eq!((up[0].kind, up[0].renewal_on.as_str(), up[0].days_left), (RenewalKind::Ends, "2027-01-31", 48));
    d.set_renewal_terms(k, &RenewalTerms { kind: RenewalKind::Evergreen, term_months: 12, notice_days: 30 }).unwrap();
    assert!(d.upcoming_renewals(NOW).unwrap().is_empty(), "an evergreen contract given an end date is ending");
}

#[test]
fn the_dashboard_renewals_figure_equals_its_list() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let list = d.upcoming_renewals(NOW).unwrap();
    assert_eq!(d.dashboard_money(NOW).unwrap().renewals, list.len() as i64);
    assert!(list.len() >= 2, "two sample contracts renew automatically");
    assert!(list.iter().all(|r| r.ticket.is_none()), "the sample opens no ticket itself");
    assert!(d.open_renewal_tickets_due(NOW).unwrap().is_empty(), "both are more than 30 days off");
    assert_eq!(d.open_renewal_tickets_due(NOW + 30 * 86_400).unwrap().len(), 2, "a month later both are due");
    let list = d.upcoming_renewals(NOW + 30 * 86_400).unwrap();
    assert_eq!(d.dashboard_money(NOW + 30 * 86_400).unwrap().renewals, list.len() as i64);
    assert!(list.iter().filter(|r| r.ticket.is_some()).count() == 2);
}

#[test]
fn layout32_file_gets_the_renewal_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..31] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=32;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout32-backup").exists());
    assert_eq!(d.conn.query_row("SELECT COUNT(*) FROM renewal_tickets", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}
