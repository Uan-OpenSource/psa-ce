//! Quotes and projects, follow-up to #73 (#75): a fixed-fee milestone from a quote is the lines'
//! total before tax and takes tax once when invoiced; quoted against billed is pre-tax on both
//! sides and counts everything the quote billed (direct invoices, its contract, milestones, and
//! the time and charges on its project's tickets); an older file's unbilled milestones are
//! recalculated.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC

struct F {
    d: Desk,
    acme: Id,
    tech: Id,
    laptop: Id,
    labor: Id,
    seat: Id,
}

fn setup() -> F {
    let d = Desk::open_in_memory().unwrap();
    let acme = d.add_client("Acme", "555-0100").unwrap();
    let tech = d.add_tech("Avery").unwrap();
    let laptop = d.add_charge_item(&ChargeItem { id: 0, name: "Laptop".into(), category: ChargeCategory::Hardware, unit: ChargeUnit::Each, cost: 70_000, price: 89_900, taxable: true, contract_covers: false, draws_prepaid: false, retired: false }).unwrap();
    let labor = d.add_charge_item(&ChargeItem { id: 0, name: "Setup labour".into(), category: ChargeCategory::Labor, unit: ChargeUnit::Hour, cost: 4_000, price: 12_500, taxable: false, contract_covers: false, draws_prepaid: false, retired: false }).unwrap();
    let seat = d.add_service(&Service { id: 0, name: "Managed seat".into(), kind: ServiceKind::ManagedServices, method: BillingMethod::Fixed, rate: 4_500, taxable: true, retired: false }).unwrap();
    let region = d.add_tax_region(&TaxRegion { id: 0, name: "State".into(), rate_ppm: 100_000, retired: false }).unwrap();
    d.set_client_tax_region(acme, Some(region)).unwrap();
    d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
    F { d, acme, tech, laptop, labor, seat }
}

fn lf(kind: QuoteLineKind, item: Option<Id>, q: &str, p: &str, taxable: bool) -> QuoteLineForm {
    QuoteLineForm { kind, item_id: item, description: if item.is_none() { "Cabling".into() } else { String::new() }, quantity: q.into(), unit_price: p.into(), taxable }
}

/// Two taxable laptops ($1,798.00), 1.5 h labour ($187.50), $250 custom, two seats a month ($90.00).
fn accepted(f: &mut F) -> Id {
    let form = QuoteForm {
        id: None,
        client_id: f.acme,
        contact_id: None,
        title: "Front desk refresh".into(),
        valid_until: String::new(),
        notes: String::new(),
        lines: vec![
            lf(QuoteLineKind::Product, Some(f.laptop), "2", "", true),
            lf(QuoteLineKind::Labour, Some(f.labor), "1.5", "", false),
            lf(QuoteLineKind::Service, Some(f.seat), "2", "", true),
            lf(QuoteLineKind::Custom, None, "1", "250", false),
        ],
    };
    let id = f.d.save_quote(&form, None, NOW).unwrap();
    f.d.mark_quote_sent(id, None, NOW).unwrap();
    f.d.record_quote_answer(id, true, "Pat", "", None, NOW).unwrap();
    id
}

fn line_id(d: &Desk, q: Id, kind: QuoteLineKind) -> Id {
    d.quote(q).unwrap().newest().lines.iter().find(|l| l.kind == kind).unwrap().id
}

#[test]
fn a_fixed_fee_milestone_from_a_quote_is_before_tax_and_taxed_once_when_invoiced() {
    let mut f = setup();
    let q = accepted(&mut f);
    // One-off lines before tax: 2 laptops $1,798.00 + labour $187.50 + custom $250.00.
    let pretax = 179_800 + 18_750 + 25_000;
    let p = f.d.quote_to_project(q, &[], ProjectBilling::FixedFee, None, NOW).unwrap();
    let pr = f.d.project(p).unwrap();
    assert_eq!(pr.phases[0].milestone, pretax, "not the $2,415.30 the lines come to with tax");
    assert!(pr.description.contains("before tax") && pr.description.contains("added when"), "{}", pr.description);
    let ph = pr.phases[0].id;
    f.d.save_phase(p, &ProjectPhase { id: ph, name: "Delivery".into(), milestone: pretax, completed: true, ..Default::default() }).unwrap();
    let inv = f.d.invoice_milestone(ph, NOW).unwrap();
    let i = f.d.invoice(inv).unwrap();
    // #90: the quote mixes taxable (laptops $1,798.00) and non-taxable (labour, custom $437.50) lines, so two lines.
    let (taxable, exempt) = (179_800, 18_750 + 25_000);
    assert_eq!(pr.phases[0].milestone_exempt, exempt);
    assert_eq!(i.lines.len(), 2);
    assert_eq!((i.lines[0].amount, i.lines[0].taxable, i.lines[0].tax), (taxable, true, 17_980), "tax only on the taxable part");
    assert_eq!((i.lines[1].amount, i.lines[1].taxable, i.lines[1].tax), (exempt, false, 0));
    assert!(i.lines[0].description.contains("taxable") && i.lines[1].description.contains("non-taxable"));
    assert_eq!((i.totals.subtotal, i.totals.tax, i.totals.total), (pretax, 17_980, pretax + 17_980));
    // Quoted and billed are both before tax, so the finished project matches its quote.
    let (quoted, billed) = f.d.quote_quoted_billed(q).unwrap();
    assert_eq!((quoted, billed), (pretax, 0), "a draft is not billed yet");
    f.d.finalize_invoice(inv, NOW).unwrap();
    assert_eq!(f.d.quote_quoted_billed(q).unwrap(), (pretax, pretax));
    assert_eq!(f.d.quote_billed_parts(q).unwrap().milestones, pretax);
}

#[test]
fn billed_counts_invoices_the_contract_milestones_and_time_and_charges_on_the_projects_tickets() {
    let mut f = setup();
    let q = accepted(&mut f);
    let laptops = line_id(&f.d, q, QuoteLineKind::Product);
    // (1) A direct one-off invoice for the laptops (tax is not counted).
    let inv1 = f.d.quote_to_invoice(q, &[laptops], NOW).unwrap();
    f.d.finalize_invoice(inv1, NOW).unwrap();
    // (2) The contract for its service, (3) a time-and-materials project for the rest.
    f.d.quote_to_contract(q, "2026-12-01", NOW).unwrap();
    let p = f.d.quote_to_project(q, &[], ProjectBilling::TimeAndMaterials, None, NOW).unwrap();
    let task = f.d.project(p).unwrap().phases[0].tasks[0].id;
    let t = f.d.task_ticket(task, Some(f.tech), NOW).unwrap();
    let other = f.d.create_ticket(&NewTicket { client_id: f.acme, title: "Printer".into(), ..Default::default() }, Some(f.tech), NOW).unwrap();
    f.d.log_time(t, f.tech, 60, None, "cabling", Some(1), NOW).unwrap();
    f.d.log_time(other, f.tech, 30, None, "printer", Some(1), NOW).unwrap();
    // A laptop charged on the project's ticket; the month's invoice takes it and the contract.
    f.d.add_charge(&NewCharge { ticket_id: Some(t), item_id: f.laptop, quantity: Some(1), ..Default::default() }, Some(f.tech), NOW).unwrap();
    let month = f.d.generate_invoice(f.acme, f.d.today(NOW).unwrap(), NOW).unwrap();
    // The hourly line (billed through the contract) covers the project's hour and the printer's half hour.
    f.d.conn.execute("INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (?1,'hourly','Support time',90,12500,18750,0,0)", [month]).unwrap();
    let hourly = f.d.conn.last_insert_rowid();
    for tk in [t, other] {
        let e: Id = f.d.conn.query_row("SELECT id FROM time_entries WHERE ticket_id=?1", [tk], |r| r.get(0)).unwrap();
        f.d.conn.execute("INSERT INTO invoice_time(time_entry_id, invoice_line_id) VALUES (?1,?2)", [e, hourly]).unwrap();
    }
    let before = f.d.quote_billed_parts(q).unwrap();
    assert_eq!((before.invoices, before.contract, before.time, before.charges), (179_800, 0, 0, 0), "a draft bills nothing");
    f.d.finalize_invoice(month, NOW).unwrap();
    let parts = f.d.quote_billed_parts(q).unwrap();
    assert_eq!(parts.invoices, 179_800, "direct invoice lines, before tax");
    assert_eq!(parts.contract, 9_000, "two seats for the month, before tax");
    assert_eq!(parts.time, 12_500, "two thirds of the hourly line: the project's hour of the 90 minutes");
    assert_eq!(parts.charges, 89_900, "the laptop charged on the project's ticket");
    assert_eq!(parts.milestones, 0);
    assert_eq!(parts.total(), 179_800 + 9_000 + 12_500 + 89_900);
    // Quoted: the one-off lines before tax, and the monthly lines for the one month billed so far.
    let (quoted, billed) = f.d.quote_quoted_billed(q).unwrap();
    assert_eq!((quoted, billed), (179_800 + 18_750 + 25_000 + 9_000, parts.total()));
    // Work on other tickets of the client is not the project's.
    assert_eq!(f.d.quote_billed_parts(q).unwrap().time, 12_500);
}

#[test]
fn a_quote_with_nothing_converted_has_billed_nothing() {
    let mut f = setup();
    let q = accepted(&mut f);
    let parts = f.d.quote_billed_parts(q).unwrap();
    assert_eq!(parts.total(), 0);
    assert_eq!(f.d.quote_quoted_billed(q).unwrap(), (179_800 + 18_750 + 25_000, 0), "no month billed yet, so no monthly in the quoted figure");
}

#[test]
fn layout54_file_recalculates_unbilled_tax_included_milestones_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..53] {
            step(&tx).unwrap();
        }
        let mut sql = String::from("INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');\n");
        // Three accepted quotes, each: NAS $900 taxable + 6 h labour at $125, tax 10%: $1,650.00, $1,740.00 with tax.
        for n in 1..=3 {
            let (l1, l2) = (n * 2 - 1, n * 2);
            sql += &format!(
                "INSERT INTO quotes(id, client_id, title, number, created_at, project_id) VALUES ({n}, 1, 'Quote {n}', 'Q-0000{n}', 0, {n});
                 INSERT INTO quote_versions(id, quote_id, version, state, valid_until, tax_region, tax_rate_ppm, created_at, sent_at, answered_at) VALUES ({n}, {n}, 1, 'draft', '2027-01-01', 'State', 100000, 0, NULL, NULL);
                 INSERT INTO quote_lines(id, version_id, position, kind, item_id, description, quantity, unit_price, taxable) VALUES ({l1}, {n}, 0, 'custom', NULL, 'NAS', 1, 90000, 1), ({l2}, {n}, 1, 'labour', 1, 'Migrate', 360, 12500, 0);
                 UPDATE quote_versions SET state='sent', sent_at=0 WHERE id={n};
                 UPDATE quote_versions SET state='accepted', answered_at=0 WHERE id={n};
                 INSERT INTO projects(id, client_id, name, status, billing, quote_id, description, created_at) VALUES ({n}, 1, 'Quote {n}', 'planned', 'fixed_fee', {n}, 'From quote Q-0000{n}.', 0);
                 INSERT INTO project_phases(id, project_id, position, name, milestone) VALUES ({n}, {n}, 0, 'Delivery', {m});
                 INSERT INTO quote_line_uses(quote_line_id, kind, project_id, used_at) VALUES ({l1}, 'project', {n}, 0), ({l2}, 'project', {n}, 0);\n",
                m = if n == 3 { 150_000 } else { 174_000 },
            );
        }
        // Quote 2's milestone was invoiced before the upgrade.
        sql += "INSERT INTO invoices(id, client_id, period_start, period_end, created_at, one_off) VALUES (1, 1, '2026-12-14', '2026-12-14', 0, 1);
                UPDATE project_phases SET invoice_id = 1 WHERE id = 2;
                PRAGMA user_version=54;";
        tx.execute_batch(&sql).unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout54-backup").exists());
    let ms = |p: Id| d.project(p).unwrap().phases[0].milestone;
    assert_eq!(ms(1), 165_000, "unbilled and still the amount with tax: now before tax");
    assert!(d.project(1).unwrap().description.contains("before tax"), "{}", d.project(1).unwrap().description);
    assert_eq!(ms(2), 174_000, "billed: stays as it is");
    assert!(d.project(2).unwrap().description.contains("tax included"), "{}", d.project(2).unwrap().description);
    assert_eq!(ms(3), 150_000, "a milestone someone set by hand is left alone");
    assert_eq!(d.project(3).unwrap().description, "From quote Q-00003.");
    // Opening again changes nothing more.
    drop(d);
    let d = Desk::open(&path).unwrap();
    assert_eq!(d.project(1).unwrap().phases[0].milestone, 165_000);
}

#[test]
fn an_all_taxable_or_all_non_taxable_quote_milestone_is_one_line() {
    for taxable in [true, false] {
        let mut f = setup();
        let form = QuoteForm {
            id: None,
            client_id: f.acme,
            contact_id: None,
            title: "One kind".into(),
            valid_until: String::new(),
            notes: String::new(),
            lines: vec![lf(QuoteLineKind::Custom, None, "1", "100", taxable), lf(QuoteLineKind::Custom, None, "2", "50", taxable)],
        };
        let q = f.d.save_quote(&form, None, NOW).unwrap();
        f.d.mark_quote_sent(q, None, NOW).unwrap();
        f.d.record_quote_answer(q, true, "Pat", "", None, NOW).unwrap();
        let p = f.d.quote_to_project(q, &[], ProjectBilling::FixedFee, None, NOW).unwrap();
        let ph = f.d.project(p).unwrap().phases[0].clone();
        assert_eq!(ph.milestone_exempt, if taxable { 0 } else { 20_000 });
        f.d.save_phase(p, &ProjectPhase { completed: true, ..ph.clone() }).unwrap();
        let inv = f.d.invoice_milestone(ph.id, NOW).unwrap();
        let i = f.d.invoice(inv).unwrap();
        assert_eq!(i.lines.len(), 1);
        assert_eq!((i.lines[0].amount, i.lines[0].taxable, i.lines[0].tax), (20_000, taxable, if taxable { 2_000 } else { 0 }));
    }
}

#[test]
fn layout55_file_gets_the_non_taxable_part_of_unbilled_quote_milestones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..54] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO quotes(id, client_id, title, number, created_at, project_id) VALUES (1, 1, 'Q', 'Q-00001', 0, 1);
             INSERT INTO quote_versions(id, quote_id, version, state, valid_until, tax_region, tax_rate_ppm, created_at, sent_at, answered_at) VALUES (1, 1, 1, 'draft', '2027-01-01', 'State', 100000, 0, NULL, NULL);
             INSERT INTO quote_lines(id, version_id, position, kind, item_id, description, quantity, unit_price, taxable) VALUES (1, 1, 0, 'custom', NULL, 'NAS', 1, 90000, 1), (2, 1, 1, 'labour', 1, 'Migrate', 360, 12500, 0);
             UPDATE quote_versions SET state='sent', sent_at=0 WHERE id=1;
             UPDATE quote_versions SET state='accepted', answered_at=0 WHERE id=1;
             INSERT INTO projects(id, client_id, name, status, billing, quote_id, description, created_at) VALUES (1, 1, 'Q', 'planned', 'fixed_fee', 1, 'From quote Q-00001.', 0);
             INSERT INTO project_phases(id, project_id, position, name, milestone) VALUES (1, 1, 0, 'Delivery', 165000);
             INSERT INTO quote_line_uses(quote_line_id, kind, project_id, used_at) VALUES (1, 'project', 1, 0), (2, 'project', 1, 0);
             PRAGMA user_version=55;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout55-backup").exists());
    assert_eq!(d.project(1).unwrap().phases[0].milestone_exempt, 75_000);
}
