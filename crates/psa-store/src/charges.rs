//! Charge items and charges (#50). Rules come from `psa_core::charges`. Integrity is in the
//! schema, like invoices:
//! - a time entry has at most one charge (`charges.time_entry_id` is unique),
//! - a charge is on at most one invoice line (`invoice_charges` keyed by the charge), only a
//!   billable charge of the invoice's own client goes on one, and a charge on an invoice cannot
//!   change or be taken off the ticket (triggers),
//! - charges are history: never deleted, a wrong one is marked removed (while not invoiced).

use super::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Layout 19 (#50): the charge catalog, charges on tickets (or on a client), which invoice line
/// billed each charge, and the new Charges permissions for the starting roles that still exist.
pub(crate) fn layout19(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE charge_items (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  category TEXT NOT NULL CHECK (category IN ('labor','prepay_hours','saas','hardware','deposit','other')),
  unit TEXT NOT NULL CHECK (unit IN ('hour','each')),
  cost INTEGER NOT NULL CHECK (cost >= 0),
  price INTEGER NOT NULL CHECK (price >= 0),
  taxable INTEGER NOT NULL DEFAULT 0,
  contract_covers INTEGER NOT NULL DEFAULT 0,
  draws_prepaid INTEGER NOT NULL DEFAULT 0,
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX charge_items_name ON charge_items(name COLLATE NOCASE);
CREATE TABLE charges (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  ticket_id INTEGER REFERENCES tickets(id),
  item_id INTEGER NOT NULL REFERENCES charge_items(id),
  description TEXT NOT NULL,
  time_entry_id INTEGER UNIQUE REFERENCES time_entries(id),
  quantity INTEGER NOT NULL CHECK (quantity > 0),
  unit TEXT NOT NULL CHECK (unit IN ('hour','each')),
  unit_price INTEGER NOT NULL CHECK (unit_price >= 0),
  unit_cost INTEGER NOT NULL CHECK (unit_cost >= 0),
  billing TEXT NOT NULL CHECK (billing IN ('billable','contract','prepaid','no_charge')),
  prepaid_minutes INTEGER NOT NULL DEFAULT 0 CHECK (prepaid_minutes >= 0),
  amount INTEGER NOT NULL CHECK (amount >= 0),
  taxable INTEGER NOT NULL,
  on_date TEXT NOT NULL,
  currency TEXT NOT NULL DEFAULT 'USD' CHECK (currency = 'USD'),
  created_by INTEGER REFERENCES techs(id),
  created_at INTEGER NOT NULL,
  removed INTEGER NOT NULL DEFAULT 0,
  removed_by INTEGER REFERENCES techs(id),
  removed_at INTEGER,
  CHECK ((billing = 'billable') = (amount > 0) OR (billing = 'billable' AND amount = 0 AND unit_price = 0))
);
CREATE INDEX charges_ticket ON charges(ticket_id);
CREATE INDEX charges_client ON charges(client_id, removed);
-- A charge is billed at most once: the charge is the key.
CREATE TABLE invoice_charges (
  charge_id INTEGER PRIMARY KEY REFERENCES charges(id),
  invoice_line_id INTEGER NOT NULL REFERENCES invoice_lines(id)
);
CREATE INDEX invoice_charges_line ON invoice_charges(invoice_line_id);

CREATE TRIGGER charges_no_delete BEFORE DELETE ON charges
BEGIN SELECT RAISE(ABORT, 'charges are history; a wrong one is removed, not deleted'); END;
CREATE TRIGGER charges_locked_on_invoice BEFORE UPDATE ON charges
WHEN EXISTS (SELECT 1 FROM invoice_charges WHERE charge_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'a charge on an invoice cannot change; take its line off the draft first'); END;
CREATE TRIGGER charges_stay_removed BEFORE UPDATE ON charges WHEN OLD.removed = 1
BEGIN SELECT RAISE(ABORT, 'a removed charge stays removed'); END;
CREATE TRIGGER invoice_charges_billable_only BEFORE INSERT ON invoice_charges
WHEN (SELECT billing <> 'billable' OR removed = 1 FROM charges WHERE id = NEW.charge_id)
BEGIN SELECT RAISE(ABORT, 'only billable charges go on an invoice'); END;
CREATE TRIGGER invoice_charges_same_client BEFORE INSERT ON invoice_charges
WHEN (SELECT client_id FROM charges WHERE id = NEW.charge_id) IS NOT
     (SELECT i.client_id FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = NEW.invoice_line_id)
BEGIN SELECT RAISE(ABORT, 'a charge goes on its own client''s invoice'); END;
CREATE TRIGGER invoice_charges_locked_insert BEFORE INSERT ON invoice_charges
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = NEW.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_charges_locked_update BEFORE UPDATE ON invoice_charges
BEGIN SELECT RAISE(ABORT, 'a billed charge stays on its line; remove the line from the draft instead'); END;
CREATE TRIGGER invoice_charges_locked_delete BEFORE DELETE ON invoice_charges
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = OLD.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
"#,
    )?;
    grant_new(tx, &[(2, Area::Charges, &Verb::ALL), (3, Area::Charges, &[Verb::View, Verb::Create, Verb::Delete]), (4, Area::Charges, &Verb::ALL)])
}

/// Gives starting roles that still exist single new permissions (an action, #34), unless the
/// role already has a row for it.
pub(crate) fn grant_perms(tx: &Transaction, grants: &[(Id, Permission)]) -> rusqlite::Result<()> {
    for (role, p) in grants {
        tx.execute(
            "INSERT INTO role_grants(role_id, permission, granted, by_id, at)
             SELECT ?1, ?2, 1, NULL, 0 WHERE EXISTS (SELECT 1 FROM roles WHERE id = ?1 AND deleted = 0 AND is_admin = 0)
               AND NOT EXISTS (SELECT 1 FROM role_grants WHERE role_id = ?1 AND permission = ?2)",
            params![role, p.key()],
        )?;
    }
    Ok(())
}

/// Gives starting roles that still exist a new area's permissions, unless the role already has
/// a row for that permission (a new file got them from `starting_roles` already).
pub(crate) fn grant_new(tx: &Transaction, grants: &[(Id, Area, &[Verb])]) -> rusqlite::Result<()> {
    for (role, area, verbs) in grants {
        for v in verbs.iter() {
            let key = Permission::Can(*area, *v).key();
            tx.execute(
                "INSERT INTO role_grants(role_id, permission, granted, by_id, at)
                 SELECT ?1, ?2, 1, NULL, 0 WHERE EXISTS (SELECT 1 FROM roles WHERE id = ?1 AND deleted = 0 AND is_admin = 0)
                   AND NOT EXISTS (SELECT 1 FROM role_grants WHERE role_id = ?1 AND permission = ?2)",
                params![role, key],
            )?;
        }
    }
    Ok(())
}

fn item_from_row(r: &Row) -> rusqlite::Result<ChargeItem> {
    Ok(ChargeItem {
        id: r.get("id")?,
        name: r.get("name")?,
        category: ChargeCategory::from_key(&r.get::<_, String>("category")?).unwrap_or(ChargeCategory::Other),
        unit: ChargeUnit::from_key(&r.get::<_, String>("unit")?).unwrap_or(ChargeUnit::Each),
        cost: r.get("cost")?,
        price: r.get("price")?,
        taxable: r.get("taxable")?,
        contract_covers: r.get("contract_covers")?,
        draws_prepaid: r.get("draws_prepaid")?,
        retired: r.get("retired")?,
    })
}

pub(crate) const CHARGE_COLS: &str = "c.id, c.client_id, c.ticket_id, c.item_id, c.description, c.time_entry_id, c.quantity, c.unit, c.unit_price, c.unit_cost,
     c.billing, c.prepaid_minutes, c.amount, c.taxable, c.on_date, c.created_by, c.created_at, l.invoice_id, (i.state = 'finalized') AS fin";
pub(crate) const CHARGE_FROM: &str =
    "FROM charges c LEFT JOIN invoice_charges ic ON ic.charge_id = c.id LEFT JOIN invoice_lines l ON l.id = ic.invoice_line_id LEFT JOIN invoices i ON i.id = l.invoice_id";

pub(crate) fn charge_from_row(r: &Row) -> rusqlite::Result<Charge> {
    Ok(Charge {
        id: r.get(0)?,
        client_id: r.get(1)?,
        ticket_id: r.get(2)?,
        item_id: r.get(3)?,
        description: r.get(4)?,
        time_entry_id: r.get(5)?,
        quantity: r.get(6)?,
        unit: ChargeUnit::from_key(&r.get::<_, String>(7)?).unwrap_or(ChargeUnit::Each),
        unit_price: r.get(8)?,
        unit_cost: r.get(9)?,
        billing: ChargeBilling::from_key(&r.get::<_, String>(10)?).unwrap_or(ChargeBilling::Billable),
        prepaid_minutes: r.get(11)?,
        amount: r.get(12)?,
        taxable: r.get(13)?,
        on: r.get(14)?,
        created_by: r.get(15)?,
        created_at: r.get(16)?,
        invoice_id: r.get(17)?,
        invoice_finalized: r.get::<_, Option<bool>>(18)?.unwrap_or(false),
    })
}

/// A charge to add: to a ticket, or to the client alone (prepaid hours sold, #32).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NewCharge {
    pub ticket_id: Option<Id>,
    pub client_id: Option<Id>,
    pub item_id: Id,
    /// Minutes for hourly items (None: the time entry's minutes), units for the rest.
    pub quantity: Option<i64>,
    pub time_entry_id: Option<Id>,
    /// Empty: the item's name.
    pub description: String,
    pub no_charge: bool,
    /// A recurring run's top-up of prepaid hours (#32), not a sale by hand.
    pub top_up: bool,
    /// A unit price other than the item's (a product put on a draft, #33); None: the item's.
    pub price: Option<Cents>,
}

impl Desk {
    // ------------------------------------------------------------ the catalog

    /// Every charge item, retired ones too, by name.
    pub fn charge_items(&self) -> R<Vec<ChargeItem>> {
        let mut st = self.conn.prepare("SELECT * FROM charge_items ORDER BY name COLLATE NOCASE").map_err(e)?;
        let rows = st.query_map([], item_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    pub fn charge_item(&self, id: Id) -> R<ChargeItem> {
        self.conn
            .query_row("SELECT * FROM charge_items WHERE id=?1", [id], item_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That charge item does not exist.".into())
    }

    fn check_item(&self, i: &ChargeItem) -> R<()> {
        validate_charge_item(i)?;
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM charge_items WHERE name=?1 COLLATE NOCASE AND id<>?2", params![i.name.trim(), i.id], |r| r.get(0))
            .map_err(e)?;
        if n > 0 {
            return Err(format!("There is already a charge item called {}.", i.name.trim()));
        }
        Ok(())
    }

    pub fn add_charge_item(&self, i: &ChargeItem) -> R<Id> {
        self.check_item(&ChargeItem { id: 0, ..i.clone() })?;
        self.conn
            .execute(
                "INSERT INTO charge_items(name, category, unit, cost, price, taxable, contract_covers, draws_prepaid) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![i.name.trim(), i.category.key(), i.unit.key(), i.cost, i.price, i.taxable, i.contract_covers, i.draws_prepaid],
            )
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Name, category, cost, price and flags. Charges already made keep the price they were given;
    /// an item in use keeps its unit.
    pub fn update_charge_item(&self, i: &ChargeItem) -> R<()> {
        let old = self.charge_item(i.id)?;
        self.check_item(i)?;
        let used: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM charges WHERE item_id=?1)", [i.id], |r| r.get(0)).map_err(e)?;
        if used && old.unit != i.unit {
            return Err(format!("{} is on charges {}. Add a new item instead of changing how it is counted.", old.name, old.unit.label().to_lowercase()));
        }
        self.conn
            .execute(
                "UPDATE charge_items SET name=?2, category=?3, unit=?4, cost=?5, price=?6, taxable=?7, contract_covers=?8, draws_prepaid=?9 WHERE id=?1",
                params![i.id, i.name.trim(), i.category.key(), i.unit.key(), i.cost, i.price, i.taxable, i.contract_covers, i.draws_prepaid],
            )
            .map_err(e)?;
        Ok(())
    }

    pub fn set_charge_item_retired(&self, id: Id, retired: bool) -> R<()> {
        self.charge_item(id)?;
        self.conn.execute("UPDATE charge_items SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    // ------------------------------------------------------------ charges

    pub fn charge(&self, id: Id) -> R<Charge> {
        self.conn
            .query_row(&format!("SELECT {CHARGE_COLS} {CHARGE_FROM} WHERE c.id=?1 AND c.removed=0"), [id], charge_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That charge does not exist.".into())
    }

    /// A ticket's charges (not removed), oldest first.
    pub fn ticket_charges(&self, ticket_id: Id) -> R<Vec<Charge>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {CHARGE_COLS} {CHARGE_FROM} WHERE c.ticket_id=?1 AND c.removed=0 ORDER BY c.on_date, c.id"))
            .map_err(e)?;
        let rows = st.query_map([ticket_id], charge_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    /// Adds a charge. Who pays is decided now (`decide_charge`) and kept: a later contract or
    /// price change never moves it. Returns the new charge's id.
    pub fn add_charge(&mut self, c: &NewCharge, by: Option<Id>, now: Ts) -> R<Id> {
        let tx = self.conn.transaction().map_err(e)?;
        let id = add_charge_in(&tx, c, by, now)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Marks a charge removed (it stays in the history). Refused once it is on an invoice.
    pub fn remove_charge(&mut self, id: Id, by: Option<Id>, now: Ts) -> R<()> {
        let c = self.charge(id)?;
        if c.invoice_id.is_some() {
            return Err("This charge is on an invoice. Take its line off the draft first; a finalized invoice keeps it.".into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE charges SET removed=1, removed_by=?2, removed_at=?3 WHERE id=?1", params![id, by, now]).map_err(e)?;
        crate::prepaid::charge_removed(&tx, &c, by, now)?;
        tx.commit().map_err(e)
    }

    /// Billable time entries that nothing will bill: started in the warning window, finished,
    /// not on an invoice, with no charge, and no active contract line covering them. By ticket.
    pub fn uncharged_time(&self, now: Ts) -> R<BTreeMap<Id, Vec<(Id, i64)>>> {
        uncharged_in(&self.conn, None, now)
    }

    /// Ticket ids with uncharged time (the warning list).
    pub fn uncharged_ticket_ids(&self, now: Ts) -> R<Vec<Id>> {
        Ok(self.uncharged_time(now)?.into_keys().collect())
    }

    /// What a ticket's billing status is worked out from.
    pub fn charge_counts(&self, ticket_id: Id, now: Ts) -> R<TicketChargeCounts> {
        let cov = coverage(&self.conn, Some(ticket_id), now)?;
        let mut c = counts_sql(&self.conn, &format!("t.id = {ticket_id}"))?.remove(&ticket_id).unwrap_or_default();
        c.uncharged_entries = cov.uncharged.get(&ticket_id).map(|v| v.len() as i64).unwrap_or(0);
        c.covered += cov.covered.get(&ticket_id).copied().unwrap_or(0);
        Ok(c)
    }
}

/// Charge counts per ticket for the tickets matching `cond` (on `tickets t`); covered also counts
/// time on the ticket that a contract line has billed or will bill.
pub(crate) fn counts_sql(conn: &rusqlite::Connection, cond: &str) -> R<HashMap<Id, TicketChargeCounts>> {
    let sql = format!(
        "SELECT t.id,
           (SELECT COUNT(*) FROM charges c WHERE c.ticket_id IN {group} AND c.removed=0 AND c.billing='billable' AND c.id NOT IN (SELECT charge_id FROM invoice_charges)),
           (SELECT COUNT(*) FROM charges c JOIN invoice_charges ic ON ic.charge_id=c.id JOIN invoice_lines l ON l.id=ic.invoice_line_id JOIN invoices i ON i.id=l.invoice_id
              WHERE c.ticket_id IN {group} AND i.state='draft'),
           (SELECT COUNT(*) FROM charges c JOIN invoice_charges ic ON ic.charge_id=c.id JOIN invoice_lines l ON l.id=ic.invoice_line_id JOIN invoices i ON i.id=l.invoice_id
              WHERE c.ticket_id IN {group} AND i.state='finalized'),
           (SELECT COUNT(*) FROM charges c WHERE c.ticket_id IN {group} AND c.removed=0 AND c.billing IN ('contract','prepaid'))
             + (SELECT COUNT(*) FROM time_entries x JOIN invoice_time b ON b.time_entry_id=x.id WHERE x.ticket_id IN {group})
         FROM tickets t WHERE {cond}",
        group = crate::ticket_merge::GROUP_OF_T
    );
    let mut st = conn.prepare(&sql).map_err(e)?;
    let rows = st
        .query_map([], |r| Ok((r.get::<_, Id>(0)?, TicketChargeCounts { uncharged_entries: 0, pending: r.get(1)?, on_draft: r.get(2)?, invoiced: r.get(3)?, covered: r.get(4)? })))
        .map_err(e)?
        .collect::<Result<HashMap<_, _>, _>>()
        .map_err(e)?;
    Ok(rows)
}

/// Recent billable time not charged and not on an invoice, by ticket: what nothing will bill
/// (`uncharged`, entry id and minutes), and how many entries a contract line will bill (`covered`).
#[derive(Default)]
pub(crate) struct Coverage {
    pub uncharged: BTreeMap<Id, Vec<(Id, i64)>>,
    pub covered: HashMap<Id, i64>,
}

/// Uncharged time by ticket: (entry id, minutes). One ticket or all.
pub(crate) fn uncharged_in(conn: &rusqlite::Connection, ticket: Option<Id>, now: Ts) -> R<BTreeMap<Id, Vec<(Id, i64)>>> {
    Ok(coverage(conn, ticket, now)?.uncharged)
}

pub(crate) fn coverage(conn: &rusqlite::Connection, ticket: Option<Id>, now: Ts) -> R<Coverage> {
    let zone: String = conn.query_row("SELECT time_zone FROM company WHERE id=1", [], |r| r.get(0)).map_err(e)?;
    let mut st = conn
        .prepare(
            "SELECT x.id, COALESCE(t.merged_into, x.ticket_id), t.client_id, x.started_at, x.ended_at, x.work_type_id FROM time_entries x JOIN tickets t ON t.id=x.ticket_id
             WHERE x.billable=1 AND x.ended_at IS NOT NULL AND x.started_at >= ?1 AND (?2 IS NULL OR COALESCE(t.merged_into, x.ticket_id) = ?2)
               AND x.id NOT IN (SELECT time_entry_id FROM invoice_time)
               AND x.id NOT IN (SELECT time_entry_id FROM charges WHERE time_entry_id IS NOT NULL AND removed=0)
             ORDER BY COALESCE(t.merged_into, x.ticket_id), x.started_at, x.id",
        )
        .map_err(e)?;
    let rows = st
        .query_map(params![uncharged_since(now), ticket], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Id>(1)?, r.get::<_, Id>(2)?, r.get::<_, Ts>(3)?, r.get::<_, Ts>(4)?, r.get::<_, Option<Id>>(5)?)))
        .map_err(e)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e)?;
    let clients: BTreeSet<Id> = rows.iter().map(|r| r.2).collect();
    let mut contracts: HashMap<Id, Vec<Contract>> = HashMap::new();
    for c in clients {
        contracts.insert(c, crate::billing::contracts_of(conn, c)?);
    }
    let mut out = Coverage::default();
    for (id, tid, client, start, end, wt) in rows {
        let on = date_in_zone(&zone, start);
        if hourly_line_for(&contracts[&client], wt, on).is_none() {
            out.uncharged.entry(tid).or_default().push((id, ((end - start).max(0) + 59) / 60));
        } else {
            *out.covered.entry(tid).or_default() += 1;
        }
    }
    Ok(out)
}

/// Adds a charge inside a transaction (the composer adds its time and charge together, #49).
pub(crate) fn add_charge_in(tx: &Transaction, c: &NewCharge, by: Option<Id>, now: Ts) -> R<Id> {
    let item = tx.query_row("SELECT * FROM charge_items WHERE id=?1", [c.item_id], item_from_row).optional().map_err(e)?.ok_or("Choose a charge item.")?;
    if item.retired {
        return Err(format!("{} is retired. Choose another item.", item.name));
    }
    let zone: String = tx.query_row("SELECT time_zone FROM company WHERE id=1", [], |r| r.get(0)).map_err(e)?;
    // Whose charge: the ticket's client, or the client given.
    let (client_id, ticket) = match (c.ticket_id, c.client_id) {
        (Some(t), _) => {
            let (client, merged): (Id, Option<Id>) = tx
                .query_row("SELECT client_id, merged_into FROM tickets WHERE id=?1", [t], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()
                .map_err(e)?
                .ok_or("That ticket does not exist.")?;
            if merged.is_some() {
                return Err("That ticket was merged into another ticket; work on that one.".into());
            }
            (client, Some(t))
        }
        (None, Some(cl)) => {
            tx.query_row("SELECT id FROM clients WHERE id=?1", [cl], |r| r.get::<_, Id>(0)).optional().map_err(e)?.ok_or("That client does not exist.")?;
            (cl, None)
        }
        (None, None) => return Err("internal error: a charge needs a ticket or a client".into()),
    };
    // The time entry it charges, if any: on this ticket, finished, not billed another way.
    let mut on = date_in_zone(&zone, now);
    let mut work_type = None;
    let mut entry_minutes = None;
    if let Some(eid) = c.time_entry_id {
        if item.unit != ChargeUnit::Hour {
            return Err(format!("{} is charged each, not by the hour. Choose a labour item for time.", item.name));
        }
        // The ticket the time counts under: its own, or the ticket it was merged into (#80).
        let (tid, start, end, wt): (Id, Ts, Option<Ts>, Option<Id>) = tx
            .query_row("SELECT COALESCE((SELECT merged_into FROM tickets WHERE id = x.ticket_id), x.ticket_id), x.started_at, x.ended_at, x.work_type_id FROM time_entries x WHERE x.id=?1", [eid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()
            .map_err(e)?
            .ok_or("That time entry does not exist.")?;
        if Some(tid) != ticket {
            return Err("That time is on another ticket.".into());
        }
        let Some(end) = end else { return Err("Stop the timer before charging its time.".into()) };
        let billed: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM invoice_time WHERE time_entry_id=?1)", [eid], |r| r.get(0)).map_err(e)?;
        if billed {
            return Err("That time is already on an invoice through the contract.".into());
        }
        let charged: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM charges WHERE time_entry_id=?1 AND removed=0)", [eid], |r| r.get(0)).map_err(e)?;
        if charged {
            return Err("That time already has a charge.".into());
        }
        on = date_in_zone(&zone, start);
        work_type = wt;
        entry_minutes = Some(((end - start).max(0) + 59) / 60);
    }
    let quantity = c.quantity.or(entry_minutes).ok_or_else(|| if item.unit == ChargeUnit::Hour { "Enter the minutes to charge." } else { "Enter how many." })?;
    validate_charge_quantity(item.unit, quantity)?;
    let description = if c.description.trim().is_empty() { item.name.clone() } else { c.description.trim().to_string() };
    if description.chars().count() > DESCRIPTION_MAX {
        return Err(format!("Keep the description under {DESCRIPTION_MAX} characters."));
    }
    let covered = item.unit == ChargeUnit::Hour && hourly_line_for(&crate::billing::contracts_of(tx, client_id)?, work_type, on).is_some();
    let left = crate::prepaid::left_in(tx, client_id)?;
    let price = c.price.unwrap_or(item.price);
    if !(0..=MONEY_MAX).contains(&price) {
        return Err(format!("Keep the price between $0.00 and {}.", fmt_money(MONEY_MAX)));
    }
    let d = decide_charge(&item, quantity, price, covered, left, c.no_charge);
    tx.execute(
        "INSERT INTO charges(client_id, ticket_id, item_id, description, time_entry_id, quantity, unit, unit_price, unit_cost, billing, prepaid_minutes, amount, taxable, on_date, created_by, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        params![
            client_id,
            ticket,
            item.id,
            description,
            c.time_entry_id,
            quantity,
            item.unit.key(),
            price,
            item.cost,
            d.billing.key(),
            d.prepaid_minutes,
            d.amount,
            item.taxable,
            date_text(on),
            by,
            now
        ],
    )
    .map_err(e)?;
    let id = tx.last_insert_rowid();
    // Prepaid hours (#32): a Prepay hours item that bills is a purchase of that many minutes.
    let purchase = if item.category == ChargeCategory::PrepayHours && d.billing == ChargeBilling::Billable {
        if item.unit != ChargeUnit::Hour {
            return Err(format!("{} sells prepaid hours, so it is counted per hour. Change it in Settings > Charge items.", item.name));
        }
        Some((quantity, if c.top_up { PrepaidKind::TopUp } else { PrepaidKind::Purchase }))
    } else {
        None
    };
    crate::prepaid::charge_added(tx, id, client_id, d.prepaid_minutes, purchase, by, now)?;
    if let Some(t) = ticket {
        tx.execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![t, now]).map_err(e)?;
    }
    Ok(id)
}
