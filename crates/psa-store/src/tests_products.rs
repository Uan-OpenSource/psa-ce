//! Products on contracts and invoices (#33).

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC

fn product(d: &Desk, name: &str, cost: Cents, price: Cents) -> Id {
    d.add_charge_item(&ChargeItem { id: 0, name: name.into(), category: ChargeCategory::Hardware, unit: ChargeUnit::Each, cost, price, taxable: true, contract_covers: false, draws_prepaid: false, retired: false })
        .unwrap()
}

fn setup() -> (Desk, Id, Id, Id) {
    let mut d = Desk::open_in_memory().unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    let ws = d.add_service(&Service { id: 0, name: "Managed workstation".into(), kind: ServiceKind::ManagedServices, method: BillingMethod::Fixed, rate: 4_500, taxable: true, retired: false }).unwrap();
    let k = d
        .add_contract(
            &Contract {
                id: 0,
                client_id: c,
                name: "Care".into(),
                start_on: "2026-09-01".into(),
                end_on: None,
                currency: String::new(),
                lines: vec![ContractLine { id: 0, service_id: ws, kind: LineKind::Fixed, description: String::new(), rate: 4_500, quantity: 2, work_type_id: None, nodes: NodeCard::default() }],
            },
            NOW,
        )
        .unwrap();
    let fw = product(&d, "Firewall lease", 2_500, 4_500);
    d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
    (d, c, k, fw)
}

fn cp(item_id: Id, qty: i64, price: Cents) -> ContractProduct {
    ContractProduct { id: 0, item_id, description: String::new(), quantity: qty, price, unit_cost: 0 }
}

#[test]
fn contract_products_bill_monthly_once_with_their_cost_copied() {
    let (mut d, c, k, fw) = setup();
    d.set_contract_products(k, &[cp(fw, 2, 4_500)]).unwrap();
    let ps = d.contract_products(k).unwrap();
    assert_eq!((ps[0].quantity, ps[0].price, ps[0].unit_cost), (2, 4_500, 2_500), "cost copied from the product");
    // A catalog change never changes the contract product.
    let mut item = d.charge_item(fw).unwrap();
    item.cost = 9_999;
    item.price = 9_999;
    d.update_charge_item(&item).unwrap();
    d.set_contract_products(k, &d.contract_products(k).unwrap()).unwrap();
    assert_eq!(d.contract_products(k).unwrap()[0].unit_cost, 2_500, "a saved product keeps its cost");
    let oct = d.generate_invoice(c, parse_date("2026-10-05").unwrap(), NOW).unwrap();
    let inv = d.invoice(oct).unwrap();
    let line = inv.lines.iter().find(|l| l.description == "Firewall lease").unwrap();
    assert_eq!((line.quantity, line.unit_price, line.amount), (2, 4_500, 9_000));
    let m = d.invoice_product_margin(oct).unwrap().unwrap();
    assert_eq!((m.price, m.cost, m.margin, m.percent), (9_000, 5_000, 4_000, Some(44)));
    // October is billed once: another draft for it is refused; taking the line off frees it.
    d.remove_invoice_line(oct, line.id).unwrap();
    assert_eq!(d.invoice_product_margin(oct).unwrap(), None);
    d.delete_draft(oct).unwrap();
    let oct = d.generate_invoice(c, parse_date("2026-10-05").unwrap(), NOW).unwrap();
    assert!(d.invoice(oct).unwrap().lines.iter().any(|l| l.description == "Firewall lease"));
    d.finalize_invoice(oct, NOW).unwrap();
    assert!(d.conn.execute("DELETE FROM invoice_line_costs", []).is_err(), "a finalized invoice keeps its costs");
    assert!(d.conn.execute("DELETE FROM invoice_product_months", []).is_err());
    // A new product is refused if retired or charged by the hour; removing one keeps the row.
    let labour = d.add_charge_item(&ChargeItem { id: 0, name: "Labor".into(), category: ChargeCategory::Labor, unit: ChargeUnit::Hour, cost: 1, price: 2, taxable: false, contract_covers: true, draws_prepaid: false, retired: false }).unwrap();
    assert!(d.set_contract_products(k, &[cp(labour, 1, 1)]).unwrap_err().contains("by the hour"));
    d.set_charge_item_retired(fw, true).unwrap();
    assert!(d.set_contract_products(k, &[cp(fw, 1, 1)]).unwrap_err().contains("retired"));
    d.set_contract_products(k, &[]).unwrap();
    assert!(d.contract_products(k).unwrap().is_empty());
    assert_eq!(d.conn.query_row("SELECT COUNT(*) FROM contract_products WHERE removed=1", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
}

#[test]
fn a_product_goes_on_a_draft_as_a_charge_at_the_price_given() {
    let (mut d, c, _k, fw) = setup();
    let dock = product(&d, "USB-C dock", 12_000, 18_900);
    let inv = d.generate_invoice(c, parse_date("2026-12-05").unwrap(), NOW).unwrap();
    let line = d.add_invoice_product(inv, dock, 2, Some(17_000), None, NOW).unwrap_or_else(|x| panic!("{x}"));
    let l = d.invoice(inv).unwrap().lines.into_iter().find(|l| l.id == line).unwrap();
    assert_eq!((l.amount, l.taxable), (34_000, true));
    let m = d.invoice_product_margin(inv).unwrap().unwrap();
    assert_eq!((m.price, m.cost), (34_000, 24_000));
    d.add_invoice_product(inv, fw, 1, None, None, NOW).unwrap();
    assert_eq!(d.invoice_product_margin(inv).unwrap().unwrap().price, 34_000 + 4_500, "the product's own price when none is given");
    assert!(d.add_invoice_product(inv, dock, 0, None, None, NOW).is_err());
    // Taken off the draft, it waits in the pending charges.
    d.remove_invoice_line(inv, line).unwrap();
    assert!(d.pending_charges(c, &[], None).unwrap().iter().any(|p| p.charge.item_id == dock && p.charge.unit_price == 17_000));
    d.finalize_invoice(inv, NOW).unwrap();
    assert!(d.add_invoice_product(inv, dock, 1, None, None, NOW).unwrap_err().contains("finalized"));
}

#[test]
fn sample_contract_products_count_in_monthly_recurring_revenue() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let k = d.contracts(Some(5)).unwrap()[0].clone();
    let ps = d.contract_products(k.id).unwrap();
    assert_eq!(ps.iter().map(|p| p.monthly()).sum::<Cents>(), 7_500);
    let row = d.recurring(NOW).unwrap().into_iter().find(|r| r.contract_id == k.id).unwrap();
    assert_eq!(row.monthly, k.monthly() + 7_500, "the list counts the products");
}

#[test]
fn layout31_file_gets_the_product_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..30] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=31;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout31-backup").exists());
    assert_eq!(d.conn.query_row("SELECT COUNT(*) FROM contract_products", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert!(d.contract_product_monthly().unwrap().is_empty());
}
