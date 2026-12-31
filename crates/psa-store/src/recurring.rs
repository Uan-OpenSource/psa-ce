//! Recurring invoice runs (#52). Layout 22: one plan per client and the run history. A run is
//! recorded once per client and period (unique), and the invoice itself is one per client and
//! period (generate refuses a second), so a run the server missed is made up once, never twice.

use crate::{e, Desk, NewMail, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};

pub(crate) fn layout22(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE recurring_plans (
  client_id INTEGER PRIMARY KEY REFERENCES clients(id),
  enabled INTEGER NOT NULL DEFAULT 0,
  start_on TEXT NOT NULL,
  publish INTEGER NOT NULL DEFAULT 1,
  email_to TEXT NOT NULL DEFAULT '',
  charge_statuses TEXT NOT NULL DEFAULT 'resolved closed',
  apply_credit INTEGER NOT NULL DEFAULT 1,
  prepaid_top_up_minutes INTEGER NOT NULL DEFAULT 0 CHECK (prepaid_top_up_minutes >= 0)
);
CREATE TABLE recurring_runs (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  period_start TEXT NOT NULL,
  period_end TEXT NOT NULL,
  ran_at INTEGER NOT NULL,
  outcome TEXT NOT NULL CHECK (outcome IN ('made','existing','nothing','failed')),
  invoice_id INTEGER REFERENCES invoices(id),
  notes TEXT NOT NULL DEFAULT '',
  UNIQUE (client_id, period_start)
);
CREATE TRIGGER recurring_runs_no_delete BEFORE DELETE ON recurring_runs BEGIN SELECT RAISE(ABORT, 'the run history is history'); END;
CREATE TRIGGER recurring_runs_no_update BEFORE UPDATE ON recurring_runs BEGIN SELECT RAISE(ABORT, 'the run history is history'); END;
"#,
    )
}

fn plan_from_row(r: &Row) -> rusqlite::Result<RecurringPlan> {
    let statuses: String = r.get(5)?;
    Ok(RecurringPlan {
        client_id: r.get(0)?,
        enabled: r.get(1)?,
        start_on: r.get(2)?,
        publish: r.get(3)?,
        email_to: r.get(4)?,
        charge_status_ids: statuses.split_whitespace().filter_map(status_ref).collect(),
        apply_credit: r.get(6)?,
        prepaid_top_up_minutes: r.get(7)?,
    })
}

const PLAN_COLS: &str = "client_id, enabled, start_on, publish, email_to, charge_statuses, apply_credit, prepaid_top_up_minutes";

fn run_from_row(r: &Row) -> rusqlite::Result<RecurringRun> {
    Ok(RecurringRun {
        id: r.get(0)?,
        client_id: r.get(1)?,
        period_start: r.get(2)?,
        period_end: r.get(3)?,
        ran_at: r.get(4)?,
        outcome: RunOutcome::from_key(&r.get::<_, String>(5)?).unwrap_or(RunOutcome::Failed),
        invoice_id: r.get(6)?,
        notes: r.get(7)?,
    })
}

const RUN_COLS: &str = "id, client_id, period_start, period_end, ran_at, outcome, invoice_id, notes";

fn day(s: &str) -> R<NaiveDate> {
    parse_date(s)
}

impl Desk {
    pub fn recurring_plan(&self, client_id: Id) -> R<Option<RecurringPlan>> {
        self.conn.query_row(&format!("SELECT {PLAN_COLS} FROM recurring_plans WHERE client_id=?1"), [client_id], plan_from_row).optional().map_err(e)
    }

    pub fn save_recurring_plan(&mut self, p: &RecurringPlan) -> R<()> {
        validate_plan(p)?;
        self.client(p.client_id)?;
        let statuses = p.charge_status_ids.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(" ");
        self.conn
            .execute(
                &format!(
                    "INSERT INTO recurring_plans({PLAN_COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
                     ON CONFLICT(client_id) DO UPDATE SET enabled=excluded.enabled, start_on=excluded.start_on, publish=excluded.publish, email_to=excluded.email_to,
                     charge_statuses=excluded.charge_statuses, apply_credit=excluded.apply_credit, prepaid_top_up_minutes=excluded.prepaid_top_up_minutes"
                ),
                params![p.client_id, p.enabled, p.start_on, p.publish, p.email_to.trim(), statuses, p.apply_credit, p.prepaid_top_up_minutes],
            )
            .map_err(e)?;
        Ok(())
    }

    /// A client's runs, newest first.
    pub fn recurring_runs(&self, client_id: Id) -> R<Vec<RecurringRun>> {
        let mut st = self.conn.prepare(&format!("SELECT {RUN_COLS} FROM recurring_runs WHERE client_id=?1 ORDER BY period_start DESC")).map_err(e)?;
        let rows = st.query_map([client_id], run_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    fn run_done(&self, client_id: Id, start: NaiveDate) -> R<bool> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM recurring_runs WHERE client_id=?1 AND period_start=?2", params![client_id, date_text(start)], |r| r.get(0))
            .map_err(e)?;
        Ok(n > 0)
    }

    /// Every enabled plan's due periods, run now (the server's schedule calls this). Returns the
    /// runs made.
    pub fn run_recurring_due(&mut self, now: Ts) -> R<Vec<RecurringRun>> {
        let plans: Vec<RecurringPlan> = {
            let mut st = self.conn.prepare(&format!("SELECT {PLAN_COLS} FROM recurring_plans WHERE enabled=1 ORDER BY client_id")).map_err(e)?;
            let v = st.query_map([], plan_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        let today = self.today(now)?;
        let mut out = Vec::new();
        for p in plans {
            let schedule = self.billing_schedule(p.client_id)?;
            let mut done = std::collections::HashSet::new();
            for r in self.recurring_runs(p.client_id)? {
                done.insert(r.period_start);
            }
            let start = day(&p.start_on)?;
            for period in due_periods(&schedule, start, today, &|s| done.contains(&date_text(s))) {
                if self.run_done(p.client_id, period.start)? {
                    continue;
                }
                out.push(self.run_one(&p, &period, now)?);
            }
        }
        Ok(out)
    }

    fn run_one(&mut self, p: &RecurringPlan, period: &Period, now: Ts) -> R<RecurringRun> {
        let start = date_text(period.start);
        let mut notes: Vec<String> = Vec::new();
        // Prepaid hours top-up first (#32), so its charge is billed on this run's invoice.
        if p.prepaid_top_up_minutes > 0 && !self.run_done(p.client_id, period.start)? {
            let tx = self.conn.transaction().map_err(e)?;
            match crate::prepaid::run_top_up(&tx, p, &start, now) {
                Ok(n) => {
                    tx.commit().map_err(e)?;
                    notes.extend(n);
                }
                Err(why) => notes.push(format!("Prepaid hours not topped up: {why}")),
            }
        }
        let (outcome, invoice_id) = match self.generate_invoice_with(p.client_id, period.start, &p.charge_status_ids, now) {
            Ok(id) => (RunOutcome::Made, Some(id)),
            Err(m) if m.contains("already has an invoice") => {
                let id: Option<Id> = self
                    .conn
                    .query_row("SELECT id FROM invoices WHERE client_id=?1 AND period_start=?2 AND one_off=0", params![p.client_id, start], |r| r.get(0))
                    .optional()
                    .map_err(e)?;
                notes.push("The period already had an invoice; the run links to it.".into());
                (RunOutcome::Existing, id)
            }
            Err(m) if m.starts_with("Nothing to bill") => {
                notes.push(m);
                (RunOutcome::Nothing, None)
            }
            Err(m) => {
                notes.push(m);
                (RunOutcome::Failed, None)
            }
        };
        if outcome == RunOutcome::Made {
            let id = invoice_id.expect("made");
            if p.publish {
                match self.finalize_invoice(id, now) {
                    Ok(number) => {
                        notes.push(format!("Finalized as {number}."));
                        // Credit on account (#34) is applied before the email, so the PDF sent
                        // shows it.
                        if p.apply_credit {
                            match self.apply_available_credit(id, None, now) {
                                Ok(0) => notes.push("No credit on account to apply.".into()),
                                Ok(c) => notes.push(format!("Applied {} of credit on account.", fmt_money(c))),
                                Err(why) => notes.push(format!("Credit not applied: {why}")),
                            }
                        }
                        if !p.email_to.trim().is_empty() {
                            match self.queue_invoice_mail(id, &p.email_to, now) {
                                Ok(_) => notes.push(format!("Emailed to {} (see the send log).", p.email_to.trim())),
                                Err(why) => notes.push(format!("Not emailed: {why}")),
                            }
                        }
                    }
                    Err(why) => notes.push(format!("Left as a draft: {why}")),
                }
            } else {
                notes.push("Left as a draft to check.".into());
                if p.apply_credit && self.credit_available(p.client_id, now)? > 0 {
                    notes.push("Credit on account is applied once the invoice is finalized.".into());
                }
            }
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO recurring_runs(client_id, period_start, period_end, ran_at, outcome, invoice_id, notes) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![p.client_id, start, date_text(period.last_day()), now, outcome.key(), invoice_id, notes.join(" ")],
        )
        .map_err(e)?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(e)?;
        self.conn.query_row(&format!("SELECT {RUN_COLS} FROM recurring_runs WHERE id=?1"), [id], run_from_row).map_err(e)
    }

    /// Queues the invoice email (with the PDF, attached when it is sent).
    pub fn queue_invoice_mail(&mut self, invoice_id: Id, to: &str, now: Ts) -> R<Id> {
        let inv = self.invoice(invoice_id)?;
        let sum = self.invoice_summary(invoice_id)?;
        let company = self.company()?.name;
        let client = self.client(inv.client_id)?.name;
        let contact = self.contacts(inv.client_id)?.into_iter().find(|c| c.email.trim().eq_ignore_ascii_case(to.trim())).map(|c| c.name).unwrap_or_default();
        let due = inv.due_on.as_deref().and_then(|d| day(d).ok()).map(fmt_date_short).unwrap_or_default();
        let tpl = self.mail_template(MailTemplateKind::Invoice)?;
        let m = compose_invoice(&tpl, &company, &client, inv.number.as_deref().unwrap_or(""), sum.total, &due, &contact, None);
        let (subject, body) = (m.subject, m.body);
        self.queue_mail(&NewMail { kind: Some(MailKind::Invoice), to: to.trim().into(), subject, body, invoice_id: Some(invoice_id), ticket_id: None, quote_version_id: None, credit_note_id: None }, None, now)
    }
}
