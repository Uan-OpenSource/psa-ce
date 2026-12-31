//! Usage-based lines (#31).

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC

fn usage_client() -> (Desk, Id, Id, Id) {
    let mut d = Desk::open_in_memory().unwrap();
    let tech = d.add_tech("Avery").unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    let m365 = d
        .add_service(&Service { id: 0, name: "Microsoft 365".into(), kind: ServiceKind::Licences, method: BillingMethod::PerUnit, rate: 1_250, taxable: true, retired: false })
        .unwrap();
    let k = d
        .add_contract(
            &Contract {
                id: 0,
                client_id: c,
                name: "Licences".into(),
                start_on: "2026-09-01".into(),
                end_on: None,
                currency: String::new(),
                lines: vec![ContractLine { id: 0, service_id: m365, kind: LineKind::Fixed, description: String::new(), rate: 1_250, quantity: 10, work_type_id: None, nodes: NodeCard::default() }],
            },
            NOW,
        )
        .unwrap();
    (d, tech, c, k)
}

#[test]
fn a_usage_line_bills_each_months_count_and_keeps_the_history() {
    let (mut d, tech, c, k) = usage_client();
    let line = d.contract(k).unwrap().lines[0].clone();
    assert_eq!(line.kind, LineKind::Usage, "a per-unit service makes a usage line");
    // The starting count from the contract's start month.
    let counts = d.usage_counts(line.id).unwrap();
    assert_eq!(counts.iter().map(|x| (x.month.as_str(), x.units, x.source)).collect::<Vec<_>>(), vec![("2026-09", 10, UsageSource::Contract)]);
    // October bills 10 seats; then 12 from November and a correction to 13 for November.
    let oct = d.generate_invoice(c, parse_date("2026-10-05").unwrap(), NOW).unwrap();
    let l = &d.invoice(oct).unwrap().lines[0];
    assert_eq!((l.description.as_str(), l.quantity, l.unit_price, l.amount), ("Microsoft 365, October 2026", 10, 1_250, 12_500));
    d.record_usage(line.id, "2026-11", 12, "Two new starters", UsageSource::Hand, Some(tech), NOW).unwrap();
    d.record_usage(line.id, "2026-11", 13, "Missed one", UsageSource::Hand, Some(tech), NOW + 1).unwrap();
    let nov = d.generate_invoice(c, parse_date("2026-11-05").unwrap(), NOW).unwrap();
    assert_eq!(d.invoice(nov).unwrap().lines[0].quantity, 13, "the newest count for the month");
    let dec = d.generate_invoice(c, parse_date("2026-12-05").unwrap(), NOW).unwrap();
    assert_eq!(d.invoice(dec).unwrap().lines[0].quantity, 13, "carried forward");
    // A billed month cannot be recounted; the history is never changed.
    assert!(d.record_usage(line.id, "2026-12", 9, "", UsageSource::Hand, Some(tech), NOW).unwrap_err().contains("December 2026 is already billed"));
    assert!(d.record_usage(line.id, "2026-10", 9, "", UsageSource::Hand, Some(tech), NOW).is_err());
    assert!(d.record_usage(line.id, "2027-01", -1, "", UsageSource::Hand, Some(tech), NOW).unwrap_err().contains("0 to 100000"));
    assert!(d.record_usage(line.id, "Jan", 1, "", UsageSource::Hand, Some(tech), NOW).unwrap_err().contains("not a month"));
    assert!(d.conn.execute("UPDATE usage_counts SET units=1", []).is_err());
    assert!(d.conn.execute("DELETE FROM usage_counts", []).is_err());
    // Zero seats from January: January bills nothing for the line.
    d.record_usage(line.id, "2027-01", 0, "Moved to another provider", UsageSource::Hand, Some(tech), NOW).unwrap();
    assert!(d.generate_invoice(c, parse_date("2027-01-05").unwrap(), NOW).unwrap_err().starts_with("Nothing to bill"));
    let lines = d.usage_lines(c, parse_date("2026-12-14").unwrap()).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].counts.len(), 4);
    assert_eq!(lines[0].last_billed.as_deref(), Some("2026-12"));
    // A fixed line is not a usage line.
    let ws = d.add_service(&Service { id: 0, name: "Managed workstation".into(), kind: ServiceKind::ManagedServices, method: BillingMethod::Fixed, rate: 4_500, taxable: true, retired: false }).unwrap();
    let mut kk = d.contract(k).unwrap();
    kk.lines.push(ContractLine { id: 0, service_id: ws, kind: LineKind::Fixed, description: String::new(), rate: 4_500, quantity: 2, work_type_id: None, nodes: NodeCard::default() });
    d.update_contract(&kk).unwrap();
    let fixed = d.contract(k).unwrap().lines.into_iter().find(|l| l.kind == LineKind::Fixed).unwrap();
    assert!(d.record_usage(fixed.id, "2027-02", 3, "", UsageSource::Hand, Some(tech), NOW).unwrap_err().contains("not a per-unit line"));
}

#[test]
fn changing_the_count_on_the_contract_records_a_count_from_this_month() {
    let (mut d, _tech, c, k) = usage_client();
    let today = d.today(now()).unwrap();
    let mut kk = d.contract(k).unwrap();
    kk.lines[0].quantity = 15;
    d.update_contract(&kk).unwrap();
    let counts = d.usage_counts(kk.lines[0].id).unwrap();
    assert_eq!(counts.len(), 2);
    assert_eq!((counts[1].month.clone(), counts[1].units, counts[1].source), (usage_month(today), 15, UsageSource::Contract));
    // Saving again with the same count records nothing.
    d.update_contract(&d.contract(k).unwrap()).unwrap();
    assert_eq!(d.usage_counts(kk.lines[0].id).unwrap().len(), 2);
    assert_eq!(d.usage_lines(c, today).unwrap()[0].counts.len(), 2);
}

#[test]
fn sample_m365_seats_are_counted_and_billed() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let today = d.today(NOW).unwrap();
    let clients: Vec<Id> = d.contracts(None).unwrap().iter().filter(|c| c.lines.iter().any(|l| l.kind == LineKind::Usage)).map(|c| c.client_id).collect();
    assert!(clients.len() >= 5, "the Backup and security plan counts Microsoft 365 seats");
    let u = d.usage_lines(clients[0], today).unwrap();
    assert_eq!(u[0].counts.len(), 2, "a starting count and a change last month");
    assert_eq!(u[0].counts[1].units, u[0].counts[0].units + 2);
    // Every sample invoice line for a usage line bills that month's count.
    let n: i64 = d
        .conn
        .query_row(
            "SELECT COUNT(*) FROM invoice_lines il JOIN invoice_months m ON m.invoice_line_id = il.id
             JOIN contract_lines l ON l.id = m.contract_line_id WHERE l.service_id = 8",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(n > 0, "sample invoices bill seats");
    let mut st = d
        .conn
        .prepare(
            "SELECT il.quantity, m.contract_line_id, m.month_start FROM invoice_lines il JOIN invoice_months m ON m.invoice_line_id = il.id
             JOIN contract_lines l ON l.id = m.contract_line_id WHERE l.service_id = 8",
        )
        .unwrap();
    let rows: Vec<(i64, Id, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<Result<_, _>>().unwrap();
    for (q, line, month) in rows {
        let counts = d.usage_counts(line).unwrap();
        assert_eq!(Some(q), units_for_month(&counts, &month[..7]), "line {line} {month}");
    }
}

#[test]
fn layout30_per_unit_lines_get_their_quantity_as_a_count() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..29] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "PRAGMA user_version=30;
             INSERT INTO clients(id, name) VALUES (1, 'Acme');
             INSERT INTO services(id, name, kind, method, rate) VALUES (1, 'M365', 'licences', 'per_unit', 1250), (2, 'Workstation', 'managed_services', 'fixed', 4500);
             INSERT INTO contracts(id, client_id, name, start_on, created_at) VALUES (1, 1, 'Plan', '2026-08-01', 0);
             INSERT INTO contract_lines(contract_id, service_id, kind, description, rate, quantity) VALUES (1, 1, 'fixed', 'M365', 1250, 7), (1, 2, 'fixed', 'WS', 4500, 3);",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout30-backup").exists());
    let k = d.contract(1).unwrap();
    assert_eq!(k.lines.iter().map(|l| l.kind).collect::<Vec<_>>(), vec![LineKind::Usage, LineKind::Fixed]);
    let counts = d.usage_counts(k.lines[0].id).unwrap();
    assert_eq!(counts.iter().map(|c| (c.month.as_str(), c.units, c.source)).collect::<Vec<_>>(), vec![("2026-08", 7, UsageSource::Upgrade)]);
    assert!(d.usage_counts(k.lines[1].id).unwrap().is_empty());
}
