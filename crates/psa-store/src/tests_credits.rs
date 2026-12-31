//! Credits (#34): credit notes, overpayments, credit on account and applying it.

use super::tests_charges::{fix, four_items, NOW};
use super::*;

const DAY: Ts = 86_400;

fn ready(d: &mut Desk) {
    d.set_company(&Company { name: "Example IT".into(), ..Company::default() }).unwrap();
}

/// A finalized invoice for `client` with `trips` trip charges ($85.00 each, no tax region).
fn invoice_with(d: &mut Desk, client: Id, ticket: Id, trip: Id, trips: i64, on: NaiveDate, now: Ts) -> Id {
    d.add_charge(&NewCharge { ticket_id: Some(ticket), item_id: trip, quantity: Some(trips), ..Default::default() }, None, now).unwrap();
    let id = d.generate_invoice(client, on, now).unwrap();
    d.finalize_invoice(id, now).unwrap();
    id
}

fn dec(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
}

#[test]
fn a_credit_note_settles_the_invoice_first_and_the_rest_is_credit_on_account() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    let inv = invoice_with(d, f.acme, f.t_acme, trip, 1, dec(14), NOW - DAY);
    assert_eq!(d.invoice_summary(inv).unwrap().total, 8_500);
    d.record_payment(inv, dec(14), 5_000, PaymentMethod::Ach, "", NOW).unwrap();
    // $50.00 credited: $35.00 settles the invoice, $15.00 is credit on account.
    let cn = d.issue_credit_note(inv, 5_000, " Trip not needed ", Some(f.tech), NOW).unwrap();
    assert_eq!((cn.number.as_str(), cn.amount, cn.to_invoice, cn.reason.as_str(), cn.issued_on.as_str()), ("CN-00001", 5_000, 3_500, "Trip not needed", "2026-12-14"));
    let s = d.invoice_summary(inv).unwrap();
    assert_eq!((s.paid, s.credited, s.owed()), (5_000, 3_500, 0));
    assert_eq!(d.credit_balance(f.acme).unwrap(), 1_500);
    let ledger = d.credit_ledger(f.acme).unwrap();
    assert_eq!((ledger.len(), ledger[0].kind, ledger[0].amount, ledger[0].document.as_str()), (1, CreditKind::CreditNote, 1_500, "CN-00001"));
    // Never more than the invoice charged, across credit notes.
    assert!(d.issue_credit_note(inv, 3_501, "x", None, NOW).unwrap_err().contains("At most $35.00"));
    let second = d.issue_credit_note(inv, 3_500, "Rest", None, NOW).unwrap();
    assert_eq!((second.number.as_str(), second.to_invoice), ("CN-00002", 0), "nothing owed: all to credit on account");
    assert!(d.issue_credit_note(inv, 1, "x", None, NOW).unwrap_err().contains("credited in full"));
    assert_eq!(d.credit_balance(f.acme).unwrap(), 5_000);
    // A draft is changed, not credited; a refusal uses no number.
    d.add_charge(&NewCharge { ticket_id: Some(f.t_acme), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW).unwrap();
    let draft = d.generate_invoice(f.acme, NaiveDate::from_ymd_opt(2027, 1, 5).unwrap(), NOW).unwrap();
    assert!(d.issue_credit_note(draft, 100, "x", None, NOW).unwrap_err().contains("finalized invoice"));
    assert_eq!(d.credit_numbering().unwrap().next, 3);
    // The schema keeps credit notes and the ledger as history.
    assert!(d.conn.execute("DELETE FROM credit_notes", []).is_err());
    assert!(d.conn.execute("UPDATE credit_notes SET amount=1", []).is_err());
    assert!(d.conn.execute("DELETE FROM client_credits", []).is_err());
    assert!(
        d.conn
            .execute("INSERT INTO credit_notes(number, client_id, invoice_id, issued_on, reason, amount, to_invoice, issued_at) VALUES ('CN-00099', ?1, ?2, '2026-12-14', 'x', 1, 0, 0)", params![f.acme, inv])
            .is_err(),
        "a number the counter did not give"
    );
    assert!(
        d.conn.execute("INSERT INTO client_credits(client_id, at, on_date, kind, amount, invoice_id) VALUES (?1, 0, '2026-12-14', 'applied', -5001, ?2)", params![f.acme, inv]).is_err(),
        "below zero"
    );
}

#[test]
fn an_overpayment_becomes_credit_on_account_and_credit_is_applied_to_another_invoice() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    let dec_inv = invoice_with(d, f.bolt, f.t_bolt, trip, 1, dec(14), NOW - DAY);
    // $100.00 against $85.00: the invoice is paid, $15.00 is credit on account.
    let pay = d.record_payment(dec_inv, dec(14), 10_000, PaymentMethod::Check, "Check 1001", NOW).unwrap();
    let s = d.invoice_summary(dec_inv).unwrap();
    assert_eq!((s.paid, s.owed()), (8_500, 0));
    assert_eq!(d.credit_balance(f.bolt).unwrap(), 1_500);
    let l = d.credit_ledger(f.bolt).unwrap();
    assert_eq!((l[0].kind, l[0].payment_id, l[0].document.as_str()), (CreditKind::Overpayment, Some(pay), s.number.as_deref().unwrap()));
    assert!(d.record_payment(dec_inv, dec(14), 1, PaymentMethod::Ach, "", NOW).unwrap_err().contains("paid in full"));
    // January's invoice: apply $10.00, then more than is left is refused.
    let jan_now = NOW + 25 * DAY;
    let jan = invoice_with(d, f.bolt, f.t_bolt, trip, 1, NaiveDate::from_ymd_opt(2027, 1, 8).unwrap(), jan_now);
    d.apply_credit(jan, 1_000, None, jan_now).unwrap();
    assert_eq!((d.invoice_summary(jan).unwrap().credited, d.invoice_summary(jan).unwrap().owed(), d.credit_balance(f.bolt).unwrap()), (1_000, 7_500, 500));
    assert!(d.apply_credit(jan, 600, None, jan_now).unwrap_err().contains("only $5.00 of credit"));
    // Another client's invoice cannot take Bolt's credit (the schema refuses it too).
    let acme = invoice_with(d, f.acme, f.t_acme, trip, 1, dec(14), NOW);
    assert!(d.apply_credit(acme, 100, None, NOW).unwrap_err().contains("no credit on account"));
    assert!(d.conn.execute("INSERT INTO client_credits(client_id, at, on_date, kind, amount, invoice_id) VALUES (?1, 0, '2026-12-14', 'applied', -100, ?2)", params![f.bolt, acme]).is_err());
    // A payment cannot pay more than the invoice owes after its credits.
    assert!(d.conn.execute("INSERT INTO payments(client_id, received_on, amount, method, recorded_at) VALUES (?1, '2027-01-09', 7600, 'ach', 0)", [f.bolt]).is_ok());
    let raw = d.conn.last_insert_rowid();
    assert!(d.conn.execute("INSERT INTO payment_allocations(payment_id, invoice_id, amount) VALUES (?1, ?2, 7600)", params![raw, jan]).is_err());
    // Money owed by age counts the credit.
    assert_eq!(d.client_ageing(f.bolt, jan_now).unwrap().total, 7_500);
    // The rest is applied whole by the recurring run's option (#52).
    assert_eq!(d.apply_available_credit(jan, None, jan_now).unwrap(), 500);
    assert_eq!(d.apply_available_credit(jan, None, jan_now).unwrap(), 0, "nothing left");
}

#[test]
fn credit_note_numbers_have_their_own_settable_sequence() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    assert_eq!(d.credit_numbering().unwrap(), InvoiceNumbering { prefix: "CN-".into(), digits: 5, next: 1 });
    let inv = invoice_with(d, f.acme, f.t_acme, trip, 2, dec(14), NOW);
    d.issue_credit_note(inv, 100, "One", None, NOW).unwrap();
    assert!(d.set_credit_numbering(&InvoiceNumbering { prefix: "CR-".into(), digits: 4, next: 1 }).unwrap_err().contains("above 1, the last credit note number"));
    d.set_credit_numbering(&InvoiceNumbering { prefix: "CR-".into(), digits: 4, next: 20 }).unwrap();
    assert_eq!(d.issue_credit_note(inv, 100, "Two", None, NOW).unwrap().number, "CR-0020");
    assert_eq!(d.invoice_numbering().unwrap().next, 2, "invoice numbers are untouched");
}

#[test]
fn a_recurring_run_applies_credit_on_account_before_emailing() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    let nov = invoice_with(d, f.bolt, f.t_bolt, trip, 1, NaiveDate::from_ymd_opt(2026, 11, 10).unwrap(), NOW - 30 * DAY);
    d.record_payment(nov, NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(), 10_000, PaymentMethod::Ach, "", NOW - 20 * DAY).unwrap();
    d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW - 2 * DAY).unwrap();
    d.move_status(f.t_bolt, Status::Open, None, NOW - 2 * DAY).unwrap();
    d.move_status(f.t_bolt, Status::Resolved, None, NOW - 2 * DAY).unwrap();
    d.save_recurring_plan(&RecurringPlan { enabled: true, ..RecurringPlan::new(f.bolt, "2026-12-01") }).unwrap();
    let runs = d.run_recurring_due(NOW).unwrap();
    assert!(runs[0].notes.contains("Applied $15.00 of credit on account."), "{}", runs[0].notes);
    let s = d.invoice_summary(runs[0].invoice_id.unwrap()).unwrap();
    assert_eq!((s.credited, s.owed()), (1_500, 7_000));
    assert_eq!(d.credit_balance(f.bolt).unwrap(), 0);
}

/// A real layout-23 file (before #34): Manager and Finance get "Issue credit notes".
#[test]
fn layout23_roles_get_the_credit_note_permission() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..22] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=23;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert!(dir.path().join("psa.db.layout23-backup").exists());
    let has = |role: Id| -> bool { d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE role_id=?1 AND permission='action.issue_credit_notes'", [role], |r| r.get::<_, i64>(0)).unwrap() == 1 };
    assert!(has(2) && has(4) && !has(3));
    assert_eq!(d.credit_numbering().unwrap().prefix, "CN-");
}

#[test]
fn sample_data_has_credit_notes_and_credit_on_account() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let notes: i64 = d.conn.query_row("SELECT COUNT(*) FROM credit_notes", [], |r| r.get(0)).unwrap();
    let kinds: i64 = d.conn.query_row("SELECT COUNT(DISTINCT kind) FROM client_credits", [], |r| r.get(0)).unwrap();
    assert!(notes >= 2 && kinds == 3, "{notes} notes, {kinds} kinds");
    assert!(d.credit_balances(NOW).unwrap().iter().any(|(_, b)| *b > 0), "someone has credit left");
}
