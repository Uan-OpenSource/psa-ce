//! Recurring invoice runs (#52).

use super::tests_charges::{fix, four_items, NOW};
use super::*;

const DAY: Ts = 86_400;

fn ready(d: &mut Desk) {
    d.set_company(&Company { name: "Example IT".into(), ..Company::default() }).unwrap();
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, from_address: "billing@example.com".into(), ..MailSettings::default() }, None).unwrap();
}

#[test]
fn a_run_publishes_emails_and_is_made_once_even_when_caught_up() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    // An open ticket's charge waits; a resolved ticket's charge goes on the run's invoice.
    d.add_charge(&NewCharge { ticket_id: Some(f.t_acme), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW - 3 * DAY).unwrap();
    let done = d.create_ticket(&NewTicket { client_id: f.acme, title: "Done".into(), ..Default::default() }, None, NOW - 3 * DAY).unwrap();
    d.move_status(done, Status::Open, None, NOW - 3 * DAY).unwrap();
    d.move_status(done, Status::Resolved, None, NOW - 3 * DAY).unwrap();
    d.add_charge(&NewCharge { ticket_id: Some(done), item_id: trip, quantity: Some(2), ..Default::default() }, None, NOW - 3 * DAY).unwrap();
    let mut plan = RecurringPlan::new(f.acme, "2026-12-01");
    plan.enabled = true;
    plan.email_to = "pat@acme.example.com".into();
    d.save_recurring_plan(&plan).unwrap();
    assert!(d.save_recurring_plan(&RecurringPlan { publish: false, ..plan.clone() }).unwrap_err().contains("A draft is not emailed"));
    // Dec 14: December's run.
    let runs = d.run_recurring_due(NOW).unwrap();
    assert_eq!(runs.len(), 1);
    let r = &runs[0];
    assert_eq!((r.period_start.as_str(), r.outcome), ("2026-12-01", RunOutcome::Made));
    assert!(r.notes.contains("Finalized as INV-") && r.notes.contains("Emailed to pat@acme.example.com") && r.notes.contains("No credit on account"), "{}", r.notes);
    let inv = d.invoice(r.invoice_id.unwrap()).unwrap();
    assert_eq!(inv.state, InvoiceState::Finalized);
    assert_eq!(inv.lines.iter().filter(|l| l.description.ends_with("Trip charge")).count(), 1, "only the resolved ticket's charge");
    let mails = d.due_mail(NOW).unwrap();
    assert_eq!((mails.len(), mails[0].invoice_id), (1, r.invoice_id));
    // Again on the same day, and later the same month: nothing.
    assert!(d.run_recurring_due(NOW).unwrap().is_empty());
    assert!(d.run_recurring_due(NOW + 10 * DAY).unwrap().is_empty());
    // The server was off until Feb 20: January and February, each once, in order.
    let feb = NOW + 68 * DAY;
    let caught = d.run_recurring_due(feb).unwrap();
    assert_eq!(caught.iter().map(|r| r.period_start.as_str()).collect::<Vec<_>>(), vec!["2027-01-01", "2027-02-01"]);
    assert!(d.run_recurring_due(feb).unwrap().is_empty(), "caught up exactly once");
    assert!(d.run_recurring_due(feb + DAY).unwrap().is_empty());
    let history = d.recurring_runs(f.acme).unwrap();
    assert_eq!(history.len(), 3);
    assert_eq!(history.iter().map(|r| r.outcome).collect::<Vec<_>>(), vec![RunOutcome::Nothing, RunOutcome::Nothing, RunOutcome::Made], "the hourly-only contract has nothing new in Jan and Feb");
    let invoices: i64 = d.conn.query_row("SELECT COUNT(*) FROM invoices WHERE client_id=?1", [f.acme], |r| r.get(0)).unwrap();
    assert_eq!(invoices, 1, "one invoice per period, none for nothing");
    // The history is history; a second row for a period is refused by the schema.
    assert!(d.conn.execute("DELETE FROM recurring_runs", []).is_err());
    assert!(d.conn.execute("INSERT INTO recurring_runs(client_id, period_start, period_end, ran_at, outcome) VALUES (?1,'2026-12-01','2026-12-31',0,'nothing')", [f.acme]).is_err());
}

#[test]
fn a_run_links_an_invoice_made_by_hand_and_says_when_there_is_nothing() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    ready(d);
    d.add_charge(&NewCharge { ticket_id: Some(f.t_acme), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW - 3 * DAY).unwrap();
    // Bolt has no contract and nothing pending: nothing to bill, said once.
    d.save_recurring_plan(&RecurringPlan { enabled: true, ..RecurringPlan::new(f.bolt, "2026-12-01") }).unwrap();
    // Acme's December invoice was made by hand before the run.
    let by_hand = d.generate_invoice(f.acme, NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(), NOW).unwrap();
    d.save_recurring_plan(&RecurringPlan { enabled: true, publish: false, ..RecurringPlan::new(f.acme, "2026-12-01") }).unwrap();
    let runs = d.run_recurring_due(NOW).unwrap();
    let acme = runs.iter().find(|r| r.client_id == f.acme).unwrap();
    assert_eq!((acme.outcome, acme.invoice_id), (RunOutcome::Existing, Some(by_hand)));
    let bolt = runs.iter().find(|r| r.client_id == f.bolt).unwrap();
    assert_eq!(bolt.outcome, RunOutcome::Nothing);
    assert!(d.run_recurring_due(NOW).unwrap().is_empty());
    // A disabled plan does not run.
    d.save_recurring_plan(&RecurringPlan { enabled: false, ..RecurringPlan::new(f.acme, "2026-12-01") }).unwrap();
    assert!(d.run_recurring_due(NOW + 40 * DAY).unwrap().iter().all(|r| r.client_id != f.acme));
}

#[test]
fn sample_data_has_a_recurring_plan_with_run_history() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM recurring_runs", [], |r| r.get(0)).unwrap();
    assert!(n >= 3, "{n}");
    assert!(d.run_recurring_due(NOW).unwrap().is_empty(), "the sample's runs are up to date");
}
