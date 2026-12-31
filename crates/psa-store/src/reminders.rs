//! Payment terms and overdue reminders (#57). Layout 25: a client's own terms and billing
//! address, the company's reminder schedule, and the reminders made per invoice and step
//! (unique, never changed), so each step goes at most once even when the server catches up.
//! The rules in words are `psa_core::reminders`.

use crate::{e, Desk, NewMail, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout25(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE client_terms (
  client_id INTEGER PRIMARY KEY REFERENCES clients(id),
  terms_days INTEGER CHECK (terms_days IS NULL OR terms_days BETWEEN 0 AND 365),
  billing_email TEXT NOT NULL DEFAULT ''
);
CREATE TABLE reminder_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  enabled INTEGER NOT NULL DEFAULT 0,
  steps TEXT NOT NULL DEFAULT '3 14 30'
);
INSERT INTO reminder_settings(id) VALUES (1);
CREATE TABLE invoice_reminders (
  id INTEGER PRIMARY KEY,
  invoice_id INTEGER NOT NULL REFERENCES invoices(id),
  step_days INTEGER NOT NULL CHECK (step_days > 0),
  at INTEGER NOT NULL,
  mail_id INTEGER REFERENCES mail_log(id),
  note TEXT NOT NULL DEFAULT '',
  UNIQUE (invoice_id, step_days)
);
CREATE TRIGGER invoice_reminders_no_update BEFORE UPDATE ON invoice_reminders BEGIN SELECT RAISE(ABORT, 'reminders are history'); END;
CREATE TRIGGER invoice_reminders_no_delete BEFORE DELETE ON invoice_reminders BEGIN SELECT RAISE(ABORT, 'reminders are history'); END;
CREATE TRIGGER invoice_reminders_finalized_only BEFORE INSERT ON invoice_reminders
WHEN (SELECT state FROM invoices WHERE id = NEW.invoice_id) IS NOT 'finalized'
BEGIN SELECT RAISE(ABORT, 'reminders are for finalized invoices'); END;
"#,
    )
}

/// One reminder step recorded for an invoice.
#[derive(Debug, Clone, PartialEq)]
pub struct ReminderRow {
    pub step_days: i64,
    pub at: Ts,
    pub mail_id: Option<Id>,
    pub note: String,
}

impl Desk {
    pub fn client_terms(&self, client_id: Id) -> R<ClientTerms> {
        self.client(client_id)?;
        Ok(self
            .conn
            .query_row("SELECT terms_days, billing_email FROM client_terms WHERE client_id=?1", [client_id], |r| {
                Ok(ClientTerms { client_id, terms_days: r.get(0)?, billing_email: r.get(1)? })
            })
            .optional()
            .map_err(e)?
            .unwrap_or(ClientTerms { client_id, ..Default::default() }))
    }

    pub fn set_client_terms(&mut self, t: &ClientTerms) -> R<()> {
        self.client(t.client_id)?;
        if let Some(d) = t.terms_days {
            validate_terms(d)?;
        }
        let email = t.billing_email.trim();
        if !email.is_empty() {
            validate_address(email)?;
        }
        self.conn
            .execute(
                "INSERT INTO client_terms(client_id, terms_days, billing_email) VALUES (?1,?2,?3)
                 ON CONFLICT(client_id) DO UPDATE SET terms_days=excluded.terms_days, billing_email=excluded.billing_email",
                params![t.client_id, t.terms_days, email],
            )
            .map_err(e)?;
        Ok(())
    }

    /// The terms that apply to a client: its own, else the company's.
    pub fn terms_for(&self, client_id: Id) -> R<i64> {
        let own: Option<i64> = self.conn.query_row("SELECT terms_days FROM client_terms WHERE client_id=?1", [client_id], |r| r.get(0)).optional().map_err(e)?.flatten();
        match own {
            Some(d) => Ok(d),
            None => Ok(self.company()?.terms_days),
        }
    }

    pub fn reminder_settings(&self) -> R<ReminderSettings> {
        self.conn
            .query_row("SELECT enabled, steps FROM reminder_settings WHERE id=1", [], |r| {
                let steps: String = r.get(1)?;
                Ok(ReminderSettings { enabled: r.get(0)?, steps: steps.split_whitespace().filter_map(|s| s.parse().ok()).collect() })
            })
            .map_err(e)
    }

    pub fn set_reminder_settings(&mut self, s: &ReminderSettings) -> R<()> {
        validate_reminder_steps(&s.steps)?;
        let mut steps = s.steps.clone();
        steps.sort();
        let text = steps.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(" ");
        self.conn.execute("UPDATE reminder_settings SET enabled=?1, steps=?2 WHERE id=1", params![s.enabled, text]).map_err(e)?;
        Ok(())
    }

    /// The reminders recorded for an invoice, by step.
    pub fn invoice_reminders(&self, invoice_id: Id) -> R<Vec<ReminderRow>> {
        let mut st = self.conn.prepare("SELECT step_days, at, mail_id, note FROM invoice_reminders WHERE invoice_id=?1 ORDER BY step_days").map_err(e)?;
        let v = st
            .query_map([invoice_id], |r| Ok(ReminderRow { step_days: r.get(0)?, at: r.get(1)?, mail_id: r.get(2)?, note: r.get(3)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// Finalized invoices still owing past their due date, oldest due first (one client or all).
    pub fn overdue_invoices(&self, client_id: Option<Id>, now: Ts) -> R<Vec<InvoiceSummary>> {
        let today = self.today(now)?;
        let mut v: Vec<InvoiceSummary> = self
            .invoices(client_id, Some(InvoiceState::Finalized))?
            .into_iter()
            .filter(|i| i.owed() > 0 && i.due_on.as_deref().and_then(|d| parse_date(d).ok()).is_some_and(|d| days_late(d, today) > 0))
            .collect();
        v.sort_by(|a, b| a.due_on.cmp(&b.due_on).then(a.id.cmp(&b.id)));
        Ok(v)
    }

    /// A client's overdue money (for the banner on its tickets and page).
    pub fn client_overdue(&self, client_id: Id, now: Ts) -> R<Overdue> {
        let today = self.today(now)?;
        let list = self.overdue_invoices(Some(client_id), now)?;
        Ok(Overdue {
            invoices: list.len() as i64,
            amount: list.iter().map(|i| i.owed()).sum(),
            oldest_days: list.iter().filter_map(|i| i.due_on.as_deref().and_then(|d| parse_date(d).ok())).map(|d| days_late(d, today)).max().unwrap_or(0),
        })
    }

    /// Where a reminder for this invoice goes: the client's billing address, else the address
    /// the invoice was emailed to, else the recurring plan's, else the first contact's.
    pub fn reminder_address(&self, invoice_id: Id) -> R<Option<String>> {
        let inv = self.invoice_summary(invoice_id)?;
        let t = self.client_terms(inv.client_id)?;
        if !t.billing_email.trim().is_empty() {
            return Ok(Some(t.billing_email));
        }
        let sent: Option<String> = self
            .conn
            .query_row("SELECT to_address FROM mail_log WHERE invoice_id=?1 AND kind='invoice' ORDER BY id DESC LIMIT 1", [invoice_id], |r| r.get(0))
            .optional()
            .map_err(e)?;
        if let Some(a) = sent {
            return Ok(Some(a));
        }
        if let Some(p) = self.recurring_plan(inv.client_id)? {
            if !p.email_to.trim().is_empty() {
                return Ok(Some(p.email_to));
            }
        }
        Ok(self.contacts(inv.client_id)?.into_iter().map(|c| c.email).find(|m| validate_address(m).is_ok()))
    }

    /// Every reminder due now, queued in the send log (the server's schedule calls this, and
    /// delivers right after). Returns how many emails were queued.
    pub fn run_reminders_due(&mut self, now: Ts) -> R<usize> {
        let settings = self.reminder_settings()?;
        if !settings.enabled || !self.mail_settings()?.0.configured() {
            return Ok(0);
        }
        let today = self.today(now)?;
        let company = self.company()?.name;
        let mut queued = 0;
        for inv in self.overdue_invoices(None, now)? {
            let Some(due) = inv.due_on.as_deref().and_then(|d| parse_date(d).ok()) else { continue };
            let done: Vec<i64> = self.invoice_reminders(inv.id)?.iter().map(|r| r.step_days).collect();
            let Some((step, passed)) = reminder_due(&settings.steps, days_late(due, today), &done) else { continue };
            let number = inv.number.clone().unwrap_or_default();
            let (mail_id, note) = match self.reminder_address(inv.id)? {
                Some(to) => {
                    let tpl = self.mail_template(MailTemplateKind::Reminder)?;
                    let m = compose_reminder(&tpl, &company, &inv.client, &number, inv.owed(), &fmt_date_short(due), true);
                    let (subject, body) = (m.subject, m.body);
                    match self.queue_mail(&NewMail { kind: Some(MailKind::Reminder), to: to.clone(), subject, body, invoice_id: Some(inv.id), ticket_id: None, quote_version_id: None, credit_note_id: None }, None, now) {
                        Ok(id) => {
                            queued += 1;
                            (Some(id), format!("Sent to {to}."))
                        }
                        Err(why) => (None, format!("Not sent: {why}")),
                    }
                }
                None => (None, "Not sent: the client has no email address for invoices.".to_string()),
            };
            let tx = self.conn.transaction().map_err(e)?;
            for p in passed {
                tx.execute("INSERT INTO invoice_reminders(invoice_id, step_days, at, note) VALUES (?1,?2,?3,?4)", params![inv.id, p, now, format!("Passed over: the {step}-day reminder went instead.")]).map_err(e)?;
            }
            tx.execute("INSERT INTO invoice_reminders(invoice_id, step_days, at, mail_id, note) VALUES (?1,?2,?3,?4,?5)", params![inv.id, step, now, mail_id, note]).map_err(e)?;
            tx.commit().map_err(e)?;
        }
        Ok(queued)
    }
}
