//! Accounting export (#27). Layout 40: account codes (history kept: the newest row per key is
//! the code), export batches (append-only) with the records each took and the codes it used.
//! Rules: `psa_core::accounting`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};
use std::collections::HashMap;

pub(crate) fn layout40(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE account_codes (
  id INTEGER PRIMARY KEY,
  code_for TEXT NOT NULL,
  code TEXT NOT NULL,
  set_by INTEGER REFERENCES techs(id),
  set_at INTEGER NOT NULL
);
CREATE INDEX account_codes_key ON account_codes(code_for, id);
CREATE TRIGGER account_codes_no_update BEFORE UPDATE ON account_codes BEGIN SELECT RAISE(ABORT, 'account codes keep their history'); END;
CREATE TRIGGER account_codes_no_delete BEFORE DELETE ON account_codes BEGIN SELECT RAISE(ABORT, 'account codes keep their history'); END;
CREATE TABLE export_batches (
  id INTEGER PRIMARY KEY,
  from_day TEXT NOT NULL,
  to_day TEXT NOT NULL,
  only_new INTEGER NOT NULL,
  made_by INTEGER REFERENCES techs(id),
  made_at INTEGER NOT NULL,
  invoices INTEGER NOT NULL,
  invoiced INTEGER NOT NULL,
  tax INTEGER NOT NULL,
  credit_notes INTEGER NOT NULL,
  credited INTEGER NOT NULL,
  payments INTEGER NOT NULL,
  received INTEGER NOT NULL
);
CREATE TABLE export_batch_docs (
  batch_id INTEGER NOT NULL REFERENCES export_batches(id),
  doc TEXT NOT NULL CHECK (doc IN ('invoice','credit_note','payment')),
  doc_id INTEGER NOT NULL,
  PRIMARY KEY (batch_id, doc, doc_id)
);
CREATE INDEX export_batch_docs_doc ON export_batch_docs(doc, doc_id);
CREATE TABLE export_batch_codes (
  batch_id INTEGER NOT NULL REFERENCES export_batches(id),
  code_for TEXT NOT NULL,
  code TEXT NOT NULL,
  PRIMARY KEY (batch_id, code_for)
);
CREATE TRIGGER export_batches_no_update BEFORE UPDATE ON export_batches BEGIN SELECT RAISE(ABORT, 'an export batch never changes'); END;
CREATE TRIGGER export_batches_no_delete BEFORE DELETE ON export_batches BEGIN SELECT RAISE(ABORT, 'an export batch never changes'); END;
CREATE TRIGGER export_batch_docs_no_update BEFORE UPDATE ON export_batch_docs BEGIN SELECT RAISE(ABORT, 'an export batch never changes'); END;
CREATE TRIGGER export_batch_docs_no_delete BEFORE DELETE ON export_batch_docs BEGIN SELECT RAISE(ABORT, 'an export batch never changes'); END;
CREATE TRIGGER export_batch_codes_no_update BEFORE UPDATE ON export_batch_codes BEGIN SELECT RAISE(ABORT, 'an export batch never changes'); END;
CREATE TRIGGER export_batch_codes_no_delete BEFORE DELETE ON export_batch_codes BEGIN SELECT RAISE(ABORT, 'an export batch never changes'); END;
"#,
    )?;
    crate::charges::grant_perms(tx, &[(2, Permission::Do(Action::ExportAccounts)), (4, Permission::Do(Action::ExportAccounts))])
}

fn code_for_of(item: crate::LineItemRef) -> CodeFor {
    match item {
        crate::LineItemRef::Service(i) => CodeFor::Service(i),
        crate::LineItemRef::ChargeItem(i) => CodeFor::ChargeItem(i),
        crate::LineItemRef::Other => CodeFor::OtherLines,
    }
}

impl Desk {
    /// The code for each key now (keys with a blank newest row are left out).
    pub fn account_codes(&self) -> R<HashMap<CodeFor, String>> {
        let mut st = self.conn.prepare("SELECT code_for, code FROM account_codes a WHERE id = (SELECT MAX(id) FROM account_codes b WHERE b.code_for = a.code_for)").map_err(e)?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows.into_iter().filter(|(_, c)| !c.is_empty()).filter_map(|(k, c)| CodeFor::from_key(&k).map(|k| (k, c))).collect())
    }

    /// Every code row for the screen: the fixed ones, then services, then charge items.
    pub fn code_rows(&self, when: &dyn Fn(Ts) -> String) -> R<Vec<CodeRow>> {
        let mut st = self
            .conn
            .prepare("SELECT a.code_for, a.code, u.name, a.set_at FROM account_codes a LEFT JOIN techs u ON u.id = a.set_by WHERE a.id = (SELECT MAX(id) FROM account_codes b WHERE b.code_for = a.code_for)")
            .map_err(e)?;
        let set: HashMap<String, (String, Option<String>, Ts)> = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Ts>(3)?))))
            .map_err(e)?
            .collect::<Result<_, _>>()
            .map_err(e)?;
        let row = |key: CodeFor, group: &str, name: String, retired: bool| {
            let k = key.key();
            let (code, said) = match set.get(&k) {
                Some((c, by, at)) => (c.clone(), format!("Set by {}, {}", by.clone().unwrap_or_else(|| "the system".into()), when(*at))),
                None => (String::new(), String::new()),
            };
            CodeRow { key: k, group: group.into(), name, code, said, retired }
        };
        let mut v: Vec<CodeRow> = CodeFor::FIXED.iter().map(|f| row(*f, "Fixed", f.fixed_label().into(), false)).collect();
        v.extend(self.services()?.into_iter().map(|s| row(CodeFor::Service(s.id), "Service", s.name, s.retired)));
        v.extend(self.charge_items()?.into_iter().map(|c| row(CodeFor::ChargeItem(c.id), "Charge item", c.name, c.retired)));
        Ok(v)
    }

    pub fn set_account_code(&mut self, key: &str, code: &str, by: Option<Id>, now: Ts) -> R<()> {
        let k = CodeFor::from_key(key).ok_or("PSA has no account code by that name.")?;
        let code = account_code(code)?;
        match k {
            CodeFor::Service(i) if !self.services()?.iter().any(|s| s.id == i) => return Err("That service does not exist.".into()),
            CodeFor::ChargeItem(i) if !self.charge_items()?.iter().any(|s| s.id == i) => return Err("That charge item does not exist.".into()),
            _ => {}
        }
        self.conn.execute("INSERT INTO account_codes(code_for, code, set_by, set_at) VALUES (?1,?2,?3,?4)", params![k.key(), code, by, now]).map_err(e)?;
        Ok(())
    }

    /// What a batch over the range would take (inclusive days); with `only_new`, records no
    /// earlier batch took.
    pub fn export_set(&self, from: NaiveDate, to: NaiveDate, only_new: bool) -> R<ExportSet> {
        let (f, t) = (date_text(from), date_text(to));
        let fresh = |doc: &str| if only_new { format!("AND NOT EXISTS (SELECT 1 FROM export_batch_docs x WHERE x.doc = '{doc}' AND x.doc_id = d.id)") } else { String::new() };
        let ids = |sql: String| -> R<Vec<Id>> {
            let mut st = self.conn.prepare(&sql).map_err(e)?;
            let v = st.query_map(params![f, t], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            Ok(v)
        };
        let inv = ids(format!("SELECT d.id FROM invoices d WHERE d.state = 'finalized' AND d.issued_on >= ?1 AND d.issued_on <= ?2 {} ORDER BY d.issued_on, d.number", fresh("invoice")))?;
        let cn = ids(format!("SELECT d.id FROM credit_notes d WHERE d.issued_on >= ?1 AND d.issued_on <= ?2 {} ORDER BY d.issued_on, d.number", fresh("credit_note")))?;
        let pay = ids(format!("SELECT d.id FROM payments d WHERE d.received_on >= ?1 AND d.received_on <= ?2 {} ORDER BY d.received_on, d.id", fresh("payment")))?;
        self.export_docs(&inv, &cn, &pay, (from, to))
    }

    fn export_docs(&self, inv: &[Id], cn: &[Id], pay: &[Id], range: (NaiveDate, NaiveDate)) -> R<ExportSet> {
        // Lines of the range's invoices with what they bill (the same reading as the revenue report).
        let lines = self.line_items(range.0, range.1)?;
        let mut by_inv: HashMap<Id, Vec<ExLine>> = HashMap::new();
        for l in lines {
            by_inv.entry(l.invoice_id).or_default().push(ExLine { description: l.description, code_for: code_for_of(l.item), item_name: l.item_name, amount: l.amount, tax: l.tax });
        }
        let mut set = ExportSet::default();
        for id in inv {
            let (number, client_id, client, issued_on): (String, Id, String, String) = self
                .conn
                .query_row("SELECT i.number, i.client_id, c.name, i.issued_on FROM invoices i JOIN clients c ON c.id = i.client_id WHERE i.id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(e)?;
            set.invoices.push(ExInvoice { id: *id, number, client_id, client, issued_on, lines: by_inv.remove(id).unwrap_or_default() });
        }
        for id in cn {
            set.credits.push(
                self.conn
                    .query_row(
                        "SELECT n.id, n.number, n.client_id, c.name, i.number, n.issued_on, n.amount, n.reason FROM credit_notes n JOIN clients c ON c.id = n.client_id JOIN invoices i ON i.id = n.invoice_id WHERE n.id = ?1",
                        [id],
                        |r| Ok(ExCredit { id: r.get(0)?, number: r.get(1)?, client_id: r.get(2)?, client: r.get(3)?, invoice: r.get(4)?, issued_on: r.get(5)?, amount: r.get(6)?, reason: r.get(7)? }),
                    )
                    .map_err(e)?,
            );
        }
        for id in pay {
            let (pid, client_id, client, received_on, amount, method, reference): (Id, Id, String, String, Cents, String, String) = self
                .conn
                .query_row("SELECT p.id, p.client_id, c.name, p.received_on, p.amount, p.method, p.reference FROM payments p JOIN clients c ON c.id = p.client_id WHERE p.id = ?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
                })
                .map_err(e)?;
            let method = PaymentMethod::from_key(&method).map(|m| m.label().to_string()).unwrap_or(method);
            set.payments.push(ExPayment { id: pid, client_id, client, received_on, amount, method, reference });
        }
        Ok(set)
    }

    /// Makes a batch: refused while a code is missing or there is nothing to export.
    pub fn make_export_batch(&mut self, from: NaiveDate, to: NaiveDate, only_new: bool, by: Option<Id>, now: Ts) -> R<Id> {
        let set = self.export_set(from, to, only_new)?;
        if set.is_empty() {
            return Err(if only_new { "Nothing to export: every invoice, credit note and payment in that range is in an earlier batch." } else { "Nothing to export in that range." }.into());
        }
        let codes = self.account_codes()?;
        let missing = set.missing_codes(&|c| codes.get(&c).cloned());
        if !missing.is_empty() {
            return Err(format!("Give these an account code first (Accounting, Account codes): {}.", missing.join(", ")));
        }
        let t = set.totals();
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO export_batches(from_day, to_day, only_new, made_by, made_at, invoices, invoiced, tax, credit_notes, credited, payments, received) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![date_text(from), date_text(to), only_new, by, now, t.invoices, t.invoiced, t.tax, t.credit_notes, t.credited, t.payments, t.received],
        )
        .map_err(e)?;
        let id = tx.last_insert_rowid();
        for (doc, ids) in [("invoice", set.invoices.iter().map(|x| x.id).collect::<Vec<_>>()), ("credit_note", set.credits.iter().map(|x| x.id).collect()), ("payment", set.payments.iter().map(|x| x.id).collect())] {
            for d in ids {
                tx.execute("INSERT INTO export_batch_docs(batch_id, doc, doc_id) VALUES (?1,?2,?3)", params![id, doc, d]).map_err(e)?;
            }
        }
        for (k, c) in &codes {
            tx.execute("INSERT INTO export_batch_codes(batch_id, code_for, code) VALUES (?1,?2,?3)", params![id, k.key(), c]).map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(id)
    }

    pub fn export_batches(&self) -> R<Vec<ExportBatch>> {
        let mut st = self
            .conn
            .prepare("SELECT b.id, b.from_day, b.to_day, b.only_new, b.made_at, u.name, b.invoices, b.invoiced, b.tax, b.credit_notes, b.credited, b.payments, b.received FROM export_batches b LEFT JOIN techs u ON u.id = b.made_by ORDER BY b.id DESC")
            .map_err(e)?;
        let v = st
            .query_map([], |r| {
                Ok(ExportBatch {
                    id: r.get(0)?,
                    from: r.get(1)?,
                    to: r.get(2)?,
                    only_new: r.get(3)?,
                    made_at: r.get(4)?,
                    made_by: r.get(5)?,
                    totals: ExportTotals { invoices: r.get(6)?, invoiced: r.get(7)?, tax: r.get(8)?, credit_notes: r.get(9)?, credited: r.get(10)?, payments: r.get(11)?, received: r.get(12)? },
                })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// A batch's records again (the same as when it was made) and the codes it used.
    pub fn export_batch(&self, id: Id) -> R<(ExportBatch, ExportSet, HashMap<CodeFor, String>)> {
        let b = self.export_batches()?.into_iter().find(|b| b.id == id).ok_or("That export batch does not exist.")?;
        let docs = |doc: &str| -> R<Vec<Id>> {
            let mut st = self.conn.prepare("SELECT doc_id FROM export_batch_docs WHERE batch_id = ?1 AND doc = ?2 ORDER BY doc_id").map_err(e)?;
            let v = st.query_map(params![id, doc], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            Ok(v)
        };
        // Keep the batch's order: by date then number, as when made.
        let mut inv = docs("invoice")?;
        inv.sort_by_key(|i| self.conn.query_row("SELECT issued_on || number FROM invoices WHERE id=?1", [i], |r| r.get::<_, String>(0)).unwrap_or_default());
        let mut cn = docs("credit_note")?;
        cn.sort_by_key(|i| self.conn.query_row("SELECT issued_on || number FROM credit_notes WHERE id=?1", [i], |r| r.get::<_, String>(0)).unwrap_or_default());
        let mut pay = docs("payment")?;
        pay.sort_by_key(|i| (self.conn.query_row("SELECT received_on FROM payments WHERE id=?1", [i], |r| r.get::<_, String>(0)).unwrap_or_default(), *i));
        let range = (parse_date(&b.from)?, parse_date(&b.to)?);
        let set = self.export_docs(&inv, &cn, &pay, range)?;
        let mut st = self.conn.prepare("SELECT code_for, code FROM export_batch_codes WHERE batch_id = ?1").map_err(e)?;
        let codes = st
            .query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?
            .into_iter()
            .filter_map(|(k, c)| CodeFor::from_key(&k).map(|k| (k, c)))
            .collect();
        Ok((b, set, codes))
    }

    /// The batch's clients as Nummly customers and its services and items as Nummly items.
    pub fn nummly_lists(&self, id: Id) -> R<(Vec<NummlyCustomer>, Vec<NummlyItem>)> {
        let (_, set, codes) = self.export_batch(id)?;
        let mut clients: Vec<Id> = set.invoices.iter().map(|i| i.client_id).chain(set.credits.iter().map(|c| c.client_id)).chain(set.payments.iter().map(|p| p.client_id)).collect();
        clients.sort();
        clients.dedup();
        let mut customers = vec![];
        for c in clients {
            let cl = self.client(c)?;
            let terms = self.client_terms(c)?;
            customers.push(NummlyCustomer { name: cl.name, email: terms.billing_email, phone: cl.phone, terms_days: self.terms_for(c)?, notes: "From PSA".into() });
        }
        customers.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        let mut used: Vec<CodeFor> = set.invoices.iter().flat_map(|i| i.lines.iter().map(|l| l.code_for)).filter(|c| !matches!(c, CodeFor::OtherLines)).collect();
        used.sort();
        used.dedup();
        let services = self.services()?;
        let items = self.charge_items()?;
        let mut out = vec![];
        for u in used {
            let code = codes.get(&u).cloned().unwrap_or_default();
            match u {
                CodeFor::Service(i) => {
                    if let Some(s) = services.iter().find(|s| s.id == i) {
                        out.push(NummlyItem { name: s.name.clone(), service: true, description: s.name.clone(), price: s.rate, income_account: code });
                    }
                }
                CodeFor::ChargeItem(i) => {
                    if let Some(c) = items.iter().find(|s| s.id == i) {
                        out.push(NummlyItem { name: c.name.clone(), service: matches!(c.unit, ChargeUnit::Hour), description: c.name.clone(), price: c.price, income_account: code });
                    }
                }
                _ => {}
            }
        }
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok((customers, out))
    }

    /// Is a record in a batch (for tests and the screen)?
    pub fn exported_in(&self, doc: ExportDoc, id: Id) -> R<Option<Id>> {
        self.conn.query_row("SELECT MIN(batch_id) FROM export_batch_docs WHERE doc = ?1 AND doc_id = ?2", params![doc.key(), id], |r| r.get(0)).optional().map(|x| x.flatten()).map_err(e)
    }
}
