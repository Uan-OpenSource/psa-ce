//! A card refund of a payment that partly went to credit (#75): the refund first takes back the
//! client's unused credit from that payment; credit already spent reopens the invoices it paid,
//! newest first; every step is an entry on the credit history and on the invoice, never an edit.

use super::*;

const NOW: Ts = 1_797_244_680;

fn invoice_for(d: &mut Desk, c: Id, amount: Cents) -> Id {
    let inv = d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at, one_off) VALUES (?1,'2026-12-14','2026-12-14',0,1)", [c]).map(|_| d.conn.last_insert_rowid()).unwrap();
    d.add_invoice_line(inv, "Work", amount, false).unwrap();
    d.finalize_invoice(inv, NOW).unwrap();
    inv
}

/// A $500 invoice with a $100 credit note before the client pays $500 by card: $400 pays the
/// invoice and $100 goes to credit on account.
fn paid_with_credit(d: &mut Desk) -> (Id, Id, Id) {
    let c = d.add_client("Acme", "").unwrap();
    d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
    let inv = invoice_for(d, c, 50_000);
    d.add_payment_link(inv, "plink_1", "https://x/1", 50_000, NOW).unwrap();
    d.issue_credit_note(inv, 10_000, "Goodwill", None, NOW).unwrap();
    d.record_card_payment("plink_1", "cs_1", "pi_1", 50_000, 0, NOW, NOW).unwrap();
    assert_eq!((d.invoice_summary(inv).unwrap().owed(), d.credit_balance(c).unwrap()), (0, 10_000));
    let cp = d.recent_card_payments(NOW).unwrap()[0].0;
    (c, inv, cp)
}

#[test]
fn a_refund_takes_the_unused_credit_back_first_and_then_reopens_the_invoice() {
    let mut d = Desk::open_in_memory().unwrap();
    let (c, inv, cp) = paid_with_credit(&mut d);
    // $60 of a $500 payment: it all comes out of the $100 credit; the invoice is not touched.
    assert!(d.record_card_refund(cp, "re_1", 6_000, NOW, NOW).unwrap());
    assert!(!d.record_card_refund(cp, "re_1", 6_000, NOW, NOW).unwrap(), "the same refund twice is one");
    assert_eq!((d.credit_balance(c).unwrap(), d.invoice_summary(inv).unwrap().owed()), (4_000, 0));
    let top = &d.credit_ledger(c).unwrap()[0];
    assert_eq!((top.kind, top.amount, top.reopened), (CreditKind::Refund, -6_000, 0));
    assert_eq!(top.document, d.invoice_summary(inv).unwrap().number.unwrap(), "the line names the invoice the payment paid");
    // $60 more: $40 of credit is left to take back, the other $20 reopens the invoice.
    d.record_card_refund(cp, "re_2", 6_000, NOW, NOW).unwrap();
    assert_eq!((d.credit_balance(c).unwrap(), d.invoice_summary(inv).unwrap().owed()), (0, 2_000));
    // The rest of the payment ($380) reopens the invoice; the refunds never exceed the payment.
    d.record_card_refund(cp, "re_3", 38_000, NOW, NOW).unwrap();
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 40_000);
    assert_eq!(d.credit_balance(c).unwrap(), 0);
    assert!(d.record_card_refund(cp, "re_4", 100, NOW, NOW).is_err(), "over the payment");
    let kinds: Vec<_> = d.credit_ledger(c).unwrap().iter().map(|x| (x.kind, x.amount)).collect();
    assert_eq!(kinds, vec![(CreditKind::Refund, -4_000), (CreditKind::Refund, -6_000), (CreditKind::Overpayment, 10_000)]);
    // The invoice's refund rows follow the part that reopened it: $20 + $380.
    assert_eq!(d.invoice_refunds(inv).unwrap().iter().map(|r| r.1).sum::<Cents>(), 40_000);
    // Nothing is edited or deleted.
    assert!(d.conn.execute("UPDATE client_credits SET amount = 0", []).is_err());
    assert!(d.conn.execute("DELETE FROM client_credits", []).is_err());
}

#[test]
fn credit_already_spent_reopens_the_invoices_it_paid() {
    let mut d = Desk::open_in_memory().unwrap();
    let (c, inv, cp) = paid_with_credit(&mut d);
    let other = invoice_for(&mut d, c, 30_000);
    d.apply_credit(other, 10_000, None, NOW).unwrap();
    assert_eq!((d.credit_balance(c).unwrap(), d.invoice_summary(other).unwrap().owed()), (0, 20_000));
    d.record_card_refund(cp, "re_1", 50_000, NOW, NOW).unwrap();
    let s = d.invoice_summary(other).unwrap();
    assert_eq!((s.owed(), s.credited), (30_000, 0), "the credit that paid it is taken back");
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 40_000, "and the $400 the card paid the first invoice");
    assert_eq!(d.credit_balance(c).unwrap(), 0, "the balance never goes below zero");
    let top = &d.credit_ledger(c).unwrap()[0];
    assert_eq!((top.kind, top.amount, top.reopened, top.invoice_id), (CreditKind::RefundReopen, 0, 10_000, Some(other)));
    assert_eq!(top.document, s.number.unwrap());
    assert_eq!(d.invoice_refunds(other).unwrap().iter().map(|r| r.1).sum::<Cents>(), 10_000, "and the invoice's own payments panel lists it");
    // Aging and the open list follow.
    assert_eq!(d.client_ageing(c, NOW).unwrap().total, 70_000);
    assert_eq!(d.invoice_glance(Some(c), NOW).unwrap().open.amount, 70_000);
    // The reopened balance can be paid again, and not over.
    d.record_payment(other, d.today(NOW).unwrap(), 30_000, PaymentMethod::Check, "1002", NOW).unwrap();
    assert_eq!(d.invoice_summary(other).unwrap().owed(), 0);
}

#[test]
fn spent_credit_reopens_the_newest_invoice_first() {
    let mut d = Desk::open_in_memory().unwrap();
    let (c, _, cp) = paid_with_credit(&mut d);
    let older = invoice_for(&mut d, c, 30_000);
    let newer = invoice_for(&mut d, c, 30_000);
    d.apply_credit(older, 4_000, None, NOW).unwrap();
    d.apply_credit(newer, 6_000, None, NOW).unwrap();
    d.record_card_refund(cp, "re_1", 5_000, NOW, NOW).unwrap();
    assert_eq!((d.invoice_summary(newer).unwrap().owed(), d.invoice_summary(older).unwrap().owed()), (24_000 + 5_000, 26_000), "$50 of the credit goes back on the newer invoice");
    d.record_card_refund(cp, "re_2", 5_000, NOW, NOW).unwrap();
    assert_eq!((d.invoice_summary(newer).unwrap().owed(), d.invoice_summary(older).unwrap().owed()), (30_000, 26_000 + 4_000), "the newer one is full again, the rest goes to the older");
    // A reopening can never be more than the credit that paid the invoice.
    let n: i64 = d.conn.query_row("SELECT id FROM card_refunds ORDER BY id LIMIT 1", [], |r| r.get(0)).unwrap();
    let over = d.conn.execute("INSERT INTO client_credits(client_id, at, on_date, kind, amount, invoice_id, card_refund_id, reopened) VALUES (?1,0,'2026-12-14','refund_reopen',0,?2,?3,1)", params![c, newer, n]);
    assert!(over.is_err(), "the credit that paid it is already all reopened");
}

#[test]
fn a_refund_of_a_payment_that_made_no_credit_still_reopens_only_the_invoice() {
    let mut d = Desk::open_in_memory().unwrap();
    let c = d.add_client("Acme", "").unwrap();
    d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
    let inv = invoice_for(&mut d, c, 50_000);
    d.add_payment_link(inv, "plink_1", "https://x/1", 50_000, NOW).unwrap();
    d.record_card_payment("plink_1", "cs_1", "pi_1", 50_000, 0, NOW, NOW).unwrap();
    // Credit from somewhere else is never touched.
    let n = d.issue_credit_note(inv, 5_000, "Goodwill", None, NOW).unwrap();
    assert_eq!(n.to_invoice, 0);
    assert_eq!(d.credit_balance(c).unwrap(), 5_000);
    let cp = d.recent_card_payments(NOW).unwrap()[0].0;
    d.record_card_refund(cp, "re_1", 50_000, NOW, NOW).unwrap();
    assert_eq!((d.invoice_summary(inv).unwrap().owed(), d.credit_balance(c).unwrap()), (50_000, 5_000), "a credit note that only made credit changes nothing on the invoice");
}

#[test]
fn layout53_file_keeps_its_credit_history_and_takes_a_refund_against_credit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..52] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO invoices(id, client_id, period_start, period_end, created_at, one_off) VALUES (1, 1, '2026-12-14', '2026-12-14', 0, 1), (2, 1, '2026-12-14', '2026-12-14', 0, 1);
             INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (1, 'manual', 'Work', 1, 50000, 50000, 0, 0), (2, 'manual', 'More work', 1, 30000, 30000, 0, 0);
             UPDATE invoice_counter SET last_issued = 1, next = 2;
             UPDATE invoices SET state='finalized', number='INV-00001', issued_on='2026-12-14', due_on='2027-01-13' WHERE id=1;
             UPDATE invoice_counter SET last_issued = 2, next = 3;
             UPDATE invoices SET state='finalized', number='INV-00002', issued_on='2026-12-14', due_on='2027-01-13' WHERE id=2;
             INSERT INTO payments(id, client_id, received_on, amount, method, reference, recorded_at) VALUES (1, 1, '2026-12-14', 50000, 'card', 'Stripe pi_1', 0);
             INSERT INTO payment_allocations(payment_id, invoice_id, amount) VALUES (1, 1, 40000);
             INSERT INTO client_credits(id, client_id, at, on_date, kind, amount, payment_id) VALUES (1, 1, 5, '2026-12-14', 'overpayment', 10000, 1);
             INSERT INTO client_credits(id, client_id, at, on_date, kind, amount, invoice_id) VALUES (2, 1, 6, '2026-12-14', 'applied', -10000, 2);
             INSERT INTO payment_links(id, invoice_id, provider, link_id, url, amount, created_at, active) VALUES (1, 1, 'stripe', 'plink_1', 'https://x', 50000, 0, 0);
             INSERT INTO card_payments(id, payment_id, link_id, session_id, payment_intent, fee, paid_at) VALUES (1, 1, 1, 'cs_1', 'pi_1', 100, 0);
             PRAGMA user_version=53;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout53-backup").exists());
    let ledger = d.credit_ledger(1).unwrap();
    assert_eq!(ledger.iter().map(|x| (x.id, x.kind, x.amount)).collect::<Vec<_>>(), vec![(2, CreditKind::Applied, -10_000), (1, CreditKind::Overpayment, 10_000)]);
    assert_eq!(d.invoice_summary(2).unwrap().owed(), 20_000);
    assert!(d.conn.execute("UPDATE client_credits SET amount = 1", []).is_err() && d.conn.execute("DELETE FROM client_credits", []).is_err(), "still history");
    // The credit was spent on invoice 2, so a refund of the payment reopens it as well as invoice 1.
    assert!(d.record_card_refund(1, "re_1", 50_000, NOW, NOW).unwrap());
    assert_eq!((d.invoice_summary(1).unwrap().owed(), d.invoice_summary(2).unwrap().owed(), d.credit_balance(1).unwrap()), (50_000, 30_000, 0));
    // A second overpayment for the same payment is still refused (one per payment).
    assert!(d.conn.execute("INSERT INTO client_credits(client_id, at, on_date, kind, amount, payment_id) VALUES (1, 9, '2026-12-14', 'overpayment', 1, 1)", []).is_err());
}

#[test]
fn a_fresh_file_has_the_refund_credit_columns() {
    let d = Desk::open_in_memory().unwrap();
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM pragma_table_info('client_credits') WHERE name IN ('card_refund_id','reopened')", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 2);
}
