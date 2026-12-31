//! Credit expiry (#83), the storage. Layout 62: the credit history takes an `expired` line (what
//! was left of a credit when its date passed, naming the credit it lapsed), every credit's expiry
//! date is its own append-only record (set, changed, cleared: who and when), and each credit's
//! one reminder email is recorded. The rules in words are `psa_core::credits`.

use crate::{e, Desk, R};
use crate::NewMail;
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

/// Layout 62: the history table is rebuilt because its kind check gains `expired`; ids and rows
/// are kept and every trigger is made again, with three new ones for the expired lines.
pub(crate) fn layout62(tx: &Transaction) -> rusqlite::Result<()> {
    let owed_new = crate::credits::owed_sql("NEW.invoice_id");
    tx.execute_batch(&format!(
        r#"
DROP TRIGGER credit_notes_not_over_owed;
DROP TRIGGER allocations_not_over_invoice;
CREATE TABLE client_credits_new (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  at INTEGER NOT NULL,
  on_date TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('overpayment','credit_note','applied','refund','refund_reopen','expired')),
  amount INTEGER NOT NULL,
  payment_id INTEGER REFERENCES payments(id),
  credit_note_id INTEGER UNIQUE REFERENCES credit_notes(id),
  invoice_id INTEGER REFERENCES invoices(id),
  by_id INTEGER REFERENCES techs(id),
  currency TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  card_refund_id INTEGER REFERENCES card_refunds(id),
  reopened INTEGER NOT NULL DEFAULT 0 CHECK (reopened >= 0),
  expired_credit_id INTEGER REFERENCES client_credits(id),
  CHECK ((kind = 'overpayment' AND amount > 0 AND payment_id IS NOT NULL AND credit_note_id IS NULL AND invoice_id IS NULL AND card_refund_id IS NULL AND reopened = 0 AND expired_credit_id IS NULL)
      OR (kind = 'credit_note' AND amount > 0 AND credit_note_id IS NOT NULL AND payment_id IS NULL AND invoice_id IS NULL AND card_refund_id IS NULL AND reopened = 0 AND expired_credit_id IS NULL)
      OR (kind = 'applied' AND amount < 0 AND invoice_id IS NOT NULL AND payment_id IS NULL AND credit_note_id IS NULL AND card_refund_id IS NULL AND reopened = 0 AND expired_credit_id IS NULL)
      OR (kind = 'refund' AND amount < 0 AND payment_id IS NOT NULL AND card_refund_id IS NOT NULL AND credit_note_id IS NULL AND invoice_id IS NULL AND reopened = 0 AND expired_credit_id IS NULL)
      OR (kind = 'refund_reopen' AND amount = 0 AND reopened > 0 AND invoice_id IS NOT NULL AND card_refund_id IS NOT NULL AND payment_id IS NULL AND credit_note_id IS NULL AND expired_credit_id IS NULL)
      OR (kind = 'expired' AND amount < 0 AND expired_credit_id IS NOT NULL AND payment_id IS NULL AND credit_note_id IS NULL AND invoice_id IS NULL AND card_refund_id IS NULL AND reopened = 0))
);
INSERT INTO client_credits_new(id, client_id, at, on_date, kind, amount, payment_id, credit_note_id, invoice_id, by_id, currency, card_refund_id, reopened)
  SELECT id, client_id, at, on_date, kind, amount, payment_id, credit_note_id, invoice_id, by_id, currency, card_refund_id, reopened FROM client_credits;
DROP TABLE client_credits;
ALTER TABLE client_credits_new RENAME TO client_credits;
CREATE INDEX client_credits_client ON client_credits(client_id, id);
CREATE INDEX client_credits_invoice ON client_credits(invoice_id);
CREATE UNIQUE INDEX client_credits_one_overpayment ON client_credits(payment_id) WHERE kind = 'overpayment';
CREATE UNIQUE INDEX client_credits_one_expiry ON client_credits(expired_credit_id) WHERE kind = 'expired';
CREATE TRIGGER client_credits_no_update BEFORE UPDATE ON client_credits BEGIN SELECT RAISE(ABORT, 'credit on account is history'); END;
CREATE TRIGGER client_credits_no_delete BEFORE DELETE ON client_credits BEGIN SELECT RAISE(ABORT, 'credit on account is history'); END;
CREATE TRIGGER client_credits_never_below_zero BEFORE INSERT ON client_credits
WHEN COALESCE((SELECT SUM(amount) FROM client_credits WHERE client_id = NEW.client_id), 0) + NEW.amount < 0
BEGIN SELECT RAISE(ABORT, 'more than the client''s credit on account'); END;
CREATE TRIGGER client_credits_applied_to_own_finalized BEFORE INSERT ON client_credits
WHEN NEW.kind = 'applied' AND ((SELECT state FROM invoices WHERE id = NEW.invoice_id) IS NOT 'finalized'
   OR (SELECT client_id FROM invoices WHERE id = NEW.invoice_id) IS NOT NEW.client_id)
BEGIN SELECT RAISE(ABORT, 'credit is applied to the client''s own finalized invoices'); END;
CREATE TRIGGER client_credits_applied_not_over_owed BEFORE INSERT ON client_credits
WHEN NEW.kind = 'applied' AND -NEW.amount > {owed_new}
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;
CREATE TRIGGER client_credits_overpayment_not_over_payment BEFORE INSERT ON client_credits
WHEN NEW.kind = 'overpayment' AND NEW.amount + COALESCE((SELECT SUM(amount) FROM payment_allocations WHERE payment_id = NEW.payment_id), 0)
   > (SELECT amount FROM payments WHERE id = NEW.payment_id)
BEGIN SELECT RAISE(ABORT, 'more than the payment'); END;
CREATE TRIGGER client_credits_note_not_over_note BEFORE INSERT ON client_credits
WHEN NEW.kind = 'credit_note' AND NEW.amount + (SELECT to_invoice FROM credit_notes WHERE id = NEW.credit_note_id)
   > (SELECT amount FROM credit_notes WHERE id = NEW.credit_note_id)
BEGIN SELECT RAISE(ABORT, 'more than the credit note'); END;
CREATE TRIGGER client_credits_refund_not_over_credit BEFORE INSERT ON client_credits
WHEN NEW.kind = 'refund' AND -NEW.amount + COALESCE((SELECT SUM(-amount) FROM client_credits WHERE kind = 'refund' AND payment_id = NEW.payment_id), 0)
   > COALESCE((SELECT SUM(amount) FROM client_credits WHERE kind = 'overpayment' AND payment_id = NEW.payment_id), 0)
BEGIN SELECT RAISE(ABORT, 'more than the credit the payment made'); END;
CREATE TRIGGER client_credits_reopen_own_finalized BEFORE INSERT ON client_credits
WHEN NEW.kind = 'refund_reopen' AND ((SELECT state FROM invoices WHERE id = NEW.invoice_id) IS NOT 'finalized'
   OR (SELECT client_id FROM invoices WHERE id = NEW.invoice_id) IS NOT NEW.client_id)
BEGIN SELECT RAISE(ABORT, 'a refund reopens the client''s own finalized invoices'); END;
CREATE TRIGGER client_credits_reopen_not_over_credit BEFORE INSERT ON client_credits
WHEN NEW.kind = 'refund_reopen' AND NEW.reopened + COALESCE((SELECT SUM(reopened) FROM client_credits WHERE kind = 'refund_reopen' AND invoice_id = NEW.invoice_id), 0)
   > COALESCE((SELECT SUM(-amount) FROM client_credits WHERE kind = 'applied' AND invoice_id = NEW.invoice_id), 0)
BEGIN SELECT RAISE(ABORT, 'more than the credit that paid the invoice'); END;
CREATE TRIGGER credit_notes_not_over_owed BEFORE INSERT ON credit_notes
WHEN NEW.to_invoice > {owed_new}
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;
CREATE TRIGGER allocations_not_over_invoice BEFORE INSERT ON payment_allocations
WHEN NEW.amount > {owed_new}
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;

-- An expired line lapses the client's own credit (one that was made), once, after its date, and
-- never for more than the credit was.
CREATE TRIGGER client_credits_expired_own_credit BEFORE INSERT ON client_credits
WHEN NEW.kind = 'expired' AND ((SELECT kind FROM client_credits WHERE id = NEW.expired_credit_id) NOT IN ('overpayment','credit_note')
   OR (SELECT client_id FROM client_credits WHERE id = NEW.expired_credit_id) IS NOT NEW.client_id)
BEGIN SELECT RAISE(ABORT, 'only credit that was made can expire, and only its own client''s'); END;
CREATE TRIGGER client_credits_expired_after_its_date BEFORE INSERT ON client_credits
WHEN NEW.kind = 'expired' AND COALESCE((SELECT expires_on FROM credit_expiries WHERE credit_id = NEW.expired_credit_id ORDER BY id DESC LIMIT 1), '9999-12-31') >= NEW.on_date
BEGIN SELECT RAISE(ABORT, 'credit expires the day after its expiry date'); END;
CREATE TRIGGER client_credits_expired_not_over_credit BEFORE INSERT ON client_credits
WHEN NEW.kind = 'expired' AND -NEW.amount > (SELECT amount FROM client_credits WHERE id = NEW.expired_credit_id)
BEGIN SELECT RAISE(ABORT, 'more than the credit was'); END;

CREATE TABLE credit_expiries (
  id INTEGER PRIMARY KEY,
  credit_id INTEGER NOT NULL REFERENCES client_credits(id),
  expires_on TEXT CHECK (expires_on IS NULL OR expires_on GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL
);
CREATE INDEX credit_expiries_credit ON credit_expiries(credit_id, id);
CREATE TRIGGER credit_expiries_no_update BEFORE UPDATE ON credit_expiries BEGIN SELECT RAISE(ABORT, 'expiry dates are history'); END;
CREATE TRIGGER credit_expiries_no_delete BEFORE DELETE ON credit_expiries BEGIN SELECT RAISE(ABORT, 'expiry dates are history'); END;
CREATE TRIGGER credit_expiries_made_credit_only BEFORE INSERT ON credit_expiries
WHEN (SELECT kind FROM client_credits WHERE id = NEW.credit_id) NOT IN ('overpayment','credit_note')
BEGIN SELECT RAISE(ABORT, 'only credit that was made can expire'); END;
CREATE TRIGGER credit_expiries_not_after_expiry BEFORE INSERT ON credit_expiries
WHEN EXISTS (SELECT 1 FROM client_credits WHERE kind = 'expired' AND expired_credit_id = NEW.credit_id)
BEGIN SELECT RAISE(ABORT, 'that credit has expired'); END;

CREATE TABLE credit_expiry_reminders (
  id INTEGER PRIMARY KEY,
  credit_id INTEGER NOT NULL UNIQUE REFERENCES client_credits(id),
  at INTEGER NOT NULL,
  mail_id INTEGER REFERENCES mail_log(id),
  note TEXT NOT NULL DEFAULT ''
);
CREATE TRIGGER credit_expiry_reminders_no_update BEFORE UPDATE ON credit_expiry_reminders BEGIN SELECT RAISE(ABORT, 'reminders are history'); END;
CREATE TRIGGER credit_expiry_reminders_no_delete BEFORE DELETE ON credit_expiry_reminders BEGIN SELECT RAISE(ABORT, 'reminders are history'); END;
"#
    ))?;
    crate::escalations::rewrite_table_check(tx, "mail_log", MAIL_KIND_CHECK_60, MAIL_KIND_CHECK_62)?;
    crate::charges::grant_perms(tx, &[(2, Permission::Do(Action::ManageCreditExpiry)), (4, Permission::Do(Action::ManageCreditExpiry))])
}

const MAIL_KIND_CHECK_60: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation','quote','survey','credit_note','automation'))";
const MAIL_KIND_CHECK_62: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation','quote','survey','credit_note','automation','credit_expiry'))";

/// One change of a credit's expiry date, for the history.
#[derive(Debug, Clone, PartialEq)]
pub struct CreditExpiryChange {
    pub expires_on: Option<String>,
    pub by_name: String,
    pub at: Ts,
}

impl Desk {
    /// Settings > Credits.
    pub fn credit_expiry_settings(&self) -> R<CreditExpirySettings> {
        let d = CreditExpirySettings::default();
        let num = |key: &str, def: i64| -> R<i64> { Ok(self.setting(key)?.and_then(|v| v.parse().ok()).unwrap_or(def)) };
        Ok(CreditExpirySettings { expire_days: num("credit_expire_days", d.expire_days)?, remind_days: num("credit_remind_days", d.remind_days)? })
    }

    pub fn set_credit_expiry_settings(&mut self, s: &CreditExpirySettings) -> R<()> {
        validate_credit_expiry_settings(s)?;
        let tx = self.conn.transaction().map_err(e)?;
        for (k, v) in [("credit_expire_days", s.expire_days), ("credit_remind_days", s.remind_days)] {
            tx.execute("INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![k, v.to_string()]).map_err(e)?;
        }
        tx.commit().map_err(e)
    }

    /// The expiry records of the client's credits, oldest first.
    fn credit_expiry_changes(&self, client_id: Id) -> R<Vec<ExpiryChange>> {
        let mut st = self
            .conn
            .prepare("SELECT x.credit_id, x.at, x.expires_on FROM credit_expiries x JOIN client_credits c ON c.id = x.credit_id WHERE c.client_id = ?1 ORDER BY x.id")
            .map_err(e)?;
        let v = st
            .query_map([client_id], |r| Ok(ExpiryChange { credit_id: r.get(0)?, at: r.get(1)?, expires_on: r.get(2)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    fn credit_lot_lines(&self, client_id: Id) -> R<Vec<LotLine>> {
        let mut st = self.conn.prepare("SELECT id, at, kind, amount, payment_id, expired_credit_id FROM client_credits WHERE client_id=?1 ORDER BY id").map_err(e)?;
        let v = st
            .query_map([client_id], |r| {
                Ok(LotLine { id: r.get(0)?, at: r.get(1)?, kind: CreditKind::from_key(&r.get::<_, String>(2)?).unwrap_or(CreditKind::Applied), amount: r.get(3)?, payment_id: r.get(4)?, expired_credit_id: r.get(5)? })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// What every credit of the client made and what is left of each.
    pub fn credit_lots(&self, client_id: Id) -> R<Vec<CreditLot>> {
        Ok(credit_lots(&self.credit_lot_lines(client_id)?, &self.credit_expiry_changes(client_id)?))
    }

    /// Credit on account that can be applied on the day of `now`: the history's balance less
    /// credit whose date has passed, even before the server wrote its Expired line.
    pub fn credit_available(&self, client_id: Id, now: Ts) -> R<Cents> {
        let today = date_text(self.today(now)?);
        Ok(credit_available(&self.credit_lots(client_id)?, &today))
    }

    /// Every client's available credit (those with any), for lists and the dashboard.
    pub fn credit_balances(&self, now: Ts) -> R<Vec<(Id, Cents)>> {
        let mut st = self.conn.prepare("SELECT DISTINCT client_id FROM client_credits ORDER BY client_id").map_err(e)?;
        let ids = st.query_map([], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        let mut v = Vec::new();
        for id in ids {
            let b = self.credit_available(id, now)?;
            if b != 0 {
                v.push((id, b));
            }
        }
        Ok(v)
    }

    /// Writes an expiry record without the checks (what the caller already checked; the sample data).
    pub(crate) fn write_credit_expiry(&mut self, credit_id: Id, expires_on: Option<&str>, by: Option<Id>, now: Ts) -> R<()> {
        self.conn
            .execute("INSERT INTO credit_expiries(credit_id, expires_on, by_id, at) VALUES (?1,?2,?3,?4)", params![credit_id, expires_on, by, now])
            .map_err(e)?;
        Ok(())
    }

    /// Sets, changes or clears (None) the expiry date of one credit that still has credit left.
    pub fn set_credit_expiry(&mut self, credit_id: Id, expires_on: Option<&str>, by: Option<Id>, now: Ts) -> R<()> {
        let client_id: Id = self
            .conn
            .query_row("SELECT client_id FROM client_credits WHERE id=?1 AND kind IN ('overpayment','credit_note')", [credit_id], |r| r.get(0))
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That is not a credit that was made.".to_string())?;
        self.expire_client_credits(client_id, now)?;
        let lots = self.credit_lots(client_id)?;
        let lot = lots.iter().find(|l| l.id == credit_id).ok_or_else(|| "That is not a credit that was made.".to_string())?;
        if lot.expired {
            return Err("That credit has expired already; its date cannot change.".into());
        }
        if lot.left <= 0 {
            return Err("That credit is used up; there is nothing left to expire.".into());
        }
        let today = date_text(self.today(now)?);
        let date = match expires_on {
            Some(t) => Some(validate_credit_expiry(t, &today)?),
            None => None,
        };
        if date == lot.expires_on {
            return Err(if date.is_some() { "That is the date it already has." } else { "That credit has no expiry date." }.into());
        }
        self.write_credit_expiry(credit_id, date.as_deref(), by, now)
    }

    /// The changes of one credit's date, oldest first.
    pub fn credit_expiry_history(&self, credit_id: Id) -> R<Vec<CreditExpiryChange>> {
        let mut st = self
            .conn
            .prepare("SELECT x.expires_on, COALESCE(u.name, ''), x.at FROM credit_expiries x LEFT JOIN techs u ON u.id = x.by_id WHERE x.credit_id=?1 ORDER BY x.id")
            .map_err(e)?;
        let v = st.query_map([credit_id], |r| Ok(CreditExpiryChange { expires_on: r.get(0)?, by_name: r.get(1)?, at: r.get(2)? })).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// Writes the Expired line for every credit of the client whose date has passed and that has
    /// credit left (what the server's beat does for everyone, and what applying credit does first).
    /// Returns how many lines it wrote. Safe to repeat: a credit lapses once.
    pub fn expire_client_credits(&mut self, client_id: Id, now: Ts) -> R<usize> {
        let today = date_text(self.today(now)?);
        let due: Vec<CreditLot> = self.credit_lots(client_id)?.into_iter().filter(|l| l.is_due(&today)).collect();
        if due.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.transaction().map_err(e)?;
        for l in &due {
            let on = credit_lapse_day(l.expires_on.as_deref().unwrap_or_default())?;
            tx.execute(
                "INSERT INTO client_credits(client_id, at, on_date, kind, amount, expired_credit_id, by_id) VALUES (?1,?2,?3,'expired',?4,?5,NULL)",
                params![client_id, now, on, -l.left, l.id],
            )
            .map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(due.len())
    }

    /// The server's beat: every client's lapsed credit gets its Expired line. Missed days are
    /// caught up in the same run, once. Returns how many lines it wrote.
    pub fn expire_credits_due(&mut self, now: Ts) -> R<usize> {
        let mut st = self.conn.prepare("SELECT DISTINCT c.client_id FROM credit_expiries x JOIN client_credits c ON c.id = x.credit_id ORDER BY c.client_id").map_err(e)?;
        let ids = st.query_map([], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        drop(st);
        let mut n = 0;
        for id in ids {
            n += self.expire_client_credits(id, now)?;
        }
        Ok(n)
    }

    /// The document behind a credit: its credit note's number, or what the payment paid.
    pub(crate) fn credit_reference(&self, credit_id: Id) -> R<String> {
        let (note, payment): (Option<String>, Option<Id>) = self
            .conn
            .query_row("SELECT n.number, c.payment_id FROM client_credits c LEFT JOIN credit_notes n ON n.id = c.credit_note_id WHERE c.id=?1", [credit_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(e)?;
        if let Some(n) = note {
            return Ok(n);
        }
        let inv: Option<String> = match payment {
            Some(p) => self
                .conn
                .query_row("SELECT i.number FROM payment_allocations a JOIN invoices i ON i.id = a.invoice_id WHERE a.payment_id=?1 ORDER BY i.id LIMIT 1", [p], |r| r.get(0))
                .optional()
                .map_err(e)?
                .flatten(),
            None => None,
        };
        Ok(match inv {
            Some(n) => format!("your overpayment on {n}"),
            None => "your overpayment".into(),
        })
    }

    /// Where a client's credit email goes: its billing address, else the first contact's.
    fn credit_address(&self, client_id: Id) -> R<Option<(String, String)>> {
        let t = self.client_terms(client_id)?;
        let contacts = self.contacts(client_id)?;
        if !t.billing_email.trim().is_empty() {
            let name = contacts.iter().find(|c| c.email.trim().eq_ignore_ascii_case(t.billing_email.trim())).map(|c| c.name.clone()).unwrap_or_default();
            return Ok(Some((t.billing_email.trim().to_string(), name)));
        }
        Ok(contacts.into_iter().find(|c| validate_address(&c.email).is_ok()).map(|c| (c.email.trim().to_string(), c.name)))
    }

    /// The expiry reminders due now, queued in the send log (the server's beat delivers them
    /// right after). One email per credit, never again. Returns how many were queued.
    pub fn run_credit_expiry_reminders(&mut self, now: Ts) -> R<usize> {
        let s = self.credit_expiry_settings()?;
        if s.remind_days <= 0 || !self.mail_settings()?.0.configured() {
            return Ok(0);
        }
        let today = date_text(self.today(now)?);
        let company = self.company()?.name;
        let mut st = self.conn.prepare("SELECT DISTINCT c.client_id FROM credit_expiries x JOIN client_credits c ON c.id = x.credit_id ORDER BY c.client_id").map_err(e)?;
        let ids = st.query_map([], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        drop(st);
        let mut queued = 0;
        for client_id in ids {
            for lot in self.credit_lots(client_id)? {
                if !credit_reminder_due(&lot, &today, s.remind_days) {
                    continue;
                }
                let done: i64 = self.conn.query_row("SELECT COUNT(*) FROM credit_expiry_reminders WHERE credit_id=?1", [lot.id], |r| r.get(0)).map_err(e)?;
                if done > 0 {
                    continue;
                }
                let on = parse_date(lot.expires_on.as_deref().unwrap_or_default())?;
                let days_left = (on - parse_date(&today)?).num_days();
                let (mail_id, note) = match self.credit_address(client_id)? {
                    Some((to, contact)) => {
                        let tpl = self.mail_template(MailTemplateKind::CreditExpiry)?;
                        let client = self.client(client_id)?.name;
                        let reference = self.credit_reference(lot.id)?;
                        let m = compose_credit_expiry(&tpl, &company, &client, &contact, lot.left, &fmt_date_short(on), days_left, &reference);
                        match self.queue_mail(&NewMail { kind: Some(MailKind::CreditExpiry), to: to.clone(), subject: m.subject, body: m.body, invoice_id: None, ticket_id: None, quote_version_id: None, credit_note_id: None }, None, now) {
                            Ok(id) => {
                                queued += 1;
                                (Some(id), format!("Sent to {to}."))
                            }
                            Err(why) => (None, format!("Not sent: {why}")),
                        }
                    }
                    None => (None, "Not sent: the client has no email address.".to_string()),
                };
                self.conn.execute("INSERT INTO credit_expiry_reminders(credit_id, at, mail_id, note) VALUES (?1,?2,?3,?4)", params![lot.id, now, mail_id, note]).map_err(e)?;
            }
        }
        Ok(queued)
    }

    /// The reminder recorded for a credit: (when, the email's id, what happened).
    pub fn credit_expiry_reminder(&self, credit_id: Id) -> R<Option<(Ts, Option<Id>, String)>> {
        self.conn
            .query_row("SELECT at, mail_id, note FROM credit_expiry_reminders WHERE credit_id=?1", [credit_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()
            .map_err(e)
    }
}
