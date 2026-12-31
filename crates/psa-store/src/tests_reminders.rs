//! Payment terms and overdue reminders (#57).

use super::tests_charges::{fix, four_items, NOW};
use super::*;

const DAY: Ts = 86_400;

fn ready(d: &mut Desk) {
    d.set_company(&Company { name: "Example IT".into(), terms_days: 30, ..Company::default() }).unwrap();
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, from_address: "billing@example.com".into(), ..MailSettings::default() }, None).unwrap();
}

fn day(s: &str) -> NaiveDate {
    parse_date(s).unwrap()
}

/// A finalized invoice for `client` issued on `issued`, one trip charge made `at`.
fn issued(d: &mut Desk, client: Id, ticket: Id, trip: Id, period_day: &str, issued: &str, at: Ts) -> Id {
    d.add_charge(&NewCharge { ticket_id: Some(ticket), item_id: trip, quantity: Some(1), ..Default::default() }, None, at).unwrap();
    let id = d.generate_invoice(client, day(period_day), at).unwrap();
    d.finalize_invoice_on(id, day(issued), None, at).unwrap();
    id
}

fn reminder_mails(d: &Desk, invoice: Id) -> i64 {
    d.conn.query_row("SELECT COUNT(*) FROM mail_log WHERE kind='reminder' AND invoice_id=?1", [invoice], |r| r.get(0)).unwrap()
}

#[test]
fn due_dates_follow_the_clients_terms_or_the_companys() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    d.set_client_terms(&ClientTerms { client_id: f.acme, terms_days: Some(15), billing_email: String::new() }).unwrap();
    let a = issued(d, f.acme, f.t_acme, trip, "2026-12-10", "2026-12-14", NOW);
    let b = issued(d, f.bolt, f.t_bolt, trip, "2026-12-10", "2026-12-14", NOW);
    assert_eq!(d.invoice(a).unwrap().due_on.as_deref(), Some("2026-12-29"), "Net 15");
    assert_eq!(d.invoice(b).unwrap().due_on.as_deref(), Some("2027-01-13"), "the company's Net 30");
    d.set_client_terms(&ClientTerms { client_id: f.bolt, terms_days: Some(0), billing_email: String::new() }).unwrap();
    assert_eq!(d.terms_for(f.bolt).unwrap(), 0);
    assert!(d.set_client_terms(&ClientTerms { client_id: f.bolt, terms_days: Some(366), billing_email: String::new() }).unwrap_err().contains("0 to 365"));
    assert!(d.set_client_terms(&ClientTerms { client_id: f.bolt, terms_days: None, billing_email: "ap".into() }).unwrap_err().contains("not an email address"));
    d.set_client_terms(&ClientTerms { client_id: f.bolt, terms_days: None, billing_email: "ap@bolt.example.com".into() }).unwrap();
    assert_eq!(d.terms_for(f.bolt).unwrap(), 30, "back to the company's");
}

#[test]
fn reminders_go_on_schedule_once_each_and_a_backlog_sends_one() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    d.set_client_terms(&ClientTerms { client_id: f.acme, terms_days: None, billing_email: "ap@acme.example.com".into() }).unwrap();
    // Due Dec 1 (issued Nov 1, Net 30): 13 days late on Dec 14.
    let nov = issued(d, f.acme, f.t_acme, trip, "2026-11-10", "2026-11-01", NOW - 40 * DAY);
    assert_eq!(d.run_reminders_due(NOW).unwrap(), 0, "off until turned on");
    assert!(d.set_reminder_settings(&ReminderSettings { enabled: true, steps: vec![3, 3] }).unwrap_err().contains("once"));
    d.set_reminder_settings(&ReminderSettings { enabled: true, steps: vec![30, 3, 14] }).unwrap();
    assert_eq!(d.reminder_settings().unwrap().steps, vec![3, 14, 30]);
    // 13 days late: the 3-day reminder, once.
    assert_eq!(d.run_reminders_due(NOW).unwrap(), 1);
    assert_eq!(d.run_reminders_due(NOW).unwrap(), 0);
    assert_eq!(d.run_reminders_due(NOW + 30).unwrap(), 0);
    let m = d.due_mail(NOW).unwrap();
    assert!(m.iter().any(|x| x.invoice_id == Some(nov) && x.to == "ap@acme.example.com" && x.subject.starts_with("Reminder: invoice INV-")));
    // Day 14, then day 45 (the server was off): the 14-day one, then the 30-day one.
    assert_eq!(d.run_reminders_due(NOW + DAY).unwrap(), 1);
    assert_eq!(d.run_reminders_due(NOW + 32 * DAY).unwrap(), 1);
    assert_eq!(d.run_reminders_due(NOW + 60 * DAY).unwrap(), 0, "every step sent");
    assert_eq!(reminder_mails(d, nov), 3);
    assert_eq!(d.invoice_reminders(nov).unwrap().iter().map(|r| r.step_days).collect::<Vec<_>>(), vec![3, 14, 30]);
    // A backlog: Bolt's invoice is 45 days late when first seen: one email, the 30-day one.
    d.set_client_terms(&ClientTerms { client_id: f.bolt, terms_days: None, billing_email: "ap@bolt.example.com".into() }).unwrap();
    let bolt = issued(d, f.bolt, f.t_bolt, trip, "2026-10-10", "2026-10-01", NOW - 70 * DAY);
    assert_eq!(d.run_reminders_due(NOW).unwrap(), 1);
    assert_eq!(reminder_mails(d, bolt), 1);
    let rows = d.invoice_reminders(bolt).unwrap();
    assert_eq!(rows.iter().filter(|r| r.mail_id.is_some()).map(|r| r.step_days).collect::<Vec<_>>(), vec![30]);
    assert!(rows.iter().any(|r| r.step_days == 3 && r.note.contains("Passed over")));
    // Paid invoices are not reminded; reminders are history.
    let paid = issued(d, f.bolt, f.t_bolt, trip, "2026-11-10", "2026-11-01", NOW - 40 * DAY);
    d.record_payment(paid, day("2026-11-05"), d.invoice_summary(paid).unwrap().total, PaymentMethod::Ach, "", NOW).unwrap();
    d.run_reminders_due(NOW).unwrap();
    assert_eq!(reminder_mails(d, paid), 0);
    assert!(d.conn.execute("DELETE FROM invoice_reminders", []).is_err());
    assert!(d.conn.execute("INSERT INTO invoice_reminders(invoice_id, step_days, at) VALUES (?1, 3, 0)", [nov]).is_err(), "once per step");
}

#[test]
fn a_client_with_no_address_is_recorded_once_and_overdue_adds_up() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    d.set_reminder_settings(&ReminderSettings { enabled: true, steps: vec![3] }).unwrap();
    let a = issued(d, f.acme, f.t_acme, trip, "2026-11-10", "2026-11-01", NOW - 40 * DAY);
    assert_eq!(d.run_reminders_due(NOW).unwrap(), 0);
    assert!(d.invoice_reminders(a).unwrap()[0].note.contains("no email address"));
    assert_eq!(d.run_reminders_due(NOW).unwrap(), 0);
    assert_eq!(d.invoice_reminders(a).unwrap().len(), 1);
    // The banner figure: Acme 13 days late; due today is not overdue.
    let b = issued(d, f.acme, f.t_acme, trip, "2026-12-10", "2026-11-14", NOW);
    assert_eq!(d.invoice(b).unwrap().due_on.as_deref(), Some("2026-12-14"));
    let o = d.client_overdue(f.acme, NOW).unwrap();
    assert_eq!((o.invoices, o.amount, o.oldest_days), (1, 8_500, 13));
    assert_eq!(d.client_overdue(f.bolt, NOW).unwrap(), Overdue::default());
    let list = d.overdue_invoices(None, NOW).unwrap();
    assert_eq!(list.iter().map(|i| i.owed()).sum::<Cents>(), d.dashboard_money(NOW).unwrap().overdue);
    assert_eq!(list.len() as i64, d.dashboard_money(NOW).unwrap().overdue_invoices);
}

#[test]
fn sample_data_has_client_terms_and_a_reminder_schedule() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM client_terms WHERE terms_days IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert!(n >= 2);
    assert_eq!(d.reminder_settings().unwrap().steps, vec![3, 14, 30]);
    assert!(!d.reminder_settings().unwrap().enabled, "the sample never emails anyone by itself");
    assert!(!d.overdue_invoices(None, NOW).unwrap().is_empty(), "some sample invoices are overdue");
}

fn tickets_of(d: &Desk, client: Id) -> i64 {
    d.conn.query_row("SELECT COUNT(*) FROM tickets WHERE client_id=?1", [client], |r| r.get(0)).unwrap()
}

#[test]
fn invoice_rules_fire_once_per_invoice_and_once_per_reminder_step() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    d.set_reminder_settings(&ReminderSettings { enabled: false, steps: vec![3, 14, 30] }).unwrap();
    let rule = |name: &str, trigger: Trigger, conditions: Vec<Condition>| Rule { id: 0, name: name.into(), enabled: true, trigger, board_id: None, position: 0, stop_after: false, conditions, actions: vec![AutoAction::OpenClientTicket(format!("Chase: {name}"))] };
    let cond = |field, op, v: &str| Condition { field, op, value: v.into() };
    let first = d.save_automation(&rule("Overdue", Trigger::InvoiceOverdue, vec![cond(CondField::Amount, CondOp::AtLeast, "0.01"), cond(CondField::DaysLate, CondOp::AtLeast, "1")]), NOW).unwrap();
    let step = d.save_automation(&rule("Step", Trigger::InvoiceReminderStep, vec![]), NOW).unwrap();
    let big = d.save_automation(&rule("Big only", Trigger::InvoiceOverdue, vec![cond(CondField::Amount, CondOp::AtLeast, "99999")]), NOW).unwrap();
    let mut off = rule("Off", Trigger::InvoiceOverdue, vec![]);
    off.enabled = false;
    d.save_automation(&off, NOW).unwrap();
    // Nothing yet: no overdue invoice.
    assert_eq!(d.run_invoice_automations(NOW).unwrap(), 0);
    // Due Dec 1 (Net 30 from Nov 1): 13 days late on Dec 14.
    issued(d, f.acme, f.t_acme, trip, "2026-11-10", "2026-11-01", NOW - 40 * DAY);
    let before = tickets_of(d, f.acme);
    assert_eq!(d.run_invoice_automations(NOW).unwrap(), 2, "overdue once, and the 3-day step");
    assert_eq!(tickets_of(d, f.acme), before + 2);
    assert_eq!(d.run_invoice_automations(NOW + 60).unwrap(), 0, "each once");
    // The log says why, with the invoice's values then, and has no ticket of its own.
    let log = d.automation_log(Some(first), 10).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!((log[0].outcome.as_str(), log[0].ticket_id, log[0].trigger), ("ran", None, Trigger::InvoiceOverdue));
    assert!(log[0].why.contains("Days late is at least 1") && log[0].why.contains("invoice has 13"), "{}", log[0].why);
    assert!(log[0].facts.contains("invoice INV-") && log[0].facts.contains("13 days late") && log[0].facts.contains("Acme"), "{}", log[0].facts);
    assert!(d.automation_log(Some(big), 10).unwrap().is_empty(), "a rule whose conditions do not hold leaves no line");
    // Day 14: the 14-day step. The server away until day 45: one run for the 30-day step, not two.
    assert_eq!(d.run_invoice_automations(NOW + DAY).unwrap(), 1);
    assert_eq!(d.run_invoice_automations(NOW + 32 * DAY).unwrap(), 1);
    assert_eq!(d.run_invoice_automations(NOW + 60 * DAY).unwrap(), 0);
    assert_eq!(d.automation_log(Some(step), 10).unwrap().len(), 3);
}

#[test]
fn a_layout_58_file_keeps_its_rules_when_invoice_triggers_arrive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..57] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO automation_rules(id, name, enabled, trigger, conditions, actions, created_at, updated_at) VALUES (4,'Daily',1,'schedule','[{\"field\":\"hour\",\"op\":\"is\",\"value\":\"6\"}]','[{\"kind\":\"add_tag\",\"value\":\"x\"}]',5,5);
             INSERT INTO automation_schedule_runs(rule_id, day) VALUES (4,'2026-12-13');
             PRAGMA user_version=58;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert_eq!(d.automation_rules().unwrap()[0].id, 4);
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM automation_schedule_runs WHERE rule_id=4", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1, "the daily-run record survives the rebuild");
    let invoice_rule = Rule { id: 0, name: "Late".into(), enabled: true, trigger: Trigger::InvoiceOverdue, board_id: None, position: 0, stop_after: false, conditions: vec![], actions: vec![AutoAction::OpenClientTicket("Chase".into())] };
    assert!(d.save_automation(&invoice_rule, 9).is_ok());
}
