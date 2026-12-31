//! Reports (#36): each list equals its source rows, and each figure equals its list.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC (05:38 in New York)

fn day(s: &str) -> NaiveDate {
    parse_date(s).unwrap()
}

fn fig(v: &ReportView, id: &str) -> String {
    v.figures.iter().find(|f| f.id == id).unwrap_or_else(|| panic!("no figure {id}")).value.clone()
}

fn tab<'a>(v: &'a ReportView, id: &str) -> &'a ReportTable {
    v.tables.iter().find(|t| t.id == id).unwrap_or_else(|| panic!("no table {id}"))
}

fn count(d: &Desk, sql: &str, a: Ts, b: Ts) -> i64 {
    d.conn.query_row(sql, params![a, b], |r| r.get(0)).unwrap()
}

fn sample() -> Desk {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(5000, NOW).unwrap();
    d
}

/// A small hand-made file: three tickets, one resolved in the range, one made before it; time.
#[test]
fn a_hand_made_file_reports_exactly_its_rows() {
    let mut d = Desk::open_in_memory().unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    let robin = d.add_tech("Robin").unwrap();
    let nt = |title: &str| NewTicket { client_id: c, contact_id: None, title: title.into(), priority_id: None, assign: Assign::default(), description: String::new(), board_id: None, category_id: None };
    let before = d.create_ticket(&nt("Before the range"), None, NOW - 40 * 86_400).unwrap();
    let a = d.create_ticket(&nt("Printer"), None, NOW - 3 * 86_400).unwrap();
    let _b = d.create_ticket(&nt("VPN"), None, NOW - 86_400).unwrap();
    d.resolve_and_close(before, None, "Fixed", NOW - 2 * 86_400).unwrap();
    d.log_time(a, robin, 90, Some(true), "remote", Some(1), NOW - 2 * 86_400).unwrap();
    d.log_time(a, robin, 30, Some(false), "admin", Some(4), NOW - 2 * 86_400 + 7200).unwrap();
    let (f, t) = (day("2026-12-01"), day("2026-12-14"));
    let data = d.report_tickets(f, t).unwrap();
    assert_eq!(data.opened.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), vec!["Printer", "VPN"]);
    assert_eq!(data.finished.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), vec!["Before the range"]);
    let v = tickets_view(&data, f, t, NOW, &|_| String::new());
    assert_eq!((fig(&v, "opened"), fig(&v, "finished"), fig(&v, "active")), ("2".into(), "1".into(), "2".into()));
    assert_eq!(tab(&v, "by_board").total.as_ref().unwrap(), &vec!["Total", "2", "1"]);
    let time = d.report_time(f, t, NOW).unwrap();
    assert_eq!(time.iter().map(|x| (x.minutes, x.billable)).collect::<Vec<_>>(), vec![(90, true), (30, false)]);
    let u = utilisation_view(&time, f, t, &|_| String::new());
    assert_eq!((fig(&u, "billable"), fig(&u, "non_billable"), fig(&u, "share")), ("1h 30m".into(), "0h 30m".into(), "75%".into()));
    // A day before the tickets: nothing.
    let none = d.report_tickets(day("2026-11-01"), day("2026-11-02")).unwrap();
    assert!(none.opened.is_empty() && none.finished.is_empty());
    let sla = d.report_sla(f, t, NOW).unwrap();
    assert_eq!(sla.len(), 2);
}

/// On the sample (last 30 days and this year), every list equals its source rows in SQL and
/// every figure and total equals its list.
#[test]
fn every_report_figure_equals_its_list_on_the_sample() {
    let d = sample();
    for (f, t) in [(day("2026-11-15"), day("2026-12-14")), (day("2026-01-01"), day("2026-12-14")), (day("2026-12-14"), day("2026-12-14"))] {
        let (a, b) = d.report_bounds(f, t).unwrap();
        // Tickets.
        let data = d.report_tickets(f, t).unwrap();
        assert_eq!(data.opened.len() as i64, count(&d, "SELECT COUNT(*) FROM tickets WHERE created_at >= ?1 AND created_at < ?2", a, b));
        assert_eq!(data.finished.len() as i64, count(&d, "SELECT COUNT(DISTINCT ticket_id) FROM status_changes WHERE to_status IN ('resolved','closed') AND at >= ?1 AND at < ?2", a, b));
        let v = tickets_view(&data, f, t, NOW, &|_| String::new());
        assert_eq!(fig(&v, "opened"), data.opened.len().to_string());
        assert_eq!(fig(&v, "finished"), data.finished.len().to_string());
        for g in ["by_board", "by_client", "by_tech"] {
            let tb = tab(&v, g);
            let sum = |i: usize| tb.rows.iter().map(|r| r[i].parse::<i64>().unwrap()).sum::<i64>();
            assert_eq!((sum(1), sum(2)), (data.opened.len() as i64, data.finished.len() as i64), "{g}");
            assert_eq!(tb.total.as_ref().unwrap()[1], data.opened.len().to_string());
        }
        let age = tab(&v, "ageing");
        assert_eq!(age.rows.iter().map(|r| r[1].parse::<i64>().unwrap()).sum::<i64>().to_string(), fig(&v, "active"));
        // SLA.
        let rows = d.report_sla(f, t, NOW).unwrap();
        assert_eq!(rows.len(), data.opened.len());
        let s = sla_view(&rows, &d.priority_defs().unwrap(), f, t, &|_| String::new());
        let (m, br, _) = sla_counts(&rows, false);
        assert_eq!(fig(&s, "response_met"), report_percent(m, m + br).map(|x| format!("{x}%")).unwrap_or("No finished clocks".into()));
        let clocks = tab(&s, "clocks");
        assert_eq!(clocks.rows[0][1..4].iter().map(|x| x.parse::<i64>().unwrap()).sum::<i64>(), rows.len() as i64);
        let prio = tab(&s, "by_priority");
        assert_eq!(prio.rows.iter().map(|r| r[1].parse::<i64>().unwrap()).sum::<i64>(), rows.len() as i64);
        assert_eq!(prio.rows.iter().map(|r| r[2].parse::<i64>().unwrap()).sum::<i64>(), br);
        // Utilisation.
        let time = d.report_time(f, t, NOW).unwrap();
        assert_eq!(time.len() as i64, count(&d, "SELECT COUNT(*) FROM time_entries WHERE started_at >= ?1 AND started_at < ?2", a, b));
        let minutes: i64 = d.conn.query_row("SELECT COALESCE(SUM(MAX((COALESCE(ended_at, ?3) - started_at + 59) / 60, 0)), 0) FROM time_entries WHERE started_at >= ?1 AND started_at < ?2", params![a, b, NOW], |r| r.get(0)).unwrap();
        let per = time_by_tech(&time);
        assert_eq!(per.iter().map(|x| x.billable + x.non_billable).sum::<i64>(), minutes);
        let u = utilisation_view(&time, f, t, &|_| String::new());
        assert_eq!(fig(&u, "total"), hours_text(minutes));
        // Revenue.
        let rev = d.report_revenue(f, t).unwrap();
        let (ft, tt) = (date_text(f), date_text(t));
        let q = |sql: &str| -> i64 { d.conn.query_row(sql, params![ft, tt], |r| r.get(0)).unwrap() };
        let invoiced = q("SELECT COALESCE(SUM(l.amount + l.tax), 0) FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE i.state = 'finalized' AND i.issued_on BETWEEN ?1 AND ?2");
        let before_tax = q("SELECT COALESCE(SUM(l.amount), 0) FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE i.state = 'finalized' AND i.issued_on BETWEEN ?1 AND ?2");
        let credited = q("SELECT COALESCE(SUM(amount), 0) FROM credit_notes WHERE issued_on BETWEEN ?1 AND ?2");
        let collected = q("SELECT COALESCE(SUM(amount), 0) FROM payments WHERE received_on BETWEEN ?1 AND ?2");
        assert_eq!(rev.invoices.len() as i64, q("SELECT COUNT(*) FROM invoices WHERE state = 'finalized' AND issued_on BETWEEN ?1 AND ?2"));
        let tot = revenue_totals(&rev);
        assert_eq!((tot.before_tax + tot.tax, tot.credited, tot.collected), (invoiced, credited, collected));
        assert_eq!(rev.lines.iter().map(|l| l.amount).sum::<Cents>(), before_tax, "by service adds up to the invoices before tax");
        let byc = money_by_client(&rev);
        assert_eq!(byc.iter().map(|c| c.invoiced).sum::<Cents>(), invoiced);
        assert_eq!(byc.iter().map(|c| c.collected).sum::<Cents>(), collected);
        let rv = revenue_view(&rev, f, t);
        assert_eq!((fig(&rv, "invoiced"), fig(&rv, "collected")), (fmt_money(invoiced), fmt_money(collected)));
        if t == day("2026-12-14") {
            assert_eq!(tot.mrr, d.dashboard_money(NOW).unwrap().mrr, "MRR on the last day equals the dashboard's today");
        }
    }
}

/// The sample has something in each report over the last 30 days, and by-service names what
/// the lines bill (services and charge items, not only "Other lines").
#[test]
fn the_sample_fills_every_report() {
    let d = sample();
    let (f, t) = (day("2026-11-15"), day("2026-12-14"));
    let data = d.report_tickets(f, t).unwrap();
    assert!(!data.opened.is_empty() && !data.finished.is_empty());
    assert!(!d.report_time(f, t, NOW).unwrap().is_empty());
    let rev = d.report_revenue(day("2026-01-01"), t).unwrap();
    assert!(!rev.invoices.is_empty() && !rev.payments.is_empty() && !rev.recurring.is_empty());
    let items = money_by_item(&rev);
    assert!(items.iter().any(|(n, _)| n == "Managed workstation"), "{items:?}");
    let lines = d.line_items(day("2026-01-01"), t).unwrap();
    assert!(lines.iter().any(|l| matches!(l.item, LineItemRef::Service(_))));
}

#[test]
fn layout36_file_gives_managers_and_finance_reports() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..35] {
            step(&tx).unwrap();
        }
        // An older file's roles never had the area.
        tx.execute("DELETE FROM role_grants WHERE permission = 'reports.view'", []).ok();
        tx.execute_batch("PRAGMA user_version=36;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout36-backup").exists());
    let has = |role: Id| -> bool { d.conn.query_row("SELECT EXISTS (SELECT 1 FROM role_grants WHERE role_id = ?1 AND permission = 'reports.view' AND granted = 1)", [role], |r| r.get(0)).unwrap() };
    assert!(has(2) && has(4) && !has(3));
}
