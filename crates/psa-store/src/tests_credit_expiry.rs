//! Credit expiry (#83): the date on a credit, the Expired line the server's beat writes (once,
//! with catch-up), expired credit out of every balance, the soonest-expiring credit used first,
//! the reminder email once per credit, and a layout 61 file upgraded.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
const DAY: Ts = 86_400;

fn ready(d: &mut Desk) {
    d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), ..Company::default() }).unwrap();
}

fn mail_on(d: &mut Desk) {
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, from_address: "billing@example.com".into(), ..MailSettings::default() }, None).unwrap();
}

fn invoice_for(d: &mut Desk, c: Id, amount: Cents) -> Id {
    let inv = d.conn.execute("INSERT INTO invoices(client_id, period_start, period_end, created_at, one_off) VALUES (?1,'2026-12-14','2026-12-14',0,1)", [c]).map(|_| d.conn.last_insert_rowid()).unwrap();
    d.add_invoice_line(inv, "Work", amount, false).unwrap();
    d.finalize_invoice(inv, NOW).unwrap();
    inv
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 14).unwrap()
}

/// A client who paid a $100 invoice with $`over` too much: that much is credit on account.
fn client_with_overpayment(d: &mut Desk, name: &str, over: Cents) -> (Id, Id) {
    let c = d.add_client(name, "").unwrap();
    let inv = invoice_for(d, c, 10_000);
    d.record_payment(inv, today(), 10_000 + over, PaymentMethod::Check, "Check 1", NOW).unwrap();
    let credit = d.conn.query_row("SELECT MAX(id) FROM client_credits WHERE client_id=?1", [c], |r| r.get(0)).unwrap();
    (c, credit)
}

/// A fully paid $100 invoice of `c`, for credit notes that all become credit on account.
fn paid_invoice(d: &mut Desk, c: Id) -> Id {
    let inv = invoice_for(d, c, 10_000);
    d.record_payment(inv, today(), 10_000, PaymentMethod::Check, "Check 2", NOW).unwrap();
    inv
}

fn lines(d: &Desk, c: Id) -> Vec<(CreditKind, Cents)> {
    let mut v: Vec<_> = d.credit_ledger(c).unwrap().iter().map(|x| (x.kind, x.amount)).collect();
    v.reverse();
    v
}

#[test]
fn the_settings_default_to_no_expiry_and_a_reminder_two_weeks_before_and_are_checked() {
    let mut d = Desk::open_in_memory().unwrap();
    assert_eq!(d.credit_expiry_settings().unwrap(), CreditExpirySettings { expire_days: 0, remind_days: 14 });
    d.set_credit_expiry_settings(&CreditExpirySettings { expire_days: 90, remind_days: 7 }).unwrap();
    assert_eq!(d.credit_expiry_settings().unwrap(), CreditExpirySettings { expire_days: 90, remind_days: 7 });
    assert!(d.set_credit_expiry_settings(&CreditExpirySettings { expire_days: 4000, remind_days: 7 }).is_err());
    assert_eq!(d.credit_expiry_settings().unwrap().expire_days, 90, "a refused save changes nothing");
}

#[test]
fn a_new_credit_takes_the_default_expiry_and_a_credit_note_can_choose_its_own_date() {
    let mut d = Desk::open_in_memory().unwrap();
    ready(&mut d);
    let (c, over) = client_with_overpayment(&mut d, "Acme", 2_500);
    assert!(d.credit_lots(c).unwrap()[0].expires_on.is_none(), "no default, no date");
    d.set_credit_expiry_settings(&CreditExpirySettings { expire_days: 30, remind_days: 14 }).unwrap();
    let inv = paid_invoice(&mut d, c);
    d.issue_credit_note(inv, 4_000, "Goodwill", None, NOW).unwrap();
    let lots = d.credit_lots(c).unwrap();
    assert_eq!((lots[0].expires_on.as_deref(), lots[1].expires_on.as_deref()), (None, Some("2027-01-13")), "30 days from the 14th; the earlier credit is untouched");
    assert_eq!(lots[0].id, over);
    let inv2 = paid_invoice(&mut d, c);
    d.issue_credit_note_expiring(inv2, 1_000, "Own date", Some("2027-03-31"), None, NOW).unwrap();
    assert_eq!(d.credit_lots(c).unwrap()[2].expires_on.as_deref(), Some("2027-03-31"));
    let inv3 = paid_invoice(&mut d, c);
    assert!(d.issue_credit_note_expiring(inv3, 1_000, "Past", Some("2026-12-13"), None, NOW).unwrap_err().contains("past"));
    assert_eq!(d.credit_notes(inv3).unwrap().len(), 0, "a refused date issues nothing");
    // A payment's overpayment takes the default too.
    let c2 = d.add_client("Bolt", "").unwrap();
    let i = invoice_for(&mut d, c2, 10_000);
    d.record_payment(i, today(), 11_000, PaymentMethod::Ach, "", NOW).unwrap();
    assert_eq!(d.credit_lots(c2).unwrap()[0].expires_on.as_deref(), Some("2027-01-13"));
}

#[test]
fn a_date_is_set_changed_and_cleared_with_every_change_kept_and_refused_where_it_means_nothing() {
    let mut d = Desk::open_in_memory().unwrap();
    ready(&mut d);
    let tech = d.add_tech("Avery").unwrap();
    let (c, credit) = client_with_overpayment(&mut d, "Acme", 2_500);
    d.set_credit_expiry(credit, Some("2026-12-31"), Some(tech), NOW).unwrap();
    assert!(d.set_credit_expiry(credit, Some("2026-12-31"), Some(tech), NOW).unwrap_err().contains("already has"));
    assert!(d.set_credit_expiry(credit, Some("2026-12-13"), Some(tech), NOW).unwrap_err().contains("past"));
    assert!(d.set_credit_expiry(credit, Some("tomorrow"), Some(tech), NOW).unwrap_err().contains("date"));
    d.set_credit_expiry(credit, Some("2027-02-01"), Some(tech), NOW + 60).unwrap();
    d.set_credit_expiry(credit, None, Some(tech), NOW + 120).unwrap();
    assert!(d.set_credit_expiry(credit, None, Some(tech), NOW + 130).unwrap_err().contains("no expiry"));
    let h = d.credit_expiry_history(credit).unwrap();
    assert_eq!(h.iter().map(|x| (x.expires_on.as_deref(), x.by_name.as_str())).collect::<Vec<_>>(), vec![(Some("2026-12-31"), "Avery"), (Some("2027-02-01"), "Avery"), (None, "Avery")]);
    assert_eq!(d.credit_lots(c).unwrap()[0].expires_on, None, "cleared");
    // Only a credit that was made, with credit left.
    let applied_to = invoice_for(&mut d, c, 5_000);
    d.apply_credit(applied_to, 2_500, None, NOW).unwrap();
    assert!(d.set_credit_expiry(credit, Some("2027-02-01"), None, NOW).unwrap_err().contains("used up"));
    let applied_line: Id = d.conn.query_row("SELECT id FROM client_credits WHERE kind='applied'", [], |r| r.get(0)).unwrap();
    assert!(d.set_credit_expiry(applied_line, Some("2027-02-01"), None, NOW).unwrap_err().contains("not a credit"));
    assert!(d.conn.execute("UPDATE credit_expiries SET expires_on='2030-01-01'", []).is_err());
    assert!(d.conn.execute("DELETE FROM credit_expiries", []).is_err());
}

#[test]
fn the_beat_writes_one_expired_line_for_what_was_left_and_catches_up_once() {
    let mut d = Desk::open_in_memory().unwrap();
    ready(&mut d);
    let (c, credit) = client_with_overpayment(&mut d, "Acme", 5_000);
    d.set_credit_expiry(credit, Some("2026-12-20"), None, NOW).unwrap();
    let inv = invoice_for(&mut d, c, 1_800);
    d.apply_credit(inv, 1_800, None, NOW).unwrap();
    assert_eq!(d.credit_balance(c).unwrap(), 3_200);
    // Through its last day the credit is usable and nothing is written.
    assert_eq!(d.expire_credits_due(NOW + 6 * DAY).unwrap(), 0);
    assert_eq!(d.credit_available(c, NOW + 6 * DAY).unwrap(), 3_200);
    // The server was down for days: the first beat after writes the one line, dated the day it lapsed.
    assert_eq!(d.expire_credits_due(NOW + 40 * DAY).unwrap(), 1);
    assert_eq!(d.expire_credits_due(NOW + 40 * DAY).unwrap(), 0, "once");
    assert_eq!(d.expire_credits_due(NOW + 41 * DAY).unwrap(), 0);
    let l = d.credit_ledger(c).unwrap();
    assert_eq!((l[0].kind, l[0].amount, l[0].on_date.as_str(), l[0].expired_credit_id), (CreditKind::Expired, -3_200, "2026-12-21", Some(credit)));
    assert_eq!(l[0].document, d.invoice_summary(1).unwrap().number.unwrap(), "the line names what the credit came from");
    assert_eq!(d.credit_balance(c).unwrap(), 0);
    assert_eq!(d.credit_available(c, NOW + 40 * DAY).unwrap(), 0);
    assert_eq!(lines(&d, c), vec![(CreditKind::Overpayment, 5_000), (CreditKind::Applied, -1_800), (CreditKind::Expired, -3_200)]);
    // Nothing else changed: the invoice stays paid by the credit.
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 0);
    // Its date can no longer change.
    assert!(d.set_credit_expiry(credit, Some("2027-06-01"), None, NOW + 40 * DAY).unwrap_err().contains("expired already"));
}

#[test]
fn expired_credit_cannot_be_applied_even_before_the_beat_wrote_its_line() {
    let mut d = Desk::open_in_memory().unwrap();
    ready(&mut d);
    let (c, credit) = client_with_overpayment(&mut d, "Acme", 4_000);
    d.set_credit_expiry(credit, Some("2026-12-15"), None, NOW).unwrap();
    let later = NOW + 3 * DAY;
    let inv = invoice_for(&mut d, c, 6_000);
    // The books still hold it, the available balance does not.
    assert_eq!((d.credit_balance(c).unwrap(), d.credit_available(c, later).unwrap()), (4_000, 0));
    assert_eq!(d.client_glance(c, later).unwrap().credit, 0, "money at a glance");
    assert_eq!(d.credit_balances(later).unwrap(), vec![], "the list of balances");
    assert!(d.apply_credit(inv, 100, None, later).unwrap_err().contains("no credit on account"));
    assert_eq!(lines(&d, c).last().unwrap().0, CreditKind::Expired, "applying wrote the lapse first");
    assert_eq!(d.apply_available_credit(inv, None, later).unwrap(), 0);
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 6_000);
}

#[test]
fn the_credit_that_expires_soonest_is_used_first_so_only_the_rest_lapses() {
    let mut d = Desk::open_in_memory().unwrap();
    ready(&mut d);
    let c = d.add_client("Acme", "").unwrap();
    let first = paid_invoice(&mut d, c);
    d.issue_credit_note_expiring(first, 5_000, "Never expires", None, None, NOW).unwrap();
    let second = paid_invoice(&mut d, c);
    d.issue_credit_note_expiring(second, 3_000, "Soon", Some("2026-12-18"), None, NOW).unwrap();
    let credits: Vec<Id> = d.credit_lots(c).unwrap().iter().map(|l| l.id).collect();
    let inv = invoice_for(&mut d, c, 2_000);
    d.apply_credit(inv, 2_000, None, NOW).unwrap();
    let lots = d.credit_lots(c).unwrap();
    assert_eq!((lots[0].left, lots[1].left), (5_000, 1_000), "the dated credit gave the $20.00");
    assert_eq!(d.expire_credits_due(NOW + 10 * DAY).unwrap(), 1);
    assert_eq!(d.credit_balance(c).unwrap(), 5_000, "only the $10.00 lapsed");
    let l = d.credit_ledger(c).unwrap();
    assert_eq!((l[0].kind, l[0].amount, l[0].expired_credit_id), (CreditKind::Expired, -1_000, Some(credits[1])));
    assert_eq!((l[1].kind, l[1].left), (CreditKind::Applied, 0));
    let note_line = l.iter().find(|x| x.id == credits[1]).unwrap();
    assert_eq!((note_line.left, note_line.expires_on.as_deref()), (0, Some("2026-12-18")));
}

#[test]
fn the_schema_only_lets_credit_lapse_after_its_date_once_and_never_for_more_than_it_was() {
    let mut d = Desk::open_in_memory().unwrap();
    ready(&mut d);
    let (c, credit) = client_with_overpayment(&mut d, "Acme", 2_500);
    let ins = |d: &Desk, on: &str, amount: Cents, credit: Id, client: Id| {
        d.conn.execute("INSERT INTO client_credits(client_id, at, on_date, kind, amount, expired_credit_id) VALUES (?1, 0, ?2, 'expired', ?3, ?4)", params![client, on, amount, credit])
    };
    assert!(ins(&d, "2026-12-21", -2_500, credit, c).is_err(), "no date set");
    d.set_credit_expiry(credit, Some("2026-12-20"), None, NOW).unwrap();
    assert!(ins(&d, "2026-12-20", -2_500, credit, c).is_err(), "not before the day after");
    assert!(ins(&d, "2026-12-21", -2_501, credit, c).is_err(), "not more than the credit was");
    let other = d.add_client("Bolt", "").unwrap();
    assert!(ins(&d, "2026-12-21", -100, credit, other).is_err(), "not another client's credit");
    assert!(ins(&d, "2026-12-21", -2_500, credit, c).is_ok());
    assert!(ins(&d, "2026-12-22", -1, credit, c).is_err(), "once");
    assert!(d.conn.execute("INSERT INTO credit_expiries(credit_id, expires_on, at) VALUES (?1, '2027-01-01', 0)", [credit]).is_err(), "no new date after it expired");
    let ex: Id = d.conn.query_row("SELECT id FROM client_credits WHERE kind='expired'", [], |r| r.get(0)).unwrap();
    assert!(d.conn.execute("INSERT INTO credit_expiries(credit_id, expires_on, at) VALUES (?1, '2027-01-01', 0)", [ex]).is_err(), "only credit that was made");
    assert!(d.conn.execute("INSERT INTO client_credits(client_id, at, on_date, kind, amount) VALUES (?1, 0, '2026-12-21', 'expired', -1)", [c]).is_err(), "an expired line names its credit");
    assert!(d.conn.execute("DELETE FROM client_credits WHERE kind='expired'", []).is_err());
}

#[test]
fn the_reminder_goes_once_per_credit_from_the_template_to_the_billing_address() {
    let mut d = Desk::open_in_memory().unwrap();
    ready(&mut d);
    let tech = d.add_tech("Avery").unwrap();
    let (c, credit) = client_with_overpayment(&mut d, "Acme", 2_500);
    let contact = d.add_contact(c, "Pat Doe", "pat@acme.example.com", "").unwrap();
    assert!(contact > 0);
    d.set_credit_expiry(credit, Some("2026-12-24"), None, NOW).unwrap();
    assert_eq!(d.run_credit_expiry_reminders(NOW).unwrap(), 0, "email is not set up: nothing is queued and nothing is recorded");
    assert!(d.credit_expiry_reminder(credit).unwrap().is_none());
    mail_on(&mut d);
    // Ten days out is inside the 14-day window.
    assert_eq!(d.run_credit_expiry_reminders(NOW).unwrap(), 1);
    assert_eq!(d.run_credit_expiry_reminders(NOW + 60).unwrap(), 0, "once per credit");
    assert_eq!(d.run_credit_expiry_reminders(NOW + 8 * DAY).unwrap(), 0);
    let m = d.mail_log(10).unwrap();
    assert_eq!((m.len(), m[0].kind, m[0].to.as_str()), (1, MailKind::CreditExpiry, "pat@acme.example.com"));
    assert_eq!(m[0].subject, "Your credit with Example IT expires Dec 24, 2026");
    assert!(m[0].body.contains("Hello Pat Doe,") && m[0].body.contains("$25.00") && m[0].body.contains("10 days") && m[0].body.contains("your overpayment on INV-"), "{}", m[0].body);
    assert!(d.credit_expiry_reminder(credit).unwrap().unwrap().2.contains("pat@acme.example.com"));
    // The company's own words, and a billing address that wins over the contact.
    let (c2, credit2) = client_with_overpayment(&mut d, "Bolt", 1_000);
    d.set_client_terms(&ClientTerms { client_id: c2, terms_days: None, billing_email: "ap@bolt.example.com".into() }).unwrap();
    d.set_credit_expiry(credit2, Some("2026-12-20"), None, NOW).unwrap();
    d.save_template("mail.credit_expiry", &serde_json::to_string(&MailTemplate { subject: "Use it: {amount} for {client}".into(), body: "{greeting}\nBy {expires} ({days_left}).".into() }).unwrap(), Some(tech), NOW).unwrap();
    assert_eq!(d.run_credit_expiry_reminders(NOW).unwrap(), 1);
    let m = d.mail_log(10).unwrap();
    assert_eq!((m[0].to.as_str(), m[0].subject.as_str()), ("ap@bolt.example.com", "Use it: $10.00 for Bolt"));
    // A credit with no date, one out of the window, used up, or a setting of 0 sends nothing.
    let (_, none) = client_with_overpayment(&mut d, "Cole", 1_000);
    let (_, far) = client_with_overpayment(&mut d, "Dune", 1_000);
    d.set_credit_expiry(far, Some("2027-06-01"), None, NOW).unwrap();
    assert_eq!(d.run_credit_expiry_reminders(NOW).unwrap(), 0);
    assert!(d.credit_expiry_reminder(none).unwrap().is_none());
    d.set_credit_expiry_settings(&CreditExpirySettings { expire_days: 0, remind_days: 0 }).unwrap();
    assert_eq!(d.run_credit_expiry_reminders(NOW + 150 * DAY).unwrap(), 0, "reminders are off");
}

#[test]
fn a_client_with_no_address_records_why_no_mail_went_and_is_not_asked_again() {
    let mut d = Desk::open_in_memory().unwrap();
    ready(&mut d);
    mail_on(&mut d);
    let (_, credit) = client_with_overpayment(&mut d, "Acme", 2_500);
    d.set_credit_expiry(credit, Some("2026-12-20"), None, NOW).unwrap();
    assert_eq!(d.run_credit_expiry_reminders(NOW).unwrap(), 0);
    assert!(d.credit_expiry_reminder(credit).unwrap().unwrap().2.contains("no email address"));
    assert_eq!(d.mail_log(10).unwrap().len(), 0);
    assert_eq!(d.run_credit_expiry_reminders(NOW + 60).unwrap(), 0);
}

#[test]
fn a_card_refund_after_the_credit_lapsed_does_not_reopen_for_credit_that_is_gone() {
    let mut d = Desk::open_in_memory().unwrap();
    d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
    let c = d.add_client("Acme", "").unwrap();
    let inv = invoice_for(&mut d, c, 50_000);
    d.add_payment_link(inv, "plink_1", "https://x/1", 50_000, NOW).unwrap();
    d.issue_credit_note(inv, 10_000, "Goodwill", None, NOW).unwrap();
    d.record_card_payment("plink_1", "cs_1", "pi_1", 50_000, 0, NOW, NOW).unwrap();
    let credit: Id = d.conn.query_row("SELECT id FROM client_credits WHERE kind='overpayment'", [], |r| r.get(0)).unwrap();
    d.set_credit_expiry(credit, Some("2026-12-20"), None, NOW).unwrap();
    let cp = d.recent_card_payments(NOW).unwrap()[0].0;
    // A refund of $60 after the credit lapsed: the credit is gone, so the invoice reopens by $60 (not more).
    assert!(d.record_card_refund(cp, "re_1", 6_000, NOW + 10 * DAY, NOW + 10 * DAY).unwrap());
    assert_eq!(d.credit_balance(c).unwrap(), 0);
    let kinds: Vec<_> = lines(&d, c);
    assert!(kinds.contains(&(CreditKind::Expired, -10_000)), "{kinds:?}");
    assert_eq!(d.invoice_summary(inv).unwrap().owed(), 6_000);
}

#[test]
fn a_layout_61_file_upgrades_with_a_backup_keeping_the_credit_history_and_roles_get_the_permission() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..60] {
            step(&tx).unwrap();
        }
        // A client with a paid invoice, a credit note and an overpayment on the books, credit applied to another invoice.
        tx.execute_batch(
            "INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO invoices(id, client_id, period_start, period_end, created_at, one_off) VALUES (1, 1, '2026-12-14', '2026-12-14', 0, 1), (2, 1, '2026-12-14', '2026-12-14', 0, 1);
             INSERT INTO invoice_lines(invoice_id, kind, description, quantity, unit_price, amount, taxable, tax) VALUES (1, 'manual', 'Work', 1, 10000, 10000, 0, 0), (2, 'manual', 'More', 1, 4000, 4000, 0, 0);
             UPDATE invoice_counter SET last_issued = 1, next = 2;
             UPDATE invoices SET state='finalized', number='INV-00001', issued_on='2026-12-14', due_on='2027-01-13' WHERE id=1;
             UPDATE invoice_counter SET last_issued = 2, next = 3;
             UPDATE invoices SET state='finalized', number='INV-00002', issued_on='2026-12-14', due_on='2027-01-13' WHERE id=2;
             INSERT INTO payments(id, client_id, received_on, amount, method, reference, recorded_at) VALUES (1, 1, '2026-12-14', 12500, 'check', '', 0);
             INSERT INTO payment_allocations(payment_id, invoice_id, amount) VALUES (1, 1, 10000);
             INSERT INTO client_credits(client_id, at, on_date, kind, amount, payment_id) VALUES (1, 10, '2026-12-14', 'overpayment', 2500, 1);
             UPDATE credit_counter SET last_issued = 1, next = 2;
             INSERT INTO credit_notes(id, number, client_id, invoice_id, issued_on, reason, amount, to_invoice, issued_at) VALUES (1, 'CN-00001', 1, 1, '2026-12-14', 'Goodwill', 3000, 0, 20);
             INSERT INTO client_credits(client_id, at, on_date, kind, amount, credit_note_id) VALUES (1, 20, '2026-12-14', 'credit_note', 3000, 1);
             INSERT INTO client_credits(client_id, at, on_date, kind, amount, invoice_id) VALUES (1, 30, '2026-12-14', 'applied', -4000, 2);
             PRAGMA user_version=61;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout61-backup").exists());
    let old = rusqlite::Connection::open(dir.path().join("psa.db.layout61-backup")).unwrap();
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 61, "the backup is the file as it was");
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert_eq!(lines(&d, 1), vec![(CreditKind::Overpayment, 2_500), (CreditKind::CreditNote, 3_000), (CreditKind::Applied, -4_000)]);
    assert_eq!(d.credit_balance(1).unwrap(), 1_500);
    // Old credit has no date and first-in is used first; the new rules work on the old rows.
    let lots = d.credit_lots(1).unwrap();
    assert_eq!((lots[0].left, lots[1].left, lots[0].expires_on.clone()), (0, 1_500, None));
    d.set_credit_expiry(lots[1].id, Some("2026-12-30"), None, NOW).unwrap();
    assert_eq!(d.expire_credits_due(NOW + 30 * DAY).unwrap(), 1);
    assert_eq!(d.credit_balance(1).unwrap(), 0);
    let has = |role: Id| -> bool { d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE role_id=?1 AND permission='action.manage_credit_expiry'", [role], |r| r.get::<_, i64>(0)).unwrap() == 1 };
    assert!(has(2) && has(4) && !has(3), "Manager and Finance, not Technician");
    // The send log takes the new kind and keeps its old rows.
    d.conn.execute("INSERT INTO mail_log(kind, to_address, subject, body, state, created_at, next_try_at) VALUES ('credit_expiry', 'a@b.example.com', 's', 'b', 'queued', 0, 0)", []).unwrap();
    drop(d);
    let d = Desk::open(&path).unwrap();
    assert_eq!(d.credit_balance(1).unwrap(), 0, "opening again changes nothing");
}

#[test]
fn the_sample_data_has_a_credit_in_the_reminder_window_and_one_the_first_beat_lapses() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let dated: i64 = d.conn.query_row("SELECT COUNT(*) FROM credit_expiries", [], |r| r.get(0)).unwrap();
    assert_eq!(dated, 2);
    let written: i64 = d.conn.query_row("SELECT COUNT(*) FROM client_credits WHERE kind='expired'", [], |r| r.get(0)).unwrap();
    assert_eq!(written, 0, "left for the server's first beat");
    assert_eq!(d.expire_credits_due(NOW).unwrap(), 1);
    assert_eq!(d.expire_credits_due(NOW).unwrap(), 0);
}
