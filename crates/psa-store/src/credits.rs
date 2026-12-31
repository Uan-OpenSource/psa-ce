//! Credits (#34). Layout 24: the credit note counter (its own gap-free sequence and look,
//! default "CN-00001"), credit notes, and credit on account as an append-only ledger. Integrity
//! is in the schema, like invoices and payments:
//! - a credit note takes exactly the number the counter just gave out, is against a finalized
//!   invoice of its own client, never credits more than the invoice charged, settles at most what
//!   the invoice still owes, and never changes or goes (triggers);
//! - a client's credit on account never goes below zero, credit is applied only to the client's
//!   own finalized invoices and never more than they owe, and the ledger never changes;
//! - a payment never pays an invoice more than it owes after its credits.
//! The rules in words are `psa_core::credits`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};

/// What an invoice still owes, in SQL, for the invoice whose id is `x`.
pub(crate) fn owed_sql(x: &str) -> String {
    format!(
        "({} + COALESCE((SELECT SUM(reopened) FROM client_credits WHERE kind = 'refund_reopen' AND invoice_id = {x}), 0))",
        owed_sql_v52(x)
    )
}

/// What it owed before a card refund could reopen an invoice the credit had paid (#75); layout
/// 52's triggers were made with it.
pub(crate) fn owed_sql_v52(x: &str) -> String {
    format!(
        "({} + COALESCE((SELECT SUM(reopened) FROM card_refunds WHERE invoice_id = {x}), 0))",
        owed_sql_v24(x)
    )
}

/// What it owed before card refunds reopened balances (#72); layout 24's triggers were made with it.
fn owed_sql_v24(x: &str) -> String {
    format!(
        "((SELECT COALESCE(SUM(amount + tax), 0) FROM invoice_lines WHERE invoice_id = {x})
          - COALESCE((SELECT SUM(amount) FROM payment_allocations WHERE invoice_id = {x}), 0)
          - COALESCE((SELECT SUM(to_invoice) FROM credit_notes WHERE invoice_id = {x}), 0)
          + COALESCE((SELECT SUM(amount) FROM client_credits WHERE kind = 'applied' AND invoice_id = {x}), 0))"
    )
}

pub(crate) fn layout24(tx: &Transaction) -> rusqlite::Result<()> {
    let owed_new_cn = owed_sql_v24("NEW.invoice_id");
    tx.execute_batch(&format!(
        r#"
CREATE TABLE credit_counter (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  prefix TEXT NOT NULL DEFAULT 'CN-' CHECK (length(prefix) <= 10),
  digits INTEGER NOT NULL DEFAULT 5 CHECK (digits BETWEEN 1 AND 10),
  next INTEGER NOT NULL DEFAULT 1 CHECK (next >= 1),
  last_issued INTEGER NOT NULL DEFAULT 0 CHECK (last_issued >= 0)
);
INSERT INTO credit_counter(id) VALUES (1);
CREATE TRIGGER credit_counter_issues_in_order BEFORE UPDATE ON credit_counter
WHEN NEW.last_issued IS NOT OLD.last_issued AND NOT (NEW.last_issued = OLD.next AND NEW.next = OLD.next + 1)
BEGIN SELECT RAISE(ABORT, 'credit note numbers are issued one at a time from the next number'); END;
CREATE TRIGGER credit_counter_next_above_issued BEFORE UPDATE ON credit_counter
WHEN NEW.next <= NEW.last_issued
BEGIN SELECT RAISE(ABORT, 'the next credit note number must be above the last one issued'); END;
CREATE TRIGGER credit_counter_no_delete BEFORE DELETE ON credit_counter
BEGIN SELECT RAISE(ABORT, 'credit note numbers step by one'); END;

CREATE TABLE credit_notes (
  id INTEGER PRIMARY KEY,
  number TEXT NOT NULL UNIQUE,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  invoice_id INTEGER NOT NULL REFERENCES invoices(id),
  issued_on TEXT NOT NULL,
  reason TEXT NOT NULL CHECK (length(trim(reason)) > 0),
  amount INTEGER NOT NULL CHECK (amount > 0),
  to_invoice INTEGER NOT NULL CHECK (to_invoice >= 0 AND to_invoice <= amount),
  currency TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  issued_by INTEGER REFERENCES techs(id),
  issued_at INTEGER NOT NULL
);
CREATE INDEX credit_notes_invoice ON credit_notes(invoice_id);
CREATE INDEX credit_notes_client ON credit_notes(client_id);
CREATE TRIGGER credit_notes_no_update BEFORE UPDATE ON credit_notes BEGIN SELECT RAISE(ABORT, 'a credit note cannot change'); END;
CREATE TRIGGER credit_notes_no_delete BEFORE DELETE ON credit_notes BEGIN SELECT RAISE(ABORT, 'a credit note cannot change'); END;
CREATE TRIGGER credit_notes_number_from_counter BEFORE INSERT ON credit_notes
WHEN NEW.number IS NOT (SELECT prefix || printf('%0*d', digits, last_issued) FROM credit_counter WHERE id = 1)
BEGIN SELECT RAISE(ABORT, 'a credit note takes the next number'); END;
CREATE TRIGGER credit_notes_finalized_only BEFORE INSERT ON credit_notes
WHEN (SELECT state FROM invoices WHERE id = NEW.invoice_id) IS NOT 'finalized'
BEGIN SELECT RAISE(ABORT, 'a credit note is against a finalized invoice'); END;
CREATE TRIGGER credit_notes_same_client BEFORE INSERT ON credit_notes
WHEN (SELECT client_id FROM invoices WHERE id = NEW.invoice_id) IS NOT NEW.client_id
BEGIN SELECT RAISE(ABORT, 'a credit note is for the invoice''s own client'); END;
CREATE TRIGGER credit_notes_not_over_invoice BEFORE INSERT ON credit_notes
WHEN COALESCE((SELECT SUM(amount) FROM credit_notes WHERE invoice_id = NEW.invoice_id), 0) + NEW.amount
   > (SELECT COALESCE(SUM(amount + tax), 0) FROM invoice_lines WHERE invoice_id = NEW.invoice_id)
BEGIN SELECT RAISE(ABORT, 'more than the invoice charged'); END;
CREATE TRIGGER credit_notes_not_over_owed BEFORE INSERT ON credit_notes
WHEN NEW.to_invoice > {owed_new_cn}
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;

CREATE TABLE client_credits (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  at INTEGER NOT NULL,
  on_date TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('overpayment','credit_note','applied')),
  amount INTEGER NOT NULL,
  payment_id INTEGER UNIQUE REFERENCES payments(id),
  credit_note_id INTEGER UNIQUE REFERENCES credit_notes(id),
  invoice_id INTEGER REFERENCES invoices(id),
  by_id INTEGER REFERENCES techs(id),
  currency TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  CHECK ((kind = 'overpayment' AND amount > 0 AND payment_id IS NOT NULL AND credit_note_id IS NULL AND invoice_id IS NULL)
      OR (kind = 'credit_note' AND amount > 0 AND credit_note_id IS NOT NULL AND payment_id IS NULL AND invoice_id IS NULL)
      OR (kind = 'applied' AND amount < 0 AND invoice_id IS NOT NULL AND payment_id IS NULL AND credit_note_id IS NULL))
);
CREATE INDEX client_credits_client ON client_credits(client_id, id);
CREATE INDEX client_credits_invoice ON client_credits(invoice_id);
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
WHEN NEW.kind = 'applied' AND -NEW.amount > {owed_new_cn}
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;
CREATE TRIGGER client_credits_overpayment_not_over_payment BEFORE INSERT ON client_credits
WHEN NEW.kind = 'overpayment' AND NEW.amount + COALESCE((SELECT SUM(amount) FROM payment_allocations WHERE payment_id = NEW.payment_id), 0)
   > (SELECT amount FROM payments WHERE id = NEW.payment_id)
BEGIN SELECT RAISE(ABORT, 'more than the payment'); END;
CREATE TRIGGER client_credits_note_not_over_note BEFORE INSERT ON client_credits
WHEN NEW.kind = 'credit_note' AND NEW.amount + (SELECT to_invoice FROM credit_notes WHERE id = NEW.credit_note_id)
   > (SELECT amount FROM credit_notes WHERE id = NEW.credit_note_id)
BEGIN SELECT RAISE(ABORT, 'more than the credit note'); END;

-- A payment never pays more than the invoice owes after its credits.
DROP TRIGGER allocations_not_over_invoice;
CREATE TRIGGER allocations_not_over_invoice BEFORE INSERT ON payment_allocations
WHEN NEW.amount > {owed_new_cn}
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;
"#
    ))?;
    crate::charges::grant_perms(tx, &[(2, Permission::Do(Action::IssueCreditNotes)), (4, Permission::Do(Action::IssueCreditNotes))])
}

fn note_from_row(r: &Row) -> rusqlite::Result<CreditNote> {
    Ok(CreditNote {
        id: r.get("id")?,
        number: r.get("number")?,
        client_id: r.get("client_id")?,
        invoice_id: r.get("invoice_id")?,
        issued_on: r.get("issued_on")?,
        reason: r.get("reason")?,
        amount: r.get("amount")?,
        to_invoice: r.get("to_invoice")?,
    })
}

impl Desk {
    /// The credit note number look and the number the next one takes.
    pub fn credit_numbering(&self) -> R<InvoiceNumbering> {
        self.conn
            .query_row("SELECT prefix, digits, next FROM credit_counter WHERE id=1", [], |r| Ok(InvoiceNumbering { prefix: r.get(0)?, digits: r.get(1)?, next: r.get(2)? }))
            .map_err(e)
    }

    pub fn last_credit_number(&self) -> R<i64> {
        self.conn.query_row("SELECT last_issued FROM credit_counter WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    pub fn set_credit_numbering(&mut self, n: &InvoiceNumbering) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        let last: i64 = tx.query_row("SELECT last_issued FROM credit_counter WHERE id=1", [], |r| r.get(0)).map_err(e)?;
        validate_document_numbering(n, last, "credit note")?;
        tx.execute("UPDATE credit_counter SET prefix=?1, digits=?2, next=?3 WHERE id=1", params![n.prefix, n.digits, n.next]).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// Credit notes against an invoice, oldest first.
    pub fn credit_notes(&self, invoice_id: Id) -> R<Vec<CreditNote>> {
        let mut st = self.conn.prepare("SELECT * FROM credit_notes WHERE invoice_id=?1 ORDER BY id").map_err(e)?;
        let v = st.query_map([invoice_id], note_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    pub fn credit_note(&self, id: Id) -> R<CreditNote> {
        self.conn
            .query_row("SELECT * FROM credit_notes WHERE id=?1", [id], note_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That credit note does not exist.".into())
    }

    /// Issues a credit note against a finalized invoice, numbered and dated today, in one
    /// transaction: what the invoice owes is settled first, the rest becomes credit on account.
    pub fn issue_credit_note(&mut self, invoice_id: Id, amount: Cents, reason: &str, by: Option<Id>, now: Ts) -> R<CreditNote> {
        self.issue_credit_note_expiring(invoice_id, amount, reason, None, by, now)
    }

    /// The same, with the date the credit on account it makes expires (#83); None takes the
    /// company's default (Settings > Credits), which is no expiry unless set.
    pub fn issue_credit_note_expiring(&mut self, invoice_id: Id, amount: Cents, reason: &str, expires_on: Option<&str>, by: Option<Id>, now: Ts) -> R<CreditNote> {
        let inv = self.invoice_summary(invoice_id)?;
        let noted: Cents = self.credit_notes(invoice_id)?.iter().map(|c| c.amount).sum();
        validate_credit_note(&inv, noted, amount, reason)?;
        let today = date_text(self.today(now)?);
        let (to_invoice, rest) = split_credit(amount, inv.owed());
        let expiry = match expires_on {
            Some(t) => Some(validate_credit_expiry(t, &today)?),
            None => default_credit_expiry(&today, self.credit_expiry_settings()?.expire_days),
        };
        let tx = self.conn.transaction().map_err(e)?;
        let n: InvoiceNumbering = tx
            .query_row("SELECT prefix, digits, next FROM credit_counter WHERE id=1", [], |r| Ok(InvoiceNumbering { prefix: r.get(0)?, digits: r.get(1)?, next: r.get(2)? }))
            .map_err(e)?;
        tx.execute("UPDATE credit_counter SET last_issued = next, next = next + 1 WHERE id=1", []).map_err(e)?;
        tx.execute(
            "INSERT INTO credit_notes(number, client_id, invoice_id, issued_on, reason, amount, to_invoice, issued_by, issued_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![n.next_ref(), inv.client_id, invoice_id, today, reason.trim(), amount, to_invoice, by, now],
        )
        .map_err(e)?;
        let id = tx.last_insert_rowid();
        if rest > 0 {
            tx.execute(
                "INSERT INTO client_credits(client_id, at, on_date, kind, amount, credit_note_id, by_id) VALUES (?1,?2,?3,'credit_note',?4,?5,?6)",
                params![inv.client_id, now, today, rest, id, by],
            )
            .map_err(e)?;
            if let Some(d) = &expiry {
                let credit = tx.last_insert_rowid();
                tx.execute("INSERT INTO credit_expiries(credit_id, expires_on, by_id, at) VALUES (?1,?2,?3,?4)", params![credit, d, by, now]).map_err(e)?;
            }
        }
        tx.commit().map_err(e)?;
        self.credit_note(id)
    }

    /// A client's credit on account in the books (expired credit already written off). What can
    /// be applied is `credit_available`.
    pub fn credit_balance(&self, client_id: Id) -> R<Cents> {
        self.conn.query_row("SELECT COALESCE(SUM(amount), 0) FROM client_credits WHERE client_id=?1", [client_id], |r| r.get(0)).map_err(e)
    }

    /// A client's credit on account, line by line, newest first.
    pub fn credit_ledger(&self, client_id: Id) -> R<Vec<CreditEntry>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT x.id, x.client_id, x.at, x.on_date, x.kind, x.amount, x.payment_id, x.credit_note_id, x.invoice_id,
                        COALESCE(i.number, n.number, pi.number, ''), x.reopened, x.expired_credit_id
                 FROM client_credits x
                 LEFT JOIN invoices i ON i.id = x.invoice_id
                 LEFT JOIN credit_notes n ON n.id = x.credit_note_id
                 LEFT JOIN payment_allocations pa ON pa.payment_id = x.payment_id
                 LEFT JOIN invoices pi ON pi.id = pa.invoice_id
                 WHERE x.client_id=?1 GROUP BY x.id ORDER BY x.id DESC",
            )
            .map_err(e)?;
        let mut v = st
            .query_map([client_id], |r| {
                Ok(CreditEntry {
                    id: r.get(0)?,
                    client_id: r.get(1)?,
                    at: r.get(2)?,
                    on_date: r.get(3)?,
                    kind: CreditKind::from_key(&r.get::<_, String>(4)?).unwrap_or(CreditKind::Applied),
                    amount: r.get(5)?,
                    payment_id: r.get(6)?,
                    credit_note_id: r.get(7)?,
                    invoice_id: r.get(8)?,
                    document: r.get(9)?,
                    reopened: r.get(10)?,
                    expires_on: None,
                    left: 0,
                    expired_credit_id: r.get(11)?,
                })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let lots = self.credit_lots(client_id)?;
        let documents: Vec<(Id, String)> = v.iter().map(|x| (x.id, x.document.clone())).collect();
        for x in v.iter_mut() {
            if let Some(l) = lots.iter().find(|l| l.id == x.id) {
                x.expires_on = l.expires_on.clone();
                x.left = l.left;
            }
            if let Some(c) = x.expired_credit_id {
                x.document = documents.iter().find(|(id, _)| *id == c).map(|(_, d)| d.clone()).unwrap_or_default();
            }
        }
        Ok(v)
    }

    /// Applies credit on account to a finalized invoice of the same client.
    pub fn apply_credit(&mut self, invoice_id: Id, amount: Cents, by: Option<Id>, now: Ts) -> R<()> {
        let inv = self.invoice_summary(invoice_id)?;
        // Credit whose date has passed is written off first, so it cannot be applied.
        self.expire_client_credits(inv.client_id, now)?;
        let balance = self.credit_balance(inv.client_id)?;
        validate_apply_credit(&inv, balance, amount)?;
        let today = date_text(self.today(now)?);
        self.conn
            .execute(
                "INSERT INTO client_credits(client_id, at, on_date, kind, amount, invoice_id, by_id) VALUES (?1,?2,?3,'applied',?4,?5,?6)",
                params![inv.client_id, now, today, -amount, invoice_id, by],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Applies as much credit on account as the invoice owes (a recurring run's option, #52).
    /// Returns what was applied (0 when there was no credit or nothing owed).
    pub fn apply_available_credit(&mut self, invoice_id: Id, by: Option<Id>, now: Ts) -> R<Cents> {
        let inv = self.invoice_summary(invoice_id)?;
        let amount = self.credit_available(inv.client_id, now)?.min(inv.owed());
        if amount <= 0 {
            return Ok(0);
        }
        self.apply_credit(invoice_id, amount, by, now)?;
        Ok(amount)
    }
}

/// The part of a payment above what the invoice owed, recorded as credit on account (#34).
pub(crate) fn overpayment(tx: &Transaction, client_id: Id, payment_id: Id, amount: Cents, on: &str, by: Option<Id>, now: Ts) -> R<()> {
    tx.execute(
        "INSERT INTO client_credits(client_id, at, on_date, kind, amount, payment_id, by_id) VALUES (?1,?2,?3,'overpayment',?4,?5,?6)",
        params![client_id, now, on, amount, payment_id, by],
    )
    .map_err(e)?;
    // The company's default expiry (#83), when it has one.
    let days: i64 = tx
        .query_row("SELECT value FROM settings WHERE key='credit_expire_days'", [], |r| r.get::<_, String>(0))
        .optional()
        .map_err(e)?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if let Some(d) = default_credit_expiry(on, days) {
        let credit = tx.last_insert_rowid();
        tx.execute("INSERT INTO credit_expiries(credit_id, expires_on, by_id, at) VALUES (?1,?2,?3,?4)", params![credit, d, by, now]).map_err(e)?;
    }
    Ok(())
}
