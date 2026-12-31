//! Card payments (#43): links on finalized invoices only, payments and refunds recorded once,
//! the fee kept, nothing over the invoice or the payment.

use super::*;

const NOW: Ts = 1_797_244_680;

fn finalized(d: &mut Desk) -> (Id, Id) {
    let c = d.add_client("Acme", "").unwrap();
    d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
    let inv = d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at, one_off) VALUES (?1,'2026-12-14','2026-12-14',0,1)", [c]).map(|_| d.conn.last_insert_rowid()).unwrap();
    d.add_invoice_line(inv, "Work", 50_000, false).unwrap();
    d.finalize_invoice(inv, NOW).unwrap();
    (c, inv)
}

#[test]
fn a_link_is_paid_once_with_its_fee_and_refunds_are_recorded_once() {
    let mut d = Desk::open_in_memory().unwrap();
    let (_, inv) = finalized(&mut d);
    assert_eq!(d.payment_link_amount(inv).unwrap(), 50_000);
    d.add_payment_link(inv, "plink_1", "https://buy.stripe.com/test_1", 50_000, NOW).unwrap();
    assert_eq!(d.payment_link(inv).unwrap().unwrap().url, "https://buy.stripe.com/test_1");
    // A second link replaces the first (one active per invoice).
    d.add_payment_link(inv, "plink_2", "https://buy.stripe.com/test_2", 50_000, NOW).unwrap();
    assert_eq!(d.active_payment_links().unwrap().len(), 1);
    assert_eq!(d.record_card_payment("plink_2", "cs_1", "pi_1", 50_000, 1_480, NOW, NOW).unwrap(), CardOutcome::Recorded(1));
    assert_eq!(d.record_card_payment("plink_2", "cs_1", "pi_1", 50_000, 1_480, NOW, NOW).unwrap(), CardOutcome::Known, "the same session twice is taken once");
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 0);
    assert!(d.payment_link(inv).unwrap().is_none(), "a paid link is switched off");
    assert!(d.payment_link_amount(inv).unwrap_err().contains("paid"));
    let rows = d.invoice_card_payments(inv).unwrap();
    assert_eq!((rows[0].amount, rows[0].fee, rows[0].payment_intent.as_str()), (50_000, 1_480, "pi_1"));
    let p: (String, String) = d.conn.query_row("SELECT method, reference FROM payments WHERE id=?1", [rows[0].payment_id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(p, ("card".to_string(), "Stripe pi_1".to_string()));
    // Refunds: each once, never over the payment.
    let cp = d.recent_card_payments(NOW).unwrap()[0].0;
    assert!(d.record_card_refund(cp, "re_1", 10_000, NOW, NOW).unwrap());
    assert!(!d.record_card_refund(cp, "re_1", 10_000, NOW, NOW).unwrap());
    assert!(d.record_card_refund(cp, "re_2", 45_000, NOW, NOW).is_err(), "over the payment");
    assert_eq!(d.invoice_card_payments(inv).unwrap()[0].refunded(), 10_000);
    assert!(d.conn.execute("DELETE FROM card_refunds", []).is_err() && d.conn.execute("UPDATE card_payments SET fee=0", []).is_err());
}

#[test]
fn a_payment_the_invoice_cannot_take_is_refused_in_a_sentence() {
    let mut d = Desk::open_in_memory().unwrap();
    let (_, inv) = finalized(&mut d);
    d.add_payment_link(inv, "plink_1", "https://x/1", 50_000, NOW).unwrap();
    d.record_payment(inv, d.today(NOW).unwrap(), 50_000, PaymentMethod::Check, "1001", NOW).unwrap();
    match d.record_card_payment("plink_1", "cs_9", "pi_9", 50_000, 1_480, NOW, NOW).unwrap() {
        CardOutcome::Refused(why) => assert!(why.contains("refund it in Stripe"), "{why}"),
        other => panic!("{other:?}"),
    }
    // Drafts never get links.
    let c = d.add_client("Other", "").unwrap();
    let draft = d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at, one_off) VALUES (?1,'2026-12-14','2026-12-14',0,1)", [c]).map(|_| d.conn.last_insert_rowid()).unwrap();
    assert!(d.add_payment_link(draft, "plink_x", "https://x/x", 100, NOW).is_err());
    assert!(d.payment_link_amount(draft).unwrap_err().contains("Finalize"));
}

#[test]
fn layout50_file_gets_the_card_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..49] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=50;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout50-backup").exists());
    assert!(d.active_payment_links().unwrap().is_empty());
}

fn paid_by_card(d: &mut Desk, inv: Id, link: &str, n: i64) -> Id {
    let amount = d.payment_link_amount(inv).unwrap();
    d.add_payment_link(inv, link, &format!("https://x/{link}"), amount, NOW).unwrap();
    d.record_card_payment(link, &format!("cs_{n}"), &format!("pi_{n}"), amount, 100, NOW, NOW).unwrap();
    d.recent_card_payments(NOW).unwrap().iter().find(|p| p.1 == format!("pi_{n}")).unwrap().0
}

#[test]
fn a_full_refund_reopens_the_whole_balance_and_aging_equals_the_list() {
    let mut d = Desk::open_in_memory().unwrap();
    let (c, inv) = finalized(&mut d);
    let cp = paid_by_card(&mut d, inv, "plink_1", 1);
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 0);
    assert_eq!(d.client_ageing(c, NOW).unwrap().total, 0);
    assert!(d.record_card_refund(cp, "re_1", 50_000, NOW, NOW).unwrap());
    let s = d.invoice_summary(inv).unwrap();
    assert_eq!((s.owed(), s.paid), (50_000, 0));
    assert_eq!(d.client_ageing(c, NOW).unwrap().total, 50_000);
    assert_eq!(d.ageing_by_client(NOW).unwrap().1.total, 50_000);
    assert_eq!(d.invoice_glance(Some(c), NOW).unwrap().open.amount, 50_000);
    // The original payment stays; the refund is its own entry; the fee stays.
    assert_eq!(d.invoice_payments(inv).unwrap()[0].amount, 50_000);
    let row = &d.invoice_card_payments(inv).unwrap()[0];
    assert_eq!((row.fee, row.refunded(), row.reopened), (100, 50_000, 50_000));
    // The reopened balance can be paid again, by any means, and not over.
    d.record_payment(inv, d.today(NOW).unwrap(), 50_000, PaymentMethod::Check, "1002", NOW).unwrap();
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 0);
}

#[test]
fn a_partial_refund_reopens_only_that_part_once() {
    let mut d = Desk::open_in_memory().unwrap();
    let (c, inv) = finalized(&mut d);
    let cp = paid_by_card(&mut d, inv, "plink_1", 1);
    d.record_card_refund(cp, "re_1", 12_345, NOW, NOW).unwrap();
    d.record_card_refund(cp, "re_1", 12_345, NOW, NOW).unwrap();
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 12_345, "the same refund twice reopens once");
    assert_eq!(d.client_ageing(c, NOW).unwrap().total, 12_345);
    d.record_card_refund(cp, "re_2", 100, NOW, NOW).unwrap();
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 12_445);
    assert!(d.record_payment(inv, d.today(NOW).unwrap(), 12_446, PaymentMethod::Ach, "", NOW).is_ok(), "a payment above the balance becomes credit");
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 0);
}

#[test]
fn a_refund_beside_other_payments_and_credit_reopens_only_the_refunded_part() {
    let mut d = Desk::open_in_memory().unwrap();
    let (_, inv) = finalized(&mut d);
    d.record_payment(inv, d.today(NOW).unwrap(), 20_000, PaymentMethod::Check, "1001", NOW).unwrap();
    d.issue_credit_note(inv, 5_000, "Goodwill", None, NOW).unwrap();
    let cp = paid_by_card(&mut d, inv, "plink_1", 1);
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 0);
    d.record_card_refund(cp, "re_1", 25_000, NOW, NOW).unwrap();
    let s = d.invoice_summary(inv).unwrap();
    assert_eq!((s.owed(), s.paid, s.credited), (25_000, 20_000, 5_000), "the check and the credit note still count");
}

#[test]
fn a_refund_of_money_that_went_to_credit_on_account_does_not_touch_the_invoice() {
    let mut d = Desk::open_in_memory().unwrap();
    let (c, inv) = finalized(&mut d);
    // The link was for $500; a $100 credit note arrived before the client paid by card: $100 became credit.
    d.add_payment_link(inv, "plink_1", "https://x/1", 50_000, NOW).unwrap();
    d.issue_credit_note(inv, 10_000, "Goodwill", None, NOW).unwrap();
    d.record_card_payment("plink_1", "cs_1", "pi_1", 50_000, 0, NOW, NOW).unwrap();
    assert_eq!((d.invoice_summary(inv).unwrap().owed(), d.credit_balance(c).unwrap()), (0, 10_000));
    let cp = d.recent_card_payments(NOW).unwrap()[0].0;
    d.record_card_refund(cp, "re_1", 50_000, NOW, NOW).unwrap();
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 40_000, "only the $400 that paid the invoice reopens");
}

#[test]
fn layout51_file_gets_the_reopened_balance_for_refunds_it_already_has() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..50] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO invoices(id, client_id, period_start, period_end, created_at, one_off) VALUES (1, 1, '2026-12-14', '2026-12-14', 0, 1);
             INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (1, 'manual', 'Work', 1, 50000, 50000, 0, 0);
             UPDATE invoice_counter SET last_issued = 1, next = 2;
             UPDATE invoices SET state='finalized', number='INV-00001', issued_on='2026-12-14', due_on='2027-01-13' WHERE id=1;
             INSERT INTO payments(id, client_id, received_on, amount, method, reference, recorded_at) VALUES (1, 1, '2026-12-14', 50000, 'card', 'Stripe pi_1', 0);
             INSERT INTO payment_allocations(payment_id, invoice_id, amount) VALUES (1, 1, 50000);
             INSERT INTO payment_links(id, invoice_id, provider, link_id, url, amount, created_at, active) VALUES (1, 1, 'stripe', 'plink_1', 'https://x', 50000, 0, 0);
             INSERT INTO card_payments(id, payment_id, link_id, session_id, payment_intent, fee, paid_at) VALUES (1, 1, 1, 'cs_1', 'pi_1', 100, 0);
             INSERT INTO card_refunds(card_payment_id, refund_id, amount, refunded_at, recorded_at) VALUES (1, 're_1', 10000, 0, 0);
             PRAGMA user_version=51;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout51-backup").exists());
    let s = d.invoice_summary(1).unwrap();
    assert_eq!((s.paid, s.owed()), (40_000, 10_000), "a refund recorded before the upgrade reopens its part");
    assert_eq!(d.invoice_refunds(1).unwrap().len(), 1);
}
