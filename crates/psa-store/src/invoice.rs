//! Invoice storage (#19): drafts generated from contracts and unbilled time, edited, then
//! finalized with the next number in the same transaction. Integrity is in the schema:
//! - a time entry is on at most one invoice line (`invoice_time` keyed by the entry),
//! - a fixed fee's month is charged at most once (`invoice_months` keyed by line and month),
//! - a finalized invoice, its lines and what they billed cannot change or go (triggers),
//! - billed time cannot change (trigger),
//! - numbers come from one counter that issues them one at a time, are unique, and exist only
//!   on finalized invoices (CHECK), so there are no gaps; the next number can be raised above
//!   the last issued (#45, layout 17), never set at or below it.

use super::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};

/// Layout 14 (#19): invoices, their lines, what each line billed, and the number counter.
pub(crate) fn layout14(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE invoices (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  number TEXT UNIQUE,
  state TEXT NOT NULL DEFAULT 'draft' CHECK (state IN ('draft','finalized')),
  period_start TEXT NOT NULL,
  period_end TEXT NOT NULL,
  issued_on TEXT,
  due_on TEXT,
  currency TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  tax_region TEXT NOT NULL DEFAULT '',
  tax_rate_ppm INTEGER NOT NULL DEFAULT 0,
  from_name TEXT NOT NULL DEFAULT '',
  from_address TEXT NOT NULL DEFAULT '',
  from_phone TEXT NOT NULL DEFAULT '',
  from_email TEXT NOT NULL DEFAULT '',
  from_tax_number TEXT NOT NULL DEFAULT '',
  payment_instructions TEXT NOT NULL DEFAULT '',
  bill_to TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  finalized_at INTEGER,
  CHECK ((state = 'draft' AND number IS NULL AND issued_on IS NULL) OR (state = 'finalized' AND number IS NOT NULL AND issued_on IS NOT NULL AND due_on IS NOT NULL))
);
CREATE INDEX invoices_client ON invoices(client_id);
CREATE TABLE invoice_lines (
  id INTEGER PRIMARY KEY,
  invoice_id INTEGER NOT NULL REFERENCES invoices(id),
  kind TEXT NOT NULL CHECK (kind IN ('fixed','hourly','manual')),
  description TEXT NOT NULL,
  contract_line_id INTEGER REFERENCES contract_lines(id),
  quantity INTEGER NOT NULL,
  unit_price INTEGER NOT NULL,
  amount INTEGER NOT NULL,
  taxable INTEGER NOT NULL,
  tax INTEGER NOT NULL
);
CREATE INDEX invoice_lines_invoice ON invoice_lines(invoice_id);
-- A time entry is billed at most once: the entry is the key.
CREATE TABLE invoice_time (
  time_entry_id INTEGER PRIMARY KEY REFERENCES time_entries(id),
  invoice_line_id INTEGER NOT NULL REFERENCES invoice_lines(id)
);
CREATE INDEX invoice_time_line ON invoice_time(invoice_line_id);
-- A fixed fee's month is charged at most once.
CREATE TABLE invoice_months (
  contract_line_id INTEGER NOT NULL REFERENCES contract_lines(id),
  month_start TEXT NOT NULL,
  invoice_line_id INTEGER NOT NULL REFERENCES invoice_lines(id),
  PRIMARY KEY (contract_line_id, month_start)
);
CREATE INDEX invoice_months_line ON invoice_months(invoice_line_id);
CREATE TABLE invoice_counter (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  next INTEGER NOT NULL CHECK (next >= 1)
);
INSERT INTO invoice_counter(id, next) VALUES (1, 1);

CREATE TRIGGER invoice_counter_steps_by_one BEFORE UPDATE ON invoice_counter WHEN NEW.next <> OLD.next + 1
BEGIN SELECT RAISE(ABORT, 'invoice numbers step by one'); END;
CREATE TRIGGER invoice_counter_no_delete BEFORE DELETE ON invoice_counter
BEGIN SELECT RAISE(ABORT, 'invoice numbers step by one'); END;
-- Finalizing takes exactly the number the counter just gave out.
CREATE TRIGGER invoices_number_from_counter BEFORE UPDATE OF state ON invoices
WHEN OLD.state = 'draft' AND NEW.state = 'finalized'
  AND NEW.number IS NOT printf('INV-%05d', (SELECT next - 1 FROM invoice_counter WHERE id = 1))
BEGIN SELECT RAISE(ABORT, 'an invoice takes the next number when it is finalized'); END;
CREATE TRIGGER invoices_no_numbered_insert BEFORE INSERT ON invoices WHEN NEW.state <> 'draft'
BEGIN SELECT RAISE(ABORT, 'invoices start as drafts'); END;

CREATE TRIGGER invoices_locked_update BEFORE UPDATE ON invoices WHEN OLD.state = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoices_locked_delete BEFORE DELETE ON invoices WHEN OLD.state = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_lines_locked_insert BEFORE INSERT ON invoice_lines
WHEN (SELECT state FROM invoices WHERE id = NEW.invoice_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_lines_locked_update BEFORE UPDATE ON invoice_lines
WHEN (SELECT state FROM invoices WHERE id = OLD.invoice_id) = 'finalized' OR (SELECT state FROM invoices WHERE id = NEW.invoice_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_lines_locked_delete BEFORE DELETE ON invoice_lines
WHEN (SELECT state FROM invoices WHERE id = OLD.invoice_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_time_locked_insert BEFORE INSERT ON invoice_time
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = NEW.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_time_locked_update BEFORE UPDATE ON invoice_time
BEGIN SELECT RAISE(ABORT, 'billed time stays on its line; remove the line from the draft instead'); END;
CREATE TRIGGER invoice_time_locked_delete BEFORE DELETE ON invoice_time
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = OLD.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_months_locked_insert BEFORE INSERT ON invoice_months
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = NEW.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_months_locked_update BEFORE UPDATE ON invoice_months
BEGIN SELECT RAISE(ABORT, 'a charged month stays on its line; remove the line from the draft instead'); END;
CREATE TRIGGER invoice_months_locked_delete BEFORE DELETE ON invoice_months
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = OLD.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
-- Time on an invoice (draft or final) cannot change; remove it from a draft first.
CREATE TRIGGER time_billed_no_update BEFORE UPDATE ON time_entries
WHEN EXISTS (SELECT 1 FROM invoice_time WHERE time_entry_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'time on an invoice cannot change'); END;
"#,
    )
}

/// What a generation run made.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GenerateReport {
    pub made: Vec<Id>,
    /// Clients that already have an invoice for their period.
    pub already: usize,
    /// Clients with contracts but nothing to bill.
    pub nothing: usize,
}

/// A piece of time on an invoice line.
#[derive(Debug, Clone, PartialEq)]
pub struct BilledTime {
    pub line_id: Id,
    pub entry_id: Id,
    pub reference: String,
    pub title: String,
    pub on: String,
    pub minutes: i64,
}

fn line_from_row(r: &Row) -> rusqlite::Result<InvoiceLine> {
    Ok(InvoiceLine {
        id: r.get("id")?,
        kind: InvoiceLineKind::from_key(&r.get::<_, String>("kind")?).unwrap_or(InvoiceLineKind::Manual),
        description: r.get("description")?,
        contract_line_id: r.get("contract_line_id")?,
        quantity: r.get("quantity")?,
        unit_price: r.get("unit_price")?,
        amount: r.get("amount")?,
        taxable: r.get("taxable")?,
        tax: r.get("tax")?,
    })
}

const SUMMARY: &str = "SELECT i.id, i.client_id, c.name, i.number, i.state, i.period_start, i.period_end, i.issued_on, i.due_on,
        COALESCE((SELECT SUM(amount + tax) FROM invoice_lines WHERE invoice_id = i.id), 0) AS total,
        COALESCE((SELECT SUM(amount) FROM payment_allocations WHERE invoice_id = i.id), 0)
          - COALESCE((SELECT SUM(reopened) FROM card_refunds WHERE invoice_id = i.id), 0) AS paid,
        COALESCE((SELECT SUM(to_invoice) FROM credit_notes WHERE invoice_id = i.id), 0)
          - COALESCE((SELECT SUM(amount) FROM client_credits WHERE kind = 'applied' AND invoice_id = i.id), 0)
          - COALESCE((SELECT SUM(reopened) FROM client_credits WHERE kind = 'refund_reopen' AND invoice_id = i.id), 0) AS credited
     FROM invoices i JOIN clients c ON c.id = i.client_id";

fn summary_from_row(r: &Row) -> rusqlite::Result<InvoiceSummary> {
    Ok(InvoiceSummary {
        id: r.get(0)?,
        client_id: r.get(1)?,
        client: r.get(2)?,
        number: r.get(3)?,
        state: InvoiceState::from_key(&r.get::<_, String>(4)?).unwrap_or(InvoiceState::Draft),
        period_start: r.get(5)?,
        period_end: r.get(6)?,
        issued_on: r.get(7)?,
        due_on: r.get(8)?,
        total: r.get(9)?,
        paid: r.get(10)?,
        credited: r.get(11)?,
    })
}

impl Desk {
    /// Invoices newest first: one client's or everyone's, optionally one state only.
    pub fn invoices(&self, client_id: Option<Id>, state: Option<InvoiceState>) -> R<Vec<InvoiceSummary>> {
        let sql = format!(
            "{SUMMARY} WHERE (?1 IS NULL OR i.client_id = ?1) AND (?2 IS NULL OR i.state = ?2)
             ORDER BY i.state = 'finalized', COALESCE(i.issued_on, i.period_start) DESC, i.number DESC, i.id DESC"
        );
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let rows = st.query_map(params![client_id, state.map(|s| s.key())], summary_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    pub fn invoice_summary(&self, id: Id) -> R<InvoiceSummary> {
        self.conn
            .query_row(&format!("{SUMMARY} WHERE i.id = ?1"), [id], summary_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That invoice does not exist.".into())
    }

    pub fn invoice(&self, id: Id) -> R<Invoice> {
        let mut inv = self
            .conn
            .query_row("SELECT * FROM invoices WHERE id=?1", [id], |r| {
                Ok(Invoice {
                    id: r.get("id")?,
                    client_id: r.get("client_id")?,
                    number: r.get("number")?,
                    state: InvoiceState::from_key(&r.get::<_, String>("state")?).unwrap_or(InvoiceState::Draft),
                    period_start: r.get("period_start")?,
                    period_end: r.get("period_end")?,
                    issued_on: r.get("issued_on")?,
                    due_on: r.get("due_on")?,
                    currency: r.get("currency")?,
                    tax_region: r.get("tax_region")?,
                    tax_rate_ppm: r.get("tax_rate_ppm")?,
                    parties: InvoiceParties {
                        from_name: r.get("from_name")?,
                        from_address: r.get("from_address")?,
                        from_phone: r.get("from_phone")?,
                        from_email: r.get("from_email")?,
                        from_tax_number: r.get("from_tax_number")?,
                        payment_instructions: r.get("payment_instructions")?,
                        bill_to: r.get("bill_to")?,
                    },
                    lines: vec![],
                    totals: Totals::default(),
                })
            })
            .optional()
            .map_err(e)?
            .ok_or("That invoice does not exist.")?;
        let mut st = self.conn.prepare("SELECT * FROM invoice_lines WHERE invoice_id=?1 ORDER BY id").map_err(e)?;
        inv.lines = st.query_map([id], line_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        inv.totals = totals(&inv.lines);
        if inv.state == InvoiceState::Draft {
            // A draft shows today's parties; a finalized one what it was issued with.
            inv.parties = self.parties(inv.client_id)?;
        }
        Ok(inv)
    }

    fn parties(&self, client_id: Id) -> R<InvoiceParties> {
        let c = self.company()?;
        Ok(InvoiceParties {
            from_name: c.name,
            from_address: c.address,
            from_phone: c.phone,
            from_email: c.email,
            from_tax_number: c.tax_number,
            payment_instructions: c.payment_instructions,
            bill_to: self.client(client_id)?.name,
        })
    }

    /// The time each line of an invoice billed.
    pub fn billed_time(&self, invoice_id: Id) -> R<Vec<BilledTime>> {
        let zone = self.billing_zone()?;
        let mut st = self
            .conn
            .prepare(
                "SELECT b.invoice_line_id, x.id, t.number, t.title, x.started_at, x.ended_at
                 FROM invoice_time b JOIN invoice_lines l ON l.id = b.invoice_line_id
                 JOIN time_entries x ON x.id = b.time_entry_id JOIN tickets t ON t.id = x.ticket_id
                 WHERE l.invoice_id = ?1 ORDER BY x.started_at, x.id",
            )
            .map_err(e)?;
        let rows = st
            .query_map([invoice_id], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Id>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, Ts>(4)?, r.get::<_, Ts>(5)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|(line_id, entry_id, n, title, s, end)| BilledTime {
                line_id,
                entry_id,
                reference: self.reference(n),
                title,
                on: date_text(date_in_zone(&zone, s)),
                minutes: ((end - s).max(0) + 59) / 60,
            })
            .collect())
    }

    fn month_charged(&self, line: Id, month: NaiveDate) -> R<bool> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM invoice_months WHERE contract_line_id=?1 AND month_start=?2", params![line, date_text(month)], |r| r.get(0))
            .map_err(e)?;
        Ok(n > 0)
    }

    /// A draft invoice for the client's billing period that `on` falls in. Refuses when the
    /// client already has an invoice for that period or there is nothing to bill.
    pub fn generate_invoice(&mut self, client_id: Id, on: NaiveDate, now: Ts) -> R<Id> {
        self.generate_invoice_with(client_id, on, &[], now)
    }

    /// The same, taking only pending charges whose ticket has one of `statuses` (empty: all).
    pub fn generate_invoice_with(&mut self, client_id: Id, on: NaiveDate, statuses: &[Id], now: Ts) -> R<Id> {
        let client = self.client(client_id)?;
        let schedule = self.billing_schedule(client_id)?;
        let period = period_containing(&schedule, on);
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM invoices WHERE client_id=?1 AND period_start=?2 AND one_off=0", params![client_id, date_text(period.start)], |r| r.get(0))
            .map_err(e)?;
        if n > 0 {
            return Err(format!("{} already has an invoice for {}.", client.name, fmt_period(&period)));
        }
        let contracts = self.contracts(Some(client_id))?;
        let cutoff = day_start(&self.billing_zone()?, period.end);
        let unbilled = self.unbilled_time(client_id, cutoff)?;
        let services = self.services()?;
        let region = self.client_tax_region(client_id)?;
        // Which months are already charged, read up front (the rule is a pure function).
        let mut charged = std::collections::HashSet::new();
        let mut counts: std::collections::HashMap<Id, Vec<UsageCount>> = std::collections::HashMap::new();
        for c in &contracts {
            for l in c.lines.iter().filter(|l| matches!(l.kind, LineKind::Fixed | LineKind::Usage)) {
                for m in month_starts(&schedule, &period) {
                    if self.month_charged(l.id, m)? {
                        charged.insert((l.id, m));
                    }
                }
                if l.kind == LineKind::Usage {
                    counts.insert(l.id, self.usage_counts(l.id)?);
                }
            }
        }
        let usage = |line: Id, m: NaiveDate| counts.get(&line).and_then(|c| units_for_month(c, &usage_month(m)));
        let lines = draft_lines(&contracts, &schedule, &period, &|l, m| charged.contains(&(l, m)), &unbilled, &services, region.as_ref().map(|r| r.rate_ppm), &usage);
        // Pending ticket charges for work done by the period's end (#51); a run may narrow them
        // by ticket status (#52).
        let pending = self.pending_charges(client_id, statuses, Some(&date_text(period.last_day())))?;
        // Contract products (#33): each month once, with the cost behind the line.
        let mut with_products = vec![];
        let mut product_charged = std::collections::HashSet::new();
        for c in &contracts {
            let ps = self.contract_products(c.id)?;
            for p in &ps {
                for m in month_starts(&schedule, &period) {
                    if self.product_month_charged(p.id, m)? {
                        product_charged.insert((p.id, m));
                    }
                }
            }
            with_products.push((c.clone(), ps));
        }
        let product_lines = draft_product_lines(&with_products, &schedule, &period, &|p, m| product_charged.contains(&(p, m)), &self.charge_items()?, region.as_ref().map(|r| r.rate_ppm));
        // Managed nodes (#67): per node type and month, from the client's snapshot.
        let node_lines = self.node_drafts(client_id, &contracts, &schedule, &period, &services, region.as_ref().map(|r| r.rate_ppm), now)?;
        if lines.is_empty() && pending.is_empty() && product_lines.is_empty() && node_lines.is_empty() {
            return Err(format!("Nothing to bill for {} for {}.", client.name, fmt_period(&period)));
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO invoices(client_id, period_start, period_end, currency, tax_region, tax_rate_ppm, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                client_id,
                date_text(period.start),
                date_text(period.last_day()),
                CURRENCY,
                region.as_ref().map(|r| r.name.clone()).unwrap_or_default(),
                region.as_ref().map(|r| r.rate_ppm).unwrap_or(0),
                now
            ],
        )
        .map_err(e)?;
        let id = tx.last_insert_rowid();
        for dl in &lines {
            let line_id = insert_line(&tx, id, &dl.line)?;
            for m in &dl.months {
                tx.execute(
                    "INSERT INTO invoice_months(contract_line_id, month_start, invoice_line_id) VALUES (?1,?2,?3)",
                    params![dl.line.contract_line_id, date_text(*m), line_id],
                )
                .map_err(e)?;
            }
            for t in &dl.entries {
                tx.execute("INSERT INTO invoice_time(time_entry_id, invoice_line_id) VALUES (?1,?2)", params![t, line_id]).map_err(e)?;
            }
        }
        crate::nodes::put_node_lines(&tx, id, &node_lines)?;
        crate::products::put_product_lines(&tx, id, &product_lines)?;
        crate::pending::put_charges_in(&tx, id, region.as_ref().map(|r| r.rate_ppm), &pending)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Drafts for every client with a contract or a pending charge, each for its own period that
    /// `on` falls in.
    pub fn generate_invoices(&mut self, on: NaiveDate, now: Ts) -> R<GenerateReport> {
        let ids: Vec<Id> = {
            let mut st = self
                .conn
                .prepare(
                    "SELECT client_id FROM contracts UNION SELECT client_id FROM charges
                     WHERE removed=0 AND billing='billable' AND id NOT IN (SELECT charge_id FROM invoice_charges) ORDER BY 1",
                )
                .map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        let mut rep = GenerateReport::default();
        for c in ids {
            match self.generate_invoice(c, on, now) {
                Ok(id) => rep.made.push(id),
                Err(m) if m.contains("already has an invoice") => rep.already += 1,
                Err(m) if m.starts_with("Nothing to bill") => rep.nothing += 1,
                Err(m) => return Err(m),
            }
        }
        Ok(rep)
    }

    pub(crate) fn draft(&self, id: Id) -> R<Invoice> {
        let inv = self.invoice(id)?;
        if inv.state != InvoiceState::Draft {
            return Err("This invoice is finalized; it cannot change.".into());
        }
        Ok(inv)
    }

    /// Takes a line off a draft; its time and months are free to bill again.
    pub fn remove_invoice_line(&mut self, invoice_id: Id, line_id: Id) -> R<()> {
        let inv = self.draft(invoice_id)?;
        if !inv.lines.iter().any(|l| l.id == line_id) {
            return Err("That line is not on this invoice.".into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        release_line(&tx, line_id)?;
        tx.commit().map_err(e)
    }

    pub fn add_invoice_line(&mut self, invoice_id: Id, description: &str, amount: Cents, taxable: bool) -> R<Id> {
        let inv = self.draft(invoice_id)?;
        let rate = if inv.tax_region.is_empty() { None } else { Some(inv.tax_rate_ppm) };
        let line = manual_line(description, amount, taxable, rate)?;
        let tx = self.conn.transaction().map_err(e)?;
        let id = insert_line(&tx, invoice_id, &line)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    pub fn set_invoice_line_text(&self, invoice_id: Id, line_id: Id, text: &str) -> R<()> {
        let inv = self.draft(invoice_id)?;
        if !inv.lines.iter().any(|l| l.id == line_id) {
            return Err("That line is not on this invoice.".into());
        }
        let t = text.trim();
        if t.is_empty() {
            return Err("Describe the line.".into());
        }
        if t.chars().count() > DESCRIPTION_MAX {
            return Err(format!("Keep the description under {DESCRIPTION_MAX} characters."));
        }
        self.conn.execute("UPDATE invoice_lines SET description=?2 WHERE id=?1", params![line_id, t]).map_err(e)?;
        Ok(())
    }

    /// Throws a draft away; what it billed is free to bill again.
    pub fn delete_draft(&mut self, invoice_id: Id) -> R<()> {
        let inv = self.draft(invoice_id)?;
        let tx = self.conn.transaction().map_err(e)?;
        for l in &inv.lines {
            release_line(&tx, l.id)?;
        }
        tx.execute("DELETE FROM invoices WHERE id=?1 AND state='draft'", [invoice_id]).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// Finalizes a draft dated today (billing time zone), by nobody in particular (tests).
    pub fn finalize_invoice(&mut self, invoice_id: Id, now: Ts) -> R<String> {
        self.finalize_invoice_by(invoice_id, None, now)
    }

    /// Finalizes a draft dated today, stamped with the person who did it.
    pub fn finalize_invoice_by(&mut self, invoice_id: Id, by: Option<Id>, now: Ts) -> R<String> {
        let today = self.today(now)?;
        self.finalize_invoice_on(invoice_id, today, by, now)
    }

    /// Who finalized an invoice (None for invoices from before sign-in, and sample data).
    pub fn finalized_by(&self, invoice_id: Id) -> R<Option<Id>> {
        self.conn.query_row("SELECT finalized_by FROM invoices WHERE id=?1", [invoice_id], |r| r.get(0)).map_err(e)
    }

    /// Gives the next number, the issue and due dates, and freezes our company and the client
    /// as printed; all in one transaction, so a refusal uses no number.
    pub(crate) fn finalize_invoice_on(&mut self, invoice_id: Id, issued: NaiveDate, by: Option<Id>, now: Ts) -> R<String> {
        let inv = self.invoice(invoice_id)?;
        validate_finalize(&inv)?;
        let co = self.company()?;
        if co.name.trim().is_empty() {
            return Err("Fill in our company (Settings > Our company) before finalizing; it heads the invoice.".into());
        }
        let p = self.parties(inv.client_id)?;
        // The client's own payment terms, else the company's (#57).
        let terms = self.terms_for(inv.client_id)?;
        let tx = self.conn.transaction().map_err(e)?;
        let numbering: InvoiceNumbering = tx
            .query_row("SELECT prefix, digits, next FROM invoice_counter WHERE id=1", [], |r| {
                Ok(InvoiceNumbering { prefix: r.get(0)?, digits: r.get(1)?, next: r.get(2)? })
            })
            .map_err(e)?;
        tx.execute("UPDATE invoice_counter SET last_issued = next, next = next + 1 WHERE id=1", []).map_err(e)?;
        let number = numbering.next_ref();
        let changed = tx
            .execute(
                "UPDATE invoices SET state='finalized', number=?2, issued_on=?3, due_on=?4, finalized_at=?5, from_name=?6, from_address=?7,
                 from_phone=?8, from_email=?9, from_tax_number=?10, payment_instructions=?11, bill_to=?12, finalized_by=?13 WHERE id=?1 AND state='draft'",
                params![
                    invoice_id,
                    number,
                    date_text(issued),
                    date_text(due_date(issued, terms)),
                    now,
                    p.from_name,
                    p.from_address,
                    p.from_phone,
                    p.from_email,
                    p.from_tax_number,
                    p.payment_instructions,
                    p.bill_to,
                    by
                ],
            )
            .map_err(e)?;
        if changed != 1 {
            return Err("This invoice is already finalized; it cannot change.".into());
        }
        tx.commit().map_err(e)?;
        Ok(number)
    }
}

pub(crate) fn insert_line(tx: &Transaction, invoice_id: Id, l: &InvoiceLine) -> R<Id> {
    tx.execute(
        "INSERT INTO invoice_lines(invoice_id, kind, description, contract_line_id, quantity, unit_price, amount, taxable, tax) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![invoice_id, l.kind.key(), l.description, l.contract_line_id, l.quantity, l.unit_price, l.amount, l.taxable, l.tax],
    )
    .map_err(e)?;
    Ok(tx.last_insert_rowid())
}

pub(crate) fn release_line(tx: &Transaction, line_id: Id) -> R<()> {
    tx.execute("DELETE FROM invoice_time WHERE invoice_line_id=?1", [line_id]).map_err(e)?;
    tx.execute("DELETE FROM invoice_months WHERE invoice_line_id=?1", [line_id]).map_err(e)?;
    tx.execute("DELETE FROM invoice_node_months WHERE invoice_line_id=?1", [line_id]).map_err(e)?;
    // A charge's line taken off a draft: the charge is pending again (#51).
    tx.execute("DELETE FROM invoice_charges WHERE invoice_line_id=?1", [line_id]).map_err(e)?;
    crate::products::release_product_line(tx, line_id)?;
    tx.execute("DELETE FROM invoice_lines WHERE id=?1", [line_id]).map_err(e)?;
    Ok(())
}

impl Desk {
    /// How many months each fixed line of an invoice charges, by line id.
    pub fn invoice_line_months(&self, invoice_id: Id) -> R<std::collections::HashMap<Id, i64>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT m.invoice_line_id, COUNT(*) FROM invoice_months m JOIN invoice_lines l ON l.id = m.invoice_line_id WHERE l.invoice_id=?1 GROUP BY m.invoice_line_id
                 UNION ALL SELECT n.invoice_line_id, 1 FROM invoice_node_months n JOIN invoice_lines l ON l.id = n.invoice_line_id WHERE l.invoice_id=?1",
            )
            .map_err(e)?;
        let rows = st.query_map([invoice_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        Ok(rows)
    }
}

/// Layout 15 (#21): payments and what each pays. Payments are history: they cannot be changed
/// or removed (a reversal comes later); the tables refuse paying a draft, paying more than an
/// invoice's total, allocating more than the payment, or paying another client's invoice.
pub(crate) fn layout15(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE payments (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  received_on TEXT NOT NULL,
  amount INTEGER NOT NULL CHECK (amount > 0),
  method TEXT NOT NULL CHECK (method IN ('ach','check','card','cash','other')),
  reference TEXT NOT NULL DEFAULT '',
  currency TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  recorded_at INTEGER NOT NULL
);
CREATE INDEX payments_client ON payments(client_id);
CREATE TABLE payment_allocations (
  payment_id INTEGER NOT NULL REFERENCES payments(id),
  invoice_id INTEGER NOT NULL REFERENCES invoices(id),
  amount INTEGER NOT NULL CHECK (amount > 0),
  PRIMARY KEY (payment_id, invoice_id)
);
CREATE INDEX payment_allocations_invoice ON payment_allocations(invoice_id);
CREATE TRIGGER payments_no_update BEFORE UPDATE ON payments BEGIN SELECT RAISE(ABORT, 'payments are history'); END;
CREATE TRIGGER payments_no_delete BEFORE DELETE ON payments BEGIN SELECT RAISE(ABORT, 'payments are history'); END;
CREATE TRIGGER allocations_no_update BEFORE UPDATE ON payment_allocations BEGIN SELECT RAISE(ABORT, 'payments are history'); END;
CREATE TRIGGER allocations_no_delete BEFORE DELETE ON payment_allocations BEGIN SELECT RAISE(ABORT, 'payments are history'); END;
CREATE TRIGGER allocations_finalized_only BEFORE INSERT ON payment_allocations
WHEN (SELECT state FROM invoices WHERE id = NEW.invoice_id) IS NOT 'finalized'
BEGIN SELECT RAISE(ABORT, 'only finalized invoices are paid'); END;
CREATE TRIGGER allocations_same_client BEFORE INSERT ON payment_allocations
WHEN (SELECT client_id FROM invoices WHERE id = NEW.invoice_id) IS NOT (SELECT client_id FROM payments WHERE id = NEW.payment_id)
BEGIN SELECT RAISE(ABORT, 'a payment pays its own client''s invoices'); END;
CREATE TRIGGER allocations_not_over_invoice BEFORE INSERT ON payment_allocations
WHEN COALESCE((SELECT SUM(amount) FROM payment_allocations WHERE invoice_id = NEW.invoice_id), 0) + NEW.amount
   > (SELECT COALESCE(SUM(amount + tax), 0) FROM invoice_lines WHERE invoice_id = NEW.invoice_id)
BEGIN SELECT RAISE(ABORT, 'more than the invoice owes'); END;
CREATE TRIGGER allocations_not_over_payment BEFORE INSERT ON payment_allocations
WHEN COALESCE((SELECT SUM(amount) FROM payment_allocations WHERE payment_id = NEW.payment_id), 0) + NEW.amount
   > (SELECT amount FROM payments WHERE id = NEW.payment_id)
BEGIN SELECT RAISE(ABORT, 'more than the payment'); END;
"#,
    )
}

fn payment_from_row(r: &Row) -> rusqlite::Result<Payment> {
    Ok(Payment {
        id: r.get("id")?,
        client_id: r.get("client_id")?,
        invoice_id: r.get("invoice_id")?,
        received_on: r.get("received_on")?,
        amount: r.get("paid")?,
        method: PaymentMethod::from_key(&r.get::<_, String>("method")?).unwrap_or(PaymentMethod::Other),
        reference: r.get("reference")?,
        currency: r.get("currency")?,
    })
}

const PAYMENTS: &str = "SELECT p.id, p.client_id, a.invoice_id, p.received_on, a.amount AS paid, p.method, p.reference, p.currency
     FROM payments p JOIN payment_allocations a ON a.payment_id = p.id";

impl Desk {
    /// Records money received against a finalized invoice: the whole balance or part of it; a
    /// payment above the balance pays it in full and the rest becomes credit on account (#34).
    pub fn record_payment(&mut self, invoice_id: Id, received_on: NaiveDate, amount: Cents, method: PaymentMethod, reference: &str, now: Ts) -> R<Id> {
        self.record_payment_by(invoice_id, received_on, amount, method, reference, None, now)
    }

    /// The same, stamped with the person who recorded it.
    #[allow(clippy::too_many_arguments)]
    pub fn record_payment_by(&mut self, invoice_id: Id, received_on: NaiveDate, amount: Cents, method: PaymentMethod, reference: &str, by: Option<Id>, now: Ts) -> R<Id> {
        let inv = self.invoice_summary(invoice_id)?;
        validate_payment(&inv, amount, received_on, self.today(now)?)?;
        if reference.trim().chars().count() > 100 {
            return Err("Keep the reference under 100 characters.".into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO payments(client_id, received_on, amount, method, reference, currency, recorded_at, recorded_by) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![inv.client_id, date_text(received_on), amount, method.key(), reference.trim(), CURRENCY, now, by],
        )
        .map_err(e)?;
        let id = tx.last_insert_rowid();
        let (to_invoice, rest) = split_credit(amount, inv.owed());
        tx.execute("INSERT INTO payment_allocations(payment_id, invoice_id, amount) VALUES (?1,?2,?3)", params![id, invoice_id, to_invoice]).map_err(e)?;
        if rest > 0 {
            crate::credits::overpayment(&tx, inv.client_id, id, rest, &date_text(received_on), by, now)?;
        }
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Who recorded a payment.
    pub fn recorded_by(&self, payment_id: Id) -> R<Option<Id>> {
        self.conn.query_row("SELECT recorded_by FROM payments WHERE id=?1", [payment_id], |r| r.get(0)).map_err(e)
    }

    /// Payments against an invoice, oldest first.
    pub fn invoice_payments(&self, invoice_id: Id) -> R<Vec<Payment>> {
        let mut st = self.conn.prepare(&format!("{PAYMENTS} WHERE a.invoice_id = ?1 ORDER BY p.received_on, p.id")).map_err(e)?;
        let rows = st.query_map([invoice_id], payment_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    /// A client's payments, newest first.
    pub fn client_payments(&self, client_id: Id) -> R<Vec<Payment>> {
        let mut st = self.conn.prepare(&format!("{PAYMENTS} WHERE p.client_id = ?1 ORDER BY p.received_on DESC, p.id DESC")).map_err(e)?;
        let rows = st.query_map([client_id], payment_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    /// Money owed by one client, by age on today's date (billing time zone).
    pub fn client_ageing(&self, client_id: Id, now: Ts) -> R<Ageing> {
        Ok(ageing(&self.invoices(Some(client_id), Some(InvoiceState::Finalized))?, self.today(now)?))
    }

    /// Money owed by every client that owes any, by age, largest total first; and the sum.
    pub fn ageing_by_client(&self, now: Ts) -> R<(Vec<(Id, String, Ageing)>, Ageing)> {
        let today = self.today(now)?;
        let all = self.invoices(None, Some(InvoiceState::Finalized))?;
        let mut by: std::collections::BTreeMap<Id, (String, Vec<InvoiceSummary>)> = Default::default();
        for i in all {
            by.entry(i.client_id).or_insert_with(|| (i.client.clone(), vec![])).1.push(i);
        }
        let mut rows: Vec<(Id, String, Ageing)> = by.into_iter().map(|(id, (name, list))| (id, name, ageing(&list, today))).filter(|r| r.2.total > 0).collect();
        rows.sort_by(|a, b| b.2.total.cmp(&a.2.total).then(a.1.cmp(&b.1)));
        let mut sum = Ageing::default();
        for (_, _, a) in &rows {
            sum.current += a.current;
            sum.days_1_30 += a.days_1_30;
            sum.days_31_60 += a.days_31_60;
            sum.over_60 += a.over_60;
            sum.total += a.total;
        }
        Ok((rows, sum))
    }
}

/// Layout 17 (#45): the invoice number look and a settable next number, kept on the counter
/// row. `last_issued` is the number the newest finalized invoice took (0 when none); finalizing
/// steps it to `next` and `next` by one in the same update. `next` may be set to anything above
/// `last_issued`, never at or below it. A finalized invoice must carry `last_issued` in the look
/// of that moment; invoices already finalized keep their stored number text.
pub(crate) fn layout17(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
DROP TRIGGER invoice_counter_steps_by_one;
DROP TRIGGER invoices_number_from_counter;
ALTER TABLE invoice_counter ADD COLUMN prefix TEXT NOT NULL DEFAULT 'INV-' CHECK (length(prefix) <= 10);
ALTER TABLE invoice_counter ADD COLUMN digits INTEGER NOT NULL DEFAULT 5 CHECK (digits BETWEEN 1 AND 10);
ALTER TABLE invoice_counter ADD COLUMN last_issued INTEGER NOT NULL DEFAULT 0 CHECK (last_issued >= 0);
UPDATE invoice_counter SET last_issued = next - 1;

CREATE TRIGGER invoice_counter_issues_in_order BEFORE UPDATE ON invoice_counter
WHEN NEW.last_issued IS NOT OLD.last_issued AND NOT (NEW.last_issued = OLD.next AND NEW.next = OLD.next + 1)
BEGIN SELECT RAISE(ABORT, 'invoice numbers are issued one at a time from the next number'); END;
CREATE TRIGGER invoice_counter_next_above_issued BEFORE UPDATE ON invoice_counter
WHEN NEW.next <= NEW.last_issued
BEGIN SELECT RAISE(ABORT, 'the next invoice number must be above the last one issued'); END;
-- Finalizing takes exactly the number the counter just gave out, in the current look.
CREATE TRIGGER invoices_number_from_counter BEFORE UPDATE OF state ON invoices
WHEN OLD.state = 'draft' AND NEW.state = 'finalized'
  AND NEW.number IS NOT (SELECT prefix || printf('%0*d', digits, last_issued) FROM invoice_counter WHERE id = 1)
BEGIN SELECT RAISE(ABORT, 'an invoice takes the next number when it is finalized'); END;
"#,
    )
}

impl Desk {
    /// The invoice number look and the number the next finalized invoice takes.
    pub fn invoice_numbering(&self) -> R<InvoiceNumbering> {
        self.conn
            .query_row("SELECT prefix, digits, next FROM invoice_counter WHERE id=1", [], |r| {
                Ok(InvoiceNumbering { prefix: r.get(0)?, digits: r.get(1)?, next: r.get(2)? })
            })
            .map_err(e)
    }

    /// The highest invoice number already given (0 when none).
    pub fn last_invoice_number(&self) -> R<i64> {
        self.conn.query_row("SELECT last_issued FROM invoice_counter WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    /// Sets the prefix, digits and next number. The next number must be above the last one
    /// issued (the core says so in a sentence; the schema refuses it too).
    pub fn set_invoice_numbering(&mut self, n: &InvoiceNumbering) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        let last: i64 = tx.query_row("SELECT last_issued FROM invoice_counter WHERE id=1", [], |r| r.get(0)).map_err(e)?;
        validate_invoice_numbering(n, last)?;
        tx.execute("UPDATE invoice_counter SET prefix=?1, digits=?2, next=?3 WHERE id=1", params![n.prefix, n.digits, n.next]).map_err(e)?;
        tx.commit().map_err(e)
    }
}
