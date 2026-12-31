//! Templates in use (#78): the emails the store itself queues come from the company's template,
//! and the automation actions send email from a template, send a canned reply and add a charge.

use super::tests_charges::{fix, four_items, Fix, NOW};
use super::*;

const DAY: Ts = 86_400;

fn mail_ready(d: &mut Desk) {
    d.set_company(&Company { name: "Example IT".into(), terms_days: 30, time_zone: "America/New_York".into(), ..Company::default() }).unwrap();
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, from_address: "billing@example.com".into(), ..MailSettings::default() }, None).unwrap();
}

fn json(subject: &str, body: &str) -> String {
    serde_json::to_string(&MailTemplate { subject: subject.into(), body: body.into() }).unwrap()
}

fn rule(name: &str, trigger: Trigger, actions: Vec<AutoAction>) -> Rule {
    Rule { id: 0, name: name.into(), enabled: true, trigger, board_id: None, position: 0, stop_after: false, conditions: vec![], actions }
}

fn mails(d: &Desk, kind: &str) -> Vec<(String, String, String)> {
    let mut st = d.conn.prepare("SELECT to_address, subject, body FROM mail_log WHERE kind=?1 ORDER BY id").unwrap();
    st.query_map([kind], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<Result<Vec<_>, _>>().unwrap()
}

fn with_contact(f: &mut Fix) -> Id {
    mail_ready(&mut f.d);
    let c = f.d.add_contact(f.acme, "Pat Lee", "pat@acme.example.com", "").unwrap();
    f.d.conn.execute("UPDATE tickets SET contact_id=?2 WHERE id=?1", params![f.t_acme, c]).unwrap();
    c
}

#[test]
fn an_edited_template_is_what_the_reminder_and_recurring_invoice_emails_say() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let tech = f.tech;
    let d = &mut f.d;
    mail_ready(d);
    // Reminder (the server's beat): invoice due Dec 1, 13 days late on Dec 14.
    d.add_charge(&NewCharge { ticket_id: Some(f.t_acme), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW - 40 * DAY).unwrap();
    let inv = d.generate_invoice(f.acme, parse_date("2026-11-10").unwrap(), NOW - 40 * DAY).unwrap();
    d.finalize_invoice_on(inv, parse_date("2026-11-01").unwrap(), None, NOW - 40 * DAY).unwrap();
    d.set_client_terms(&ClientTerms { client_id: f.acme, terms_days: None, billing_email: "ap@acme.example.com".into() }).unwrap();
    d.set_reminder_settings(&ReminderSettings { enabled: true, steps: vec![3] }).unwrap();
    d.save_template("mail.reminder", &json("Overdue: {number} ({client})", "{company} here: {balance} {due_phrase}."), Some(tech), NOW).unwrap();
    assert_eq!(d.run_reminders_due(NOW).unwrap(), 1);
    let m = mails(d, "reminder");
    assert_eq!(m[0].1, "Overdue: INV-00001 (Acme)");
    assert!(m[0].2.starts_with("Example IT here: $85.00 was due"), "{}", m[0].2);
    // Recurring invoice email.
    d.save_template("mail.invoice", &json("Your invoice {number}", "{greeting} {total} {due_date}"), Some(tech), NOW).unwrap();
    d.queue_invoice_mail(inv, "ap@acme.example.com", NOW).unwrap();
    assert_eq!(mails(d, "invoice")[0].1, "Your invoice INV-00001");
    assert!(mails(d, "invoice")[0].2.starts_with("Hello Acme, $85.00"), "{}", mails(d, "invoice")[0].2);
}

#[test]
fn an_automation_sends_email_from_a_template_to_the_tickets_contact_and_the_log_says_so() {
    let mut f = fix();
    with_contact(&mut f);
    let tech = f.tech;
    let d = &mut f.d;
    let key = d.new_custom_template("We are on it", Some(tech), NOW).unwrap();
    d.save_template(&key, &json("{reference}: we are on it", "{greeting}\nYour {title} is {status}, priority {priority}. Invoice {number}."), Some(tech), NOW).unwrap();
    // A rule that names a template that does not exist is refused when saved.
    assert!(d.save_automation(&rule("Bad", Trigger::TicketCreated, vec![AutoAction::SendEmail("9".into())]), NOW).unwrap_err().contains("does not exist"));
    let id = d.save_automation(&rule("Ack", Trigger::TicketCreated, vec![AutoAction::SendEmail("1".into())]), NOW).unwrap();
    let t = d.create_ticket(&NewTicket { client_id: f.acme, contact_id: d.contacts(f.acme).unwrap().first().map(|c| c.id), title: "Wifi down".into(), ..Default::default() }, None, NOW).unwrap();
    d.process_automations(NOW).unwrap();
    let m = mails(d, "automation");
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].0, "pat@acme.example.com");
    assert_eq!(m[0].1, format!("{}: we are on it", d.reference(d.ticket(t).unwrap().number)));
    assert!(m[0].2.starts_with("Hello Pat,\nYour Wifi down is New, priority Normal. Invoice ."), "{}", m[0].2);
    let log = d.automation_log(Some(id), 5).unwrap();
    assert_eq!(log[0].outcome, "ran");
    assert!(log[0].done.contains("send the email \"We are on it\" to the contact (queued for pat@acme.example.com; no value for {number})"), "{}", log[0].done);
    // A client with nobody to write to is an error line, not a crash.
    let bolt_t = d.create_ticket(&NewTicket { client_id: f.bolt, title: "Laptop slow".into(), ..Default::default() }, None, NOW).unwrap();
    d.process_automations(NOW).unwrap();
    let log = d.automation_log(Some(id), 5).unwrap();
    assert_eq!(log[0].outcome, "error");
    assert!(log[0].done.contains("no contact with an email address"), "{}", log[0].done);
    let _ = bolt_t;
    assert_eq!(mails(d, "automation").len(), 1);
}

#[test]
fn a_canned_reply_is_a_public_update_emailed_through_the_reply_template() {
    let mut f = fix();
    with_contact(&mut f);
    let tech = f.tech;
    let d = &mut f.d;
    let canned = d.add_canned_response(&CannedResponse { id: 0, name: "Got it".into(), body: "We have your request and will be in touch today.".into(), retired: false }).unwrap();
    d.save_template("mail.reply", &json("Re: {title} [{reference}]", "{message}\n-- {company}"), Some(tech), NOW).unwrap();
    assert!(d.save_automation(&rule("Bad", Trigger::TicketCreated, vec![AutoAction::SendCannedReply("99".into())]), NOW).unwrap_err().contains("canned response"));
    d.save_automation(&rule("Reply", Trigger::TicketCreated, vec![AutoAction::SendCannedReply(canned.to_string())]), NOW).unwrap();
    let contact = d.contacts(f.acme).unwrap()[0].id;
    let t = d.create_ticket(&NewTicket { client_id: f.acme, contact_id: Some(contact), title: "Wifi down".into(), ..Default::default() }, None, NOW).unwrap();
    d.process_automations(NOW).unwrap();
    let m = mails(d, "automation");
    assert_eq!(m.len(), 1);
    assert!(m[0].1.starts_with("Re: Wifi down [T-"), "{}", m[0].1);
    assert_eq!(m[0].2, "We have your request and will be in touch today.\n-- Example IT");
    let public: i64 = d.conn.query_row("SELECT COUNT(*) FROM notes WHERE ticket_id=?1 AND internal=0 AND body LIKE 'We have your request%'", [t], |r| r.get(0)).unwrap();
    assert_eq!(public, 1);
    // A retired canned response can no longer be chosen.
    d.set_canned_retired(canned, true).unwrap();
    assert!(d.save_automation(&rule("Again", Trigger::TicketCreated, vec![AutoAction::SendCannedReply(canned.to_string())]), NOW).unwrap_err().contains("retired"));
}

#[test]
fn an_automation_adds_a_charge_on_the_ticket_and_for_an_invoice_rule_on_the_client() {
    let mut f = fix();
    let (labor, _, _, trip) = four_items(&f.d);
    mail_ready(&mut f.d);
    let d = &mut f.d;
    assert!(d.save_automation(&rule("Bad", Trigger::TicketCreated, vec![AutoAction::AddCharge("999".into())]), NOW).unwrap_err().contains("charge item"));
    d.save_automation(&rule("Trip", Trigger::TicketCreated, vec![AutoAction::AddCharge(format!("{trip}:2")), AutoAction::AddCharge(labor.to_string())]), NOW).unwrap();
    let t = d.create_ticket(&NewTicket { client_id: f.bolt, title: "Onsite".into(), ..Default::default() }, None, NOW).unwrap();
    d.process_automations(NOW).unwrap();
    let charges = d.ticket_charges(t).unwrap();
    assert_eq!(charges.len(), 2);
    assert!(charges.iter().any(|c| c.item_id == trip && c.amount == 2 * 8_500), "{charges:?}");
    assert!(charges.iter().any(|c| c.item_id == labor && c.amount == 12_500), "an hourly item with no quantity is one hour");
    let log = d.automation_log(None, 5).unwrap();
    assert!(log[0].done.contains("add the charge Trip charge \u{d7} 2") && log[0].done.contains("add the charge Labor"), "{}", log[0].done);
    // An invoice rule: a late fee on the client, and an email with the invoice PDF's invoice id.
    d.add_charge(&NewCharge { ticket_id: Some(f.t_acme), item_id: trip, quantity: Some(1), ..Default::default() }, None, NOW - 40 * DAY).unwrap();
    let inv = d.generate_invoice(f.acme, parse_date("2026-11-10").unwrap(), NOW - 40 * DAY).unwrap();
    d.finalize_invoice_on(inv, parse_date("2026-11-01").unwrap(), None, NOW - 40 * DAY).unwrap();
    d.add_contact(f.acme, "Ana Ruiz", "ana@acme.example.com", "").unwrap();
    let key = d.new_custom_template("Late", None, NOW).unwrap();
    d.save_template(&key, &json("Invoice {number} is {days_late} days late", "{greeting} {balance} was due {due_date}."), None, NOW).unwrap();
    d.save_automation(&rule("Late fee", Trigger::InvoiceOverdue, vec![AutoAction::AddCharge(trip.to_string()), AutoAction::SendEmail("1".into())]), NOW).unwrap();
    assert_eq!(d.run_invoice_automations(NOW).unwrap(), 1);
    let client_charges: i64 = d.conn.query_row("SELECT COUNT(*) FROM charges WHERE client_id=?1 AND ticket_id IS NULL", [f.acme], |r| r.get(0)).unwrap();
    assert_eq!(client_charges, 1);
    let m = mails(d, "automation");
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].0.as_str(), m[0].1.as_str()), ("ana@acme.example.com", "Invoice INV-00001 is 13 days late"));
    assert!(m[0].2.starts_with("Hello Ana, $85.00 was due Dec 1, 2026."), "{}", m[0].2);
    let attached: Option<Id> = d.conn.query_row("SELECT invoice_id FROM mail_log WHERE kind='automation'", [], |r| r.get(0)).unwrap();
    assert_eq!(attached, Some(inv), "the invoice's PDF goes with it");
}
