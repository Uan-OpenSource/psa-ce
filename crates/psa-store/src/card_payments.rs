//! Card payments (#43). Layout 51: `payment_links` (a payment provider's link for an invoice's
//! open balance, at most one active per invoice), `card_payments` (a payment taken through a link:
//! the provider's session and payment ids, each recorded once, and the fee) and `card_refunds`
//! (refunds the provider reports, each once). No card data is ever stored: only the provider's
//! ids, amounts and fees.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout51(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE payment_links (
  id INTEGER PRIMARY KEY,
  invoice_id INTEGER NOT NULL REFERENCES invoices(id),
  provider TEXT NOT NULL CHECK (provider IN ('stripe')),
  link_id TEXT NOT NULL UNIQUE,
  url TEXT NOT NULL,
  amount INTEGER NOT NULL CHECK (amount > 0),
  created_at INTEGER NOT NULL,
  active INTEGER NOT NULL DEFAULT 1,
  closed_why TEXT NOT NULL DEFAULT ''
);
CREATE UNIQUE INDEX payment_links_one_active ON payment_links(invoice_id) WHERE active = 1;
CREATE TRIGGER payment_links_no_delete BEFORE DELETE ON payment_links BEGIN SELECT RAISE(ABORT, 'payment links are kept'); END;
CREATE TRIGGER payment_links_finalized_only BEFORE INSERT ON payment_links
  WHEN (SELECT number FROM invoices WHERE id = NEW.invoice_id) IS NULL
BEGIN SELECT RAISE(ABORT, 'only a finalized invoice gets a payment link'); END;
CREATE TABLE card_payments (
  id INTEGER PRIMARY KEY,
  payment_id INTEGER NOT NULL UNIQUE REFERENCES payments(id),
  link_id INTEGER NOT NULL REFERENCES payment_links(id),
  session_id TEXT NOT NULL UNIQUE,
  payment_intent TEXT NOT NULL UNIQUE,
  fee INTEGER NOT NULL DEFAULT 0 CHECK (fee >= 0),
  paid_at INTEGER NOT NULL
);
CREATE TRIGGER card_payments_no_change BEFORE UPDATE ON card_payments BEGIN SELECT RAISE(ABORT, 'payments are history'); END;
CREATE TRIGGER card_payments_no_delete BEFORE DELETE ON card_payments BEGIN SELECT RAISE(ABORT, 'payments are history'); END;
CREATE TABLE card_refunds (
  id INTEGER PRIMARY KEY,
  card_payment_id INTEGER NOT NULL REFERENCES card_payments(id),
  refund_id TEXT NOT NULL UNIQUE,
  amount INTEGER NOT NULL CHECK (amount > 0),
  refunded_at INTEGER NOT NULL,
  recorded_at INTEGER NOT NULL
);
CREATE TRIGGER card_refunds_no_change BEFORE UPDATE ON card_refunds BEGIN SELECT RAISE(ABORT, 'refunds are history'); END;
CREATE TRIGGER card_refunds_no_delete BEFORE DELETE ON card_refunds BEGIN SELECT RAISE(ABORT, 'refunds are history'); END;
CREATE TRIGGER card_refunds_not_over BEFORE INSERT ON card_refunds
  WHEN COALESCE((SELECT SUM(amount) FROM card_refunds WHERE card_payment_id = NEW.card_payment_id), 0) + NEW.amount
     > (SELECT p.amount FROM card_payments c JOIN payments p ON p.id = c.payment_id WHERE c.id = NEW.card_payment_id)
BEGIN SELECT RAISE(ABORT, 'a refund cannot be more than the payment'); END;
"#,
    )
}

/// Layout 52 (#72): a refund reopens the invoice balance. Each refund keeps the invoice and how
/// much of it reopened (the part of the payment that had paid the invoice); the invoice's paid
/// figure and balance are derived from the payments less these, never stored on the invoice.
pub(crate) fn layout52(tx: &Transaction) -> rusqlite::Result<()> {
    let owed_new = crate::credits::owed_sql_v52("NEW.invoice_id");
    tx.execute_batch(&format!(
        r#"
ALTER TABLE card_refunds ADD COLUMN invoice_id INTEGER REFERENCES invoices(id);
ALTER TABLE card_refunds ADD COLUMN reopened INTEGER NOT NULL DEFAULT 0 CHECK (reopened >= 0 AND reopened <= amount);
DROP TRIGGER card_refunds_no_change;
UPDATE card_refunds SET invoice_id = (SELECT l.invoice_id FROM card_payments c JOIN payment_links l ON l.id = c.link_id WHERE c.id = card_refunds.card_payment_id);
UPDATE card_refunds SET reopened = MIN(amount, COALESCE((SELECT SUM(a.amount) FROM card_payments c JOIN payment_allocations a ON a.payment_id = c.payment_id AND a.invoice_id = card_refunds.invoice_id WHERE c.id = card_refunds.card_payment_id), 0));
CREATE TRIGGER card_refunds_no_change BEFORE UPDATE ON card_refunds BEGIN SELECT RAISE(ABORT, 'refunds are history'); END;
DROP TRIGGER credit_notes_not_over_owed;
CREATE TRIGGER credit_notes_not_over_owed BEFORE INSERT ON credit_notes
WHEN NEW.to_invoice > {owed_new}
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;
DROP TRIGGER client_credits_applied_not_over_owed;
CREATE TRIGGER client_credits_applied_not_over_owed BEFORE INSERT ON client_credits
WHEN NEW.kind = 'applied' AND -NEW.amount > {owed_new}
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;
DROP TRIGGER allocations_not_over_invoice;
CREATE TRIGGER allocations_not_over_invoice BEFORE INSERT ON payment_allocations
WHEN NEW.amount > {owed_new}
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;
"#
    ))
}

/// Layout 54 (#75): a card refund of a payment that partly went to credit. Credit on account
/// takes two more kinds of line, both made by a refund (`card_refund_id`): `refund` takes back
/// the unused credit the payment had made (negative), and `refund_reopen` reopens an invoice the
/// credit had paid (`reopened`, no credit moves). The table is rebuilt because its kind check
/// changes; ids and rows are kept, the history stays append-only. What an invoice owes is
/// derived with the reopened amounts added (the owed triggers are made again).
pub(crate) fn layout54(tx: &Transaction) -> rusqlite::Result<()> {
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
  kind TEXT NOT NULL CHECK (kind IN ('overpayment','credit_note','applied','refund','refund_reopen')),
  amount INTEGER NOT NULL,
  payment_id INTEGER REFERENCES payments(id),
  credit_note_id INTEGER UNIQUE REFERENCES credit_notes(id),
  invoice_id INTEGER REFERENCES invoices(id),
  by_id INTEGER REFERENCES techs(id),
  currency TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  card_refund_id INTEGER REFERENCES card_refunds(id),
  reopened INTEGER NOT NULL DEFAULT 0 CHECK (reopened >= 0),
  CHECK ((kind = 'overpayment' AND amount > 0 AND payment_id IS NOT NULL AND credit_note_id IS NULL AND invoice_id IS NULL AND card_refund_id IS NULL AND reopened = 0)
      OR (kind = 'credit_note' AND amount > 0 AND credit_note_id IS NOT NULL AND payment_id IS NULL AND invoice_id IS NULL AND card_refund_id IS NULL AND reopened = 0)
      OR (kind = 'applied' AND amount < 0 AND invoice_id IS NOT NULL AND payment_id IS NULL AND credit_note_id IS NULL AND card_refund_id IS NULL AND reopened = 0)
      OR (kind = 'refund' AND amount < 0 AND payment_id IS NOT NULL AND card_refund_id IS NOT NULL AND credit_note_id IS NULL AND invoice_id IS NULL AND reopened = 0)
      OR (kind = 'refund_reopen' AND amount = 0 AND reopened > 0 AND invoice_id IS NOT NULL AND card_refund_id IS NOT NULL AND payment_id IS NULL AND credit_note_id IS NULL))
);
INSERT INTO client_credits_new(id, client_id, at, on_date, kind, amount, payment_id, credit_note_id, invoice_id, by_id, currency)
  SELECT id, client_id, at, on_date, kind, amount, payment_id, credit_note_id, invoice_id, by_id, currency FROM client_credits;
DROP TABLE client_credits;
ALTER TABLE client_credits_new RENAME TO client_credits;
CREATE INDEX client_credits_client ON client_credits(client_id, id);
CREATE INDEX client_credits_invoice ON client_credits(invoice_id);
CREATE UNIQUE INDEX client_credits_one_overpayment ON client_credits(payment_id) WHERE kind = 'overpayment';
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
"#
    ))
}

#[derive(Debug, Clone, PartialEq)]
pub struct PaymentLink {
    pub id: Id,
    pub invoice_id: Id,
    pub link_id: String,
    pub url: String,
    pub amount: Cents,
    pub created_at: Ts,
    pub active: bool,
}

/// A card payment on an invoice, with its fee and refunds.
#[derive(Debug, Clone, PartialEq)]
pub struct CardPaymentRow {
    pub id: Id,
    pub payment_id: Id,
    pub payment_intent: String,
    pub amount: Cents,
    pub fee: Cents,
    pub paid_at: Ts,
    /// (refund id, amount, when).
    pub refunds: Vec<(String, Cents, Ts)>,
    /// How much of the refunds reopened the invoice balance.
    pub reopened: Cents,
    /// What each refund did, in the order of `refunds` (#75).
    pub effects: Vec<RefundEffect>,
}

/// Where a refund's money came from: the invoice this payment paid reopened, the client's
/// unused credit taken back, and other invoices the payment's spent credit had paid reopened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RefundEffect {
    pub reopened: Cents,
    pub credit_back: Cents,
    pub other_invoices: Cents,
}

impl CardPaymentRow {
    pub fn refunded(&self) -> Cents {
        self.refunds.iter().map(|r| r.1).sum()
    }
}

/// What a card payment's recording did.
#[derive(Debug, Clone, PartialEq)]
pub enum CardOutcome {
    Recorded(Id),
    /// Seen before (same session): nothing done.
    Known,
    /// The invoice cannot take it (already paid another way): the sentence says what to do.
    Refused(String),
}

const LINK_COLS: &str = "id, invoice_id, link_id, url, amount, created_at, active";

fn link_row(r: &rusqlite::Row) -> rusqlite::Result<PaymentLink> {
    Ok(PaymentLink { id: r.get(0)?, invoice_id: r.get(1)?, link_id: r.get(2)?, url: r.get(3)?, amount: r.get(4)?, created_at: r.get(5)?, active: r.get::<_, i64>(6)? != 0 })
}

impl Desk {
    /// The invoice's active payment link, if any.
    pub fn payment_link(&self, invoice_id: Id) -> R<Option<PaymentLink>> {
        self.conn.query_row(&format!("SELECT {LINK_COLS} FROM payment_links WHERE invoice_id=?1 AND active=1"), [invoice_id], link_row).optional().map_err(e)
    }

    pub fn active_payment_links(&self) -> R<Vec<PaymentLink>> {
        let mut st = self.conn.prepare(&format!("SELECT {LINK_COLS} FROM payment_links WHERE active=1 ORDER BY id")).map_err(e)?;
        let v = st.query_map([], link_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// What a new link would ask for: the open balance of a finalized invoice (an error sentence
    /// when there is nothing to pay or it already has a link for that amount).
    pub fn payment_link_amount(&self, invoice_id: Id) -> R<Cents> {
        let inv = self.invoice_summary(invoice_id)?;
        if inv.number.is_none() {
            return Err("Finalize the invoice first; a draft cannot be paid.".into());
        }
        if inv.owed() <= 0 {
            return Err("The invoice is paid; there is nothing to pay by card.".into());
        }
        Ok(inv.owed())
    }

    /// Keeps a new link (switching off an older one for a different amount).
    pub fn add_payment_link(&mut self, invoice_id: Id, link_id: &str, url: &str, amount: Cents, now: Ts) -> R<Id> {
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE payment_links SET active=0, closed_why='replaced by a new link' WHERE invoice_id=?1 AND active=1", [invoice_id]).map_err(e)?;
        tx.execute("INSERT INTO payment_links(invoice_id, provider, link_id, url, amount, created_at) VALUES (?1,'stripe',?2,?3,?4,?5)", params![invoice_id, link_id, url, amount, now]).map_err(e)?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(e)?;
        Ok(id)
    }

    pub fn close_payment_link(&mut self, link_id: &str, why: &str) -> R<()> {
        self.conn.execute("UPDATE payment_links SET active=0, closed_why=?2 WHERE link_id=?1", params![link_id, why]).map_err(e)?;
        Ok(())
    }

    /// Records a card payment taken through a link (once per session) as a card payment on the
    /// invoice, with the provider's fee, and switches the link off.
    #[allow(clippy::too_many_arguments)]
    pub fn record_card_payment(&mut self, link_id: &str, session_id: &str, payment_intent: &str, amount: Cents, fee: Cents, paid_at: Ts, now: Ts) -> R<CardOutcome> {
        let known: bool = self.conn.query_row("SELECT COUNT(*) FROM card_payments WHERE session_id=?1 OR payment_intent=?2", params![session_id, payment_intent], |r| r.get::<_, i64>(0)).map_err(e)? > 0;
        if known {
            return Ok(CardOutcome::Known);
        }
        let (lid, invoice_id): (Id, Id) = self.conn.query_row("SELECT id, invoice_id FROM payment_links WHERE link_id=?1", [link_id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(e)?.ok_or("That payment link is not this PSA's.")?;
        let zone = self.billing_zone()?;
        let day = date_in_zone(&zone, paid_at);
        let pid = match self.record_payment(invoice_id, day.min(self.today(now)?), amount, PaymentMethod::Card, &format!("Stripe {payment_intent}"), now) {
            Ok(p) => p,
            Err(why) => {
                let n = self.invoice_summary(invoice_id)?.number.unwrap_or_default();
                return Ok(CardOutcome::Refused(format!("A card payment of {} for {n} could not be recorded: {why} Record it by hand, or refund it in Stripe.", fmt_money(amount))));
            }
        };
        self.conn
            .execute("INSERT INTO card_payments(payment_id, link_id, session_id, payment_intent, fee, paid_at) VALUES (?1,?2,?3,?4,?5,?6)", params![pid, lid, session_id, payment_intent, fee.max(0), paid_at])
            .map_err(e)?;
        self.conn.execute("UPDATE payment_links SET active=0, closed_why='paid' WHERE id=?1", [lid]).map_err(e)?;
        Ok(CardOutcome::Recorded(pid))
    }

    /// Card payments whose refunds are still looked for: taken in the last 180 days.
    pub fn recent_card_payments(&self, now: Ts) -> R<Vec<(Id, String)>> {
        let mut st = self.conn.prepare("SELECT id, payment_intent FROM card_payments WHERE paid_at >= ?1 ORDER BY id").map_err(e)?;
        let v = st.query_map([now - 180 * 86_400], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// Records a refund the provider reports (once per refund id). Ok(false) when seen before.
    /// A refund is shared out in this order (#75): the client's unused credit that this payment
    /// made is taken back first (a `refund` line on the credit history); credit of the payment
    /// that is already spent reopens the invoices it paid, newest first (a `refund_reopen` line
    /// each); what is left reopens the invoice the payment paid (#72). Nothing is edited.
    pub fn record_card_refund(&mut self, card_payment_id: Id, refund_id: &str, amount: Cents, refunded_at: Ts, now: Ts) -> R<bool> {
        let known: bool = self.conn.query_row("SELECT COUNT(*) FROM card_refunds WHERE refund_id=?1", [refund_id], |r| r.get::<_, i64>(0)).map_err(e)? > 0;
        if known || amount <= 0 {
            return Ok(false);
        }
        let today = date_text(self.today(now)?);
        // Credit whose date has passed is written off before the refund is shared out (#83).
        let payer: Option<Id> = self
            .conn
            .query_row("SELECT p.client_id FROM card_payments c JOIN payments p ON p.id = c.payment_id WHERE c.id=?1", [card_payment_id], |r| r.get(0))
            .optional()
            .map_err(e)?;
        if let Some(c) = payer {
            self.expire_client_credits(c, now)?;
        }
        let tx = self.conn.transaction().map_err(e)?;
        let (invoice_id, payment_id, client_id, paid_to_invoice, reopened_so_far, credit_made, credit_dealt, balance): (Id, Id, Id, Cents, Cents, Cents, Cents, Cents) = tx
            .query_row(
                "SELECT l.invoice_id, c.payment_id, p.client_id,
                        COALESCE((SELECT SUM(a.amount) FROM payment_allocations a WHERE a.payment_id = c.payment_id AND a.invoice_id = l.invoice_id), 0),
                        COALESCE((SELECT SUM(reopened) FROM card_refunds WHERE card_payment_id = c.id), 0),
                        COALESCE((SELECT SUM(amount) FROM client_credits WHERE kind = 'overpayment' AND payment_id = c.payment_id), 0),
                        COALESCE((SELECT SUM(-amount) FROM client_credits WHERE kind = 'refund' AND payment_id = c.payment_id), 0)
                          + COALESCE((SELECT SUM(x.reopened) FROM client_credits x JOIN card_refunds r ON r.id = x.card_refund_id WHERE x.kind = 'refund_reopen' AND r.card_payment_id = c.id), 0)
                          + COALESCE((SELECT SUM(-x.amount) FROM client_credits x WHERE x.kind = 'expired' AND x.expired_credit_id IN (SELECT id FROM client_credits WHERE kind = 'overpayment' AND payment_id = c.payment_id)), 0),
                        COALESCE((SELECT SUM(amount) FROM client_credits WHERE client_id = p.client_id), 0)
                 FROM card_payments c JOIN payment_links l ON l.id = c.link_id JOIN payments p ON p.id = c.payment_id WHERE c.id = ?1",
                [card_payment_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
            )
            .map_err(e)?;
        let split = split_refund(amount, credit_made - credit_dealt, balance, paid_to_invoice - reopened_so_far);
        tx.execute(
            "INSERT INTO card_refunds(card_payment_id, refund_id, amount, refunded_at, recorded_at, invoice_id, reopened) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![card_payment_id, refund_id, amount, refunded_at, now, invoice_id, split.invoice],
        )
        .map_err(e)?;
        let refund_row = tx.last_insert_rowid();
        if split.credit_back > 0 {
            tx.execute(
                "INSERT INTO client_credits(client_id, at, on_date, kind, amount, payment_id, card_refund_id) VALUES (?1,?2,?3,'refund',?4,?5,?6)",
                params![client_id, now, today, -split.credit_back, payment_id, refund_row],
            )
            .map_err(e)?;
        }
        if split.credit_spent > 0 {
            // The invoices the credit paid, newest use first, each up to what the credit paid it.
            let paid_by_credit: Vec<(Id, Cents)> = {
                let mut st = tx
                    .prepare(
                        "SELECT invoice_id,
                                SUM(-amount) - COALESCE((SELECT SUM(reopened) FROM client_credits r WHERE r.kind = 'refund_reopen' AND r.invoice_id = a.invoice_id), 0) AS remaining
                         FROM client_credits a WHERE kind = 'applied' AND client_id = ?1 GROUP BY invoice_id HAVING remaining > 0 ORDER BY MAX(id) DESC",
                    )
                    .map_err(e)?;
                let v = st.query_map([client_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                v
            };
            let mut to_place = split.credit_spent;
            for (inv, left) in paid_by_credit {
                if to_place <= 0 {
                    break;
                }
                let take = to_place.min(left);
                tx.execute(
                    "INSERT INTO client_credits(client_id, at, on_date, kind, amount, invoice_id, card_refund_id, reopened) VALUES (?1,?2,?3,'refund_reopen',0,?4,?5,?6)",
                    params![client_id, now, today, inv, refund_row, take],
                )
                .map_err(e)?;
                to_place -= take;
            }
        }
        tx.commit().map_err(e)?;
        Ok(true)
    }

    /// What card refunds put back on an invoice, oldest first: (refund id, amount reopened,
    /// when): the part of the payment that had paid it, and credit that had paid it (#75).
    pub fn invoice_refunds(&self, invoice_id: Id) -> R<Vec<(String, Cents, Ts)>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT refund_id, reopened, refunded_at, id FROM card_refunds WHERE invoice_id=?1 AND reopened > 0
                 UNION ALL
                 SELECT r.refund_id, x.reopened, r.refunded_at, x.id FROM client_credits x JOIN card_refunds r ON r.id = x.card_refund_id WHERE x.kind = 'refund_reopen' AND x.invoice_id=?1
                 ORDER BY 3, 4",
            )
            .map_err(e)?;
        let v = st.query_map([invoice_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// An invoice's card payments with fees and refunds.
    pub fn invoice_card_payments(&self, invoice_id: Id) -> R<Vec<CardPaymentRow>> {
        let mut st = self
            .conn
            .prepare("SELECT c.id, c.payment_id, c.payment_intent, p.amount, c.fee, c.paid_at FROM card_payments c JOIN payments p ON p.id = c.payment_id JOIN payment_links l ON l.id = c.link_id WHERE l.invoice_id=?1 ORDER BY c.id")
            .map_err(e)?;
        let mut rows = st
            .query_map([invoice_id], |r| Ok(CardPaymentRow { id: r.get(0)?, payment_id: r.get(1)?, payment_intent: r.get(2)?, amount: r.get(3)?, fee: r.get(4)?, paid_at: r.get(5)?, refunds: vec![], reopened: 0, effects: vec![] }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut rs = self.conn.prepare("SELECT refund_id, amount, refunded_at FROM card_refunds WHERE card_payment_id=?1 ORDER BY id").map_err(e)?;
        let mut fx = self
            .conn
            .prepare(
                "SELECT r.reopened, COALESCE((SELECT SUM(-amount) FROM client_credits WHERE kind = 'refund' AND card_refund_id = r.id), 0),
                        COALESCE((SELECT SUM(reopened) FROM client_credits WHERE kind = 'refund_reopen' AND card_refund_id = r.id), 0)
                 FROM card_refunds r WHERE r.card_payment_id=?1 ORDER BY r.id",
            )
            .map_err(e)?;
        for row in &mut rows {
            row.refunds = rs.query_map([row.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            row.reopened = self.conn.query_row("SELECT COALESCE(SUM(reopened), 0) FROM card_refunds WHERE card_payment_id=?1", [row.id], |r| r.get(0)).map_err(e)?;
            row.effects = fx
                .query_map([row.id], |r| Ok(RefundEffect { reopened: r.get(0)?, credit_back: r.get(1)?, other_invoices: r.get(2)? }))
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
        }
        Ok(rows)
    }
}
