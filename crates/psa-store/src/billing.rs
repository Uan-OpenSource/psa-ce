//! Billing storage: the service catalog (#13). Rules come from `psa_core::billing`.

use super::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row};

/// Layout 8 (#13): the service catalog. A new file starts with none; sample data adds some.
pub(crate) fn layout8(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE services (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  kind TEXT NOT NULL,
  method TEXT NOT NULL,
  rate INTEGER NOT NULL CHECK (rate >= 0),
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX services_name ON services(name COLLATE NOCASE);
"#,
    )
}

fn service_from_row(r: &Row) -> rusqlite::Result<Service> {
    Ok(Service {
        id: r.get("id")?,
        name: r.get("name")?,
        kind: ServiceKind::from_key(&r.get::<_, String>("kind")?).unwrap_or(ServiceKind::Other),
        method: BillingMethod::from_key(&r.get::<_, String>("method")?).unwrap_or(BillingMethod::Fixed),
        rate: r.get("rate")?,
        taxable: r.get("taxable")?,
        retired: r.get("retired")?,
    })
}

impl Desk {
    /// Every service, retired ones too, by name.
    pub fn services(&self) -> R<Vec<Service>> {
        let mut st = self.conn.prepare("SELECT * FROM services ORDER BY name COLLATE NOCASE").map_err(e)?;
        let rows = st.query_map([], service_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    pub fn service(&self, id: Id) -> R<Service> {
        self.conn
            .query_row("SELECT * FROM services WHERE id=?1", [id], service_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That service does not exist.".into())
    }

    fn check_service(&self, s: &Service) -> R<()> {
        validate_service(s)?;
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM services WHERE name=?1 COLLATE NOCASE AND id<>?2", params![s.name.trim(), s.id], |r| r.get(0))
            .map_err(e)?;
        if n > 0 {
            return Err(format!("There is already a service called {}.", s.name.trim()));
        }
        Ok(())
    }

    /// Adds a service (its `id` and `retired` are ignored).
    pub fn add_service(&self, s: &Service) -> R<Id> {
        self.check_service(&Service { id: 0, ..s.clone() })?;
        self.conn
            .execute(
                "INSERT INTO services(name, kind, method, rate, taxable) VALUES (?1,?2,?3,?4,?5)",
                params![s.name.trim(), s.kind.key(), s.method.key(), s.rate, s.taxable],
            )
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Name, kind, method and default rate. Contracts keep the rate they were given.
    pub fn update_service(&self, s: &Service) -> R<()> {
        let old = self.service(s.id)?;
        self.check_service(s)?;
        if old.method != s.method && self.service_in_use(s.id)? {
            return Err(format!("{} is on contracts as {}. Add a new service instead of changing how it is charged.", old.name, old.method.label().to_lowercase()));
        }
        self.conn
            .execute(
                "UPDATE services SET name=?2, kind=?3, method=?4, rate=?5, taxable=?6 WHERE id=?1",
                params![s.id, s.name.trim(), s.kind.key(), s.method.key(), s.rate, s.taxable],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Whether any contract or template line uses the service.
    pub(crate) fn service_in_use(&self, id: Id) -> R<bool> {
        let n: i64 = self
            .conn
            .query_row("SELECT (SELECT COUNT(*) FROM contract_lines WHERE service_id=?1) + (SELECT COUNT(*) FROM template_lines WHERE service_id=?1)", [id], |r| r.get(0))
            .map_err(e)?;
        Ok(n > 0)
    }

    /// Retired services stay on the contracts that have them; new lines cannot choose them.
    pub fn set_service_retired(&self, id: Id, retired: bool) -> R<()> {
        self.service(id)?;
        self.conn.execute("UPDATE services SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    // ------------------------------------------------------------ contracts (#14)

    /// The time zone billing dates are counted in (time entries' days, periods, invoice dates):
    /// the company record's.
    pub fn billing_zone(&self) -> R<String> {
        Ok(self.company()?.time_zone)
    }

    /// Today's date in the billing time zone.
    pub fn today(&self, now: Ts) -> R<NaiveDate> {
        Ok(date_in_zone(&self.billing_zone()?, now))
    }

    /// Contracts, newest start first; one client's or everyone's.
    pub fn contracts(&self, client_id: Option<Id>) -> R<Vec<Contract>> {
        let ids: Vec<Id> = {
            let mut st = self
                .conn
                .prepare("SELECT id FROM contracts WHERE ?1 IS NULL OR client_id=?1 ORDER BY start_on DESC, id DESC")
                .map_err(e)?;
            let v = st.query_map([client_id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        ids.into_iter().map(|id| self.contract(id)).collect()
    }

    pub fn contract(&self, id: Id) -> R<Contract> {
        contract_in(&self.conn, id)
    }
}

/// Usage lines (#31) are stored as `fixed` (the line tables' CHECK predates them) and read back
/// as usage from their per-unit service; a service's method cannot change while lines use it.
pub(crate) const LINE_KIND: &str = "CASE WHEN kind = 'fixed' AND (SELECT method FROM services WHERE services.id = service_id) = 'per_unit' THEN 'usage' WHEN kind = 'fixed' AND (SELECT method FROM services WHERE services.id = service_id) = 'per_node' THEN 'nodes' ELSE kind END";
/// LINE_KIND as layout 31 read it (a step never changes once a file may exist at it).
pub(crate) const LINE_KIND_31: &str = "CASE WHEN kind = 'fixed' AND (SELECT method FROM services WHERE services.id = service_id) = 'per_unit' THEN 'usage' ELSE kind END";

pub(crate) fn db_kind(k: LineKind) -> &'static str {
    match k {
        // Per-node lines (#67) are stored as fixed too, read back from their per-node service.
        LineKind::Usage | LineKind::Nodes => "fixed",
        k => k.key(),
    }
}

/// A contract with its lines, read on any connection (or transaction).
pub(crate) fn contract_in(conn: &rusqlite::Connection, id: Id) -> R<Contract> {
    let mut c = conn
        .query_row("SELECT id, client_id, name, start_on, end_on, currency FROM contracts WHERE id=?1", [id], |r| {
            Ok(Contract { id: r.get(0)?, client_id: r.get(1)?, name: r.get(2)?, start_on: r.get(3)?, end_on: r.get(4)?, currency: r.get(5)?, lines: vec![] })
        })
        .optional()
        .map_err(e)?
        .ok_or("That contract does not exist.")?;
    c.lines = contract_lines_in(conn, id)?;
    Ok(c)
}

fn contract_lines_in(conn: &rusqlite::Connection, contract_id: Id) -> R<Vec<ContractLine>> {
    let mut st = conn
        .prepare(&format!("SELECT id, service_id, {LINE_KIND} AS kind, description, rate, quantity, work_type_id FROM contract_lines WHERE contract_id=?1 AND removed=0 ORDER BY id"))
        .map_err(e)?;
    let mut rows = st.query_map([contract_id], line_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
    crate::nodes::attach_cards(conn, "contract", &mut rows)?;
    Ok(rows)
}

/// One client's contracts, newest start first.
pub(crate) fn contracts_of(conn: &rusqlite::Connection, client_id: Id) -> R<Vec<Contract>> {
    let ids: Vec<Id> = {
        let mut st = conn.prepare("SELECT id FROM contracts WHERE client_id=?1 ORDER BY start_on DESC, id DESC").map_err(e)?;
        let v = st.query_map([client_id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        v
    };
    ids.into_iter().map(|id| contract_in(conn, id)).collect()
}

impl Desk {
    /// Every Managed nodes line's rate card against the node types (#67); a retired type stays
    /// on a card that had it.
    fn check_node_cards(&self, lines: &[ContractLine], owner: &str) -> R<()> {
        let types = self.node_types()?;
        for (i, l) in lines.iter().enumerate().filter(|(_, l)| l.kind == LineKind::Nodes) {
            let saved = if l.id > 0 { Some(crate::nodes::card_in(&self.conn, owner, l.id)?) } else { None };
            validate_node_card(&l.nodes, &types, saved.as_ref(), i + 1)?;
        }
        Ok(())
    }

    /// Fills what the store decides (each line's kind from its service, an empty description
    /// from the service name, USD) and checks the contract with the core.
    pub(crate) fn complete_lines(&self, lines: &[ContractLine]) -> R<Vec<ContractLine>> {
        let services = self.services()?;
        Ok(lines
            .iter()
            .map(|l| {
                let s = services.iter().find(|s| s.id == l.service_id);
                ContractLine {
                    kind: s.map(|s| LineKind::for_method(s.method)).unwrap_or(l.kind),
                    description: if l.description.trim().is_empty() { s.map(|s| s.name.clone()).unwrap_or_default() } else { l.description.trim().to_string() },
                    ..l.clone()
                }
            })
            .collect())
    }

    pub(crate) fn work_type_label(&self) -> R<impl Fn(Option<Id>) -> String> {
        let types = self.work_types()?;
        Ok(move |w: Option<Id>| match w {
            None => "any other work type".to_string(),
            Some(id) => types.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_else(|| "an unknown work type".into()),
        })
    }

    fn checked_contract(&self, c: &Contract) -> R<Contract> {
        self.client(c.client_id)?;
        let c = Contract { name: c.name.trim().to_string(), currency: CURRENCY.into(), lines: self.complete_lines(&c.lines)?, ..c.clone() };
        let services = self.services()?;
        let label = self.work_type_label()?;
        validate_contract(&c, &services, &label)?;
        for l in c.lines.iter().filter(|l| l.work_type_id.is_some()) {
            self.work_type_opt(l.work_type_id)?;
        }
        self.check_node_cards(&c.lines, "contract")?;
        Ok(c)
    }

    fn write_lines(tx: &rusqlite::Transaction, contract_id: Id, lines: &[ContractLine]) -> R<()> {
        let keep: Vec<Id> = lines.iter().map(|l| l.id).filter(|id| *id > 0).collect();
        let existing: Vec<Id> = {
            let mut st = tx.prepare("SELECT id FROM contract_lines WHERE contract_id=?1 AND removed=0").map_err(e)?;
            let v = st.query_map([contract_id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        for id in &keep {
            if !existing.contains(id) {
                return Err("A line on the form is not on this contract. Reopen the contract and try again.".into());
            }
        }
        for id in existing.iter().filter(|id| !keep.contains(id)) {
            // Lines are never deleted: invoices may point at them.
            tx.execute("UPDATE contract_lines SET removed=1 WHERE id=?1", [id]).map_err(e)?;
        }
        for l in lines {
            let id = if l.id > 0 {
                tx.execute(
                    "UPDATE contract_lines SET service_id=?2, kind=?3, description=?4, rate=?5, quantity=?6, work_type_id=?7 WHERE id=?1",
                    params![l.id, l.service_id, db_kind(l.kind), l.description, l.rate, l.quantity.max(1), l.work_type_id],
                )
                .map_err(e)?;
                l.id
            } else {
                tx.execute(
                    "INSERT INTO contract_lines(contract_id, service_id, kind, description, rate, quantity, work_type_id) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                    params![contract_id, l.service_id, db_kind(l.kind), l.description, l.rate, l.quantity.max(1), l.work_type_id],
                )
                .map_err(e)?;
                tx.last_insert_rowid()
            };
            crate::nodes::write_card(tx, "contract", id, l)?;
        }
        Ok(())
    }

    /// A new contract with its lines (ids and the currency given are ignored).
    pub fn add_contract(&mut self, c: &Contract, now: Ts) -> R<Id> {
        let lines: Vec<ContractLine> = c.lines.iter().map(|l| ContractLine { id: 0, ..l.clone() }).collect();
        let c = self.checked_contract(&Contract { id: 0, lines, ..c.clone() })?;
        let today = self.today(now)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO contracts(client_id, name, start_on, end_on, currency, created_at) VALUES (?1,?2,?3,?4,?5,?6)",
            params![c.client_id, c.name, c.start_on.trim(), c.end_on.as_deref().map(str::trim), CURRENCY, now],
        )
        .map_err(e)?;
        let id = tx.last_insert_rowid();
        Desk::write_lines(&tx, id, &c.lines)?;
        crate::usage::sync_contract_counts(&tx, id, &[], today, now)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Name, dates and lines. The client stays. Removed lines are kept (hidden) because
    /// invoices may refer to them; invoiced amounts never change with the contract.
    pub fn update_contract(&mut self, c: &Contract) -> R<()> {
        let old = self.contract(c.id)?;
        if old.client_id != c.client_id {
            return Err("A contract stays with its client. End it and start one for the other client.".into());
        }
        let c = self.checked_contract(c)?;
        let now = crate::now();
        let today = self.today(now)?;
        let typed: Vec<(Id, i64)> = c.lines.iter().filter(|l| l.id > 0 && l.kind == LineKind::Usage).map(|l| (l.id, l.quantity)).collect();
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "UPDATE contracts SET name=?2, start_on=?3, end_on=?4 WHERE id=?1",
            params![c.id, c.name, c.start_on.trim(), c.end_on.as_deref().map(str::trim)],
        )
        .map_err(e)?;
        Desk::write_lines(&tx, c.id, &c.lines)?;
        crate::usage::sync_contract_counts(&tx, c.id, &typed, today, now)?;
        tx.commit().map_err(e)
    }

    /// Ends a contract: `end_on` is the last day it bills.
    pub fn end_contract(&mut self, id: Id, end_on: &str) -> R<()> {
        let c = self.contract(id)?;
        self.update_contract(&Contract { end_on: Some(end_on.trim().to_string()), ..c })
    }

    /// The client's billable time not invoiced yet that started before `before`, each piece
    /// with the contract line it bills against (None when no active contract covers it).
    pub fn unbilled_time(&self, client_id: Id, before: Ts) -> R<Vec<UnbilledTime>> {
        let zone = self.billing_zone()?;
        let contracts = self.contracts(Some(client_id))?;
        let mut st = self
            .conn
            .prepare(
                "SELECT x.id, x.ticket_id, t.number, t.title, x.started_at, x.ended_at, x.work_type_id
                 FROM time_entries x JOIN tickets t ON t.id=x.ticket_id
                 WHERE t.client_id=?1 AND x.billable=1 AND x.ended_at IS NOT NULL AND x.started_at < ?2
                   AND x.id NOT IN (SELECT time_entry_id FROM invoice_time)
                   AND x.id NOT IN (SELECT time_entry_id FROM charges WHERE time_entry_id IS NOT NULL AND removed=0 AND billing<>'contract')
                 ORDER BY x.started_at, x.id",
            )
            .map_err(e)?;
        let rows = st
            .query_map(params![client_id, before], |r| {
                Ok((r.get::<_, Id>(0)?, r.get::<_, Id>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, Ts>(4)?, r.get::<_, Ts>(5)?, r.get::<_, Option<Id>>(6)?))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|(id, ticket_id, number, title, start, end, wt)| {
                let on = date_in_zone(&zone, start);
                let minutes = ((end - start).max(0) + 59) / 60;
                let line = hourly_line_for(&contracts, wt, on);
                UnbilledTime {
                    entry_id: id,
                    ticket_id,
                    reference: self.reference(number),
                    title,
                    on: date_text(on),
                    work_type_id: wt,
                    minutes,
                    amount: line.map(|l| hourly_amount(minutes, l.rate)).unwrap_or(0),
                    line,
                }
            })
            .collect())
    }
}

fn line_from_row(r: &Row) -> rusqlite::Result<ContractLine> {
    Ok(ContractLine {
        id: r.get("id")?,
        service_id: r.get("service_id")?,
        kind: LineKind::from_key(&r.get::<_, String>("kind")?).unwrap_or(LineKind::Fixed),
        description: r.get("description")?,
        rate: r.get("rate")?,
        quantity: r.get("quantity")?,
        work_type_id: r.get("work_type_id")?,
        nodes: NodeCard::default(),
    })
}

/// Layout 9 (#14): contracts and their lines. Lines are never deleted (invoices point at
/// them); a removed line is flagged. Currency is stored and fixed to USD for now (#2).
pub(crate) fn layout9(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE contracts (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  name TEXT NOT NULL,
  start_on TEXT NOT NULL,
  end_on TEXT,
  currency TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  created_at INTEGER NOT NULL,
  CHECK (end_on IS NULL OR end_on >= start_on)
);
CREATE INDEX contracts_client ON contracts(client_id);
CREATE TABLE contract_lines (
  id INTEGER PRIMARY KEY,
  contract_id INTEGER NOT NULL REFERENCES contracts(id),
  service_id INTEGER NOT NULL REFERENCES services(id),
  kind TEXT NOT NULL CHECK (kind IN ('fixed','hourly')),
  description TEXT NOT NULL,
  rate INTEGER NOT NULL CHECK (rate >= 0),
  quantity INTEGER NOT NULL DEFAULT 1 CHECK (quantity >= 1),
  work_type_id INTEGER REFERENCES work_types(id),
  removed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX contract_lines_contract ON contract_lines(contract_id);
CREATE TRIGGER contracts_no_delete BEFORE DELETE ON contracts BEGIN SELECT RAISE(ABORT, 'contracts are ended, not deleted'); END;
CREATE TRIGGER contract_lines_no_delete BEFORE DELETE ON contract_lines BEGIN SELECT RAISE(ABORT, 'contract lines are removed, not deleted'); END;
"#,
    )
}

/// Layout 10 (#15): contract templates (the standard plans) and their lines.
pub(crate) fn layout10(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE contract_templates (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX contract_templates_name ON contract_templates(name COLLATE NOCASE);
CREATE TABLE template_lines (
  id INTEGER PRIMARY KEY,
  template_id INTEGER NOT NULL REFERENCES contract_templates(id),
  service_id INTEGER NOT NULL REFERENCES services(id),
  kind TEXT NOT NULL CHECK (kind IN ('fixed','hourly')),
  description TEXT NOT NULL,
  rate INTEGER NOT NULL CHECK (rate >= 0),
  quantity INTEGER NOT NULL DEFAULT 1 CHECK (quantity >= 1),
  work_type_id INTEGER REFERENCES work_types(id)
);
CREATE INDEX template_lines_template ON template_lines(template_id);
"#,
    )
}

impl Desk {
    // ------------------------------------------------------------ contract templates (#15)

    /// Every template, retired ones too, by name.
    pub fn templates(&self) -> R<Vec<ContractTemplate>> {
        let ids: Vec<Id> = {
            let mut st = self.conn.prepare("SELECT id FROM contract_templates ORDER BY name COLLATE NOCASE").map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        ids.into_iter().map(|id| self.template(id)).collect()
    }

    pub fn template(&self, id: Id) -> R<ContractTemplate> {
        let mut t = self
            .conn
            .query_row("SELECT id, name, retired FROM contract_templates WHERE id=?1", [id], |r| {
                Ok(ContractTemplate { id: r.get(0)?, name: r.get(1)?, lines: vec![], retired: r.get(2)? })
            })
            .optional()
            .map_err(e)?
            .ok_or("That template does not exist.")?;
        let mut st = self
            .conn
            .prepare(&format!("SELECT id, service_id, {LINE_KIND} AS kind, description, rate, quantity, work_type_id FROM template_lines WHERE template_id=?1 ORDER BY id"))
            .map_err(e)?;
        t.lines = st.query_map([id], line_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        crate::nodes::attach_cards(&self.conn, "template", &mut t.lines)?;
        Ok(t)
    }

    fn checked_template(&self, t: &ContractTemplate) -> R<ContractTemplate> {
        let t = ContractTemplate { name: t.name.trim().to_string(), lines: self.complete_lines(&t.lines)?, ..t.clone() };
        validate_template(&t, &self.services()?, &self.work_type_label()?)?;
        self.check_node_cards(&t.lines, "template")?;
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM contract_templates WHERE name=?1 COLLATE NOCASE AND id<>?2", params![t.name, t.id], |r| r.get(0))
            .map_err(e)?;
        if n > 0 {
            return Err(format!("There is already a template called {}.", t.name));
        }
        Ok(t)
    }

    /// Replaces a template's lines; saved lines keep their ids.
    fn write_template_lines(tx: &rusqlite::Transaction, id: Id, lines: &[ContractLine]) -> R<()> {
        for t in ["node_rates", "node_cards"] {
            tx.execute(&format!("DELETE FROM {t} WHERE owner='template' AND line_id IN (SELECT id FROM template_lines WHERE template_id=?1)"), [id]).map_err(e)?;
        }
        tx.execute("DELETE FROM template_lines WHERE template_id=?1", [id]).map_err(e)?;
        for l in lines {
            tx.execute(
                "INSERT INTO template_lines(id, template_id, service_id, kind, description, rate, quantity, work_type_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![if l.id > 0 { Some(l.id) } else { None }, id, l.service_id, db_kind(l.kind), l.description, l.rate, l.quantity.max(1), l.work_type_id],
            )
            .map_err(e)?;
            crate::nodes::write_card(tx, "template", tx.last_insert_rowid(), l)?;
        }
        Ok(())
    }

    pub fn add_template(&mut self, t: &ContractTemplate) -> R<Id> {
        let lines = t.lines.iter().map(|l| ContractLine { id: 0, ..l.clone() }).collect();
        let t = self.checked_template(&ContractTemplate { id: 0, lines, ..t.clone() })?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("INSERT INTO contract_templates(name) VALUES (?1)", [&t.name]).map_err(e)?;
        let id = tx.last_insert_rowid();
        Desk::write_template_lines(&tx, id, &t.lines)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Name and lines. Contracts made from it keep their own copies.
    pub fn update_template(&mut self, t: &ContractTemplate) -> R<()> {
        let old = self.template(t.id)?;
        for l in t.lines.iter().filter(|l| l.id > 0) {
            if !old.lines.iter().any(|o| o.id == l.id) {
                return Err("A line on the form is not on this template. Reopen it and try again.".into());
            }
        }
        let t = self.checked_template(t)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE contract_templates SET name=?2 WHERE id=?1", params![t.id, t.name]).map_err(e)?;
        Desk::write_template_lines(&tx, t.id, &t.lines)?;
        tx.commit().map_err(e)
    }

    pub fn set_template_retired(&self, id: Id, retired: bool) -> R<()> {
        self.template(id)?;
        self.conn.execute("UPDATE contract_templates SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    /// Saves a contract's current lines as a new template.
    pub fn save_contract_as_template(&mut self, contract_id: Id, name: &str) -> R<Id> {
        let c = self.contract(contract_id)?;
        self.add_template(&ContractTemplate { id: 0, name: name.into(), lines: c.lines, retired: false })
    }

    /// A new contract for a client with a copy of the template's lines.
    pub fn contract_from_template(&mut self, template_id: Id, client_id: Id, name: &str, start_on: &str, now: Ts) -> R<Id> {
        let t = self.template(template_id)?;
        if t.retired {
            return Err(format!("The {} template is retired.", t.name));
        }
        let c = Contract { id: 0, client_id, name: name.into(), start_on: start_on.into(), end_on: None, currency: CURRENCY.into(), lines: lines_from_template(&t) };
        self.add_contract(&c, now)
    }
}

/// Layout 11 (#16): each client's billing schedule (frequency, day, the month cycles start in).
pub(crate) fn layout11(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
ALTER TABLE clients ADD COLUMN billing_frequency TEXT NOT NULL DEFAULT 'monthly';
ALTER TABLE clients ADD COLUMN billing_day INTEGER NOT NULL DEFAULT 1;
ALTER TABLE clients ADD COLUMN billing_anchor_month INTEGER NOT NULL DEFAULT 1;
"#,
    )
}

impl Desk {
    // ------------------------------------------------------------ billing cycles (#16)

    pub fn billing_schedule(&self, client_id: Id) -> R<BillingSchedule> {
        self.client(client_id)?;
        self.conn
            .query_row("SELECT billing_frequency, billing_day, billing_anchor_month FROM clients WHERE id=?1", [client_id], |r| {
                Ok(BillingSchedule {
                    frequency: Frequency::from_key(&r.get::<_, String>(0)?).unwrap_or(Frequency::Monthly),
                    day: r.get(1)?,
                    anchor_month: r.get(2)?,
                })
            })
            .map_err(e)
    }

    pub fn set_billing_schedule(&self, client_id: Id, s: &BillingSchedule) -> R<()> {
        self.client(client_id)?;
        validate_schedule(s)?;
        self.conn
            .execute(
                "UPDATE clients SET billing_frequency=?2, billing_day=?3, billing_anchor_month=?4 WHERE id=?1",
                params![client_id, s.frequency.key(), s.day, s.anchor_month],
            )
            .map_err(e)?;
        Ok(())
    }

    /// The client's billing period that today falls in (billing time zone).
    pub fn current_period(&self, client_id: Id, now: Ts) -> R<Period> {
        Ok(period_containing(&self.billing_schedule(client_id)?, self.today(now)?))
    }
}

/// Layout 12 (#17): tax regions with a rate in parts per million, each client's region, and
/// whether each service is taxable (existing services are).
pub(crate) fn layout12(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE tax_regions (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  rate_ppm INTEGER NOT NULL CHECK (rate_ppm BETWEEN 0 AND 1000000),
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX tax_regions_name ON tax_regions(name COLLATE NOCASE);
ALTER TABLE clients ADD COLUMN tax_region_id INTEGER REFERENCES tax_regions(id);
ALTER TABLE services ADD COLUMN taxable INTEGER NOT NULL DEFAULT 1;
"#,
    )
}

fn region_from_row(r: &Row) -> rusqlite::Result<TaxRegion> {
    Ok(TaxRegion { id: r.get("id")?, name: r.get("name")?, rate_ppm: r.get("rate_ppm")?, retired: r.get("retired")? })
}

impl Desk {
    // ------------------------------------------------------------ tax (#17)

    /// Every tax region, retired ones too, by name.
    pub fn tax_regions(&self) -> R<Vec<TaxRegion>> {
        let mut st = self.conn.prepare("SELECT * FROM tax_regions ORDER BY name COLLATE NOCASE").map_err(e)?;
        let rows = st.query_map([], region_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    pub fn tax_region(&self, id: Id) -> R<TaxRegion> {
        self.conn
            .query_row("SELECT * FROM tax_regions WHERE id=?1", [id], region_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That tax region does not exist.".into())
    }

    fn check_region(&self, t: &TaxRegion) -> R<()> {
        validate_tax_region(t)?;
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM tax_regions WHERE name=?1 COLLATE NOCASE AND id<>?2", params![t.name.trim(), t.id], |r| r.get(0))
            .map_err(e)?;
        if n > 0 {
            return Err(format!("There is already a tax region called {}.", t.name.trim()));
        }
        Ok(())
    }

    pub fn add_tax_region(&self, t: &TaxRegion) -> R<Id> {
        self.check_region(&TaxRegion { id: 0, ..t.clone() })?;
        self.conn.execute("INSERT INTO tax_regions(name, rate_ppm) VALUES (?1,?2)", params![t.name.trim(), t.rate_ppm]).map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Name and rate. Draft invoices pick up a new rate when they are generated again;
    /// finalized invoices keep the tax they were issued with.
    pub fn update_tax_region(&self, t: &TaxRegion) -> R<()> {
        self.tax_region(t.id)?;
        self.check_region(t)?;
        self.conn.execute("UPDATE tax_regions SET name=?2, rate_ppm=?3 WHERE id=?1", params![t.id, t.name.trim(), t.rate_ppm]).map_err(e)?;
        Ok(())
    }

    /// A retired region stays on its clients (and their invoices keep taxing) but is not
    /// offered for others.
    pub fn set_tax_region_retired(&self, id: Id, retired: bool) -> R<()> {
        self.tax_region(id)?;
        self.conn.execute("UPDATE tax_regions SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    /// The client's tax region, or None (no tax).
    pub fn client_tax_region(&self, client_id: Id) -> R<Option<TaxRegion>> {
        self.client(client_id)?;
        let id: Option<Id> = self.conn.query_row("SELECT tax_region_id FROM clients WHERE id=?1", [client_id], |r| r.get(0)).map_err(e)?;
        id.map(|i| self.tax_region(i)).transpose()
    }

    pub fn set_client_tax_region(&self, client_id: Id, region: Option<Id>) -> R<()> {
        self.client(client_id)?;
        if let Some(r) = region {
            let t = self.tax_region(r)?;
            let current = self.client_tax_region(client_id)?.map(|x| x.id);
            if t.retired && current != Some(r) {
                return Err(format!("{} is retired. Choose another tax region.", t.name));
            }
        }
        self.conn.execute("UPDATE clients SET tax_region_id=?2 WHERE id=?1", params![client_id, region]).map_err(e)?;
        Ok(())
    }
}

/// Layout 13 (#18): our company record (one row) and its logo, printed on invoices.
pub(crate) fn layout13(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE company (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  name TEXT NOT NULL DEFAULT '',
  address TEXT NOT NULL DEFAULT '',
  phone TEXT NOT NULL DEFAULT '',
  email TEXT NOT NULL DEFAULT '',
  tax_number TEXT NOT NULL DEFAULT '',
  payment_instructions TEXT NOT NULL DEFAULT '',
  terms_days INTEGER NOT NULL DEFAULT 30,
  time_zone TEXT NOT NULL DEFAULT 'America/New_York',
  logo BLOB,
  logo_kind TEXT
);
INSERT INTO company(id) VALUES (1);
"#,
    )
}

impl Desk {
    // ------------------------------------------------------------ our company (#18)

    pub fn company(&self) -> R<Company> {
        self.conn
            .query_row("SELECT name, address, phone, email, tax_number, payment_instructions, terms_days, time_zone FROM company WHERE id=1", [], |r| {
                Ok(Company {
                    name: r.get(0)?,
                    address: r.get(1)?,
                    phone: r.get(2)?,
                    email: r.get(3)?,
                    tax_number: r.get(4)?,
                    payment_instructions: r.get(5)?,
                    terms_days: r.get(6)?,
                    time_zone: r.get(7)?,
                })
            })
            .map_err(e)
    }

    pub fn set_company(&self, c: &Company) -> R<()> {
        validate_company(c)?;
        self.conn
            .execute(
                "UPDATE company SET name=?1, address=?2, phone=?3, email=?4, tax_number=?5, payment_instructions=?6, terms_days=?7, time_zone=?8 WHERE id=1",
                params![
                    c.name.trim(),
                    c.address.trim(),
                    c.phone.trim(),
                    c.email.trim(),
                    c.tax_number.trim(),
                    c.payment_instructions.trim(),
                    c.terms_days,
                    c.time_zone.trim()
                ],
            )
            .map_err(e)?;
        Ok(())
    }

    /// The logo's bytes and kind ("png" or "jpeg"), if one is set.
    pub fn logo(&self) -> R<Option<(Vec<u8>, String)>> {
        let (b, k): (Option<Vec<u8>>, Option<String>) = self.conn.query_row("SELECT logo, logo_kind FROM company WHERE id=1", [], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?;
        Ok(b.zip(k))
    }

    /// Keeps a PNG or JPEG logo inside the data file. None removes it.
    pub fn set_logo(&self, bytes: Option<&[u8]>) -> R<()> {
        let kind = bytes.map(logo_kind).transpose()?;
        self.conn.execute("UPDATE company SET logo=?1, logo_kind=?2 WHERE id=1", params![bytes, kind]).map_err(e)?;
        Ok(())
    }
}
