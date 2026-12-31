//! Prepaid hour blocks (#32).

use super::tests_charges::{fix, four_items, item, NOW};
use super::*;

const DAY: Ts = 86_400;

#[test]
fn hours_are_sold_drawn_by_contract_labour_and_given_back() {
    let mut f = fix();
    let (labor, _, contract, _) = four_items(&f.d);
    let d = &mut f.d;
    let block = d.add_charge_item(&item("Prepaid hours", ChargeCategory::PrepayHours, ChargeUnit::Hour, 4_500, 11_500, false, false)).unwrap();
    assert_eq!(d.prepaid_left(f.bolt).unwrap(), 0);
    // Sell Bolt a 10-hour block: a billable charge, and 600 minutes in the ledger.
    let sale = d.add_charge(&NewCharge { client_id: Some(f.bolt), item_id: block, quantity: Some(600), ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert_eq!((d.charge(sale).unwrap().amount, d.prepaid_left(f.bolt).unwrap()), (115_000, 600));
    // Contract labour draws them; plain Labor does not.
    let c1 = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: contract, quantity: Some(90), ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert_eq!((d.charge(c1).unwrap().billing, d.charge(c1).unwrap().amount), (ChargeBilling::Prepaid, 0));
    d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: labor, quantity: Some(30), ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert_eq!(d.prepaid_left(f.bolt).unwrap(), 510);
    // Running out part way: the rest is billed.
    let big = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: contract, quantity: Some(540), ..Default::default() }, Some(f.tech), NOW).unwrap();
    let b = d.charge(big).unwrap();
    assert_eq!((b.billing, b.prepaid_minutes, b.amount, d.prepaid_left(f.bolt).unwrap()), (ChargeBilling::Billable, 510, 6_250, 0), "30 min over at $125/h");
    // The block cannot be taken back while hours from it are used; returning the use frees it.
    assert!(d.remove_charge(sale, None, NOW).unwrap_err().contains("already used"));
    d.remove_charge(big, None, NOW).unwrap();
    d.remove_charge(c1, None, NOW).unwrap();
    assert_eq!(d.prepaid_left(f.bolt).unwrap(), 600);
    d.remove_charge(sale, None, NOW).unwrap();
    assert_eq!(d.prepaid_left(f.bolt).unwrap(), 0);
    let kinds: Vec<PrepaidKind> = d.prepaid_ledger(f.bolt).unwrap().iter().map(|x| x.kind).collect();
    assert_eq!(kinds, vec![PrepaidKind::Purchase, PrepaidKind::Draw, PrepaidKind::Draw, PrepaidKind::Return, PrepaidKind::Return, PrepaidKind::Cancel]);
    // The ledger is history and never below zero, even past the Desk.
    assert!(d.conn.execute("DELETE FROM prepaid_ledger", []).is_err());
    assert!(d.conn.execute("INSERT INTO prepaid_ledger(client_id, at, on_date, minutes, kind) VALUES (?1, 0, '2026-12-14', -5, 'draw')", [f.bolt]).is_err());
    // A Prepay hours item counted each is refused in the catalog already.
    assert!(d.add_charge_item(&item("Hours pack", ChargeCategory::PrepayHours, ChargeUnit::Each, 0, 100, false, false)).unwrap_err().contains("sold by the hour"));
}

#[test]
fn a_recurring_run_tops_up_and_bills_the_top_up_once() {
    let mut f = fix();
    four_items(&f.d);
    let d = &mut f.d;
    d.set_company(&Company { name: "Example IT".into(), ..Company::default() }).unwrap();
    d.add_charge_item(&item("Prepaid hours", ChargeCategory::PrepayHours, ChargeUnit::Hour, 4_500, 11_500, false, false)).unwrap();
    let plan = RecurringPlan { enabled: true, prepaid_top_up_minutes: 300, ..RecurringPlan::new(f.bolt, "2026-12-01") };
    d.save_recurring_plan(&plan).unwrap();
    let runs = d.run_recurring_due(NOW).unwrap();
    assert!(runs[0].notes.contains("Prepaid hours topped up by 5h"), "{}", runs[0].notes);
    let inv = d.invoice(runs[0].invoice_id.unwrap()).unwrap();
    assert_eq!(inv.lines.iter().map(|l| l.amount).collect::<Vec<_>>(), vec![57_500], "the top-up is billed on the run's invoice");
    assert_eq!(d.prepaid_left(f.bolt).unwrap(), 300);
    assert!(d.run_recurring_due(NOW + DAY).unwrap().is_empty());
    assert_eq!(d.prepaid_left(f.bolt).unwrap(), 300, "topped up once a period");
    assert_eq!(d.prepaid_ledger(f.bolt).unwrap()[0].kind, PrepaidKind::TopUp);
}

#[test]
fn balance_statement_and_alerts() {
    let mut f = fix();
    let (_, _, contract, _) = four_items(&f.d);
    let d = &mut f.d;
    let block = d.add_charge_item(&item("Prepaid hours", ChargeCategory::PrepayHours, ChargeUnit::Hour, 4_500, 11_500, false, false)).unwrap();
    assert!(d.prepaid_summary(f.bolt).unwrap().is_none(), "no ledger, no panel");
    d.add_charge(&NewCharge { client_id: Some(f.bolt), item_id: block, quantity: Some(600), ..Default::default() }, None, NOW - 40 * DAY).unwrap();
    d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: contract, quantity: Some(500), ..Default::default() }, None, NOW).unwrap();
    let (left, statement, alert) = d.prepaid_summary(f.bolt).unwrap().unwrap();
    assert_eq!((left, alert), (100, Some(PrepaidAlert::Low)));
    assert_eq!(statement.iter().map(|r| (r.bought, r.used)).collect::<Vec<_>>(), vec![(600, 0), (0, 500)]);
    assert_eq!(d.prepaid_alerts().unwrap(), vec![(f.bolt, PrepaidAlert::Low, 100)]);
}

#[test]
fn sample_data_has_a_prepaid_client_with_a_statement() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let ids: Vec<Id> = {
        let mut st = d.conn.prepare("SELECT DISTINCT client_id FROM prepaid_ledger").unwrap();
        let v = st.query_map([], |r| r.get(0)).unwrap().collect::<Result<Vec<Id>, _>>().unwrap();
        v
    };
    assert!(!ids.is_empty());
    let (left, statement, _) = d.prepaid_summary(ids[0]).unwrap().unwrap();
    assert!(left > 0 && statement.len() >= 2, "{left} {statement:?}");
}
