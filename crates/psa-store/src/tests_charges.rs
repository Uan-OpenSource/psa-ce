//! Charge tests (#50): the catalog, charges on tickets, who pays, billing status, the
//! uncharged-time warning, and the schema keeping a charge on one invoice and time charged once.

use super::*;

pub(crate) const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
pub(crate) const DAY: Ts = 86_400;
const REMOTE: Id = 1;
const ONSITE: Id = 2;

pub(crate) fn item(name: &str, category: ChargeCategory, unit: ChargeUnit, cost: Cents, price: Cents, covers: bool, prepaid: bool) -> ChargeItem {
    ChargeItem { id: 0, name: name.into(), category, unit, cost, price, taxable: unit == ChargeUnit::Each, contract_covers: covers, draws_prepaid: prepaid, retired: false }
}

/// Syncro's four: Labor, Rush labor, Contract labor, Trip charge.
pub(crate) fn four_items(d: &Desk) -> (Id, Id, Id, Id) {
    let labor = d.add_charge_item(&item("Labor", ChargeCategory::Labor, ChargeUnit::Hour, 4_500, 12_500, true, false)).unwrap();
    let rush = d.add_charge_item(&item("Rush labor", ChargeCategory::Labor, ChargeUnit::Hour, 4_500, 18_750, false, false)).unwrap();
    let contract = d.add_charge_item(&item("Contract labor", ChargeCategory::Labor, ChargeUnit::Hour, 4_500, 12_500, true, true)).unwrap();
    let trip = d.add_charge_item(&item("Trip charge", ChargeCategory::Other, ChargeUnit::Each, 2_000, 8_500, false, false)).unwrap();
    (labor, rush, contract, trip)
}

/// Two clients: Acme with a contract whose catch-all hourly line covers remote work (onsite not
/// covered), Bolt with none. A ticket each with time logged yesterday.
pub(crate) struct Fix {
    pub d: Desk,
    pub tech: Id,
    pub acme: Id,
    pub bolt: Id,
    pub t_acme: Id,
    pub t_bolt: Id,
}

pub(crate) fn fix() -> Fix {
    let mut d = Desk::open_in_memory().unwrap();
    let tech = d.add_tech("Avery").unwrap();
    let acme = d.add_client("Acme", "").unwrap();
    let bolt = d.add_client("Bolt", "").unwrap();
    let remote = d.add_service(&Service { id: 0, name: "Remote support".into(), kind: ServiceKind::HourlySupport, method: BillingMethod::Hourly, rate: 12_500, taxable: false, retired: false }).unwrap();
    let line = ContractLine { id: 0, service_id: remote, kind: LineKind::Hourly, description: String::new(), rate: 12_500, quantity: 1, work_type_id: Some(REMOTE), nodes: NodeCard::default() };
    d.add_contract(&Contract { id: 0, client_id: acme, name: "Care".into(), start_on: "2026-11-01".into(), end_on: None, currency: String::new(), lines: vec![line] }, NOW).unwrap();
    let t_acme = d.create_ticket(&NewTicket { client_id: acme, title: "Printer".into(), ..Default::default() }, Some(tech), NOW - 5 * DAY).unwrap();
    let t_bolt = d.create_ticket(&NewTicket { client_id: bolt, title: "Laptop".into(), ..Default::default() }, Some(tech), NOW - 5 * DAY).unwrap();
    Fix { d, tech, acme, bolt, t_acme, t_bolt }
}

fn entries(d: &Desk, ticket: Id) -> Vec<Id> {
    let mut st = d.conn.prepare("SELECT id FROM time_entries WHERE ticket_id=?1 ORDER BY id").unwrap();
    let v = st.query_map([ticket], |r| r.get(0)).unwrap().collect::<Result<Vec<Id>, _>>().unwrap();
    v
}

#[test]
fn charge_items_have_cost_and_price_and_refuse_bad_input() {
    let f = fix();
    let d = &f.d;
    assert!(d.charge_items().unwrap().is_empty(), "a new file starts with no charge items");
    let (labor, _, _, trip) = four_items(d);
    assert!(d.add_charge_item(&item("labor", ChargeCategory::Labor, ChargeUnit::Hour, 0, 1, true, false)).unwrap_err().contains("already a charge item"));
    assert!(d.add_charge_item(&item("Dock", ChargeCategory::Hardware, ChargeUnit::Each, 0, 1, true, false)).unwrap_err().contains("Only hourly items"));
    let mut t = d.charge_item(trip).unwrap();
    assert_eq!((t.cost, t.price, margin_percent(t.cost, t.price)), (2_000, 8_500, Some(76)));
    t.price = 9_500;
    d.update_charge_item(&t).unwrap();
    assert_eq!(d.charge_item(trip).unwrap().price, 9_500);
    d.set_charge_item_retired(labor, true).unwrap();
    assert!(d.charge_item(labor).unwrap().retired);
    assert!(d.conn.execute("UPDATE charge_items SET price=-1 WHERE id=?1", [trip]).is_err(), "the table refuses a negative price");
}

#[test]
fn who_pays_is_decided_when_charged_and_kept() {
    let mut f = fix();
    let (labor, rush, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    d.log_time(f.t_acme, f.tech, 60, None, "remote", Some(REMOTE), NOW - DAY).unwrap();
    d.log_time(f.t_acme, f.tech, 30, None, "onsite", Some(ONSITE), NOW - DAY).unwrap();
    d.log_time(f.t_bolt, f.tech, 90, None, "remote", Some(REMOTE), NOW - DAY).unwrap();
    let (a, b) = (entries(d, f.t_acme), entries(d, f.t_bolt));
    // Remote time on Acme: the contract's line covers Labor.
    let c1 = d.add_charge(&NewCharge { ticket_id: Some(f.t_acme), item_id: labor, time_entry_id: Some(a[0]), ..Default::default() }, Some(f.tech), NOW).unwrap();
    let c = d.charge(c1).unwrap();
    assert_eq!((c.billing, c.amount, c.quantity, c.client_id), (ChargeBilling::Contract, 0, 60, f.acme));
    // Onsite time on Acme is not covered (the line is for remote): Rush labor bills at its price.
    let c2 = d.add_charge(&NewCharge { ticket_id: Some(f.t_acme), item_id: rush, time_entry_id: Some(a[1]), ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert_eq!((d.charge(c2).unwrap().billing, d.charge(c2).unwrap().amount), (ChargeBilling::Billable, 9_375), "30 min at $187.50");
    // Bolt has no contract: Labor bills.
    let c3 = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: labor, time_entry_id: Some(b[0]), ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert_eq!(d.charge(c3).unwrap().amount, 18_750);
    // A trip charge, and a goodwill one.
    let c4 = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(2), ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert_eq!((d.charge(c4).unwrap().amount, d.charge(c4).unwrap().taxable), (17_000, true));
    let c5 = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(1), no_charge: true, ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert_eq!((d.charge(c5).unwrap().billing, d.charge(c5).unwrap().amount), (ChargeBilling::NoCharge, 0));
    // A price change later does not move a charge made.
    let mut l = d.charge_item(labor).unwrap();
    l.price = 20_000;
    d.update_charge_item(&l).unwrap();
    assert_eq!(d.charge(c3).unwrap().amount, 18_750);
    // Refusals.
    assert!(d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: labor, time_entry_id: Some(b[0]), ..Default::default() }, None, NOW).unwrap_err().contains("already has a charge"));
    assert!(d.add_charge(&NewCharge { ticket_id: Some(f.t_acme), item_id: labor, time_entry_id: Some(b[0]), ..Default::default() }, None, NOW).unwrap_err().contains("another ticket"));
    assert!(d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, time_entry_id: Some(b[0]), ..Default::default() }, None, NOW).unwrap_err().contains("not by the hour"));
    assert!(d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: labor, ..Default::default() }, None, NOW).unwrap_err().contains("Enter the minutes"));
    assert!(d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: labor, quantity: Some(0), ..Default::default() }, None, NOW).unwrap_err().contains("between 1 minute"));
    d.set_charge_item_retired(trip, true).unwrap();
    assert!(d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW).unwrap_err().contains("retired"));
    // The schema keeps one charge per time entry even past the Desk.
    let dup = d.conn.execute(
        "INSERT INTO charges(client_id, ticket_id, item_id, description, time_entry_id, quantity, unit, unit_price, unit_cost, billing, amount, taxable, on_date, created_at) VALUES (?1,?2,?3,'x',?4,1,'hour',0,0,'no_charge',0,0,'2026-12-13',0)",
        params![f.bolt, f.t_bolt, labor, b[0]],
    );
    assert!(dup.is_err(), "a time entry has one charge");
    assert!(d.conn.execute("DELETE FROM charges WHERE id=?1", [c5]).is_err(), "charges are never deleted");
    // Charged time is not billed again by the contract path; contract-covered time still is.
    let unbilled: Vec<Id> = d.unbilled_time(f.acme, NOW).unwrap().iter().map(|u| u.entry_id).collect();
    assert_eq!(unbilled, vec![a[0]], "the onsite entry is billed by its Rush labor charge, not twice");
    assert!(d.unbilled_time(f.bolt, NOW).unwrap().is_empty());
}

#[test]
fn billing_status_and_the_uncharged_time_warning() {
    let mut f = fix();
    let (labor, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    let status = |d: &Desk, t: Id| d.ticket_detail(t, None, NOW).unwrap().billing;
    assert_eq!(status(d, f.t_bolt), BillingStatus::NonBillable);
    d.log_time(f.t_bolt, f.tech, 45, None, "remote", Some(REMOTE), NOW - DAY).unwrap();
    d.log_time(f.t_acme, f.tech, 20, None, "remote", Some(REMOTE), NOW - DAY).unwrap();
    // Old billable time (before the window) and non-billable time are not warned about.
    d.log_time(f.t_bolt, f.tech, 10, Some(false), "admin", Some(REMOTE), NOW - DAY).unwrap();
    d.conn.execute("UPDATE time_entries SET started_at=started_at-200*86400, ended_at=ended_at-200*86400 WHERE id=(SELECT MAX(id) FROM time_entries)", []).unwrap();
    d.log_time(f.t_bolt, f.tech, 10, None, "old", Some(REMOTE), NOW - DAY).unwrap();
    d.conn.execute("UPDATE time_entries SET started_at=started_at-200*86400, ended_at=ended_at-200*86400 WHERE id=(SELECT MAX(id) FROM time_entries)", []).unwrap();
    assert_eq!(status(d, f.t_bolt), BillingStatus::NotCharged, "45 min nothing will bill");
    assert_eq!(status(d, f.t_acme), BillingStatus::Covered, "the contract bills Acme's remote time");
    assert_eq!(d.uncharged_ticket_ids(NOW).unwrap(), vec![f.t_bolt]);
    let det = d.ticket_detail(f.t_bolt, None, NOW).unwrap();
    assert_eq!(det.uncharged.iter().map(|x| x.1).collect::<Vec<_>>(), vec![45]);
    // The warning list is a queue set, of any status, and its count equals the list.
    d.move_status(f.t_bolt, Status::Open, None, NOW).unwrap();
    d.move_status(f.t_bolt, Status::Resolved, None, NOW).unwrap();
    let q = d.list_tickets(&TicketFilter { set: Some(TicketSet::Uncharged), ..Default::default() }, Sort::default(), 0, 100, NOW).unwrap();
    assert_eq!((q.total, q.rows[0].id, q.rows[0].billing), (1, f.t_bolt, BillingStatus::NotCharged), "a resolved ticket is still listed");
    // Charging the time clears the warning; the charge waits for an invoice.
    d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: labor, time_entry_id: Some(det.uncharged[0].0), ..Default::default() }, Some(f.tech), NOW).unwrap();
    d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(1), ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert!(d.uncharged_ticket_ids(NOW).unwrap().is_empty());
    let q = d.list_tickets(&TicketFilter { client_id: Some(f.bolt), status_ids: vec![Status::Resolved.builtin_id()], ..Default::default() }, Sort::default(), 0, 100, NOW).unwrap();
    assert_eq!((q.rows[0].charges_total, q.rows[0].billing), (9_375 + 8_500, BillingStatus::Pending), "45 min at $125 and a trip charge");
    // On a draft, then on a finalized invoice (written straight to the tables; #51 adds the screen's path).
    company(d);
    d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at) VALUES (?1,'2026-12-01','2026-12-31',0)", [f.bolt]).unwrap();
    let inv = d.conn.last_insert_rowid();
    d.conn.execute("INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (?1,'manual','x',1,1,1,0,0)", [inv]).unwrap();
    let line = d.conn.last_insert_rowid();
    for c in d.ticket_charges(f.t_bolt).unwrap() {
        d.conn.execute("INSERT INTO invoice_charges(charge_id, invoice_line_id) VALUES (?1,?2)", params![c.id, line]).unwrap();
    }
    assert_eq!(status(d, f.t_bolt), BillingStatus::OnDraft);
    let c = d.ticket_charges(f.t_bolt).unwrap()[0].clone();
    assert!(d.remove_charge(c.id, None, NOW).unwrap_err().contains("on an invoice"));
    assert!(d.conn.execute("UPDATE charges SET amount=1 WHERE id=?1", [c.id]).is_err(), "a charge on an invoice cannot change");
    d.finalize_invoice(inv, NOW).unwrap();
    assert_eq!(status(d, f.t_bolt), BillingStatus::Invoiced);
    assert!(d.conn.execute("DELETE FROM invoice_charges WHERE charge_id=?1", [c.id]).is_err(), "a finalized invoice keeps its charges");
}

fn company(d: &Desk) {
    d.set_company(&Company { name: "Example IT".into(), ..Company::default() }).unwrap();
}

#[test]
fn the_schema_keeps_a_charge_on_one_invoice_of_its_own_client() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    let c = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW).unwrap();
    let free = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(1), no_charge: true, ..Default::default() }, None, NOW).unwrap();
    let line_for = |d: &Desk, client: Id| {
        d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at) VALUES (?1,'2026-12-01','2026-12-31',0)", [client]).unwrap();
        let inv = d.conn.last_insert_rowid();
        d.conn.execute("INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (?1,'manual','x',1,1,1,0,0)", [inv]).unwrap();
        d.conn.last_insert_rowid()
    };
    let (bolt1, bolt2, acme) = (line_for(d, f.bolt), line_for(d, f.bolt), line_for(d, f.acme));
    let put = |d: &Desk, charge: Id, line: Id| d.conn.execute("INSERT INTO invoice_charges(charge_id, invoice_line_id) VALUES (?1,?2)", params![charge, line]);
    assert!(put(d, c, acme).is_err(), "another client's invoice");
    assert!(put(d, free, bolt1).is_err(), "a no-charge charge is not billed");
    put(d, c, bolt1).unwrap();
    assert!(put(d, c, bolt2).is_err(), "a charge goes on one invoice only");
    // Removing a charge not on an invoice keeps it in the history.
    d.remove_charge(free, None, NOW).unwrap();
    assert!(d.charge(free).is_err());
    let kept: i64 = d.conn.query_row("SELECT COUNT(*) FROM charges WHERE id=?1 AND removed=1", [free], |r| r.get(0)).unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn sample_data_has_charge_items_and_charges() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(800, NOW).unwrap();
    let names: Vec<String> = d.charge_items().unwrap().into_iter().map(|i| i.name).collect();
    for n in ["Labor", "Rush labor", "Contract labor", "Trip charge"] {
        assert!(names.contains(&n.to_string()), "{n} in {names:?}");
    }
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM charges", [], |r| r.get(0)).unwrap();
    assert!(n >= 10, "sample charges: {n}");
    let pending: i64 = d.conn.query_row("SELECT COUNT(*) FROM charges WHERE billing='billable' AND id NOT IN (SELECT charge_id FROM invoice_charges)", [], |r| r.get(0)).unwrap();
    assert!(pending > 0);
    assert!(!d.uncharged_ticket_ids(NOW).unwrap().is_empty(), "some time is left uncharged so the warning has rows");
}

/// A real layout-18 file (before #50): the starting roles get the new Charges permissions, a
/// deleted role gets none, and charges work.
#[test]
fn layout18_roles_get_charges_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..17] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "PRAGMA user_version=18;
             UPDATE roles SET deleted=1 WHERE id=4;
             INSERT INTO techs(id, name, username) VALUES (1, 'Avery Tech', 'avery');
             INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO tickets(id, number, client_id, title, status, priority, prio_rank, created_at, updated_at) VALUES (1, 1, 1, 'Printer', 'open', 'normal', 1, 1000, 1000);",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert!(dir.path().join("psa.db.layout18-backup").exists());
    let perms = |role: Id| -> Vec<String> {
        let mut st = d.conn.prepare("SELECT permission FROM role_grants WHERE role_id=?1 AND permission LIKE 'charges.%' ORDER BY permission").unwrap();
        let v = st.query_map([role], |r| r.get(0)).unwrap().collect::<Result<Vec<String>, _>>().unwrap();
        v
    };
    assert_eq!(perms(3), vec!["charges.create", "charges.delete", "charges.view"], "Technician");
    assert_eq!(perms(2).len(), 4, "Manager");
    assert!(perms(4).is_empty(), "a deleted role gets nothing");
    assert!(perms(1).is_empty(), "Admin holds everything without rows");
    let trip = d.add_charge_item(&item("Trip charge", ChargeCategory::Other, ChargeUnit::Each, 2_000, 8_500, false, false)).unwrap();
    d.add_charge(&NewCharge { ticket_id: Some(1), item_id: trip, quantity: Some(1), ..Default::default() }, Some(1), NOW).unwrap();
    assert_eq!(d.ticket_charges(1).unwrap().len(), 1);
    // A fresh file's roles have each permission once (no second grant from the step).
    let fresh = Desk::open_in_memory().unwrap();
    let dup: i64 = fresh.conn.query_row("SELECT COUNT(*) FROM (SELECT role_id, permission FROM role_grants GROUP BY 1, 2 HAVING COUNT(*) > 1)", [], |r| r.get(0)).unwrap();
    assert_eq!(dup, 0);
}
