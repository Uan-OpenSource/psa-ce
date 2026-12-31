//! Per-node billing by node type (#67).

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
const DAY: Ts = 86_400;

fn type_id(d: &Desk, name: &str) -> Id {
    d.asset_types().unwrap().into_iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no type {name}")).id
}

fn card(d: &Desk, rates: &[(&str, Cents)]) -> NodeCard {
    NodeCard { rates: rates.iter().map(|(n, r)| NodeRate { type_id: type_id(d, n), rate: *r }).collect(), checked_in_only: false }
}

fn nodes_service(d: &mut Desk) -> Id {
    d.add_service(&Service { id: 0, name: "Managed nodes".into(), kind: ServiceKind::ManagedServices, method: BillingMethod::PerNode, rate: 0, taxable: true, retired: false }).unwrap()
}

fn nodes_line(service: Id, default_rate: Cents, nodes: NodeCard) -> ContractLine {
    ContractLine { id: 0, service_id: service, kind: LineKind::Fixed, description: String::new(), rate: default_rate, quantity: 1, work_type_id: None, nodes }
}

fn contract(d: &mut Desk, client: Id, line: ContractLine) -> Id {
    d.add_contract(&Contract { id: 0, client_id: client, name: "Managed nodes".into(), start_on: "2026-09-01".into(), end_on: None, currency: String::new(), lines: vec![line] }, NOW).unwrap()
}

fn asset(d: &mut Desk, client: Id, type_name: &str, name: &str) -> Id {
    let t = type_id(d, type_name);
    d.save_asset(&AssetInput { client_id: client, type_id: t, name: name.into(), ..Default::default() }, NOW).unwrap()
}

/// A client on per-node billing: PC $45, Laptop $45, Server $150; 3 PCs, a laptop, a server, a
/// printer (no rate) and a switch of a type that is not billable.
fn setup() -> (Desk, Id, Id, Id) {
    let mut d = Desk::open_in_memory().unwrap();
    let tech = d.add_tech("Avery").unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    let svc = nodes_service(&mut d);
    let nodes = card(&d, &[("PC", 4_500), ("Laptop", 4_500), ("Server", 15_000)]);
    let k = contract(&mut d, c, nodes_line(svc, 0, nodes));
    for n in ["ACME-PC-1", "ACME-PC-2", "ACME-PC-3"] {
        asset(&mut d, c, "PC", n);
    }
    asset(&mut d, c, "Laptop", "ACME-LT-1");
    asset(&mut d, c, "Server", "ACME-SRV");
    asset(&mut d, c, "Printer", "Front desk printer");
    asset(&mut d, c, "Network device", "Core switch");
    (d, tech, c, k)
}

fn lines_of(d: &Desk, inv: Id) -> Vec<(String, i64, Cents, Cents)> {
    d.invoice(inv).unwrap().lines.iter().map(|l| (l.description.clone(), l.quantity, l.unit_price, l.amount)).collect()
}

#[test]
fn node_types_mapping_and_the_override_the_sync_keeps() {
    let mut d = Desk::open_in_memory().unwrap();
    let c = d.add_client("Acme", "").unwrap();
    let b = d.add_client("Bright", "").unwrap();
    let types = d.node_types().unwrap();
    for n in STARTING_NODE_TYPES {
        assert!(types.iter().any(|t| t.name == n && t.billable && !t.retired), "{n}");
    }
    assert_eq!(d.node_default_type().unwrap(), Some(type_id(&d, "Other")));
    // Level's role and Action1's OS map through the table; nothing matching: the default.
    let (srv, new) = d.import_asset(LEVEL_SOURCE, "dev-1", c, "domain_controller", "ACME-DC", "SN-1", parse_seen("2026-12-10T08:00:00Z"), NOW).unwrap();
    assert!(new);
    assert_eq!(d.asset(srv).unwrap().type_id, type_id(&d, "Server"));
    assert_eq!(d.asset(srv).unwrap().device_kind, "domain_controller");
    assert_eq!(d.asset(srv).unwrap().last_seen_at, parse_seen("2026-12-10T08:00:00Z"));
    let (pc, _) = d.import_asset(ACTION1_SOURCE, "ep-1", c, "Windows 11 Pro", "ACME-WS-1", "", None, NOW).unwrap();
    let (ws, _) = d.import_asset(ACTION1_SOURCE, "ep-2", c, "Windows Server 2022", "ACME-FS", "", None, NOW).unwrap();
    let (odd, _) = d.import_asset(LEVEL_SOURCE, "dev-9", c, "toaster", "Kitchen", "", None, NOW).unwrap();
    assert_eq!(d.asset(pc).unwrap().type_id, type_id(&d, "PC"));
    assert_eq!(d.asset(ws).unwrap().type_id, type_id(&d, "Server"), "the longest text wins");
    assert_eq!(d.asset(odd).unwrap().type_id, type_id(&d, "Other"), "no rule: the default type");
    // A new rule, applied now; the sync maps an update too.
    let edge = type_id(&d, "Edge device");
    d.save_node_rule(&NodeTypeRule { id: 0, source: "level".into(), pattern: "toaster".into(), type_id: edge }).unwrap();
    assert!(d.save_node_rule(&NodeTypeRule { id: 0, source: "level".into(), pattern: "TOASTER".into(), type_id: edge }).unwrap_err().contains("already a rule"));
    assert_eq!(d.apply_node_rules(NOW).unwrap(), 1);
    assert_eq!(d.asset(odd).unwrap().type_id, edge);
    // A person chooses Virtual server for the DC: the sync keeps it, even when it moves client.
    let vs = type_id(&d, "Virtual server");
    let mut a = d.asset(srv).unwrap();
    let input = AssetInput { id: a.id, client_id: c, type_id: vs, name: a.name.clone(), serial: a.serial.clone(), external_source: LEVEL_SOURCE.into(), external_id: "dev-1".into(), ..Default::default() };
    d.save_asset(&input, NOW).unwrap();
    a = d.asset(srv).unwrap();
    assert!(a.type_by_hand);
    d.import_asset(LEVEL_SOURCE, "dev-1", b, "domain_controller", "ACME-DC", "SN-1", parse_seen("2026-12-01T08:00:00Z"), NOW + 60).unwrap();
    let a = d.asset(srv).unwrap();
    assert_eq!((a.type_id, a.client_id), (vs, b), "the sync never overwrites a type chosen by hand");
    assert_eq!(a.last_seen_at, parse_seen("2026-12-10T08:00:00Z"), "an older check-in does not go back");
    assert_eq!(d.apply_node_rules(NOW).unwrap(), 0, "applying the rules keeps it too");
    // Follow the RMM again: mapped from the device kind now.
    assert_eq!(d.follow_rmm_type(srv, NOW).unwrap(), type_id(&d, "Server"));
    assert!(!d.asset(srv).unwrap().type_by_hand);
    let hand = asset(&mut d, c, "PC", "Hand made");
    assert!(d.follow_rmm_type(hand, NOW).unwrap_err().contains("not from an RMM"));
    // Kinds seen, with the type each maps to now.
    let seen = d.node_kinds_seen().unwrap();
    assert!(seen.iter().any(|(s, k, n, t)| s == "action1" && k == "Windows 11 Pro" && *n == 1 && *t == Some(type_id(&d, "PC"))), "{seen:?}");
}

#[test]
fn a_retired_type_keeps_its_assets_counted_and_takes_no_new_rule_rate_or_default() {
    let (mut d, _tech, c, k) = setup();
    let lt = type_id(&d, "Laptop");
    let mut t = d.asset_type(lt).unwrap();
    t.retired = true;
    d.save_asset_type(&t).unwrap();
    assert!(d.asset_types().unwrap().iter().any(|x| x.id == lt), "retired, never deleted");
    assert!(d.conn.execute("DELETE FROM asset_types WHERE id=?1", [lt]).is_err());
    assert!(d.save_node_rule(&NodeTypeRule { id: 0, source: "any".into(), pattern: "book".into(), type_id: lt }).unwrap_err().contains("Laptop is retired"));
    assert!(d.set_node_default_type(Some(lt)).unwrap_err().contains("retired"));
    // A rule whose type was retired maps nothing: the default.
    let lt_rule = d.node_rules().unwrap().into_iter().find(|r| r.type_id == lt).unwrap();
    assert_eq!(d.node_type_for_device(&lt_rule.source, &lt_rule.pattern).unwrap(), Some(type_id(&d, "Other")));
    // The card keeps its retired type's rate; a new card cannot take it.
    let mut kk = d.contract(k).unwrap();
    d.update_contract(&kk).unwrap();
    let svc = kk.lines[0].service_id;
    let other = d.add_client("Other", "").unwrap();
    let e = d
        .add_contract(&Contract { id: 0, client_id: other, name: "x".into(), start_on: "2026-09-01".into(), end_on: None, currency: String::new(), lines: vec![nodes_line(svc, 0, card(&d, &[("Laptop", 1)]))] }, NOW)
        .unwrap_err();
    assert!(e.contains("Laptop is retired"), "{e}");
    // Its laptop is still counted at the card's rate.
    let inv = d.generate_invoice(c, parse_date("2026-12-05").unwrap(), NOW).unwrap();
    assert!(lines_of(&d, inv).iter().any(|l| l.0 == "Managed nodes: Laptop, December 2026" && l.1 == 1 && l.3 == 4_500), "{:?}", lines_of(&d, inv));
    // A non-billable type cannot go on a card.
    kk.lines[0].nodes = card(&d, &[("Network device", 1_000)]);
    assert!(d.update_contract(&kk).unwrap_err().contains("not a billable node type"));
}

#[test]
fn a_rate_card_bills_one_line_per_type_from_the_snapshot_and_explains_it() {
    let (mut d, _tech, c, k) = setup();
    let line = d.contract(k).unwrap().lines[0].clone();
    assert_eq!(line.kind, LineKind::Nodes, "a per-node service makes a Managed nodes line");
    assert_eq!(line.nodes.rates.len(), 3, "the card is kept with the line");
    let inv = d.generate_invoice(c, parse_date("2026-12-05").unwrap(), NOW).unwrap();
    assert_eq!(
        lines_of(&d, inv),
        vec![
            ("Managed nodes: Laptop, December 2026".to_string(), 1, 4_500, 4_500),
            ("Managed nodes: PC, December 2026".to_string(), 3, 4_500, 13_500),
            ("Managed nodes: Server, December 2026".to_string(), 1, 15_000, 15_000),
        ],
        "the printer has no rate and the switch is not a node type"
    );
    // Money: integer cents and tax per line (no tax region here), a finalized invoice fixed.
    let s = d.invoice_summary(inv).unwrap();
    assert_eq!(s.total, 33_000);
    // The snapshot lists every asset counted, and the printer is counted but not billed.
    let p = d.node_period(c, "2026-12", &line).unwrap().unwrap();
    assert_eq!(p.snapshot.counted.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), vec!["ACME-LT-1", "ACME-PC-1", "ACME-PC-2", "ACME-PC-3", "Front desk printer", "ACME-SRV"], "by type, then name");
    assert!(p.bills.iter().any(|b| b.type_name == "Printer" && b.rate.is_none() && b.assets == 1));
    assert_eq!(p.previous_month, None);
    assert_eq!(d.invoice_node_months(inv).unwrap(), vec![(line.id, "2026-12".to_string())]);
    // Throwing the draft away and drafting again uses the same snapshot, whatever changed since.
    asset(&mut d, c, "PC", "ACME-PC-4");
    d.delete_draft(inv).unwrap();
    let again = d.generate_invoice(c, parse_date("2026-12-05").unwrap(), NOW + 60).unwrap();
    assert_eq!(lines_of(&d, again)[1].1, 3, "the first snapshot is kept");
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM node_snapshots WHERE client_id=?1", [c], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
    d.set_company(&Company { name: "Example IT".into(), ..Company::default() }).unwrap();
    d.finalize_invoice(again, NOW).unwrap();
    assert!(d.conn.execute("DELETE FROM invoice_node_months", []).is_err(), "a finalized invoice's node months stay");
    assert!(d.conn.execute("DELETE FROM node_snapshot_assets", []).is_err() && d.conn.execute("UPDATE node_snapshots SET taken_at=0", []).is_err(), "a snapshot is kept as taken");
    // January counts the new PC: the change is named before finalizing.
    let jan = d.generate_invoice(c, parse_date("2027-01-05").unwrap(), NOW + 30 * DAY).unwrap();
    assert_eq!(lines_of(&d, jan)[1], ("Managed nodes: PC, January 2027".to_string(), 4, 4_500, 18_000));
    let p = d.node_period(c, "2027-01", &line).unwrap().unwrap();
    assert_eq!(p.previous_month.as_deref(), Some("2026-12"));
    assert_eq!(p.changes, vec![NodeChange { type_name: "PC".into(), before: 3, now: 4, added: vec!["ACME-PC-4".into()], removed: vec![] }]);
    // A default rate bills the types with no rate (the printer) from the next month.
    let mut kk = d.contract(k).unwrap();
    kk.lines[0].rate = 500;
    d.update_contract(&kk).unwrap();
    let feb = d.generate_invoice(c, parse_date("2027-02-05").unwrap(), NOW + 60 * DAY).unwrap();
    assert!(lines_of(&d, feb).contains(&("Managed nodes: Printer, February 2027".to_string(), 1, 500, 500)));
}

#[test]
fn a_typed_count_wins_for_its_month_with_its_note() {
    let (mut d, tech, c, k) = setup();
    let line = d.contract(k).unwrap().lines[0].clone();
    let server = type_id(&d, "Server");
    assert!(d.record_node_count(line.id, server, "2026-12", 3, " ", Some(tech), NOW).unwrap_err().contains("Say why"));
    assert!(d.record_node_count(line.id, type_id(&d, "Network device"), "2026-12", 3, "x", Some(tech), NOW).unwrap_err().contains("not a billable node type"));
    d.record_node_count(line.id, server, "2026-12", 2, "First guess", Some(tech), NOW).unwrap();
    d.record_node_count(line.id, server, "2026-12", 3, "Two hosts not in Level yet", Some(tech), NOW + 1).unwrap();
    let inv = d.generate_invoice(c, parse_date("2026-12-05").unwrap(), NOW).unwrap();
    assert!(lines_of(&d, inv).contains(&("Managed nodes: Server, December 2026".to_string(), 3, 15_000, 45_000)));
    let p = d.node_period(c, "2026-12", &line).unwrap().unwrap();
    let b = p.bills.iter().find(|b| b.type_id == server).unwrap();
    assert_eq!((b.assets, b.units), (1, 3), "the snapshot is kept as the explanation");
    assert_eq!(b.typed.as_ref().unwrap().note, "Two hosts not in Level yet");
    let typed: Option<Id> = d.conn.query_row("SELECT typed_count_id FROM invoice_node_months WHERE type_id=?1", [server], |r| r.get(0)).unwrap();
    assert!(typed.is_some(), "the invoice line names the typed count it billed");
    // A billed month is not counted again; the next month bills the assets again.
    assert!(d.record_node_count(line.id, server, "2026-12", 9, "Late", Some(tech), NOW).unwrap_err().contains("already billed"));
    let jan = d.generate_invoice(c, parse_date("2027-01-05").unwrap(), NOW + 30 * DAY).unwrap();
    assert!(lines_of(&d, jan).contains(&("Managed nodes: Server, January 2027".to_string(), 1, 15_000, 15_000)));
    assert!(d.conn.execute("UPDATE node_counts SET units=1", []).is_err());
}

#[test]
fn an_asset_moved_between_clients_mid_period_is_counted_once() {
    // Acme bills on the 1st, Bright on the 15th: both December periods count "2026-12".
    let (mut d, _tech, acme, k) = setup();
    let svc = d.contract(k).unwrap().lines[0].service_id;
    let bright = d.add_client("Bright", "").unwrap();
    d.set_billing_schedule(bright, &BillingSchedule { frequency: Frequency::Monthly, day: 15, anchor_month: 1 }).unwrap();
    let nodes = card(&d, &[("PC", 5_000), ("Server", 16_000)]);
    let kb = contract(&mut d, bright, nodes_line(svc, 0, nodes));
    asset(&mut d, bright, "PC", "BRIGHT-PC-1");
    let moved = d.client_assets(acme, false, "ACME-PC-3").unwrap()[0].id;
    // Dec 1: Acme's snapshot counts the PC.
    let a_dec = d.generate_invoice(acme, parse_date("2026-12-01").unwrap(), NOW - 13 * DAY).unwrap();
    assert!(lines_of(&d, a_dec).contains(&("Managed nodes: PC, December 2026".to_string(), 3, 4_500, 13_500)));
    // Dec 10: the PC moves to Bright (the RMM's group changed, or by hand).
    let mut a = d.asset(moved).unwrap();
    a.client_id = bright;
    d.save_asset(&AssetInput { id: a.id, client_id: bright, type_id: a.type_id, name: a.name.clone(), ..Default::default() }, NOW - 4 * DAY).unwrap();
    // Dec 15: Bright's snapshot leaves it out, naming Acme; Bright bills one PC.
    let b_dec = d.generate_invoice(bright, parse_date("2026-12-15").unwrap(), NOW + DAY).unwrap();
    assert_eq!(lines_of(&d, b_dec), vec![("Managed nodes: PC, December 2026".to_string(), 1, 5_000, 5_000)]);
    let bl = d.contract(kb).unwrap().lines[0].clone();
    let p = d.node_period(bright, "2026-12", &bl).unwrap().unwrap();
    assert_eq!(p.snapshot.skipped.len(), 1);
    assert_eq!((p.snapshot.skipped[0].1.as_str(), p.snapshot.skipped[0].3, p.snapshot.skipped[0].4.as_str()), ("ACME-PC-3", NodeSkipReason::CountedElsewhere, "Counted for Acme this period"));
    // The database itself refuses a second count of the asset in the month.
    let sid: Id = d.conn.query_row("SELECT id FROM node_snapshots WHERE client_id=?1", [bright], |r| r.get(0)).unwrap();
    assert!(d.conn.execute("INSERT INTO node_snapshot_assets(snapshot_id, month, asset_id, asset_name, type_id, type_name) VALUES (?1,'2026-12',?2,'x',1,'PC')", params![sid, moved]).is_err());
    // January: removed for Acme, added for Bright, by name.
    let al = d.contract(k).unwrap().lines[0].clone();
    d.generate_invoice(acme, parse_date("2027-01-01").unwrap(), NOW + 18 * DAY).unwrap();
    d.generate_invoice(bright, parse_date("2027-01-15").unwrap(), NOW + 32 * DAY).unwrap();
    let pa = d.node_period(acme, "2027-01", &al).unwrap().unwrap();
    let pb = d.node_period(bright, "2027-01", &bl).unwrap().unwrap();
    assert_eq!(pa.changes, vec![NodeChange { type_name: "PC".into(), before: 3, now: 2, added: vec![], removed: vec!["ACME-PC-3".into()] }]);
    assert_eq!(pb.changes, vec![NodeChange { type_name: "PC".into(), before: 1, now: 2, added: vec!["ACME-PC-3".into()], removed: vec![] }]);
    let total: i64 = d.conn.query_row("SELECT COUNT(*) FROM node_snapshot_assets WHERE asset_id=?1", [moved], |r| r.get(0)).unwrap();
    assert_eq!(total, 2, "once in December (Acme), once in January (Bright)");
}

#[test]
fn checked_in_only_counts_nodes_seen_since_the_previous_month_began() {
    let mut d = Desk::open_in_memory().unwrap();
    let c = d.add_client("Acme", "").unwrap();
    let svc = nodes_service(&mut d);
    let mut nodes = card(&d, &[("PC", 4_500), ("Server", 15_000)]);
    nodes.checked_in_only = true;
    let k = contract(&mut d, c, nodes_line(svc, 0, nodes));
    d.import_asset(LEVEL_SOURCE, "a", c, "workstation", "SEEN", "", parse_seen("2026-11-20T08:00:00Z"), NOW).unwrap();
    d.import_asset(LEVEL_SOURCE, "b", c, "workstation", "STALE", "", parse_seen("2026-10-02T08:00:00Z"), NOW).unwrap();
    asset(&mut d, c, "Server", "NO-RMM");
    let inv = d.generate_invoice(c, parse_date("2026-12-05").unwrap(), NOW).unwrap();
    assert_eq!(lines_of(&d, inv), vec![("Managed nodes: PC, December 2026".to_string(), 1, 4_500, 4_500)]);
    let line = d.contract(k).unwrap().lines[0].clone();
    assert!(line.nodes.checked_in_only, "the setting is kept with the contract line");
    let p = d.node_period(c, "2026-12", &line).unwrap().unwrap();
    assert!(p.snapshot.checked_in_only && p.snapshot.checked_in_since.is_some());
    assert_eq!(p.snapshot.skipped.iter().map(|s| (s.1.as_str(), s.3)).collect::<Vec<_>>(), vec![("STALE", NodeSkipReason::NotCheckedIn), ("NO-RMM", NodeSkipReason::NotCheckedIn)]);
}

#[test]
fn templates_carry_the_rate_card_and_one_nodes_line_per_contract() {
    let (mut d, _tech, c, k) = setup();
    let t = d.save_contract_as_template(k, "Per node").unwrap();
    let tl = d.template(t).unwrap().lines[0].clone();
    assert_eq!((tl.kind, tl.nodes.rates.len()), (LineKind::Nodes, 3));
    let other = d.add_client("Other", "").unwrap();
    let k2 = d.contract_from_template(t, other, "From template", "2026-12-01", NOW).unwrap();
    let l2 = d.contract(k2).unwrap().lines[0].clone();
    assert_eq!(l2.nodes, tl.nodes, "a contract from the template gets the card");
    // Updating the template keeps its card.
    let mut tt = d.template(t).unwrap();
    tt.name = "Per node 2".into();
    d.update_template(&tt).unwrap();
    assert_eq!(d.template(t).unwrap().lines[0].nodes.rates.len(), 3);
    let mut kk = d.contract(k).unwrap();
    let mut second = kk.lines[0].clone();
    second.id = 0;
    kk.lines.push(second);
    assert!(d.update_contract(&kk).unwrap_err().contains("one per-node line"));
    let _ = c;
}

#[test]
fn recurring_runs_use_the_same_snapshot_caught_up_exactly_once() {
    let (mut d, _tech, c, _k) = setup();
    // A draft made by hand in October took October's snapshot; then the PC count changes.
    let oct = d.generate_invoice(c, parse_date("2026-10-05").unwrap(), NOW - 70 * DAY).unwrap();
    d.delete_draft(oct).unwrap();
    asset(&mut d, c, "PC", "ACME-PC-9");
    // The server was off since September: the run catches up October to December, once each.
    d.save_recurring_plan(&RecurringPlan { enabled: true, publish: false, ..RecurringPlan::new(c, "2026-10-01") }).unwrap();
    let runs = d.run_recurring_due(NOW).unwrap();
    assert_eq!(runs.len(), 3);
    let pcs = |inv: Id| lines_of(&d, inv).into_iter().find(|l| l.0.contains(": PC,")).unwrap().1;
    assert_eq!(pcs(runs[0].invoice_id.unwrap()), 3, "October uses the snapshot taken with the first draft");
    assert_eq!(pcs(runs[2].invoice_id.unwrap()), 4);
    assert!(d.run_recurring_due(NOW).unwrap().is_empty() && d.run_recurring_due(NOW + DAY).unwrap().is_empty(), "never twice");
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM node_snapshots WHERE client_id=?1", [c], |r| r.get(0)).unwrap();
    assert_eq!(n, 3, "one snapshot per month");
    let billed: i64 = d.conn.query_row("SELECT COUNT(DISTINCT month) FROM invoice_node_months", [], |r| r.get(0)).unwrap();
    assert_eq!(billed, 3);
}

#[test]
fn layout43_file_gets_node_types_mapping_and_rights() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..42] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO assets(client_id, type_id, name, external_source, external_id, created_at, updated_at) VALUES (1, 1, 'WS', 'level', 'd1', 0, 0), (1, 3, 'FW', 'level', 'd2', 0, 0), (1, 4, 'Printer', NULL, NULL, 0, 0);
             PRAGMA user_version=43;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout43-backup").exists());
    let names: Vec<String> = d.asset_types().unwrap().into_iter().map(|t| t.name).collect();
    assert!(names.contains(&"PC".to_string()) && names.contains(&"Mobile".to_string()) && !names.contains(&"Workstation".to_string()));
    assert_eq!(d.asset(1).unwrap().type_id, type_id(&d, "PC"), "the Workstation became PC: same id, same assets");
    let by_hand: Vec<bool> = (1..=3).map(|i| d.asset(i).unwrap().type_by_hand).collect();
    assert_eq!(by_hand, vec![false, true, true], "only the sync's own type follows the mapping");
    assert!(!d.node_rules().unwrap().is_empty());
    assert_eq!(d.node_default_type().unwrap(), Some(type_id(&d, "Other")));
    let grants: i64 = d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE permission LIKE 'nodes.%'", [], |r| r.get(0)).unwrap();
    assert_eq!(grants, 4, "Manager and Finance: view and edit");
}
