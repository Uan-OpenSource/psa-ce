//! Cost rate per tech and profit (#81): rates kept by date, time with a cost, and the profit
//! figures, each equal to its list and to SQL; a layout 66 file upgraded; the sample has rates.

use super::tests_charges::{fix, four_items, DAY, NOW};
use super::*;

const REMOTE: Id = 1;

fn day(s: &str) -> NaiveDate {
    parse_date(s).unwrap()
}

fn fig(v: &ReportView, id: &str) -> String {
    v.figures.iter().find(|f| f.id == id).unwrap_or_else(|| panic!("no figure {id}")).value.clone()
}

fn tab<'a>(v: &'a ReportView, id: &str) -> &'a ReportTable {
    v.tables.iter().find(|t| t.id == id).unwrap_or_else(|| panic!("no table {id}"))
}

#[test]
fn a_rate_is_kept_by_date_set_once_and_never_edited() {
    let mut f = fix();
    let tech = f.tech;
    let d = &mut f.d;
    assert!(d.cost_rates(None).unwrap().is_empty(), "no rate until one is set");
    d.set_cost_rate(tech, "2026-01-01", 6_000, Some(tech), NOW).unwrap();
    d.set_cost_rate(tech, "2026-12-13", 9_000, Some(tech), NOW + 1).unwrap();
    let r = d.cost_rates(Some(tech)).unwrap();
    assert_eq!(r.iter().map(|x| (x.from.as_str(), x.rate, x.rate_text.as_str())).collect::<Vec<_>>(), vec![("2026-01-01", 6_000, "$60.00"), ("2026-12-13", 9_000, "$90.00")]);
    assert_eq!(r[0].set_by.as_deref(), Some("Avery"));
    assert!(d.set_cost_rate(tech, "2026-12-13", 9_500, None, NOW).unwrap_err().contains("already has a cost rate from 2026-12-13"));
    assert!(d.set_cost_rate(tech, "2026-12-14", -1, None, NOW).unwrap_err().contains("Keep the cost rate"));
    assert!(d.set_cost_rate(tech, "December", 1, None, NOW).unwrap_err().starts_with("From:"));
    assert!(d.set_cost_rate(999, "2026-12-14", 1, None, NOW).unwrap_err().contains("does not exist"));
    assert!(d.conn.execute("UPDATE tech_cost_rates SET rate=1", []).unwrap_err().to_string().contains("history is kept"));
    assert!(d.conn.execute("DELETE FROM tech_cost_rates", []).unwrap_err().to_string().contains("history is kept"));
    assert_eq!(d.cost_rates(None).unwrap().len(), 2);
}

/// Bolt: a Labor charge for an hour (Avery) and two trip charges; Acme: a contract line billing
/// 90 minutes of Avery's and 30 of Blair's, who has no rate. Avery's rate goes up on Dec 13.
fn profit_fix() -> super::tests_charges::Fix {
    let mut f = fix();
    let (labor, _, _, trip) = four_items(&f.d);
    let blair = f.d.add_tech("Blair").unwrap();
    let (tech, t_acme, t_bolt) = (f.tech, f.t_acme, f.t_bolt);
    let d = &mut f.d;
    d.set_company(&Company { name: "Example IT".into(), ..Company::default() }).unwrap();
    d.set_cost_rate(tech, "2026-01-01", 6_000, Some(tech), NOW).unwrap();
    d.set_cost_rate(tech, "2026-12-13", 9_000, Some(tech), NOW).unwrap();
    d.log_time(t_bolt, tech, 60, None, "remote", Some(REMOTE), NOW - DAY).unwrap();
    d.log_time(t_acme, tech, 90, None, "remote", Some(REMOTE), NOW - 4 * DAY).unwrap();
    d.log_time(t_acme, blair, 30, None, "remote", Some(REMOTE), NOW - 4 * DAY).unwrap();
    let entry = |d: &Desk, ticket: Id, who: Id| -> Id { d.conn.query_row("SELECT id FROM time_entries WHERE ticket_id=?1 AND tech_id=?2 ORDER BY id DESC LIMIT 1", params![ticket, who], |r| r.get(0)).unwrap() };
    let e_bolt = entry(d, t_bolt, tech);
    let (e_a1, e_a2) = (entry(d, t_acme, tech), entry(d, t_acme, blair));
    let c1 = d.add_charge(&NewCharge { ticket_id: Some(t_bolt), item_id: labor, time_entry_id: Some(e_bolt), ..Default::default() }, Some(tech), NOW).unwrap();
    let c2 = d.add_charge(&NewCharge { ticket_id: Some(t_bolt), item_id: trip, quantity: Some(2), ..Default::default() }, Some(tech), NOW).unwrap();
    // Bolt's invoice: one line for the time charge, one for the trips.
    let bolt = f.bolt;
    let d = &mut f.d;
    d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at) VALUES (?1,'2026-12-01','2026-12-31',0)", [bolt]).unwrap();
    let inv = d.conn.last_insert_rowid();
    let line = |amount: Cents, charge: Id| -> Id {
        d.conn.execute("INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (?1,'manual','x',1,?2,?2,0,0)", params![inv, amount]).unwrap();
        let l = d.conn.last_insert_rowid();
        d.conn.execute("INSERT INTO invoice_charges(charge_id, invoice_line_id) VALUES (?1,?2)", params![charge, l]).unwrap();
        l
    };
    line(12_500, c1);
    line(17_000, c2);
    d.finalize_invoice(inv, NOW).unwrap();
    // Acme's invoice: the contract's hourly line bills both people's time.
    let acme = f.acme;
    let d = &mut f.d;
    d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at) VALUES (?1,'2026-12-01','2026-12-31',0)", [acme]).unwrap();
    let inv2 = d.conn.last_insert_rowid();
    let cl: Id = d.conn.query_row("SELECT id FROM contract_lines LIMIT 1", [], |r| r.get(0)).unwrap();
    d.conn.execute("INSERT INTO invoice_lines(invoice_id, kind, description, contract_line_id, quantity, unit_price, amount, taxable, tax) VALUES (?1,'hourly','Remote',?2,2,10000,20000,0,0)", params![inv2, cl]).unwrap();
    let l = d.conn.last_insert_rowid();
    for e in [e_a1, e_a2] {
        d.conn.execute("INSERT INTO invoice_time(time_entry_id, invoice_line_id) VALUES (?1,?2)", params![e, l]).unwrap();
    }
    d.finalize_invoice(inv2, NOW).unwrap();
    f
}

#[test]
fn time_has_a_cost_from_the_rate_on_its_day_and_the_profit_figures_equal_their_lists() {
    let f = profit_fix();
    let d = &f.d;
    let (a, b) = (day("2026-12-01"), day("2026-12-14"));
    let data = d.report_profit(a, b).unwrap();
    let v = profit_view(&data, a, b);
    // Revenue 125 + 170 + 200; product cost 2 trips at $20; labour: Bolt's hour at the new $90,
    // Acme's 90 minutes at the old $60 = $90, Blair's 30 minutes have no rate.
    assert_eq!((fig(&v, "revenue").as_str(), fig(&v, "product_cost").as_str(), fig(&v, "labour_cost").as_str(), fig(&v, "profit").as_str(), fig(&v, "margin").as_str()), ("$495.00", "$40.00", "$180.00", "$275.00", "56%"));
    assert_eq!(fig(&v, "unrated"), "1 entries");
    let lines = &tab(&v, "lines").rows;
    assert_eq!(lines.len(), 3);
    assert_eq!((lines[0][3].as_str(), lines[0][5].as_str(), lines[0][8].as_str()), ("No contract", "No project", "$90.00"), "{lines:?}");
    assert_eq!((lines[1][7].as_str(), lines[1][8].as_str()), ("$40.00", "$0.00"), "the trips' item cost, no labour");
    assert_eq!((lines[2][3].as_str(), lines[2][8].as_str()), ("Care", "$90.00"));
    // Each grouping adds up to the same totals.
    for t in ["by_client", "by_contract", "by_service", "by_project", "lines"] {
        let tb = tab(&v, t);
        let col = tb.columns.iter().position(|c| c == "Revenue").unwrap();
        assert_eq!(tb.total.as_ref().unwrap()[col], "$495.00", "{t}");
        let sum: i64 = tb.rows.iter().map(|r| parse_money_text(&r[col])).sum();
        assert_eq!(sum, 49_500, "{t} rows add up");
    }
    assert_eq!(tab(&v, "by_client").rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), vec!["Acme", "Bolt"]);
    let by_tech = tab(&v, "by_tech");
    assert_eq!(by_tech.rows, vec![vec!["Avery", "2h 30m", "$180.00", "0"], vec!["Blair", "0h 30m", "$0.00", "1"]]);
    assert_eq!(by_tech.total.as_ref().unwrap()[2], fig(&v, "labour_cost"));
    // SQL agrees on the revenue and on the minutes billed.
    let rev: i64 = d.conn.query_row("SELECT SUM(l.amount) FROM invoice_lines l JOIN invoices i ON i.id=l.invoice_id WHERE i.state='finalized' AND i.issued_on BETWEEN '2026-12-01' AND '2026-12-14'", [], |r| r.get(0)).unwrap();
    assert_eq!(rev, 49_500);
    // A range with no invoices is all zeros.
    let none = profit_view(&d.report_profit(day("2026-01-01"), day("2026-01-02")).unwrap(), day("2026-01-01"), day("2026-01-02"));
    assert_eq!((fig(&none, "revenue").as_str(), fig(&none, "margin").as_str()), ("$0.00", "No revenue"));
}

fn parse_money_text(s: &str) -> i64 {
    let neg = s.starts_with('-') || s.starts_with("($");
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    let n: i64 = digits.parse().unwrap_or(0);
    if neg { -n } else { n }
}

#[test]
fn a_rate_set_later_changes_no_figure_for_days_before_it() {
    let mut f = profit_fix();
    let tech = f.tech;
    let (a, b) = (day("2026-12-01"), day("2026-12-14"));
    let before = fig(&profit_view(&f.d.report_profit(a, b).unwrap(), a, b), "labour_cost");
    f.d.set_cost_rate(tech, "2026-12-14", 20_000, None, NOW).unwrap();
    let after = fig(&profit_view(&f.d.report_profit(a, b).unwrap(), a, b), "labour_cost");
    assert_eq!(before, after, "the time was before the new rate");
    f.d.set_cost_rate(f.d.add_tech("Casey").unwrap(), "2026-01-01", 1_000, None, NOW).unwrap();
    assert_eq!(fig(&profit_view(&f.d.report_profit(a, b).unwrap(), a, b), "labour_cost"), before, "a rate for someone with no billed time changes nothing");
}

#[test]
fn the_sample_has_rates_and_its_profit_equals_its_revenue_lines_and_its_labour_table() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let rates = d.cost_rates(None).unwrap();
    assert!(rates.len() >= 5, "four people and one raise: {}", rates.len());
    let (a, b) = (day("2026-01-01"), day("2026-12-31"));
    let data = d.report_profit(a, b).unwrap();
    let v = profit_view(&data, a, b);
    let revenue: i64 = d.line_items(a, b).unwrap().iter().map(|l| l.amount).sum();
    assert_eq!(data.lines.iter().map(|l| l.revenue).sum::<i64>(), revenue, "the same lines as Reports > Revenue");
    assert!(data.lines.len() > 5 && revenue > 0);
    assert_eq!(data.labour.iter().map(|l| l.cost).sum::<i64>(), data.lines.iter().map(|l| l.labour_cost).sum::<i64>());
    assert_eq!(data.labour.iter().map(|l| l.minutes).sum::<i64>(), data.lines.iter().map(|l| l.labour_minutes).sum::<i64>());
    assert!(data.lines.iter().any(|l| l.labour_cost > 0), "some billed time has a cost");
    assert_eq!(tab(&v, "lines").rows.len(), data.lines.len());
}

#[test]
fn a_layout_66_file_upgrades_with_a_backup_and_only_managers_and_finance_may_see_costs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..65] {
            step(&tx).unwrap();
        }
        tx.execute_batch("INSERT INTO techs(id, name, username) VALUES (1, 'Avery', 'avery'); PRAGMA user_version=66;").unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout66-backup").exists());
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert!(d.cost_rates(None).unwrap().is_empty());
    let has = |role: Id, p: &str| -> bool { d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE role_id=?1 AND permission=?2", params![role, p], |r| r.get::<_, i64>(0)).unwrap() == 1 };
    for p in ["action.see_costs", "action.set_cost_rates"] {
        assert!(has(2, p) && has(4, p) && !has(3, p), "Manager and Finance, never Technician: {p}");
    }
    d.set_cost_rate(1, "2026-01-01", 5_000, None, 1).unwrap();
    drop(d);
    assert_eq!(Desk::open(&path).unwrap().cost_rates(None).unwrap().len(), 1, "opening again changes nothing");
}
