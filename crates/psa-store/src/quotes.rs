//! Quotes (#41). Layout 47: `quotes` (client, contact, title, its own number given on first send,
//! and what it became), `quote_versions` (draft, sent, accepted or declined; valid-until, notes,
//! the tax rate frozen when sent, who sent it and the client's answer), `quote_lines` (a
//! version's lines, changeable only while the version is a draft), `quote_counter` (prefix,
//! digits, next number and the valid-for days); `invoices.one_off` and `invoices.quote_id` (a
//! quote's one-off draft invoice is not the client's invoice for the month, so it never blocks
//! it); `mail_log.quote_version_id` and the send log's kind Quote (the version's PDF goes with
//! the email). Rules in words: `psa_core::quotes`.
//!
//! Layout 53 (#73): `quote_line_uses` (where each quote line went: a project, a contract or an
//! invoice; one row per line, so a line is used once) and `contracts.from_quote_id`; a quote may
//! make several invoices (each for other lines, `invoices.quote_id`), so `quotes.invoice_id` is
//! no longer used; a conversion can be undone while what it made is untouched.
//!
//! What the tables refuse on their own (tested in `tests_quotes.rs`): a line added, changed or
//! removed on a version that is not a draft; a version's text changed once sent; a state moved
//! backwards; a quote with a number, or a sent version, deleted; a second contract or invoice
//! for one quote.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};

const MAIL_KIND_CHECK_46: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation'))";
const MAIL_KIND_CHECK_47: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation','quote'))";

pub(crate) fn layout47(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE quote_counter (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  prefix TEXT NOT NULL DEFAULT 'Q-',
  digits INTEGER NOT NULL DEFAULT 5 CHECK (digits BETWEEN 1 AND 10),
  next INTEGER NOT NULL DEFAULT 1 CHECK (next >= 1),
  last_issued INTEGER NOT NULL DEFAULT 0,
  valid_days INTEGER NOT NULL DEFAULT 30 CHECK (valid_days BETWEEN 1 AND 365),
  CHECK (next > last_issued)
);
INSERT INTO quote_counter(id) VALUES (1);
CREATE TABLE quotes (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  contact_id INTEGER REFERENCES contacts(id),
  title TEXT NOT NULL,
  number TEXT UNIQUE,
  created_at INTEGER NOT NULL,
  created_by INTEGER REFERENCES techs(id),
  contract_id INTEGER UNIQUE REFERENCES contracts(id),
  invoice_id INTEGER UNIQUE REFERENCES invoices(id),
  project_id INTEGER
);
CREATE INDEX quotes_client ON quotes(client_id);
CREATE TRIGGER quotes_number_kept BEFORE UPDATE OF number ON quotes WHEN OLD.number IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'a quote keeps its number'); END;
CREATE TRIGGER quotes_converted_once BEFORE UPDATE OF contract_id, invoice_id, project_id ON quotes
WHEN (OLD.contract_id IS NOT NULL AND NEW.contract_id IS NOT OLD.contract_id)
  OR (OLD.invoice_id IS NOT NULL AND NEW.invoice_id IS NOT OLD.invoice_id)
  OR (OLD.project_id IS NOT NULL AND NEW.project_id IS NOT OLD.project_id)
BEGIN SELECT RAISE(ABORT, 'a quote is converted once'); END;
CREATE TRIGGER quotes_numbered_kept BEFORE DELETE ON quotes WHEN OLD.number IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'a sent quote is kept'); END;
CREATE TABLE quote_versions (
  id INTEGER PRIMARY KEY,
  quote_id INTEGER NOT NULL REFERENCES quotes(id),
  version INTEGER NOT NULL CHECK (version >= 1),
  state TEXT NOT NULL DEFAULT 'draft' CHECK (state IN ('draft','sent','accepted','declined')),
  valid_until TEXT NOT NULL,
  notes TEXT NOT NULL DEFAULT '',
  tax_region TEXT NOT NULL DEFAULT '',
  tax_rate_ppm INTEGER,
  created_at INTEGER NOT NULL,
  sent_at INTEGER,
  sent_by INTEGER REFERENCES techs(id),
  answered_at INTEGER,
  answered_by INTEGER REFERENCES techs(id),
  client_person TEXT NOT NULL DEFAULT '',
  answer_note TEXT NOT NULL DEFAULT '',
  UNIQUE (quote_id, version),
  CHECK ((state = 'draft' AND sent_at IS NULL) OR (state <> 'draft' AND sent_at IS NOT NULL)),
  CHECK ((state IN ('accepted','declined')) = (answered_at IS NOT NULL))
);
CREATE TRIGGER quote_versions_forward BEFORE UPDATE OF state ON quote_versions
WHEN NOT ((OLD.state = 'draft' AND NEW.state = 'sent') OR (OLD.state = 'sent' AND NEW.state IN ('accepted','declined')) OR OLD.state = NEW.state)
BEGIN SELECT RAISE(ABORT, 'a quote version only moves forward'); END;
CREATE TRIGGER quote_versions_sent_text BEFORE UPDATE OF valid_until, notes, tax_region, tax_rate_ppm, quote_id, version ON quote_versions WHEN OLD.state <> 'draft'
BEGIN SELECT RAISE(ABORT, 'a sent quote version cannot change'); END;
CREATE TRIGGER quote_versions_sent_kept BEFORE DELETE ON quote_versions WHEN OLD.state <> 'draft'
BEGIN SELECT RAISE(ABORT, 'a sent quote version is kept'); END;
CREATE TABLE quote_lines (
  id INTEGER PRIMARY KEY,
  version_id INTEGER NOT NULL REFERENCES quote_versions(id),
  position INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('product','labour','service','custom')),
  item_id INTEGER,
  description TEXT NOT NULL,
  quantity INTEGER NOT NULL CHECK (quantity >= 1),
  unit_price INTEGER NOT NULL CHECK (unit_price >= 0),
  unit_cost INTEGER NOT NULL DEFAULT 0 CHECK (unit_cost >= 0),
  taxable INTEGER NOT NULL
);
CREATE INDEX quote_lines_version ON quote_lines(version_id);
CREATE TRIGGER quote_lines_draft_insert BEFORE INSERT ON quote_lines WHEN (SELECT state FROM quote_versions WHERE id = NEW.version_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'only a draft quote version takes lines'); END;
CREATE TRIGGER quote_lines_draft_update BEFORE UPDATE ON quote_lines WHEN (SELECT state FROM quote_versions WHERE id = OLD.version_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'a sent quote version keeps its lines'); END;
CREATE TRIGGER quote_lines_draft_delete BEFORE DELETE ON quote_lines WHEN (SELECT state FROM quote_versions WHERE id = OLD.version_id) <> 'draft'
BEGIN SELECT RAISE(ABORT, 'a sent quote version keeps its lines'); END;
ALTER TABLE invoices ADD COLUMN one_off INTEGER NOT NULL DEFAULT 0;
ALTER TABLE invoices ADD COLUMN quote_id INTEGER REFERENCES quotes(id);
ALTER TABLE mail_log ADD COLUMN quote_version_id INTEGER REFERENCES quote_versions(id);
"#,
    )?;
    crate::escalations::rewrite_table_check(tx, "mail_log", MAIL_KIND_CHECK_46, MAIL_KIND_CHECK_47)?;
    // Quotes (#41): a new area for managers (every permission but two) and finance.
    crate::charges::grant_new(tx, &[(2, Area::Quotes, Area::Quotes.verbs()), (4, Area::Quotes, Area::Quotes.verbs())])
}

pub(crate) fn layout53(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE quote_line_uses (
  quote_line_id INTEGER PRIMARY KEY REFERENCES quote_lines(id),
  kind TEXT NOT NULL CHECK (kind IN ('project','contract','invoice')),
  project_id INTEGER REFERENCES projects(id),
  contract_id INTEGER REFERENCES contracts(id),
  invoice_id INTEGER REFERENCES invoices(id),
  used_at INTEGER NOT NULL,
  CHECK ((kind = 'project' AND project_id IS NOT NULL AND contract_id IS NULL AND invoice_id IS NULL)
      OR (kind = 'contract' AND contract_id IS NOT NULL AND project_id IS NULL AND invoice_id IS NULL)
      OR (kind = 'invoice' AND invoice_id IS NOT NULL AND project_id IS NULL AND contract_id IS NULL))
);
CREATE INDEX quote_line_uses_project ON quote_line_uses(project_id);
CREATE INDEX quote_line_uses_contract ON quote_line_uses(contract_id);
CREATE INDEX quote_line_uses_invoice ON quote_line_uses(invoice_id);
ALTER TABLE contracts ADD COLUMN from_quote_id INTEGER REFERENCES quotes(id);
UPDATE contracts SET from_quote_id = (SELECT q.id FROM quotes q WHERE q.contract_id = contracts.id);
DROP TRIGGER quotes_converted_once;
UPDATE quotes SET invoice_id = NULL;
-- What the old rule converted keeps its lines: services to the contract, the one-off lines to the
-- quote's first invoice, else to its project.
INSERT OR IGNORE INTO quote_line_uses(quote_line_id, kind, contract_id, used_at)
  SELECT l.id, 'contract', q.contract_id, q.created_at FROM quotes q
  JOIN quote_versions v ON v.quote_id = q.id AND v.version = (SELECT MAX(version) FROM quote_versions WHERE quote_id = q.id)
  JOIN quote_lines l ON l.version_id = v.id
  WHERE q.contract_id IS NOT NULL AND l.kind = 'service';
INSERT OR IGNORE INTO quote_line_uses(quote_line_id, kind, invoice_id, used_at)
  SELECT l.id, 'invoice', (SELECT MIN(i.id) FROM invoices i WHERE i.quote_id = q.id), q.created_at FROM quotes q
  JOIN quote_versions v ON v.quote_id = q.id AND v.version = (SELECT MAX(version) FROM quote_versions WHERE quote_id = q.id)
  JOIN quote_lines l ON l.version_id = v.id
  WHERE EXISTS (SELECT 1 FROM invoices i WHERE i.quote_id = q.id) AND l.kind <> 'service';
INSERT OR IGNORE INTO quote_line_uses(quote_line_id, kind, project_id, used_at)
  SELECT l.id, 'project', q.project_id, q.created_at FROM quotes q
  JOIN quote_versions v ON v.quote_id = q.id AND v.version = (SELECT MAX(version) FROM quote_versions WHERE quote_id = q.id)
  JOIN quote_lines l ON l.version_id = v.id
  WHERE q.project_id IS NOT NULL AND l.kind <> 'service';
CREATE TRIGGER quote_line_uses_accepted BEFORE INSERT ON quote_line_uses
WHEN (SELECT v.state FROM quote_lines l JOIN quote_versions v ON v.id = l.version_id WHERE l.id = NEW.quote_line_id) IS NOT 'accepted'
BEGIN SELECT RAISE(ABORT, 'only the lines of an accepted quote are used'); END;
CREATE TRIGGER quote_line_uses_fit BEFORE INSERT ON quote_line_uses
WHEN ((SELECT kind FROM quote_lines WHERE id = NEW.quote_line_id) = 'service') <> (NEW.kind = 'contract')
BEGIN SELECT RAISE(ABORT, 'services go to a contract, the other lines to a project or an invoice'); END;
CREATE TRIGGER quote_line_uses_no_update BEFORE UPDATE ON quote_line_uses BEGIN SELECT RAISE(ABORT, 'a line is used or freed, never moved'); END;
-- A conversion may now be undone: the link can be cleared, but not pointed somewhere else.
CREATE TRIGGER quotes_converted_once BEFORE UPDATE OF contract_id, project_id ON quotes
WHEN (OLD.contract_id IS NOT NULL AND NEW.contract_id IS NOT NULL AND NEW.contract_id IS NOT OLD.contract_id)
  OR (OLD.project_id IS NOT NULL AND NEW.project_id IS NOT NULL AND NEW.project_id IS NOT OLD.project_id)
BEGIN SELECT RAISE(ABORT, 'a quote is converted once'); END;
-- Only what a quote made and nobody has touched can go (the undo).
DROP TRIGGER contracts_no_delete;
CREATE TRIGGER contracts_no_delete BEFORE DELETE ON contracts
WHEN OLD.from_quote_id IS NULL OR EXISTS (SELECT 1 FROM invoice_lines il JOIN contract_lines cl ON cl.id = il.contract_line_id WHERE cl.contract_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'contracts are ended, not deleted'); END;
DROP TRIGGER contract_lines_no_delete;
CREATE TRIGGER contract_lines_no_delete BEFORE DELETE ON contract_lines
WHEN (SELECT from_quote_id FROM contracts WHERE id = OLD.contract_id) IS NULL
BEGIN SELECT RAISE(ABORT, 'contract lines are removed, not deleted'); END;
DROP TRIGGER projects_no_delete;
CREATE TRIGGER projects_no_delete BEFORE DELETE ON projects
WHEN OLD.quote_id IS NULL OR OLD.status <> 'planned'
  OR EXISTS (SELECT 1 FROM project_phases f WHERE f.project_id = OLD.id AND (f.invoice_id IS NOT NULL OR f.completed <> 0))
  OR EXISTS (SELECT 1 FROM project_tasks t JOIN project_phases f ON f.id = t.phase_id WHERE f.project_id = OLD.id AND (t.ticket_id IS NOT NULL OR t.status <> 'todo'))
BEGIN SELECT RAISE(ABORT, 'projects are kept: cancel one instead'); END;
"#,
    )
}

fn version_from_row(r: &Row) -> rusqlite::Result<QuoteVersion> {
    let answered_at: Option<Ts> = r.get("answered_at")?;
    let state = QuoteState::from_key(&r.get::<_, String>("state")?);
    Ok(QuoteVersion {
        id: r.get("id")?,
        version: r.get("version")?,
        state,
        valid_until: r.get("valid_until")?,
        notes: r.get("notes")?,
        tax_region: r.get("tax_region")?,
        tax_rate_ppm: r.get("tax_rate_ppm")?,
        lines: vec![],
        created_at: r.get("created_at")?,
        sent_at: r.get("sent_at")?,
        sent_by: r.get("sent_by")?,
        answer: match answered_at {
            Some(at) => Some(QuoteAnswer {
                accepted: state == QuoteState::Accepted,
                at,
                by: r.get::<_, Option<Id>>("answered_by")?.map(|x| x.to_string()).unwrap_or_default(),
                client_person: r.get("client_person")?,
                note: r.get("answer_note")?,
            }),
            None => None,
        },
    })
}

fn line_from_row(r: &Row) -> rusqlite::Result<QuoteLine> {
    Ok(QuoteLine {
        id: r.get("id")?,
        kind: QuoteLineKind::from_key(&r.get::<_, String>("kind")?),
        item_id: r.get("item_id")?,
        description: r.get("description")?,
        quantity: r.get("quantity")?,
        unit_price: r.get("unit_price")?,
        unit_cost: r.get("unit_cost")?,
        taxable: r.get("taxable")?,
    })
}

fn put_lines(tx: &Transaction, version_id: Id, lines: &[QuoteLine]) -> R<()> {
    tx.execute("DELETE FROM quote_lines WHERE version_id=?1", [version_id]).map_err(e)?;
    for (i, l) in lines.iter().enumerate() {
        tx.execute(
            "INSERT INTO quote_lines(version_id, position, kind, item_id, description, quantity, unit_price, unit_cost, taxable) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![version_id, i as i64, l.kind.key(), l.item_id, l.description, l.quantity, l.unit_price, l.unit_cost, l.taxable],
        )
        .map_err(e)?;
    }
    Ok(())
}

/// What finalized invoices billed of a quote, before tax (#75).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct QuoteBilled {
    /// Lines of the one-off invoices made from the quote.
    pub invoices: Cents,
    /// Invoiced amounts of the contract made from it.
    pub contract: Cents,
    /// Its project's milestone invoices.
    pub milestones: Cents,
    /// Invoiced time on its project's tickets.
    pub time: Cents,
    /// Invoiced charges on its project's tickets.
    pub charges: Cents,
}

impl QuoteBilled {
    pub fn total(&self) -> Cents {
        self.invoices + self.contract + self.milestones + self.time + self.charges
    }
}

/// A quote in the list.
#[derive(Debug, Clone)]
pub struct QuoteListRow {
    pub quote: Quote,
    pub client: String,
}

impl Desk {
    pub fn quote_numbering(&self) -> R<QuoteNumbering> {
        self.conn
            .query_row("SELECT prefix, digits, next, valid_days FROM quote_counter WHERE id=1", [], |r| Ok(QuoteNumbering { prefix: r.get(0)?, digits: r.get(1)?, next: r.get(2)?, valid_days: r.get(3)? }))
            .map_err(e)
    }

    pub fn last_quote_number(&self) -> R<i64> {
        self.conn.query_row("SELECT last_issued FROM quote_counter WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    pub fn set_quote_numbering(&mut self, n: &QuoteNumbering) -> R<()> {
        validate_quote_numbering(n)?;
        let last = self.last_quote_number()?;
        if n.next <= last {
            return Err(format!("The next quote number must be above {last}, the last one given."));
        }
        self.conn
            .execute("UPDATE quote_counter SET prefix=?1, digits=?2, next=?3, valid_days=?4 WHERE id=1", params![n.prefix.trim(), n.digits, n.next, n.valid_days])
            .map_err(e)?;
        Ok(())
    }

    pub fn quote(&self, id: Id) -> R<Quote> {
        let mut q = self
            .conn
            .query_row("SELECT id, client_id, contact_id, title, number, created_at, created_by, contract_id, project_id FROM quotes WHERE id=?1", [id], |r| {
                Ok(Quote {
                    id: r.get(0)?,
                    client_id: r.get(1)?,
                    contact_id: r.get(2)?,
                    title: r.get(3)?,
                    number: r.get(4)?,
                    created_at: r.get(5)?,
                    created_by: r.get(6)?,
                    contract_id: r.get(7)?,
                    project_id: r.get(8)?,
                    invoice_ids: vec![],
                    uses: vec![],
                    versions: vec![],
                })
            })
            .optional()
            .map_err(e)?
            .ok_or("That quote does not exist.")?;
        let mut st = self.conn.prepare("SELECT * FROM quote_versions WHERE quote_id=?1 ORDER BY version").map_err(e)?;
        q.versions = st.query_map([id], version_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        let mut ls = self.conn.prepare("SELECT * FROM quote_lines WHERE version_id=?1 ORDER BY position, id").map_err(e)?;
        for v in q.versions.iter_mut() {
            v.lines = ls.query_map([v.id], line_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            if v.state == QuoteState::Draft {
                // A draft is priced at the client's tax rate today; a sent one keeps its own.
                let region = self.client_tax_region(q.client_id)?;
                v.tax_region = region.as_ref().map(|r| r.name.clone()).unwrap_or_default();
                v.tax_rate_ppm = region.map(|r| r.rate_ppm);
            }
        }
        if q.versions.is_empty() {
            return Err("That quote has no version.".into());
        }
        let mut inv = self.conn.prepare("SELECT id FROM invoices WHERE quote_id=?1 ORDER BY id").map_err(e)?;
        q.invoice_ids = inv.query_map([id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        let mut us = self
            .conn
            .prepare(
                "SELECT u.quote_line_id, u.kind, COALESCE(u.project_id, u.contract_id, u.invoice_id) FROM quote_line_uses u
                 JOIN quote_lines l ON l.id = u.quote_line_id JOIN quote_versions v ON v.id = l.version_id WHERE v.quote_id=?1 ORDER BY l.position, l.id",
            )
            .map_err(e)?;
        q.uses = us
            .query_map([id], |r| {
                let kind: String = r.get(1)?;
                Ok(QuoteUse { line_id: r.get(0)?, target: match kind.as_str() { "project" => QuoteTarget::Project, "contract" => QuoteTarget::Contract, _ => QuoteTarget::Invoice }, target_id: r.get(2)? })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(q)
    }

    /// Quotes, newest first, optionally for one client.
    pub fn quotes(&self, client_id: Option<Id>) -> R<Vec<QuoteListRow>> {
        let ids: Vec<(Id, String)> = {
            let mut st = self
                .conn
                .prepare("SELECT q.id, c.name FROM quotes q JOIN clients c ON c.id = q.client_id WHERE ?1 IS NULL OR q.client_id = ?1 ORDER BY q.created_at DESC, q.id DESC")
                .map_err(e)?;
            let v = st.query_map([client_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        ids.into_iter().map(|(id, client)| Ok(QuoteListRow { quote: self.quote(id)?, client })).collect()
    }

    /// A new quote (version 1, a draft) or the newest draft of one changed. Lines are checked
    /// against the catalog first.
    pub fn save_quote(&mut self, form: &QuoteForm, by: Option<Id>, now: Ts) -> R<Id> {
        validate_quote_head(&form.title, &form.notes)?;
        let lines = quote_lines_from_form(&form.lines, &self.charge_items()?, &self.services()?)?;
        let today = self.today(now)?;
        let valid_until = match form.valid_until.trim() {
            "" => date_text(quote_valid_until(today, self.quote_numbering()?.valid_days)),
            t => date_text(parse_date(t)?),
        };
        if let Some(c) = form.contact_id {
            if !self.contacts(form.client_id)?.iter().any(|x| x.id == c) {
                return Err("That contact is not one of the client's.".into());
            }
        }
        match form.id {
            None => {
                self.client(form.client_id)?;
                if valid_until < date_text(today) {
                    return Err("The valid-until date is in the past.".into());
                }
                let tx = self.conn.transaction().map_err(e)?;
                tx.execute(
                    "INSERT INTO quotes(client_id, contact_id, title, created_at, created_by) VALUES (?1,?2,?3,?4,?5)",
                    params![form.client_id, form.contact_id, form.title.trim(), now, by],
                )
                .map_err(e)?;
                let id = tx.last_insert_rowid();
                tx.execute("INSERT INTO quote_versions(quote_id, version, valid_until, notes, created_at) VALUES (?1,1,?2,?3,?4)", params![id, valid_until, form.notes.trim(), now]).map_err(e)?;
                put_lines(&tx, tx.last_insert_rowid(), &lines)?;
                tx.commit().map_err(e)?;
                Ok(id)
            }
            Some(id) => {
                let q = self.quote(id)?;
                let v = q.newest();
                quote_may(v.state, QuoteAct::Edit)?;
                if form.client_id != q.client_id {
                    return Err("A quote stays with its client; start a new quote for another client.".into());
                }
                if valid_until < date_text(today) {
                    return Err("The valid-until date is in the past.".into());
                }
                let tx = self.conn.transaction().map_err(e)?;
                tx.execute("UPDATE quotes SET contact_id=?2, title=?3 WHERE id=?1", params![id, form.contact_id, form.title.trim()]).map_err(e)?;
                tx.execute("UPDATE quote_versions SET valid_until=?2, notes=?3 WHERE id=?1", params![v.id, valid_until, form.notes.trim()]).map_err(e)?;
                put_lines(&tx, v.id, &lines)?;
                tx.commit().map_err(e)?;
                Ok(id)
            }
        }
    }

    /// Marks the newest version sent: it is frozen with today's tax rate, and the quote takes
    /// the next number the first time. Sending again a version already sent changes nothing.
    pub fn mark_quote_sent(&mut self, id: Id, by: Option<Id>, now: Ts) -> R<QuoteVersion> {
        let q = self.quote(id)?;
        let v = q.newest().clone();
        let today = self.today(now)?;
        let shown = quote_state(v.state, parse_date(&v.valid_until)?, today);
        quote_may(shown, QuoteAct::Send)?;
        if v.state == QuoteState::Sent {
            return Ok(v);
        }
        if v.lines.is_empty() {
            return Err("Add at least one line before sending the quote.".into());
        }
        if v.valid_until < date_text(today) {
            return Err("The valid-until date has passed. Choose a later date before sending.".into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        if q.number.is_none() {
            let (n, digits, prefix): (i64, i64, String) = tx.query_row("SELECT next, digits, prefix FROM quote_counter WHERE id=1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?;
            let number = quote_number(&QuoteNumbering { prefix, digits: digits as u32, next: n, valid_days: 30 }, n);
            tx.execute("UPDATE quote_counter SET last_issued=?1, next=?1 + 1 WHERE id=1", [n]).map_err(e)?;
            tx.execute("UPDATE quotes SET number=?2 WHERE id=?1", params![id, number]).map_err(e)?;
        }
        tx.execute(
            "UPDATE quote_versions SET tax_region=?2, tax_rate_ppm=?3 WHERE id=?1",
            params![v.id, v.tax_region, v.tax_rate_ppm],
        )
        .map_err(e)?;
        tx.execute("UPDATE quote_versions SET state='sent', sent_at=?2, sent_by=?3 WHERE id=?1", params![v.id, now, by]).map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(self.quote(id)?.newest().clone())
    }

    /// The client's answer, recorded by staff: on the newest version, once it is sent and before
    /// it expires (a decline is taken after expiry too).
    pub fn record_quote_answer(&mut self, id: Id, accepted: bool, client_person: &str, note: &str, by: Option<Id>, now: Ts) -> R<()> {
        let q = self.quote(id)?;
        let v = q.newest();
        let shown = quote_state(v.state, parse_date(&v.valid_until)?, self.today(now)?);
        let act = if accepted { QuoteAct::Accept } else { QuoteAct::Decline };
        quote_may(shown, act)?;
        if client_person.trim().is_empty() {
            return Err("Say who answered for the client (the person who accepted or declined).".into());
        }
        if client_person.chars().count() > 120 || note.chars().count() > 1000 {
            return Err("Keep the name under 120 characters and the note under 1000.".into());
        }
        self.conn
            .execute(
                "UPDATE quote_versions SET state=?2, answered_at=?3, answered_by=?4, client_person=?5, answer_note=?6 WHERE id=?1",
                params![v.id, if accepted { "accepted" } else { "declined" }, now, by, client_person.trim(), note.trim()],
            )
            .map_err(e)?;
        Ok(())
    }

    /// A new draft version with a copy of the newest version's lines, valid for the default days
    /// from today.
    pub fn new_quote_version(&mut self, id: Id, now: Ts) -> R<i64> {
        let q = self.quote(id)?;
        let v = q.newest();
        let shown = quote_state(v.state, parse_date(&v.valid_until)?, self.today(now)?);
        quote_may(shown, QuoteAct::NewVersion)?;
        let valid_until = date_text(quote_valid_until(self.today(now)?, self.quote_numbering()?.valid_days));
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("INSERT INTO quote_versions(quote_id, version, valid_until, notes, created_at) VALUES (?1,?2,?3,?4,?5)", params![id, v.version + 1, valid_until, v.notes, now]).map_err(e)?;
        put_lines(&tx, tx.last_insert_rowid(), &v.lines)?;
        tx.commit().map_err(e)?;
        Ok(v.version + 1)
    }

    /// Throws away the newest draft: a later version goes back to the one before; a quote never
    /// sent goes altogether. Returns true when the whole quote went.
    pub fn discard_quote_draft(&mut self, id: Id) -> R<bool> {
        let q = self.quote(id)?;
        let v = q.newest();
        if v.state != QuoteState::Draft {
            return Err("Only a draft is thrown away; a sent quote is kept.".into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("DELETE FROM quote_lines WHERE version_id=?1", [v.id]).map_err(e)?;
        tx.execute("DELETE FROM quote_versions WHERE id=?1", [v.id]).map_err(e)?;
        let gone = q.versions.len() == 1;
        if gone {
            tx.execute("DELETE FROM quotes WHERE id=?1", [id]).map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(gone)
    }

    fn accepted_version(&self, id: Id) -> R<(Quote, QuoteVersion)> {
        let q = self.quote(id)?;
        let v = q.newest().clone();
        quote_may(v.state, QuoteAct::Convert)?;
        Ok((q, v))
    }

    /// Marks lines as used by a project, contract or invoice (each line once; the table refuses a
    /// second use).
    pub(crate) fn use_quote_lines(tx: &Transaction, lines: &[QuoteLine], target: QuoteTarget, target_id: Id, now: Ts) -> R<()> {
        let (kind, col) = match target {
            QuoteTarget::Project => ("project", "project_id"),
            QuoteTarget::Contract => ("contract", "contract_id"),
            QuoteTarget::Invoice => ("invoice", "invoice_id"),
        };
        for l in lines {
            tx.execute(&format!("INSERT INTO quote_line_uses(quote_line_id, kind, {col}, used_at) VALUES (?1,?2,?3,?4)"), params![l.id, kind, target_id, now]).map_err(e)?;
        }
        Ok(())
    }

    /// The lines an accepted quote still has for a target, with the sentence when there are none.
    pub(crate) fn quote_lines_for(&self, q: &Quote, v: &QuoteVersion, target: QuoteTarget, chosen: &[Id]) -> R<Vec<QuoteLine>> {
        let lines = quote_pick_lines(&v.lines, &q.uses, target, chosen)?;
        if lines.is_empty() {
            let word = quote_target_word(target);
            let any_fit = v.lines.iter().any(|l| match target {
                QuoteTarget::Contract => l.kind().monthly(),
                _ => !l.kind().monthly(),
            });
            return Err(if !any_fit {
                match target {
                    QuoteTarget::Contract => "The quote has no services, so there is no contract to make.".to_string(),
                    _ => format!("The quote has only services: make a contract from it instead of a {word}."),
                }
            } else {
                format!("Every line that could go onto a {word} is already used by another conversion of this quote. Undo one first.")
            });
        }
        Ok(lines)
    }

    /// The accepted quote's unused services as a new contract for the client, starting `start_on`.
    pub fn quote_to_contract(&mut self, id: Id, start_on: &str, now: Ts) -> R<Id> {
        let (q, v) = self.accepted_version(id)?;
        if q.contract_id.is_some() {
            return Err("This quote already made a contract.".into());
        }
        let picked = self.quote_lines_for(&q, &v, QuoteTarget::Contract, &[])?;
        let lines = quote_contract_lines(&picked, &self.services()?)?;
        let start = parse_date(start_on)?;
        let name = format!("{} ({})", q.title, q.reference());
        let name: String = name.chars().take(80).collect();
        let c = Contract { id: 0, client_id: q.client_id, name, start_on: date_text(start), end_on: None, currency: CURRENCY.into(), lines };
        let cid = self.add_contract(&c, now)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE contracts SET from_quote_id=?2 WHERE id=?1", params![cid, id]).map_err(e)?;
        tx.execute("UPDATE quotes SET contract_id=?2 WHERE id=?1", params![id, cid]).map_err(e)?;
        Desk::use_quote_lines(&tx, &picked, QuoteTarget::Contract, cid, now)?;
        tx.commit().map_err(e)?;
        Ok(cid)
    }

    /// A one-off draft invoice (not the client's invoice for the month) for the chosen unused
    /// products, labour and custom lines (`chosen` empty: all of them), at the tax rate the
    /// quote was sent with. A quote may make several, each for other lines.
    pub fn quote_to_invoice(&mut self, id: Id, chosen: &[Id], now: Ts) -> R<Id> {
        let (q, v) = self.accepted_version(id)?;
        let picked = self.quote_lines_for(&q, &v, QuoteTarget::Invoice, chosen)?;
        let lines = quote_invoice_lines(&picked, v.tax_rate_ppm);
        let today = date_text(self.today(now)?);
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO invoices(client_id, period_start, period_end, currency, tax_region, tax_rate_ppm, created_at, one_off, quote_id) VALUES (?1,?2,?2,?3,?4,?5,?6,1,?7)",
            params![q.client_id, today, CURRENCY, v.tax_region, v.tax_rate_ppm.unwrap_or(0), now, id],
        )
        .map_err(e)?;
        let inv = tx.last_insert_rowid();
        for l in &lines {
            crate::invoice::insert_line(&tx, inv, l)?;
        }
        Desk::use_quote_lines(&tx, &picked, QuoteTarget::Invoice, inv, now)?;
        tx.commit().map_err(e)?;
        Ok(inv)
    }

    /// Undoes one conversion while what it made is untouched, freeing its lines: a draft invoice
    /// is deleted; a contract no invoice or count has used is deleted; a planned project
    /// nobody has started (no ticket, no task moved, no milestone invoiced) is deleted.
    pub fn undo_quote_conversion(&mut self, quote_id: Id, target: QuoteTarget, target_id: Id) -> R<()> {
        let q = self.quote(quote_id)?;
        let made = match target {
            QuoteTarget::Contract => q.contract_id == Some(target_id),
            QuoteTarget::Project => q.project_id == Some(target_id),
            QuoteTarget::Invoice => q.invoice_ids.contains(&target_id),
        };
        if !made {
            return Err("That is not something this quote made.".into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        match target {
            QuoteTarget::Invoice => {
                let state: String = tx.query_row("SELECT state FROM invoices WHERE id=?1", [target_id], |r| r.get(0)).map_err(e)?;
                if state != "draft" {
                    return Err("The invoice is finalized, so it stays; issue a credit note instead.".into());
                }
                tx.execute("DELETE FROM quote_line_uses WHERE invoice_id=?1", [target_id]).map_err(e)?;
                let line_ids: Vec<Id> = {
                    let mut st = tx.prepare("SELECT id FROM invoice_lines WHERE invoice_id=?1").map_err(e)?;
                    let v = st.query_map([target_id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                    v
                };
                for l in line_ids {
                    crate::invoice::release_line(&tx, l)?;
                }
                tx.execute("DELETE FROM invoices WHERE id=?1 AND state='draft'", [target_id]).map_err(e)?;
            }
            QuoteTarget::Contract => {
                tx.execute("DELETE FROM quote_line_uses WHERE contract_id=?1", [target_id]).map_err(e)?;
                tx.execute("UPDATE quotes SET contract_id=NULL WHERE id=?1", [quote_id]).map_err(e)?;
                tx.execute("DELETE FROM contract_lines WHERE contract_id=?1", [target_id]).map_err(|_| "The contract has been billed or counted, so it stays: end it instead.".to_string())?;
                tx.execute("DELETE FROM contracts WHERE id=?1", [target_id]).map_err(|_| "The contract has been billed or counted, so it stays: end it instead.".to_string())?;
            }
            QuoteTarget::Project => {
                let untouched = |why: &str| -> R<()> { Err(format!("The project has been started ({why}), so it stays: cancel it instead.")) };
                let (status, started): (String, i64) = tx
                    .query_row(
                        "SELECT p.status, (SELECT COUNT(*) FROM project_tasks t JOIN project_phases f ON f.id = t.phase_id WHERE f.project_id = p.id AND (t.ticket_id IS NOT NULL OR t.status <> 'todo'))
                           + (SELECT COUNT(*) FROM project_phases f WHERE f.project_id = p.id AND (f.invoice_id IS NOT NULL OR f.completed <> 0)) FROM projects p WHERE p.id=?1",
                        [target_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .map_err(e)?;
                if status != "planned" {
                    return untouched("it is no longer planned");
                }
                if started > 0 {
                    return untouched("a task or milestone has moved");
                }
                tx.execute("DELETE FROM quote_line_uses WHERE project_id=?1", [target_id]).map_err(e)?;
                tx.execute("UPDATE quotes SET project_id=NULL WHERE id=?1", [quote_id]).map_err(e)?;
                tx.execute("DELETE FROM project_tasks WHERE phase_id IN (SELECT id FROM project_phases WHERE project_id=?1)", [target_id]).map_err(e)?;
                tx.execute("DELETE FROM project_phases WHERE project_id=?1", [target_id]).map_err(e)?;
                tx.execute("DELETE FROM projects WHERE id=?1", [target_id]).map_err(e)?;
            }
        }
        tx.commit().map_err(e)
    }

    /// Whether a contract or planned project a quote made can still be undone (nothing billed,
    /// counted, started or moved).
    pub fn conversion_untouched(&self, target: QuoteTarget, id: Id) -> bool {
        match target {
            QuoteTarget::Contract => self
                .conn
                .query_row(
                    "SELECT (SELECT COUNT(*) FROM invoice_lines il JOIN contract_lines cl ON cl.id = il.contract_line_id WHERE cl.contract_id = ?1)
                          + (SELECT COUNT(*) FROM usage_counts u JOIN contract_lines cl ON cl.id = u.contract_line_id WHERE cl.contract_id = ?1)",
                    [id],
                    |r| r.get::<_, i64>(0),
                )
                .map(|n| n == 0)
                .unwrap_or(false),
            QuoteTarget::Project => self
                .conn
                .query_row(
                    "SELECT p.status = 'planned' AND (SELECT COUNT(*) FROM project_tasks t JOIN project_phases f ON f.id = t.phase_id WHERE f.project_id = p.id AND (t.ticket_id IS NOT NULL OR t.status <> 'todo'))
                           + (SELECT COUNT(*) FROM project_phases f WHERE f.project_id = p.id AND (f.invoice_id IS NOT NULL OR f.completed <> 0)) = 0 FROM projects p WHERE p.id = ?1",
                    [id],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap_or(false),
            QuoteTarget::Invoice => false,
        }
    }

    /// What the quote asked for and what was billed of it, both before tax (#75). Quoted: its
    /// one-off lines, and its monthly lines for each month its contract has billed so far. Billed:
    /// see `quote_billed_parts`.
    pub fn quote_quoted_billed(&self, quote_id: Id) -> R<(Cents, Cents)> {
        let q = self.quote(quote_id)?;
        let t = quote_totals(&q.newest().lines, None);
        let months: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(DISTINCT m.month_start) FROM invoice_months m JOIN invoice_lines l ON l.id = m.invoice_line_id JOIN invoices i ON i.id = l.invoice_id
                 WHERE i.state = 'finalized' AND m.contract_line_id IN (SELECT cl.id FROM contract_lines cl JOIN contracts c ON c.id = cl.contract_id WHERE c.from_quote_id = ?1)",
                [quote_id],
                |r| r.get(0),
            )
            .map_err(e)?;
        Ok((t.one_off + t.monthly * months, self.quote_billed_parts(quote_id)?.total()))
    }

    /// What finalized invoices billed of a quote, before tax (#75): lines of the invoices made
    /// from it; the invoiced amounts of the contract made from it; its project's milestone
    /// invoices; and the invoiced time (a line's share by the minutes worked on the project's
    /// tickets) and charges on those tickets. Drafts bill nothing.
    pub fn quote_billed_parts(&self, quote_id: Id) -> R<QuoteBilled> {
        let sum = |sql: &str| -> R<Cents> { self.conn.query_row(sql, [quote_id], |r| r.get(0)).map_err(e) };
        let contract_lines = "SELECT cl.id FROM contract_lines cl JOIN contracts c ON c.id = cl.contract_id WHERE c.from_quote_id = ?1";
        let tickets = "SELECT k.ticket_id FROM project_tasks k JOIN project_phases f ON f.id = k.phase_id JOIN projects p ON p.id = f.project_id WHERE p.quote_id = ?1 AND k.ticket_id IS NOT NULL";
        let invoices = sum("SELECT COALESCE(SUM(l.amount), 0) FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE i.state = 'finalized' AND i.quote_id = ?1")?;
        let milestones = sum(
            "SELECT COALESCE(SUM(l.amount), 0) FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id
             WHERE i.state = 'finalized' AND i.id IN (SELECT f.invoice_id FROM project_phases f JOIN projects p ON p.id = f.project_id WHERE p.quote_id = ?1 AND f.invoice_id IS NOT NULL)",
        )?;
        let contract = sum(&format!("SELECT COALESCE(SUM(l.amount), 0) FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE i.state = 'finalized' AND l.contract_line_id IN ({contract_lines})"))?;
        let charges = sum(&format!(
            "SELECT COALESCE(SUM(l.amount), 0) FROM invoice_charges ic JOIN charges c ON c.id = ic.charge_id JOIN invoice_lines l ON l.id = ic.invoice_line_id JOIN invoices i ON i.id = l.invoice_id
             WHERE i.state = 'finalized' AND l.contract_line_id IS NULL AND c.ticket_id IN ({tickets})"
        ))?;
        // Time: a line may bill several tickets; the project's share is by seconds worked.
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT l.id, l.amount, MAX(x.ended_at - x.started_at, 0), x.ticket_id IN ({tickets})
                 FROM invoice_time b JOIN invoice_lines l ON l.id = b.invoice_line_id JOIN invoices i ON i.id = l.invoice_id AND i.state = 'finalized'
                 JOIN time_entries x ON x.id = b.time_entry_id
                 WHERE (l.contract_line_id IS NULL OR l.contract_line_id NOT IN ({contract_lines}))
                   AND l.id IN (SELECT b2.invoice_line_id FROM invoice_time b2 JOIN time_entries x2 ON x2.id = b2.time_entry_id WHERE x2.ticket_id IN ({tickets}))"
            ))
            .map_err(e)?;
        let rows = st
            .query_map([quote_id], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Cents>(1)?, r.get::<_, i64>(2)?, r.get::<_, bool>(3)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut by_line: std::collections::BTreeMap<Id, (Cents, i64, i64)> = Default::default();
        for (line, amount, secs, mine) in rows {
            let x = by_line.entry(line).or_insert((amount, 0, 0));
            x.1 += secs;
            if mine {
                x.2 += secs;
            }
        }
        let time = by_line.values().map(|&(amount, all, mine)| if all > 0 { (amount as i128 * mine as i128 / all as i128) as Cents } else { 0 }).sum();
        Ok(QuoteBilled { invoices, contract, milestones, time, charges })
    }

    /// The quote a one-off invoice came from: (quote id, reference).
    pub fn invoice_quote(&self, invoice_id: Id) -> R<Option<(Id, String)>> {
        let qid: Option<Option<Id>> = self.conn.query_row("SELECT quote_id FROM invoices WHERE id=?1", [invoice_id], |r| r.get(0)).optional().map_err(e)?;
        match qid.flatten() {
            Some(q) => {
                let quote = self.quote(q)?;
                Ok(Some((q, quote.reference())))
            }
            None => Ok(None),
        }
    }

    /// The sent version an email carries: (quote, that version).
    pub fn quote_version(&self, version_id: Id) -> R<(Quote, QuoteVersion)> {
        let qid: Id = self.conn.query_row("SELECT quote_id FROM quote_versions WHERE id=?1", [version_id], |r| r.get(0)).optional().map_err(e)?.ok_or("That quote version does not exist.")?;
        let q = self.quote(qid)?;
        let v = q.versions.iter().find(|v| v.id == version_id).cloned().ok_or("That quote version does not exist.")?;
        Ok((q, v))
    }
}

/// Layout 56 (#90): a milestone keeps the non-taxable part of its quote's lines apart
/// (`project_phases.milestone_exempt`). Quote-made milestones not yet invoiced and still exactly the
/// lines' total before tax get the part from the lines they used; others stay 0 (all taxable).
pub(crate) fn layout56(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE project_phases ADD COLUMN milestone_exempt INTEGER NOT NULL DEFAULT 0 CHECK (milestone_exempt >= 0 AND milestone_exempt <= milestone);")?;
    let phases: Vec<(Id, Id, Cents)> = {
        let mut st = tx.prepare("SELECT f.id, p.id, f.milestone FROM project_phases f JOIN projects p ON p.id = f.project_id WHERE p.quote_id IS NOT NULL AND p.billing = 'fixed_fee' AND f.name = 'Delivery' AND f.invoice_id IS NULL")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
        v
    };
    for (phase_id, pid, milestone) in phases {
        let lines: Vec<QuoteLine> = {
            let mut st = tx.prepare(
                "SELECT l.id, l.kind, l.item_id, l.description, l.quantity, l.unit_price, l.unit_cost, l.taxable
                 FROM quote_line_uses u JOIN quote_lines l ON l.id = u.quote_line_id WHERE u.kind = 'project' AND u.project_id = ?1 ORDER BY l.position",
            )?;
            let v = st
                .query_map([pid], |r| {
                    Ok(QuoteLine { id: r.get(0)?, kind: QuoteLineKind::from_key(&r.get::<_, String>(1)?), item_id: r.get(2)?, description: r.get(3)?, quantity: r.get(4)?, unit_price: r.get(5)?, unit_cost: r.get(6)?, taxable: r.get(7)? })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            v
        };
        if !lines.is_empty() && quote_lines_value(&lines) == milestone {
            tx.execute("UPDATE project_phases SET milestone_exempt = ?2 WHERE id = ?1", params![phase_id, quote_lines_exempt_value(&lines)])?;
        }
    }
    Ok(())
}

/// Layout 55 (#75): a fixed-fee milestone made from a quote is the lines' total before tax (tax
/// is added when it is invoiced). Milestones an older file made with the tax included are
/// recalculated when nothing has been invoiced for them yet and their amount is still exactly
/// what the rule then gave (a milestone someone set by hand is left alone); one already invoiced
/// stays as it is, and the project says so. No schema changes: the amount of an unbilled phase
/// may be set, and a project's description is text.
pub(crate) fn layout55(tx: &Transaction) -> rusqlite::Result<()> {
    let projects: Vec<(Id, String)> = {
        let mut st = tx.prepare("SELECT id, description FROM projects WHERE quote_id IS NOT NULL AND billing = 'fixed_fee' ORDER BY id")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        v
    };
    for (pid, description) in projects {
        let phase: Option<(Id, Cents, Option<Id>)> = tx
            .query_row("SELECT id, milestone, invoice_id FROM project_phases WHERE project_id = ?1 AND name = 'Delivery' ORDER BY position LIMIT 1", [pid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((phase_id, milestone, invoice_id)) = phase else { continue };
        let (lines, rate): (Vec<QuoteLine>, Option<i64>) = {
            let mut st = tx.prepare(
                "SELECT l.id, l.kind, l.item_id, l.description, l.quantity, l.unit_price, l.unit_cost, l.taxable, v.tax_rate_ppm
                 FROM quote_line_uses u JOIN quote_lines l ON l.id = u.quote_line_id JOIN quote_versions v ON v.id = l.version_id
                 WHERE u.kind = 'project' AND u.project_id = ?1 ORDER BY l.position",
            )?;
            let rows = st
                .query_map([pid], |r| {
                    Ok((
                        QuoteLine {
                            id: r.get(0)?,
                            kind: QuoteLineKind::from_key(&r.get::<_, String>(1)?),
                            item_id: r.get(2)?,
                            description: r.get(3)?,
                            quantity: r.get(4)?,
                            unit_price: r.get(5)?,
                            unit_cost: r.get(6)?,
                            taxable: r.get(7)?,
                        },
                        r.get::<_, Option<i64>>(8)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let rate = rows.first().and_then(|x| x.1);
            (rows.into_iter().map(|x| x.0).collect(), rate)
        };
        let (pretax, with_tax) = (quote_lines_value(&lines), quote_lines_value_with_tax(&lines, rate));
        if lines.is_empty() || pretax == with_tax || milestone != with_tax {
            continue;
        }
        let note = if invoice_id.is_none() {
            tx.execute("UPDATE project_phases SET milestone = ?2 WHERE id = ?1", params![phase_id, pretax])?;
            format!("The Delivery milestone was {} with tax included; it is now {} before tax, and tax is added when it is invoiced.", fmt_money(with_tax), fmt_money(pretax))
        } else {
            format!("The Delivery milestone ({}, tax included) was already invoiced, so it stays as it was.", fmt_money(with_tax))
        };
        let description = if description.trim().is_empty() { note } else { format!("{description} {note}") };
        tx.execute("UPDATE projects SET description = ?2 WHERE id = ?1", params![pid, description])?;
    }
    Ok(())
}
