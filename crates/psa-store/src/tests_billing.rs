//! Billing tests: services, contracts, templates, billing periods, tax, invoices, payments.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC

fn small() -> (Desk, Id, Id) {
    let d = Desk::open_in_memory().unwrap();
    let tech = d.add_tech("Avery").unwrap();
    let c = d.add_client("Acme", "555-0100").unwrap();
    (d, tech, c)
}

fn svc(name: &str, method: BillingMethod, rate: Cents) -> Service {
    Service { id: 0, name: name.into(), kind: ServiceKind::Other, method, rate, taxable: true, retired: false }
}

#[test]
fn services_add_price_rename_and_retire() {
    let (d, _, _) = small();
    assert!(d.services().unwrap().is_empty(), "a new file starts with no services");
    let remote = d.add_service(&Service { kind: ServiceKind::HourlySupport, ..svc("Remote support", BillingMethod::Hourly, 12_500) }).unwrap();
    let managed = d.add_service(&Service { kind: ServiceKind::ManagedServices, ..svc("Managed workstation", BillingMethod::Fixed, 4_500) }).unwrap();
    assert!(d.add_service(&svc("remote SUPPORT", BillingMethod::Hourly, 1)).unwrap_err().contains("already a service"));
    assert!(d.add_service(&svc("  ", BillingMethod::Hourly, 1)).unwrap_err().contains("Give the service a name"));
    assert!(d.add_service(&svc("Neg", BillingMethod::Hourly, -1)).is_err());
    // Price change and rename.
    let mut s = d.service(remote).unwrap();
    assert_eq!((s.kind, s.method, s.rate), (ServiceKind::HourlySupport, BillingMethod::Hourly, 12_500));
    s.rate = 13_500;
    s.name = "Remote support (standard)".into();
    d.update_service(&s).unwrap();
    assert_eq!(d.service(remote).unwrap().rate, 13_500);
    // Retire and restore.
    d.set_service_retired(managed, true).unwrap();
    assert!(d.service(managed).unwrap().retired);
    d.set_service_retired(managed, false).unwrap();
    let names: Vec<String> = d.services().unwrap().into_iter().map(|s| s.name).collect();
    assert_eq!(names, vec!["Managed workstation", "Remote support (standard)"]);
    // The table refuses a negative rate even past the Desk.
    assert!(d.conn.execute("UPDATE services SET rate=-5 WHERE id=?1", [remote]).is_err());
}

#[test]
fn sample_data_has_a_service_catalog() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(50, NOW).unwrap();
    let s = d.services().unwrap();
    assert!(s.len() >= 6);
    assert!(s.iter().any(|x| x.method == BillingMethod::Hourly));
    assert!(s.iter().any(|x| x.method == BillingMethod::Fixed));
    // Contracts (#14): 32 clients on four plans, one older ended contract, and (#67) Orchard
    // Veterinary on per-node billing; seven without.
    let all = d.contracts(None).unwrap();
    assert_eq!(all.len(), 34);
    assert!(s.iter().any(|x| x.method == BillingMethod::PerNode));
    let today = d.today(NOW).unwrap();
    assert_eq!(all.iter().filter(|c| c.state(today) == ContractState::Ended).count(), 1);
    assert!(all.iter().all(|c| c.start_on <= date_text(today)));
    assert!(d.contracts(Some(40)).unwrap().is_empty());
    // Templates (#15): the four plans.
    assert_eq!(d.templates().unwrap().iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), vec!["Backup and security", "Complete care", "Essentials", "Hourly support"]);
}

/// Work types every file starts with (layout 7).
const REMOTE: Id = 1;
const ONSITE: Id = 2;
const TRAVEL: Id = 5;

/// A catalog for contract tests: managed workstation ($45/month), remote and onsite hourly.
fn catalog(d: &Desk) -> (Id, Id, Id) {
    let ws = d.add_service(&Service { kind: ServiceKind::ManagedServices, ..svc("Managed workstation", BillingMethod::Fixed, 4_500) }).unwrap();
    let remote = d.add_service(&Service { kind: ServiceKind::HourlySupport, ..svc("Remote support", BillingMethod::Hourly, 12_500) }).unwrap();
    let onsite = d.add_service(&Service { kind: ServiceKind::HourlySupport, ..svc("Onsite support", BillingMethod::Hourly, 15_000) }).unwrap();
    (ws, remote, onsite)
}

fn cline(service_id: Id, rate: Cents, quantity: i64, work_type_id: Option<Id>) -> ContractLine {
    ContractLine { id: 0, service_id, kind: LineKind::Fixed, description: String::new(), rate, quantity, work_type_id, nodes: NodeCard::default() }
}

fn new_contract(client_id: Id, name: &str, start: &str, lines: Vec<ContractLine>) -> Contract {
    Contract { id: 0, client_id, name: name.into(), start_on: start.into(), end_on: None, currency: String::new(), lines }
}

#[test]
fn contracts_create_edit_and_end() {
    let (mut d, _tech, c) = small();
    let (ws, remote, onsite) = catalog(&d);
    let id = d
        .add_contract(&new_contract(c, " Managed care ", "2026-09-01", vec![cline(ws, 4_500, 12, None), cline(remote, 12_500, 1, None), ContractLine { description: "Onsite visits".into(), ..cline(onsite, 15_000, 1, Some(ONSITE)) }]), NOW)
        .unwrap();
    let k = d.contract(id).unwrap();
    assert_eq!((k.name.as_str(), k.currency.as_str(), k.client_id), ("Managed care", "USD", c));
    assert_eq!(k.lines.iter().map(|l| (l.kind, l.description.as_str())).collect::<Vec<_>>(), vec![(LineKind::Fixed, "Managed workstation"), (LineKind::Hourly, "Remote support"), (LineKind::Hourly, "Onsite visits")]);
    assert_eq!(k.monthly(), 54_000);
    // Refusals leave nothing behind.
    assert!(d.add_contract(&new_contract(c, "Bad", "2026-09-01", vec![cline(remote, 1, 1, Some(REMOTE)), cline(onsite, 1, 1, Some(REMOTE))]), NOW).unwrap_err().contains("Two hourly lines bill Remote support"));
    assert!(d.add_contract(&new_contract(c, "Bad", "Sept", vec![]), NOW).unwrap_err().contains("Start date"));
    assert!(d.add_contract(&new_contract(999, "Bad", "2026-09-01", vec![]), NOW).unwrap_err().contains("client does not exist"));
    assert_eq!(d.contracts(Some(c)).unwrap().len(), 1);
    // Edit: rename, new rate on one line, drop the onsite line, add a backup line.
    let backup = d.add_service(&svc("Cloud backup", BillingMethod::Fixed, 6_000)).unwrap();
    let mut k2 = k.clone();
    k2.name = "Managed care plus".into();
    k2.lines[0].rate = 5_000;
    k2.lines.remove(2);
    k2.lines.push(cline(backup, 6_000, 1, None));
    d.update_contract(&k2).unwrap();
    let k3 = d.contract(id).unwrap();
    assert_eq!(k3.name, "Managed care plus");
    assert_eq!(k3.lines.len(), 3);
    assert_eq!(k3.lines[0].id, k.lines[0].id, "an edited line keeps its id");
    assert_eq!(k3.monthly(), 12 * 5_000 + 6_000);
    let removed: i64 = d.conn.query_row("SELECT COUNT(*) FROM contract_lines WHERE contract_id=?1 AND removed=1", [id], |r| r.get(0)).unwrap();
    assert_eq!(removed, 1, "a dropped line is kept, flagged");
    // A contract stays with its client; lines from elsewhere are refused.
    let other = d.add_client("Other", "").unwrap();
    assert!(d.update_contract(&Contract { client_id: other, ..k3.clone() }).unwrap_err().contains("stays with its client"));
    let mut stray = k3.clone();
    stray.lines[0].id = 9999;
    assert!(d.update_contract(&stray).unwrap_err().contains("not on this contract"));
    // End it.
    assert!(d.end_contract(id, "2026-08-01").unwrap_err().contains("before the start"));
    d.end_contract(id, "2026-12-31").unwrap();
    let ended = d.contract(id).unwrap();
    assert_eq!(ended.end_on.as_deref(), Some("2026-12-31"));
    assert_eq!(ended.state(parse_date("2027-01-01").unwrap()), ContractState::Ended);
    // Never deleted; a service on a contract keeps how it is charged.
    assert!(d.conn.execute("DELETE FROM contracts", []).is_err());
    assert!(d.conn.execute("DELETE FROM contract_lines", []).is_err());
    let mut s = d.service(remote).unwrap();
    s.method = BillingMethod::Fixed;
    assert!(d.update_service(&s).unwrap_err().contains("on contracts"));
}

#[test]
fn unbilled_time_maps_to_the_right_line() {
    let (mut d, tech, c) = small();
    let (ws, remote, onsite) = catalog(&d);
    let other = d.add_client("Other client", "").unwrap();
    let mk = |d: &mut Desk, client: Id, title: &str| d.create_ticket(&NewTicket { client_id: client, title: title.into(), ..Default::default() }, Some(tech), NOW - 90 * 86_400).unwrap();
    let a = mk(&mut d, c, "Printer");
    let b = mk(&mut d, other, "Elsewhere");
    let k = d
        .add_contract(&new_contract(c, "Managed care", "2026-12-01", vec![cline(ws, 4_500, 3, None), cline(remote, 12_500, 1, None), cline(onsite, 15_000, 1, Some(ONSITE))]), NOW)
        .unwrap();
    let lines = d.contract(k).unwrap().lines;
    let (catch_all, onsite_line) = (lines[1].id, lines[2].id);
    let day = 86_400;
    d.log_time(a, tech, 30, None, "remote fix", Some(REMOTE), NOW - day).unwrap();
    d.log_time(a, tech, 45, None, "onsite", Some(ONSITE), NOW - 2 * day).unwrap();
    d.log_time(a, tech, 7, None, "short call", Some(REMOTE), NOW - 3 * day).unwrap();
    d.log_time(a, tech, 20, None, "drive", Some(TRAVEL), NOW - day).unwrap(); // not billable by default
    d.log_time(a, tech, 15, None, "before the contract", Some(REMOTE), NOW - 30 * day).unwrap();
    d.log_time(b, tech, 60, None, "other client", Some(REMOTE), NOW - day).unwrap();
    d.start_timer(a, tech, Some(REMOTE), NOW - 600).unwrap(); // running: not billable yet
    let u = d.unbilled_time(c, NOW).unwrap();
    let got: Vec<(&str, i64, Option<Id>, Cents)> = u.iter().map(|x| (x.on.as_str(), x.minutes, x.line.map(|l| l.line_id), x.amount)).collect();
    assert_eq!(
        got,
        vec![
            ("2026-11-14", 15, None, 0),
            ("2026-12-11", 7, Some(catch_all), 1_458),
            ("2026-12-12", 45, Some(onsite_line), 11_250),
            ("2026-12-13", 30, Some(catch_all), 6_250),
        ],
        "time before the contract is not covered; travel, the running timer and the other client's time are left out"
    );
    assert!(u.iter().all(|x| x.reference == "T-000001"));
    // `before` cuts at a moment: work that started later waits for the next invoice.
    assert_eq!(d.unbilled_time(c, NOW - 2 * day - 50 * 60).unwrap().len(), 2);
    // Ending the contract uncovers later work.
    d.end_contract(k, "2026-12-11").unwrap();
    let u = d.unbilled_time(c, NOW).unwrap();
    assert_eq!(u.iter().filter(|x| x.line.is_some()).count(), 1, "only the 11th is still inside the contract");
}

#[test]
fn contracts_from_templates_copy_the_lines() {
    let (mut d, _tech, c) = small();
    let (ws, remote, onsite) = catalog(&d);
    let t = d
        .add_template(&ContractTemplate {
            id: 0,
            name: "Essentials".into(),
            lines: vec![cline(ws, 4_500, 5, None), cline(remote, 12_500, 1, None), cline(onsite, 15_000, 1, Some(ONSITE))],
            retired: false,
        })
        .unwrap();
    assert!(d.add_template(&ContractTemplate { id: 0, name: "essentials".into(), lines: vec![], retired: false }).unwrap_err().contains("already a template"));
    let k = d.contract_from_template(t, c, "Acme essentials", "2026-12-01", NOW).unwrap();
    let contract = d.contract(k).unwrap();
    let tmpl = d.template(t).unwrap();
    let shape = |ls: &[ContractLine]| ls.iter().map(|l| (l.service_id, l.kind, l.description.clone(), l.rate, l.quantity, l.work_type_id)).collect::<Vec<_>>();
    assert_eq!(shape(&contract.lines), shape(&tmpl.lines), "the contract has a copy of every line");
    // Editing the template changes no contract.
    let mut t2 = tmpl.clone();
    t2.lines[0].rate = 9_900;
    t2.lines.remove(2);
    t2.name = "Essentials 2027".into();
    d.update_template(&t2).unwrap();
    assert_eq!(d.template(t).unwrap().lines.len(), 2);
    assert_eq!(d.template(t).unwrap().lines[0].id, tmpl.lines[0].id, "saved template lines keep their ids");
    assert_eq!(d.contract(k).unwrap(), contract, "the contract is unchanged");
    // A contract's lines saved as a new template.
    let t3 = d.save_contract_as_template(k, "Acme plan").unwrap();
    assert_eq!(shape(&d.template(t3).unwrap().lines), shape(&contract.lines));
    // Retired templates start no contracts; services on templates keep their method.
    d.set_template_retired(t, true).unwrap();
    assert!(d.contract_from_template(t, c, "x", "2026-12-01", NOW).unwrap_err().contains("retired"));
    let mut s = d.service(ws).unwrap();
    s.method = BillingMethod::Hourly;
    assert!(d.update_service(&s).is_err());
}

#[test]
fn each_client_has_a_billing_schedule() {
    let (d, _tech, c) = small();
    assert_eq!(d.billing_schedule(c).unwrap(), BillingSchedule::default(), "monthly on the 1st unless set");
    let p = d.current_period(c, NOW).unwrap();
    assert_eq!((date_text(p.start), date_text(p.end)), ("2026-12-01".into(), "2027-01-01".into()));
    let q = BillingSchedule { frequency: Frequency::Quarterly, day: 31, anchor_month: 2 };
    d.set_billing_schedule(c, &q).unwrap();
    assert_eq!(d.billing_schedule(c).unwrap(), q);
    let p = d.current_period(c, NOW).unwrap();
    assert_eq!((date_text(p.start), date_text(p.end)), ("2026-11-30".into(), "2027-02-28".into()));
    assert!(d.set_billing_schedule(c, &BillingSchedule { day: 0, ..q }).unwrap_err().contains("billing day"));
    assert_eq!(d.billing_schedule(c).unwrap(), q, "a refusal changes nothing");
    assert!(d.billing_schedule(999).is_err());
    // Sample data spreads the three kinds of schedule.
    let mut s = Desk::open_in_memory().unwrap();
    s.seed_demo(20, NOW).unwrap();
    assert_eq!(s.billing_schedule(4).unwrap().frequency, Frequency::Quarterly);
    assert_eq!(s.billing_schedule(8).unwrap().day, 15);
    assert_eq!(s.billing_schedule(1).unwrap(), BillingSchedule::default());
}

#[test]
fn tax_regions_and_which_services_are_taxable() {
    let (d, _tech, c) = small();
    let ny = d.add_tax_region(&TaxRegion { id: 0, name: "New York City".into(), rate_ppm: 88_750, retired: false }).unwrap();
    let tt = d.add_tax_region(&TaxRegion { id: 0, name: "Trinidad and Tobago VAT".into(), rate_ppm: 125_000, retired: false }).unwrap();
    assert!(d.add_tax_region(&TaxRegion { id: 0, name: "new york city".into(), rate_ppm: 1, retired: false }).unwrap_err().contains("already a tax region"));
    assert!(d.conn.execute("UPDATE tax_regions SET rate_ppm=2000000 WHERE id=?1", [ny]).is_err(), "the table refuses a rate over 100%");
    assert_eq!(d.client_tax_region(c).unwrap(), None);
    d.set_client_tax_region(c, Some(ny)).unwrap();
    assert_eq!(d.client_tax_region(c).unwrap().unwrap().rate_ppm, 88_750);
    let mut r = d.tax_region(ny).unwrap();
    r.rate_ppm = 90_000;
    d.update_tax_region(&r).unwrap();
    assert_eq!(d.client_tax_region(c).unwrap().unwrap().rate_ppm, 90_000);
    d.set_tax_region_retired(tt, true).unwrap();
    let other = d.add_client("Other", "").unwrap();
    assert!(d.set_client_tax_region(other, Some(tt)).unwrap_err().contains("retired"));
    d.set_client_tax_region(c, None).unwrap();
    assert_eq!(d.client_tax_region(c).unwrap(), None);
    // Services carry a taxable flag.
    let labour = d.add_service(&Service { taxable: false, ..svc("Remote support", BillingMethod::Hourly, 12_500) }).unwrap();
    assert!(!d.service(labour).unwrap().taxable);
    let mut s = d.service(labour).unwrap();
    s.taxable = true;
    d.update_service(&s).unwrap();
    assert!(d.service(labour).unwrap().taxable);
    // Sample data: three regions, most clients in one, labour not taxed.
    let mut x = Desk::open_in_memory().unwrap();
    x.seed_demo(20, NOW).unwrap();
    assert_eq!(x.tax_regions().unwrap().len(), 3);
    assert_eq!(x.client_tax_region(10).unwrap().unwrap().name, "Trinidad and Tobago VAT");
    assert_eq!(x.client_tax_region(20).unwrap(), None);
    assert!(x.services().unwrap().iter().all(|s| s.taxable == (s.method != BillingMethod::Hourly)));
}

#[test]
fn our_company_record_and_logo() {
    let (d, _tech, c) = small();
    assert!(d.set_company(&Company::default()).unwrap_err().contains("company's name"));
    let co = Company {
        name: " Example IT Services ".into(),
        address: "100 Example Street\nNew York, NY 10001".into(),
        tax_number: "EIN 00-0000000".into(),
        payment_instructions: "ACH to account 000".into(),
        terms_days: 15,
        time_zone: "America/Port_of_Spain".into(),
        ..Company::default()
    };
    d.set_company(&co).unwrap();
    let got = d.company().unwrap();
    assert_eq!(got.name, "Example IT Services");
    assert_eq!(got.address, co.address);
    assert_eq!(got.terms_days, 15);
    // The billing time zone follows the company: 2026-12-15 03:00 UTC is still the 14th in
    // Port of Spain (UTC-4).
    assert_eq!(date_text(d.today(1_797_303_600).unwrap()), "2026-12-14");
    let _ = c;
    // Logo: PNG or JPEG only, kept in the file, removable.
    assert!(d.set_logo(Some(b"GIF89a....")).unwrap_err().contains("PNG or JPEG"));
    let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
    d.set_logo(Some(&png)).unwrap();
    assert_eq!(d.logo().unwrap(), Some((png, "png".to_string())));
    d.set_logo(None).unwrap();
    assert!(d.logo().unwrap().is_none());
    assert!(d.conn.execute("INSERT INTO company(id) VALUES (2)", []).is_err(), "one company row only");
}

/// A client with a contract (3 workstations, remote catch-all, onsite), New York tax, and
/// December time: 30 + 7 minutes remote, 45 onsite, 15 before the contract.
fn billing_desk() -> (Desk, Id, Id, Id) {
    let (mut d, tech, c) = small();
    let (ws, remote, onsite) = catalog(&d);
    for s in [remote, onsite] {
        let mut x = d.service(s).unwrap();
        x.taxable = false;
        d.update_service(&x).unwrap();
    }
    let ny = d.add_tax_region(&TaxRegion { id: 0, name: "New York City".into(), rate_ppm: 88_750, retired: false }).unwrap();
    d.set_client_tax_region(c, Some(ny)).unwrap();
    let k = d
        .add_contract(&new_contract(c, "Managed care", "2026-11-15", vec![cline(ws, 4_500, 3, None), cline(remote, 12_500, 1, None), cline(onsite, 15_000, 1, Some(ONSITE))]), NOW)
        .unwrap();
    let t = d.create_ticket(&NewTicket { client_id: c, title: "Printer".into(), ..Default::default() }, Some(tech), NOW - 90 * 86_400).unwrap();
    let day = 86_400;
    d.log_time(t, tech, 30, None, "remote fix", Some(REMOTE), NOW - day).unwrap();
    d.log_time(t, tech, 45, None, "onsite", Some(ONSITE), NOW - 2 * day).unwrap();
    d.log_time(t, tech, 7, None, "short call", Some(REMOTE), NOW - 3 * day).unwrap();
    d.log_time(t, tech, 15, None, "before the contract", Some(REMOTE), NOW - 60 * day).unwrap();
    (d, tech, c, k)
}

fn company(d: &Desk) {
    d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
}

#[test]
fn invoices_generate_drafts_from_contracts_and_time() {
    let (mut d, _tech, c, _k) = billing_desk();
    let dec = parse_date("2026-12-14").unwrap();
    let id = d.generate_invoice(c, dec, NOW).unwrap();
    let inv = d.invoice(id).unwrap();
    assert_eq!((inv.state, inv.number.clone(), inv.period_start.as_str(), inv.period_end.as_str()), (InvoiceState::Draft, None, "2026-12-01", "2026-12-31"));
    assert_eq!(inv.currency, "USD");
    let got: Vec<(InvoiceLineKind, i64, Cents, Cents, Cents)> = inv.lines.iter().map(|l| (l.kind, l.quantity, l.unit_price, l.amount, l.tax)).collect();
    assert_eq!(
        got,
        vec![
            (InvoiceLineKind::Fixed, 3, 4_500, 13_500, 1_198), // $135.00 x 8.875% = $11.98125 -> $11.98
            (InvoiceLineKind::Hourly, 37, 12_500, 7_708, 0),   // 37 min at $125 = $77.0833 -> $77.08
            (InvoiceLineKind::Hourly, 45, 15_000, 11_250, 0),
        ]
    );
    assert_eq!(inv.totals, Totals { subtotal: 32_458, tax: 1_198, total: 33_656 });
    assert_eq!(d.billed_time(id).unwrap().len(), 3);
    // What is billed is no longer unbilled; time before the contract stays uncovered.
    let left = d.unbilled_time(c, NOW).unwrap();
    assert_eq!(left.iter().map(|u| (u.minutes, u.line.is_some())).collect::<Vec<_>>(), vec![(15, false)]);
    assert!(d.generate_invoice(c, dec, NOW).unwrap_err().contains("already has an invoice for Dec 1 \u{2013} Dec 31, 2026"));
    // November: the contract started on the 15th, so no November month; nothing to bill.
    assert!(d.generate_invoice(c, parse_date("2026-11-20").unwrap(), NOW).unwrap_err().starts_with("Nothing to bill"));
    // January charges January only: December is not charged twice.
    let jan = d.generate_invoice(c, parse_date("2027-01-05").unwrap(), NOW).unwrap();
    assert_eq!(d.invoice(jan).unwrap().lines.iter().map(|l| (l.kind, l.amount)).collect::<Vec<_>>(), vec![(InvoiceLineKind::Fixed, 13_500)]);
    // Generating for everyone skips clients already invoiced.
    let rep = d.generate_invoices(dec, NOW).unwrap();
    assert_eq!((rep.made.len(), rep.already), (0, 1));
}

#[test]
fn time_is_billed_once_enforced_by_the_schema() {
    let (mut d, _tech, c, _k) = billing_desk();
    let id = d.generate_invoice(c, parse_date("2026-12-14").unwrap(), NOW).unwrap();
    let billed = d.billed_time(id).unwrap();
    let other = d.add_client("Other", "").unwrap();
    d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at) VALUES (?1,'2026-12-01','2026-12-31',0)", [other]).unwrap();
    let inv2 = d.conn.last_insert_rowid();
    d.conn.execute("INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (?1,'manual','x',1,1,1,0,0)", [inv2]).unwrap();
    let line2 = d.conn.last_insert_rowid();
    let again = d.conn.execute("INSERT INTO invoice_time(time_entry_id, invoice_line_id) VALUES (?1,?2)", params![billed[0].entry_id, line2]);
    assert!(again.is_err(), "the same time entry on a second line is refused by the table itself");
    let fixed = d.invoice(id).unwrap().lines[0].clone();
    let month = d.conn.execute("INSERT INTO invoice_months(contract_line_id, month_start, invoice_line_id) VALUES (?1,'2026-12-01',?2)", params![fixed.contract_line_id, line2]);
    assert!(month.is_err(), "a month of a fixed fee charged twice is refused by the table");
    assert!(d.conn.execute("UPDATE time_entries SET billable=0 WHERE id=?1", [billed[0].entry_id]).is_err(), "billed time cannot change");
    // Removing a line from the draft frees its time for the next invoice.
    let hourly = d.invoice(id).unwrap().lines[1].id;
    d.remove_invoice_line(id, hourly).unwrap();
    assert_eq!(d.unbilled_time(c, NOW).unwrap().iter().filter(|u| u.line.is_some()).count(), 2);
    // Deleting the draft frees everything; generating again bills it all once.
    d.delete_draft(id).unwrap();
    assert_eq!(d.unbilled_time(c, NOW).unwrap().iter().filter(|u| u.line.is_some()).count(), 3);
    let id = d.generate_invoice(c, parse_date("2026-12-14").unwrap(), NOW).unwrap();
    assert_eq!(d.invoice(id).unwrap().lines.len(), 3);
}

#[test]
fn drafts_edit_then_finalize_with_gapless_numbers_and_lock() {
    let (mut d, _tech, c, _k) = billing_desk();
    let id = d.generate_invoice(c, parse_date("2026-12-14").unwrap(), NOW).unwrap();
    let setup = d.add_invoice_line(id, " Setup of new laptop ", 10_000, true).unwrap();
    d.set_invoice_line_text(id, setup, "Laptop setup").unwrap();
    assert!(d.set_invoice_line_text(id, setup, " ").unwrap_err().contains("Describe"));
    let inv = d.invoice(id).unwrap();
    let l = inv.lines.iter().find(|l| l.id == setup).unwrap();
    assert_eq!((l.description.as_str(), l.amount, l.tax), ("Laptop setup", 10_000, 888), "manual lines are taxed at the invoice's rate");
    // No company yet: refused, and no number is used.
    assert!(d.finalize_invoice(id, NOW).unwrap_err().contains("Our company"));
    company(&d);
    let n = d.finalize_invoice(id, NOW).unwrap();
    assert_eq!(n, "INV-00001");
    let inv = d.invoice(id).unwrap();
    assert_eq!((inv.state, inv.issued_on.as_deref(), inv.due_on.as_deref()), (InvoiceState::Finalized, Some("2026-12-14"), Some("2027-01-13")));
    assert_eq!((inv.parties.from_name.as_str(), inv.parties.bill_to.as_str()), ("Example IT", "Acme"));
    // Frozen: our company and the client as issued, even after they change.
    d.set_company(&Company { name: "Renamed IT".into(), ..Company::default() }).unwrap();
    assert_eq!(d.invoice(id).unwrap().parties.from_name, "Example IT");
    // Nothing about it can change, through the Desk or straight SQL.
    assert!(d.finalize_invoice(id, NOW).unwrap_err().contains("already finalized"));
    assert!(d.add_invoice_line(id, "x", 1, false).unwrap_err().contains("cannot change"));
    assert!(d.remove_invoice_line(id, setup).unwrap_err().contains("cannot change"));
    assert!(d.delete_draft(id).unwrap_err().contains("cannot change"));
    let sql = |s: &str| d.conn.execute(s, [id]);
    assert!(sql("UPDATE invoices SET due_on='2030-01-01' WHERE id=?1").is_err());
    assert!(sql("DELETE FROM invoices WHERE id=?1").is_err());
    assert!(sql("UPDATE invoice_lines SET amount=1 WHERE invoice_id=?1").is_err());
    assert!(sql("DELETE FROM invoice_lines WHERE invoice_id=?1").is_err());
    assert!(sql("INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (?1,'manual','x',1,1,1,0,0)").is_err());
    assert!(sql("DELETE FROM invoice_time WHERE invoice_line_id IN (SELECT id FROM invoice_lines WHERE invoice_id=?1)").is_err());
    assert!(sql("DELETE FROM invoice_months WHERE invoice_line_id IN (SELECT id FROM invoice_lines WHERE invoice_id=?1)").is_err());
    assert_eq!(d.invoice(id).unwrap(), inv);
    // A refused finalize (no lines) uses no number; the next one is INV-00002.
    let jan = d.generate_invoice(c, parse_date("2027-01-05").unwrap(), NOW).unwrap();
    let only = d.invoice(jan).unwrap().lines[0].id;
    d.remove_invoice_line(jan, only).unwrap();
    assert!(d.finalize_invoice(jan, NOW).unwrap_err().contains("at least one line"));
    d.add_invoice_line(jan, "Project deposit", 50_000, false).unwrap();
    assert_eq!(d.finalize_invoice(jan, NOW).unwrap(), "INV-00002");
    // Issued numbers only step by one, and a finalized invoice must take its number.
    assert!(d.conn.execute("UPDATE invoice_counter SET last_issued = last_issued + 2", []).is_err());
    assert!(d.conn.execute("UPDATE invoice_counter SET next = last_issued", []).is_err());
    let other = d.add_client("Other", "").unwrap();
    d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at) VALUES (?1,'2026-12-01','2026-12-31',0)", [other]).unwrap();
    let raw = d.conn.last_insert_rowid();
    assert!(d.conn.execute("UPDATE invoices SET state='finalized', number='INV-00099', issued_on='2026-12-14', due_on='2026-12-14' WHERE id=?1", [raw]).is_err());
    assert!(d.conn.execute("INSERT INTO invoices(client_id, state, number, period_start, period_end, issued_on, due_on, created_at) VALUES (?1,'finalized','INV-00050','a','b','c','d',0)", [other]).is_err());
    let nums: Vec<String> = d.invoices(None, Some(InvoiceState::Finalized)).unwrap().into_iter().filter_map(|s| s.number).collect();
    assert_eq!(nums, vec!["INV-00002", "INV-00001"]);
}

#[test]
fn invoice_numbering_prefix_and_next_number_carry_on_without_reuse() {
    let (mut d, _tech, c, _k) = billing_desk();
    company(&d);
    let finalize = |d: &mut Desk, on: &str| {
        let id = d.generate_invoice(c, parse_date(on).unwrap(), NOW).unwrap();
        d.add_invoice_line(id, "Project work", 10_000, false).unwrap();
        d.finalize_invoice(id, NOW).unwrap()
    };
    // The default is the first version's look.
    assert_eq!(d.invoice_numbering().unwrap(), InvoiceNumbering::default());
    assert_eq!(d.last_invoice_number().unwrap(), 0);
    assert_eq!(finalize(&mut d, "2026-12-20"), "INV-00001");
    assert_eq!(d.invoice_numbering().unwrap().next, 2);
    assert_eq!(d.last_invoice_number().unwrap(), 1);
    // Lowering to or below the last issued is refused with a sentence and changes nothing.
    let syn = InvoiceNumbering { prefix: "SYN-".into(), digits: 6, next: 1 };
    let err = d.set_invoice_numbering(&syn).unwrap_err();
    assert!(err.contains("above 1, the last invoice number issued"), "{err}");
    assert!(d.set_invoice_numbering(&InvoiceNumbering { prefix: "SY N".into(), ..syn.clone() }).unwrap_err().contains("no spaces"));
    assert_eq!(d.invoice_numbering().unwrap(), InvoiceNumbering { next: 2, ..Default::default() });
    // An MSP coming from another system carries on from its last number.
    d.set_invoice_numbering(&InvoiceNumbering { next: 13_000, ..syn.clone() }).unwrap();
    d.set_invoice_numbering(&InvoiceNumbering { next: 12_000, ..syn.clone() }).unwrap();
    assert_eq!(finalize(&mut d, "2027-01-05"), "SYN-012000", "finalizing uses the setting");
    assert_eq!(finalize(&mut d, "2027-02-05"), "SYN-012001", "no gaps from there on");
    assert_eq!(d.last_invoice_number().unwrap(), 12_001);
    assert!(d.set_invoice_numbering(&InvoiceNumbering { next: 12_001, ..syn.clone() }).unwrap_err().contains("above 12001"));
    // Issued invoices keep the number they were issued with.
    let mut nums: Vec<String> = d.invoices(None, Some(InvoiceState::Finalized)).unwrap().into_iter().filter_map(|s| s.number).collect();
    nums.sort();
    assert_eq!(nums, vec!["INV-00001", "SYN-012000", "SYN-012001"]);
    // The schema holds the same rules against straight SQL.
    assert!(d.conn.execute("UPDATE invoice_counter SET next = 12001", []).is_err(), "at the last issued");
    assert!(d.conn.execute("UPDATE invoice_counter SET next = 5", []).is_err(), "below the last issued");
    assert!(d.conn.execute("UPDATE invoice_counter SET last_issued = 5", []).is_err());
    assert!(d.conn.execute("UPDATE invoice_counter SET digits = 0", []).is_err());
    let draft = d.generate_invoice(c, parse_date("2027-03-05").unwrap(), NOW).unwrap();
    let wrong = d.conn.execute_batch(&format!(
        "BEGIN; UPDATE invoice_counter SET last_issued = next, next = next + 1;
         UPDATE invoices SET state='finalized', number='INV-12002', issued_on='2026-12-14', due_on='2026-12-14' WHERE id={draft}; COMMIT;"
    ));
    assert!(wrong.is_err(), "a finalized invoice takes the number in the current look");
    d.conn.execute_batch("ROLLBACK").ok();
    assert_eq!(d.invoice_numbering().unwrap(), InvoiceNumbering { next: 12_002, ..syn });
    assert_eq!(d.finalize_invoice(draft, NOW).unwrap(), "SYN-012002");
}

/// A real layout-16 file (before #45) with two finalized invoices, written by the old steps.
#[test]
fn layout16_invoices_keep_their_numbers_and_numbering_carries_on() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..15] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "PRAGMA user_version=16;
             INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO invoices(id, client_id, period_start, period_end, created_at) VALUES (1, 1, '2026-10-01', '2026-10-31', 0), (2, 1, '2026-11-01', '2026-11-30', 0), (3, 1, '2026-12-01', '2026-12-31', 0);
             INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (1,'manual','a',1,100,100,0,0), (2,'manual','b',1,200,200,0,0), (3,'manual','c',1,300,300,0,0);
             UPDATE invoice_counter SET next = next + 1;
             UPDATE invoices SET state='finalized', number='INV-00001', issued_on='2026-10-31', due_on='2026-11-30' WHERE id=1;
             UPDATE invoice_counter SET next = next + 1;
             UPDATE invoices SET state='finalized', number='INV-00002', issued_on='2026-11-30', due_on='2026-12-30' WHERE id=2;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert!(dir.path().join("psa.db.layout16-backup").exists());
    let nums: Vec<Option<String>> = [1, 2, 3].iter().map(|i| d.invoice(*i).unwrap().number).collect();
    assert_eq!(nums, vec![Some("INV-00001".into()), Some("INV-00002".into()), None], "issued numbers are kept as issued");
    assert_eq!(d.invoice_numbering().unwrap(), InvoiceNumbering { next: 3, ..Default::default() });
    assert_eq!(d.last_invoice_number().unwrap(), 2);
    assert!(d.set_invoice_numbering(&InvoiceNumbering { next: 2, ..Default::default() }).unwrap_err().contains("above 2"));
    company(&d);
    assert_eq!(d.finalize_invoice(3, NOW).unwrap(), "INV-00003", "the current format carries on unchanged");
    assert!(d.conn.execute("UPDATE invoices SET number='X' WHERE id=1", []).is_err(), "finalized invoices stay locked");
}

#[test]
fn sample_invoices_are_numbered_in_order_with_some_drafts() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(400, NOW).unwrap();
    let fin = d.invoices(None, Some(InvoiceState::Finalized)).unwrap();
    let drafts = d.invoices(None, Some(InvoiceState::Draft)).unwrap();
    assert!(fin.len() > 40, "two periods back for each contract client: {}", fin.len());
    assert!(!drafts.is_empty() && drafts.iter().all(|x| x.client_id % 3 == 0));
    let mut nums: Vec<String> = fin.iter().filter_map(|x| x.number.clone()).collect();
    nums.sort();
    assert_eq!(nums, (1..=fin.len() as i64).map(fmt_invoice_number).collect::<Vec<_>>(), "no gaps");
    assert!(fin.iter().all(|x| x.total > 0));
    // Payments (#21): paid, part-paid and unpaid invoices, and money owed by age.
    assert!(fin.iter().any(|x| x.paid == x.total) && fin.iter().any(|x| x.paid > 0 && x.paid < x.total) && fin.iter().any(|x| x.paid == 0));
    assert!(d.ageing_by_client(NOW).unwrap().1.total > 0);
    // A quarterly client has one invoice for October to December, issued today.
    let q = d.invoices(Some(4), None).unwrap();
    assert_eq!(q.iter().map(|x| (x.period_start.as_str(), x.issued_on.as_deref())).collect::<Vec<_>>(), vec![("2026-10-01", Some("2026-12-14"))]);
    // Deterministic.
    let mut again = Desk::open_in_memory().unwrap();
    again.seed_demo(400, NOW).unwrap();
    assert_eq!(again.invoices(None, None).unwrap(), d.invoices(None, None).unwrap());
}

#[test]
fn payments_full_and_part_and_money_owed_by_age() {
    let (mut d, _tech, c, _k) = billing_desk();
    company(&d);
    // November invoice issued Nov 1, due Dec 1 (13 days late on Dec 14); December issued today.
    let jan_k = d.generate_invoice(c, parse_date("2026-12-14").unwrap(), NOW).unwrap();
    d.finalize_invoice_on(jan_k, parse_date("2026-11-01").unwrap(), None, NOW).unwrap();
    let inv = d.invoice_summary(jan_k).unwrap();
    assert_eq!((inv.total, inv.paid, inv.due_on.as_deref()), (33_656, 0, Some("2026-12-01")));
    let today = parse_date("2026-12-14").unwrap();
    assert_eq!(d.client_ageing(c, NOW).unwrap(), Ageing { days_1_30: 33_656, total: 33_656, ..Ageing::default() });
    // Part payment, then too much, then the rest.
    d.record_payment(jan_k, today, 10_000, PaymentMethod::Check, "Check 1001", NOW).unwrap();
    assert_eq!(d.invoice_summary(jan_k).unwrap().paid, 10_000);
    assert_eq!(d.client_ageing(c, NOW).unwrap().days_1_30, 23_656);
    // (More than is owed is an overpayment since #34: tests_credits.rs.)
    assert!(d.record_payment(jan_k, parse_date("2026-12-15").unwrap(), 1, PaymentMethod::Ach, "", NOW).unwrap_err().contains("after today"));
    d.record_payment(jan_k, today, 23_656, PaymentMethod::Ach, "", NOW).unwrap();
    assert!(d.record_payment(jan_k, today, 1, PaymentMethod::Ach, "", NOW).unwrap_err().contains("paid in full"));
    assert_eq!(d.client_ageing(c, NOW).unwrap(), Ageing::default(), "paid: nothing owed");
    let p = d.invoice_payments(jan_k).unwrap();
    assert_eq!(p.iter().map(|x| (x.amount, x.method, x.reference.as_str())).collect::<Vec<_>>(), vec![(10_000, PaymentMethod::Check, "Check 1001"), (23_656, PaymentMethod::Ach, "")]);
    // Drafts cannot be paid; the tables refuse what the Desk refuses.
    let draft = d.generate_invoice(c, parse_date("2027-01-05").unwrap(), NOW).unwrap();
    assert!(d.record_payment(draft, today, 1, PaymentMethod::Ach, "", NOW).unwrap_err().contains("Finalize"));
    let sql = |s: &str| d.conn.execute(s, []);
    assert!(sql("UPDATE payments SET amount = 1").is_err(), "payments are history");
    assert!(sql("DELETE FROM payment_allocations").is_err());
    d.conn.execute("INSERT INTO payments(client_id, received_on, amount, method, recorded_at) VALUES (?1,'2026-12-14',500000,'ach',0)", [c]).unwrap();
    let raw = d.conn.last_insert_rowid();
    assert!(d.conn.execute("INSERT INTO payment_allocations(payment_id, invoice_id, amount) VALUES (?1,?2,1)", params![raw, jan_k]).is_err(), "more than the invoice owes");
    assert!(d.conn.execute("INSERT INTO payment_allocations(payment_id, invoice_id, amount) VALUES (?1,?2,1)", params![raw, draft]).is_err(), "a draft");
    // Ageing across clients, with a part-paid invoice in the 31-60 bucket.
    let (other, _) = {
        let o = d.add_client("Other", "").unwrap();
        let (ws, _, _) = (d.services().unwrap()[0].id, 0, 0);
        d.add_contract(&new_contract(o, "Plan", "2026-09-01", vec![cline(ws, 10_000, 1, None)]), NOW).unwrap();
        (o, ())
    };
    let oct = d.generate_invoice(other, parse_date("2026-10-10").unwrap(), NOW).unwrap();
    d.finalize_invoice_on(oct, parse_date("2026-10-01").unwrap(), None, NOW).unwrap(); // due Oct 31: 44 days late
    d.record_payment(oct, parse_date("2026-11-02").unwrap(), 2_500, PaymentMethod::Card, "", NOW).unwrap();
    let (rows, sum) = d.ageing_by_client(NOW).unwrap();
    assert_eq!(rows.len(), 1, "only clients who owe");
    assert_eq!((rows[0].1.as_str(), rows[0].2.days_31_60), ("Other", 10_000 - 2_500), "no tax region: $100.00 less $25.00 paid");
    assert_eq!(sum.total, 7_500);
}

#[test]
fn client_summary_brings_every_part_together() {
    let (mut d, tech, c, k) = billing_desk();
    company(&d);
    // Tickets: the one from billing_desk (90 days old) plus a newer one past its due date.
    let late = d.create_ticket(&NewTicket { client_id: c, title: "Backup failing".into(), ..Default::default() }, Some(tech), NOW - 3 * 86_400).unwrap();
    d.set_due(late, Some(NOW - 86_400), NOW).unwrap();
    let nov = d.generate_invoice(c, parse_date("2026-12-14").unwrap(), NOW).unwrap();
    d.finalize_invoice_on(nov, parse_date("2026-11-01").unwrap(), None, NOW).unwrap();
    d.record_payment(nov, parse_date("2026-12-01").unwrap(), 10_000, PaymentMethod::Ach, "", NOW).unwrap();
    let t = d.ticket(late).unwrap();
    d.log_time(t.id, tech, 50, None, "triage", Some(REMOTE), NOW - 3_600).unwrap();
    let loc = d.add_location(&Location { id: 0, client_id: c, name: "Head office".into(), address: "1 Main St\nNew York".into() }).unwrap();
    assert!(d.add_location(&Location { id: 0, client_id: c, name: "".into(), address: String::new() }).unwrap_err().contains("Give the location a name"));
    d.update_location(&Location { id: loc, client_id: c, name: "Head office (3rd floor)".into(), address: "1 Main St".into() }).unwrap();
    let other = d.add_client("Other", "").unwrap();
    assert!(d.update_location(&Location { id: loc, client_id: other, name: "x".into(), address: String::new() }).is_err(), "a location stays with its client");
    d.set_client_notes(c, "  Key at reception.  ").unwrap();
    d.add_contact(c, "Dana Reyes", "dana@example.com", "555-0101").unwrap();

    let s = d.client_summary(c, NOW).unwrap();
    assert_eq!(s.client.notes, "Key at reception.");
    assert_eq!((s.tickets.open, s.tickets.overdue), (2, 2), "the old one is past its SLA, the new one past its due date");
    assert_eq!(s.tickets.late[0].title, "Printer", "oldest first");
    assert!(s.tickets.oldest.is_empty(), "both are listed as late, so neither is listed again");
    assert_eq!(s.tickets.late.last().map(|t| t.id), Some(late));
    assert_eq!(s.owed, Ageing { days_1_30: 33_656 - 10_000, total: 23_656, ..Ageing::default() }, "due Dec 1, part paid");
    assert_eq!(s.unbilled, UnbilledSummary { pieces: 2, minutes: 65, amount: hourly_amount(50, 12_500), uncovered_minutes: 15 });
    assert_eq!(s.contracts.iter().map(|x| x.id).collect::<Vec<_>>(), vec![k]);
    assert_eq!(s.contacts.len(), 1);
    assert_eq!(s.locations.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), vec!["Head office (3rd floor)"]);
    // Sample data: a main office each, notes on some.
    let mut x = Desk::open_in_memory().unwrap();
    x.seed_demo(50, NOW).unwrap();
    assert_eq!(x.locations(4).unwrap().len(), 2);
    assert!(!x.client(3).unwrap().notes.is_empty());
}
