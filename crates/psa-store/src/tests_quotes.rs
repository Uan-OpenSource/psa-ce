//! Quotes (#41): versions, numbering, expiry, the client's answer and conversion.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
const DAY: Ts = 86_400;

struct F {
    d: Desk,
    acme: Id,
    laptop: Id,
    labor: Id,
    seat: Id,
}

fn setup() -> F {
    let d = Desk::open_in_memory().unwrap();
    let acme = d.add_client("Acme", "555-0100").unwrap();
    let laptop = d.add_charge_item(&ChargeItem { id: 0, name: "Laptop".into(), category: ChargeCategory::Hardware, unit: ChargeUnit::Each, cost: 70_000, price: 89_900, taxable: true, contract_covers: false, draws_prepaid: false, retired: false }).unwrap();
    let labor = d.add_charge_item(&ChargeItem { id: 0, name: "Setup labour".into(), category: ChargeCategory::Labor, unit: ChargeUnit::Hour, cost: 4_000, price: 12_500, taxable: false, contract_covers: false, draws_prepaid: false, retired: false }).unwrap();
    let seat = d.add_service(&Service { id: 0, name: "Managed seat".into(), kind: ServiceKind::ManagedServices, method: BillingMethod::Fixed, rate: 4_500, taxable: true, retired: false }).unwrap();
    let region = d.add_tax_region(&TaxRegion { id: 0, name: "State".into(), rate_ppm: 100_000, retired: false }).unwrap();
    d.set_client_tax_region(acme, Some(region)).unwrap();
    F { d, acme, laptop, labor, seat }
}

fn lf(kind: QuoteLineKind, item: Option<Id>, q: &str, p: &str, taxable: bool) -> QuoteLineForm {
    QuoteLineForm { kind, item_id: item, description: if item.is_none() { "Cabling".into() } else { String::new() }, quantity: q.into(), unit_price: p.into(), taxable }
}

fn form(f: &F, id: Option<Id>) -> QuoteForm {
    QuoteForm {
        id,
        client_id: f.acme,
        contact_id: None,
        title: "Front desk refresh".into(),
        valid_until: String::new(),
        notes: "Prices include delivery.".into(),
        lines: vec![
            lf(QuoteLineKind::Product, Some(f.laptop), "2", "", true),
            lf(QuoteLineKind::Labour, Some(f.labor), "1.5", "", false),
            lf(QuoteLineKind::Service, Some(f.seat), "2", "", true),
            lf(QuoteLineKind::Custom, None, "1", "250", false),
        ],
    }
}

#[test]
fn a_draft_is_numbered_and_frozen_when_sent_and_changes_by_new_versions() {
    let mut f = setup();
    let id = f.d.save_quote(&form(&f, None), None, NOW).unwrap();
    let q = f.d.quote(id).unwrap();
    assert_eq!((q.number.as_deref(), q.reference().as_str(), q.newest().valid_until.as_str()), (None, "Draft", "2027-01-13"), "valid for the default 30 days");
    assert_eq!(q.newest().tax_rate_ppm, Some(100_000), "a draft shows today's rate");
    // The draft changes freely.
    let mut fm = form(&f, Some(id));
    fm.lines.pop();
    f.d.save_quote(&fm, None, NOW).unwrap();
    assert_eq!(f.d.quote(id).unwrap().newest().lines.len(), 3);
    // Sending numbers it and freezes it.
    let v = f.d.mark_quote_sent(id, None, NOW).unwrap();
    assert_eq!(v.state, QuoteState::Sent);
    let q = f.d.quote(id).unwrap();
    assert_eq!(q.reference(), "Q-00001");
    assert!(f.d.save_quote(&form(&f, Some(id)), None, NOW).unwrap_err().contains("new version"));
    // The tables refuse it too.
    assert!(f.d.conn.execute("UPDATE quote_lines SET quantity=9 WHERE version_id=?1", [v.id]).is_err());
    assert!(f.d.conn.execute("INSERT INTO quote_lines(version_id, position, kind, description, quantity, unit_price, taxable) VALUES (?1,9,'custom','x',1,1,0)", [v.id]).is_err());
    assert!(f.d.conn.execute("DELETE FROM quote_versions WHERE id=?1", [v.id]).is_err());
    assert!(f.d.conn.execute("UPDATE quote_versions SET state='draft', sent_at=NULL WHERE id=?1", [v.id]).is_err());
    assert!(f.d.conn.execute("UPDATE quotes SET number='Q-9' WHERE id=?1", [id]).is_err());
    // A later rate change does not move a sent version.
    f.d.conn.execute("UPDATE tax_regions SET rate_ppm=200000", []).unwrap();
    assert_eq!(f.d.quote(id).unwrap().versions[0].tax_rate_ppm, Some(100_000));
    // A new version copies the lines and keeps the number.
    assert_eq!(f.d.new_quote_version(id, NOW + DAY).unwrap(), 2);
    let q = f.d.quote(id).unwrap();
    assert_eq!((q.reference().as_str(), q.newest().lines.len(), q.newest().state), ("Q-00001 v2", 3, QuoteState::Draft));
    assert_eq!(q.newest().tax_rate_ppm, Some(200_000), "the new draft is priced at today's rate");
    f.d.mark_quote_sent(id, None, NOW + DAY).unwrap();
    assert_eq!(f.d.quote(id).unwrap().number.as_deref(), Some("Q-00001"), "one number for every version");
    // A second quote takes the next number.
    let id2 = f.d.save_quote(&form(&f, None), None, NOW).unwrap();
    f.d.mark_quote_sent(id2, None, NOW).unwrap();
    assert_eq!(f.d.quote(id2).unwrap().number.as_deref(), Some("Q-00002"));
}

#[test]
fn an_expired_quote_cannot_be_accepted_until_a_new_version_is_sent() {
    let mut f = setup();
    let id = f.d.save_quote(&QuoteForm { valid_until: "2026-12-20".into(), ..form(&f, None) }, None, NOW).unwrap();
    f.d.mark_quote_sent(id, None, NOW).unwrap();
    let later = NOW + 7 * DAY; // 2026-12-21
    assert!(f.d.record_quote_answer(id, true, "Pat", "", None, later).unwrap_err().contains("expired"));
    f.d.new_quote_version(id, later).unwrap();
    assert!(f.d.record_quote_answer(id, true, "Pat", "", None, later).unwrap_err().contains("Send the quote"));
    f.d.mark_quote_sent(id, None, later).unwrap();
    assert!(f.d.record_quote_answer(id, true, " ", "", None, later).unwrap_err().contains("who answered"));
    f.d.record_quote_answer(id, true, "Pat Lee", "PO 4471", None, later).unwrap();
    let a = f.d.quote(id).unwrap().newest().answer.clone().unwrap();
    assert_eq!((a.accepted, a.client_person.as_str(), a.note.as_str()), (true, "Pat Lee", "PO 4471"));
    assert!(f.d.record_quote_answer(id, false, "Pat", "", None, later).unwrap_err().contains("already recorded"));
    assert!(f.d.new_quote_version(id, later).unwrap_err().contains("accepted"));
    // A client may still decline an expired quote.
    let id2 = f.d.save_quote(&QuoteForm { valid_until: "2026-12-20".into(), ..form(&f, None) }, None, NOW).unwrap();
    f.d.mark_quote_sent(id2, None, NOW).unwrap();
    f.d.record_quote_answer(id2, false, "Pat", "Went elsewhere", None, later).unwrap();
    assert_eq!(f.d.quote(id2).unwrap().newest().state, QuoteState::Declined);
}

fn accepted(f: &mut F) -> Id {
    let id = f.d.save_quote(&form(f, None), None, NOW).unwrap();
    f.d.mark_quote_sent(id, None, NOW).unwrap();
    f.d.record_quote_answer(id, true, "Pat", "", None, NOW).unwrap();
    id
}

fn counts(d: &Desk) -> (i64, i64, i64) {
    let n = |t: &str| d.conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap();
    (n("invoices"), n("contracts"), n("projects"))
}

#[test]
fn accepting_a_quote_creates_nothing_billable() {
    let mut f = setup();
    let before = counts(&f.d);
    let id = accepted(&mut f);
    assert_eq!(counts(&f.d), before, "no invoice, contract or project");
    let q = f.d.quote(id).unwrap();
    assert_eq!((q.contract_id, q.project_id, q.invoice_ids.len(), q.uses.len()), (None, None, 0, 0));
    let a = q.newest().answer.clone().unwrap();
    assert_eq!((a.accepted, a.client_person.as_str()), (true, "Pat"), "who and when are recorded");
    assert_eq!(f.d.quote_quoted_billed(id).unwrap().1, 0);
}

#[test]
fn an_accepted_quote_becomes_a_contract_and_one_off_invoices_for_chosen_lines() {
    let mut f = setup();
    let id = f.d.save_quote(&form(&f, None), None, NOW).unwrap();
    assert!(f.d.quote_to_invoice(id, &[], NOW).unwrap_err().contains("accepted"));
    f.d.mark_quote_sent(id, None, NOW).unwrap();
    f.d.record_quote_answer(id, true, "Pat", "", None, NOW).unwrap();
    let service_line = f.d.quote(id).unwrap().newest().lines.iter().find(|l| l.kind == QuoteLineKind::Service).unwrap().id;
    assert!(f.d.quote_to_invoice(id, &[service_line], NOW).unwrap_err().contains("cannot go onto"), "a service is never invoiced");
    let k = f.d.quote_to_contract(id, "2026-12-01", NOW).unwrap();
    let c = f.d.contract(k).unwrap();
    assert_eq!((c.start_on.as_str(), c.lines.len(), c.monthly()), ("2026-12-01", 1, 9_000));
    assert!(c.name.contains("Q-00001"), "{}", c.name);
    assert!(f.d.quote_to_contract(id, "2026-12-01", NOW).unwrap_err().contains("already"));
    // An invoice for chosen lines only: the laptops.
    let lines = f.d.quote(id).unwrap().newest().lines.clone();
    let laptops = lines.iter().find(|l| l.kind == QuoteLineKind::Product).unwrap().id;
    let service = lines.iter().find(|l| l.kind == QuoteLineKind::Service).unwrap().id;
    assert!(f.d.quote_to_invoice(id, &[service], NOW).unwrap_err().contains("already used"), "the contract took the service");
    let inv = f.d.quote_to_invoice(id, &[laptops], NOW).unwrap();
    let i = f.d.invoice(inv).unwrap();
    assert_eq!((i.lines.len(), i.totals.subtotal, i.totals.tax), (1, 179_800, 17_980), "10% on the laptops");
    assert_eq!(f.d.invoice_quote(inv).unwrap().map(|x| x.1), Some("Q-00001".to_string()));
    // Each line once: the laptops are not invoiced twice, the rest still can be (a second invoice).
    assert!(f.d.quote_to_invoice(id, &[laptops], NOW).unwrap_err().contains("already used"));
    let inv2 = f.d.quote_to_invoice(id, &[], NOW).unwrap();
    assert_eq!(f.d.invoice(inv2).unwrap().lines.len(), 2, "labour and the custom line");
    assert!(f.d.quote_to_invoice(id, &[], NOW).unwrap_err().contains("already used"));
    let q = f.d.quote(id).unwrap();
    assert_eq!(q.invoice_ids, vec![inv, inv2]);
    assert_eq!(q.uses.len(), 4, "every line used once, and where");
    assert_eq!(q.uses.iter().find(|u| u.line_id == laptops).unwrap().target_id, inv);
    // The quote's one-off drafts do not take the month's place.
    let month = f.d.generate_invoice(f.acme, f.d.today(NOW).unwrap(), NOW).unwrap();
    assert!(month != inv && month != inv2);
    // Quoted against billed: one-off lines before tax (#75); drafts are not billed yet.
    f.d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
    assert_eq!(f.d.quote_quoted_billed(id).unwrap(), (179_800 + 18_750 + 25_000, 0));
    f.d.finalize_invoice(inv, NOW).unwrap();
    assert_eq!(f.d.quote_quoted_billed(id).unwrap().1, 179_800, "before tax");
    // A finalized invoice stays; its lines stay used. The draft can be undone, freeing its lines.
    assert!(f.d.undo_quote_conversion(id, QuoteTarget::Invoice, inv).unwrap_err().contains("finalized"));
    f.d.undo_quote_conversion(id, QuoteTarget::Invoice, inv2).unwrap();
    assert_eq!(f.d.quote(id).unwrap().uses.len(), 2, "the contract's service and the laptops");
    assert!(f.d.invoice_summary(inv2).is_err(), "the draft is gone");
    let again = f.d.quote_to_invoice(id, &[], NOW).unwrap();
    assert_eq!(f.d.invoice(again).unwrap().lines.len(), 2);
    assert!(f.d.undo_quote_conversion(id, QuoteTarget::Invoice, 9_999).is_err(), "only what this quote made");
}

#[test]
fn a_contract_from_a_quote_is_undone_only_while_untouched() {
    let mut f = setup();
    let id = accepted(&mut f);
    let k = f.d.quote_to_contract(id, "2026-12-01", NOW).unwrap();
    assert!(f.d.conversion_untouched(QuoteTarget::Contract, k));
    f.d.undo_quote_conversion(id, QuoteTarget::Contract, k).unwrap();
    let q = f.d.quote(id).unwrap();
    assert_eq!((q.contract_id, q.uses.len()), (None, 0));
    assert!(f.d.contract(k).is_err());
    // Made again, then billed: the month's invoice bills it, so it stays.
    let k = f.d.quote_to_contract(id, "2026-12-01", NOW).unwrap();
    f.d.generate_invoice(f.acme, f.d.today(NOW).unwrap(), NOW).unwrap();
    assert!(!f.d.conversion_untouched(QuoteTarget::Contract, k));
    assert!(f.d.undo_quote_conversion(id, QuoteTarget::Contract, k).unwrap_err().contains("stays"));
    assert_eq!(f.d.quote(id).unwrap().contract_id, Some(k), "nothing changed by the refusal");
    // Contracts not made by a quote still cannot be deleted.
    let plain = f.d.add_contract(&Contract { id: 0, client_id: f.acme, name: "Plain".into(), start_on: "2026-12-01".into(), end_on: None, currency: "USD".into(), lines: f.d.contract(k).unwrap().lines.clone() }, NOW).unwrap();
    assert!(f.d.conn.execute("DELETE FROM contracts WHERE id=?1", [plain]).is_err());
}

#[test]
fn a_draft_can_be_thrown_away_but_a_sent_quote_is_kept() {
    let mut f = setup();
    let id = f.d.save_quote(&form(&f, None), None, NOW).unwrap();
    assert!(f.d.discard_quote_draft(id).unwrap());
    assert!(f.d.quote(id).is_err());
    let id = f.d.save_quote(&form(&f, None), None, NOW).unwrap();
    f.d.mark_quote_sent(id, None, NOW).unwrap();
    assert!(f.d.discard_quote_draft(id).unwrap_err().contains("kept"));
    f.d.new_quote_version(id, NOW).unwrap();
    assert!(!f.d.discard_quote_draft(id).unwrap());
    assert_eq!(f.d.quote(id).unwrap().versions.len(), 1);
    assert!(f.d.conn.execute("DELETE FROM quotes WHERE id=?1", [id]).is_err());
    // An empty draft cannot be sent.
    let empty = f.d.save_quote(&QuoteForm { lines: vec![], ..form(&f, None) }, None, NOW).unwrap();
    assert!(f.d.mark_quote_sent(empty, None, NOW).unwrap_err().contains("at least one line"));
}

#[test]
fn numbering_and_the_valid_for_days_are_settings() {
    let mut f = setup();
    f.d.set_quote_numbering(&QuoteNumbering { prefix: "EST-".into(), digits: 3, next: 40, valid_days: 14 }).unwrap();
    let id = f.d.save_quote(&form(&f, None), None, NOW).unwrap();
    assert_eq!(f.d.quote(id).unwrap().newest().valid_until, "2026-12-28");
    f.d.mark_quote_sent(id, None, NOW).unwrap();
    assert_eq!(f.d.quote(id).unwrap().number.as_deref(), Some("EST-040"));
    assert!(f.d.set_quote_numbering(&QuoteNumbering { prefix: "EST-".into(), digits: 3, next: 40, valid_days: 14 }).unwrap_err().contains("above 40"));
    assert!(f.d.save_quote(&QuoteForm { valid_until: "2026-01-01".into(), ..form(&f, None) }, None, NOW).unwrap_err().contains("past"));
    assert!(f.d.save_quote(&QuoteForm { title: " ".into(), ..form(&f, None) }, None, NOW).is_err());
}

#[test]
fn a_quote_email_carries_its_version() {
    let mut f = setup();
    f.d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, username: String::new(), from_address: "billing@example.com".into(), from_name: "Example".into(), reply_to: String::new() }, None).unwrap();
    let id = f.d.save_quote(&form(&f, None), None, NOW).unwrap();
    let v = f.d.mark_quote_sent(id, None, NOW).unwrap();
    let m = f.d.queue_mail(&NewMail { kind: Some(MailKind::Quote), to: "pat@acme.example".into(), subject: "Quote".into(), body: "b".into(), quote_version_id: Some(v.id), ..Default::default() }, None, NOW).unwrap();
    let e = f.d.mail(m).unwrap();
    assert_eq!((e.kind, e.quote_version_id), (MailKind::Quote, Some(v.id)));
    assert_eq!(f.d.quote_version(v.id).unwrap().0.id, id);
}

#[test]
fn layout46_file_gets_quotes_and_the_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..45] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO invoices(client_id, period_start, period_end, created_at) VALUES (1, '2026-12-01', '2026-12-31', 0);
             PRAGMA user_version=46;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout46-backup").exists());
    assert_eq!(d.conn.query_row("SELECT one_off FROM invoices", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert_eq!(d.quote_numbering().unwrap(), QuoteNumbering::default());
    let role = |id: Id| d.roles().unwrap().into_iter().find(|r| r.id == id).unwrap().permissions;
    assert!(role(2).contains(&"quotes.edit".to_string()) && role(4).contains(&"quotes.create".to_string()));
    assert!(!role(3).iter().any(|p| p.starts_with("quotes.")));
    d.conn.execute("INSERT INTO mail_log(kind, to_address, subject, body, created_at) VALUES ('quote','a@b.c','s','b',0)", []).unwrap();
}

#[test]
fn layout52_file_keeps_what_the_old_rule_converted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..51] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO quotes(id, client_id, title, number, created_at) VALUES (1, 1, 'Refresh', 'Q-00001', 0);
             INSERT INTO quote_versions(id, quote_id, version, state, valid_until, created_at, sent_at, answered_at) VALUES (1, 1, 1, 'draft', '2027-01-01', 0, NULL, NULL);
             INSERT INTO quote_lines(id, version_id, position, kind, description, quantity, unit_price, taxable) VALUES (1, 1, 0, 'product', 'Laptop', 1, 90000, 0), (2, 1, 1, 'service', 'Seat', 1, 4500, 0);
             UPDATE quote_versions SET state='sent', sent_at=0 WHERE id=1;
             UPDATE quote_versions SET state='accepted', answered_at=0 WHERE id=1;
             INSERT INTO invoices(id, client_id, period_start, period_end, created_at, one_off, quote_id) VALUES (1, 1, '2026-12-14', '2026-12-14', 0, 1, 1);
             UPDATE quotes SET invoice_id = 1;
             PRAGMA user_version=52;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout52-backup").exists());
    let q = d.quote(1).unwrap();
    assert_eq!(q.invoice_ids, vec![1]);
    assert_eq!(q.uses, vec![QuoteUse { line_id: 1, target: QuoteTarget::Invoice, target_id: 1 }], "the laptop is used, the service is free for a contract");
    assert_eq!(d.conn.query_row("SELECT COUNT(*) FROM quotes WHERE invoice_id IS NOT NULL", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}
