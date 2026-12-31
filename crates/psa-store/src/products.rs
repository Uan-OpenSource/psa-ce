//! Products on contracts and invoices (#33). Layout 32: `contract_products` (never deleted; a
//! removed one is flagged because invoices point at it), `invoice_product_months` (a contract
//! product's month is billed at most once, locked with its invoice like `invoice_months`) and
//! `invoice_line_costs` (the unit cost behind a contract product's invoice line, for margin).
//! A product put on a draft is a billable charge (cost on the charge). Rules: `psa_core::products`.

use crate::charges::NewCharge;
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::collections::HashMap;

pub(crate) fn layout32(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE contract_products (
  id INTEGER PRIMARY KEY,
  contract_id INTEGER NOT NULL REFERENCES contracts(id),
  item_id INTEGER NOT NULL REFERENCES charge_items(id),
  description TEXT NOT NULL DEFAULT '',
  quantity INTEGER NOT NULL CHECK (quantity BETWEEN 1 AND 100000),
  price INTEGER NOT NULL CHECK (price >= 0),
  unit_cost INTEGER NOT NULL CHECK (unit_cost >= 0),
  removed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX contract_products_contract ON contract_products(contract_id);
CREATE TRIGGER contract_products_no_delete BEFORE DELETE ON contract_products BEGIN SELECT RAISE(ABORT, 'contract products are removed, not deleted'); END;
CREATE TABLE invoice_product_months (
  contract_product_id INTEGER NOT NULL REFERENCES contract_products(id),
  month_start TEXT NOT NULL,
  invoice_line_id INTEGER NOT NULL REFERENCES invoice_lines(id),
  PRIMARY KEY (contract_product_id, month_start)
);
CREATE INDEX invoice_product_months_line ON invoice_product_months(invoice_line_id);
CREATE TRIGGER invoice_product_months_locked_insert BEFORE INSERT ON invoice_product_months
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = NEW.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_product_months_locked_update BEFORE UPDATE ON invoice_product_months
BEGIN SELECT RAISE(ABORT, 'a charged month stays on its line; remove the line from the draft instead'); END;
CREATE TRIGGER invoice_product_months_locked_delete BEFORE DELETE ON invoice_product_months
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = OLD.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TABLE invoice_line_costs (
  invoice_line_id INTEGER PRIMARY KEY REFERENCES invoice_lines(id),
  item_id INTEGER NOT NULL REFERENCES charge_items(id),
  unit_cost INTEGER NOT NULL CHECK (unit_cost >= 0)
);
CREATE TRIGGER invoice_line_costs_locked_insert BEFORE INSERT ON invoice_line_costs
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = NEW.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_line_costs_no_update BEFORE UPDATE ON invoice_line_costs
BEGIN SELECT RAISE(ABORT, 'a line keeps the cost it was made with'); END;
CREATE TRIGGER invoice_line_costs_locked_delete BEFORE DELETE ON invoice_line_costs
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = OLD.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
"#,
    )
}

pub(crate) fn contract_products_in(conn: &Connection, contract_id: Id) -> R<Vec<ContractProduct>> {
    let mut st = conn
        .prepare("SELECT id, item_id, description, quantity, price, unit_cost FROM contract_products WHERE contract_id=?1 AND removed=0 ORDER BY id")
        .map_err(e)?;
    let v = st
        .query_map([contract_id], |r| Ok(ContractProduct { id: r.get(0)?, item_id: r.get(1)?, description: r.get(2)?, quantity: r.get(3)?, price: r.get(4)?, unit_cost: r.get(5)? }))
        .map_err(e)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e)?;
    Ok(v)
}

/// A draft line taken off: its product months and cost go with it.
pub(crate) fn release_product_line(tx: &Transaction, line_id: Id) -> R<()> {
    tx.execute("DELETE FROM invoice_product_months WHERE invoice_line_id=?1", [line_id]).map_err(e)?;
    tx.execute("DELETE FROM invoice_line_costs WHERE invoice_line_id=?1", [line_id]).map_err(e)?;
    Ok(())
}

/// Adds the contract products' lines for a period to a draft being made (inside its
/// transaction). Returns how many lines were added.
pub(crate) fn put_product_lines(tx: &Transaction, invoice_id: Id, lines: &[DraftProductLine]) -> R<usize> {
    for dl in lines {
        let line_id = crate::invoice::insert_line(tx, invoice_id, &dl.line)?;
        for m in &dl.months {
            tx.execute(
                "INSERT INTO invoice_product_months(contract_product_id, month_start, invoice_line_id) VALUES (?1,?2,?3)",
                params![dl.product_id, date_text(*m), line_id],
            )
            .map_err(e)?;
        }
        tx.execute("INSERT INTO invoice_line_costs(invoice_line_id, item_id, unit_cost) VALUES (?1,?2,?3)", params![line_id, dl.item_id, dl.unit_cost]).map_err(e)?;
    }
    Ok(lines.len())
}

impl Desk {
    pub fn contract_products(&self, contract_id: Id) -> R<Vec<ContractProduct>> {
        contract_products_in(&self.conn, contract_id)
    }

    /// Checks products for a contract and fills what the store decides: the unit cost, copied
    /// from the product for a new one or one whose product changed, kept for the rest.
    pub fn check_contract_products(&self, contract_id: Option<Id>, products: &[ContractProduct]) -> R<Vec<ContractProduct>> {
        let items = self.charge_items()?;
        let old = match contract_id {
            Some(c) => self.contract_products(c)?,
            None => vec![],
        };
        let mut out = vec![];
        for (i, p) in products.iter().enumerate() {
            let p = ContractProduct { description: p.description.trim().to_string(), ..p.clone() };
            validate_contract_product(&p, &items, i + 1)?;
            let before = old.iter().find(|o| o.id == p.id);
            if p.id > 0 && before.is_none() {
                return Err("A product on the form is not on this contract. Reopen the contract and try again.".into());
            }
            let cost = match before {
                Some(o) if o.item_id == p.item_id => o.unit_cost,
                _ => items.iter().find(|x| x.id == p.item_id).map(|x| x.cost).unwrap_or(0),
            };
            out.push(ContractProduct { unit_cost: cost, ..p });
        }
        Ok(out)
    }

    /// Replaces a contract's products (checked with `check_contract_products` first). Removed
    /// ones are flagged, never deleted.
    pub fn set_contract_products(&mut self, contract_id: Id, products: &[ContractProduct]) -> R<()> {
        let products = self.check_contract_products(Some(contract_id), products)?;
        let keep: Vec<Id> = products.iter().map(|p| p.id).filter(|id| *id > 0).collect();
        let tx = self.conn.transaction().map_err(e)?;
        for o in contract_products_in(&tx, contract_id)? {
            if !keep.contains(&o.id) {
                tx.execute("UPDATE contract_products SET removed=1 WHERE id=?1", [o.id]).map_err(e)?;
            }
        }
        for p in &products {
            if p.id > 0 {
                tx.execute(
                    "UPDATE contract_products SET item_id=?2, description=?3, quantity=?4, price=?5, unit_cost=?6 WHERE id=?1",
                    params![p.id, p.item_id, p.description, p.quantity, p.price, p.unit_cost],
                )
                .map_err(e)?;
            } else {
                tx.execute(
                    "INSERT INTO contract_products(contract_id, item_id, description, quantity, price, unit_cost) VALUES (?1,?2,?3,?4,?5,?6)",
                    params![contract_id, p.item_id, p.description, p.quantity, p.price, p.unit_cost],
                )
                .map_err(e)?;
            }
        }
        tx.commit().map_err(e)
    }

    /// Each contract's products a month (price), by contract.
    pub fn contract_product_monthly(&self) -> R<HashMap<Id, Cents>> {
        let mut st = self.conn.prepare("SELECT contract_id, SUM(quantity * price) FROM contract_products WHERE removed=0 GROUP BY contract_id").map_err(e)?;
        let v = st.query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Cents>(1)?))).map_err(e)?.collect::<Result<HashMap<_, _>, _>>().map_err(e)?;
        Ok(v)
    }

    /// Whether a contract product's month is already on an invoice.
    pub(crate) fn product_month_charged(&self, product: Id, month: NaiveDate) -> R<bool> {
        self.conn
            .query_row("SELECT EXISTS (SELECT 1 FROM invoice_product_months WHERE contract_product_id=?1 AND month_start=?2)", params![product, date_text(month)], |r| r.get(0))
            .map_err(e)
    }

    /// Puts a product on a draft: a billable charge for the client at `price` (None: the
    /// product's), with the product's cost, on its own line. Returns the line's id.
    pub fn add_invoice_product(&mut self, invoice_id: Id, item_id: Id, quantity: i64, price: Option<Cents>, by: Option<Id>, now: Ts) -> R<Id> {
        let inv = self.draft(invoice_id)?;
        let item = self.charge_item(item_id)?;
        if !is_product(&item) {
            return Err(format!("{} is charged by the hour; only items sold by the unit are products.", item.name));
        }
        let rate = if inv.tax_region.is_empty() { None } else { Some(inv.tax_rate_ppm) };
        let tx = self.conn.transaction().map_err(e)?;
        let charge = crate::charges::add_charge_in(
            &tx,
            &NewCharge { client_id: Some(inv.client_id), item_id, quantity: Some(quantity), price, ..Default::default() },
            by,
            now,
        )?;
        let c = crate::pending::pending_charge_in(&tx, charge)?;
        crate::pending::put_charges_in(&tx, invoice_id, rate, &[c])?;
        let line: Id = tx.query_row("SELECT invoice_line_id FROM invoice_charges WHERE charge_id=?1", [charge], |r| r.get(0)).map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(line)
    }

    /// The price, cost and margin of an invoice's product lines: contract products and charges
    /// of items sold by the unit.
    pub fn invoice_product_margin(&self, invoice_id: Id) -> R<Option<ProductMargin>> {
        let (n, price, cost): (i64, Cents, Cents) = self
            .conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(amount), 0), COALESCE(SUM(cost), 0) FROM (
                   SELECT l.amount AS amount, c.unit_cost * l.quantity AS cost FROM invoice_lines l JOIN invoice_line_costs c ON c.invoice_line_id = l.id WHERE l.invoice_id = ?1
                   UNION ALL
                   SELECT l.amount, ch.unit_cost * ch.quantity FROM invoice_lines l JOIN invoice_charges ic ON ic.invoice_line_id = l.id JOIN charges ch ON ch.id = ic.charge_id
                   JOIN charge_items it ON it.id = ch.item_id WHERE l.invoice_id = ?1 AND ch.unit = 'each' AND it.category <> 'prepay_hours')",
                [invoice_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(e)?
            .unwrap_or((0, 0, 0));
        Ok((n > 0).then(|| product_margin(price, cost)))
    }
}
