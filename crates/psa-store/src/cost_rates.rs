//! Cost rate per tech and profit (#81), the storage. Layout 67.
//!
//! `tech_cost_rates` is the history of each person's hourly cost, append-only: a rate has a
//! from-date, a date is set once, and a change is a new, later row. `report_profit` gathers the
//! invoice lines of the range with the time and charges billed on them; the figures are worked
//! out in `psa_core::cost` from those lists.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Transaction};
use std::collections::{BTreeMap, HashMap};

pub(crate) fn layout67(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE tech_cost_rates (
  id INTEGER PRIMARY KEY,
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  from_date TEXT NOT NULL CHECK (length(from_date) = 10),
  rate INTEGER NOT NULL CHECK (rate >= 0),
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL,
  UNIQUE (tech_id, from_date)
);
CREATE TRIGGER tech_cost_rates_no_update BEFORE UPDATE ON tech_cost_rates BEGIN SELECT RAISE(ABORT, 'cost rate history is kept: add a later rate instead'); END;
CREATE TRIGGER tech_cost_rates_no_delete BEFORE DELETE ON tech_cost_rates BEGIN SELECT RAISE(ABORT, 'cost rate history is kept: add a later rate instead'); END;
"#,
    )?;
    // Managers and Finance see costs and set the rates; Technicians never do.
    crate::charges::grant_perms(
        tx,
        &[(2, Permission::Do(Action::SeeCosts)), (4, Permission::Do(Action::SeeCosts)), (2, Permission::Do(Action::SetCostRates)), (4, Permission::Do(Action::SetCostRates))],
    )
}

impl Desk {
    /// Every rate (or one person's), by person then date.
    pub fn cost_rates(&self, tech: Option<Id>) -> R<Vec<CostRate>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT r.id, r.tech_id, r.from_date, r.rate, b.name, r.at FROM tech_cost_rates r LEFT JOIN techs b ON b.id = r.by_id
                 WHERE (?1 IS NULL OR r.tech_id = ?1) ORDER BY r.tech_id, r.from_date",
            )
            .map_err(e)?;
        let v = st
            .query_map([tech], |r| Ok(CostRate { id: r.get(0)?, tech_id: r.get(1)?, from: r.get(2)?, rate: r.get(3)?, rate_text: fmt_money(r.get(3)?), set_by: r.get(4)?, set_at: r.get(5)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// Sets a person's hourly cost from a date. A date can be set once; change it from a later one.
    pub fn set_cost_rate(&mut self, tech: Id, from: &str, rate: Cents, by: Option<Id>, now: Ts) -> R<Id> {
        let day = validate_cost_rate(rate, from)?;
        let name = self.tech_name(Some(tech)).ok_or("That person does not exist.")?;
        let from = date_text(day);
        let exists: i64 = self.conn.query_row("SELECT COUNT(*) FROM tech_cost_rates WHERE tech_id=?1 AND from_date=?2", params![tech, from], |r| r.get(0)).map_err(e)?;
        if exists > 0 {
            return Err(format!("{name} already has a cost rate from {from}. Set a change from a later date; the history is kept."));
        }
        self.conn.execute("INSERT INTO tech_cost_rates(tech_id, from_date, rate, by_id, at) VALUES (?1,?2,?3,?4,?5)", params![tech, from, rate, by, now]).map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    fn rate_book(&self) -> R<HashMap<Id, Vec<(String, Cents)>>> {
        let mut m: HashMap<Id, Vec<(String, Cents)>> = HashMap::new();
        for r in self.cost_rates(None)? {
            m.entry(r.tech_id).or_default().push((r.from, r.rate));
        }
        Ok(m)
    }

    /// The finalized invoice lines issued in the range with what they cost, and the time billed
    /// on them per tech.
    pub fn report_profit(&self, from: NaiveDate, to: NaiveDate) -> R<ProfitData> {
        let (f, t) = (date_text(from), date_text(to));
        let zone = self.billing_zone()?;
        let book = self.rate_book()?;
        let items = self.line_items(from, to)?;
        // The contract each line bills under.
        let q = |sql: &str| -> R<Vec<Vec<rusqlite::types::Value>>> {
            let mut st = self.conn.prepare(sql).map_err(e)?;
            let n = st.column_count();
            let rows = st
                .query_map(params![f, t], |r| (0..n).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect::<Result<Vec<_>, _>>())
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
            Ok(rows)
        };
        use rusqlite::types::Value as V;
        let int = |v: &V| if let V::Integer(i) = v { *i } else { 0 };
        let text = |v: &V| if let V::Text(s) = v { s.clone() } else { String::new() };
        let in_range = "i.state = 'finalized' AND i.issued_on >= ?1 AND i.issued_on <= ?2";
        let contracts: HashMap<Id, String> = q(&format!("SELECT l.id, ct.name FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id JOIN contract_lines cl ON cl.id = l.contract_line_id JOIN contracts ct ON ct.id = cl.contract_id WHERE {in_range}"))?
            .iter()
            .map(|r| (int(&r[0]), text(&r[1])))
            .collect();
        let kept: HashMap<Id, Cents> = q(&format!("SELECT l.id, lc.unit_cost * l.quantity FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id JOIN invoice_line_costs lc ON lc.invoice_line_id = l.id WHERE {in_range}"))?
            .iter()
            .map(|r| (int(&r[0]), int(&r[1])))
            .collect();
        let projects: HashMap<Id, String> = {
            let mut st = self.conn.prepare("SELECT pt.ticket_id, p.name FROM project_tasks pt JOIN project_phases ph ON ph.id = pt.phase_id JOIN projects p ON p.id = ph.project_id WHERE pt.ticket_id IS NOT NULL").map_err(e)?;
            let v = st.query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?))).map_err(e)?.collect::<Result<HashMap<_, _>, _>>().map_err(e)?;
            v
        };
        // Charges billed on the lines: (line, unit, quantity, unit cost, has time, ticket).
        let charges = q(&format!(
            "SELECT ic.invoice_line_id, ch.unit, ch.quantity, ch.unit_cost, ch.time_entry_id IS NOT NULL, ch.ticket_id FROM invoice_charges ic JOIN charges ch ON ch.id = ic.charge_id
             JOIN invoice_lines l ON l.id = ic.invoice_line_id JOIN invoices i ON i.id = l.invoice_id WHERE {in_range} ORDER BY ic.charge_id"
        ))?;
        // Time billed on the lines, through a contract's hourly line or through a charge.
        let time = q(&format!(
            "SELECT * FROM (
               SELECT it.invoice_line_id, x.id, x.tech_id, u.name, x.started_at, x.ended_at, x.ticket_id FROM invoice_time it JOIN time_entries x ON x.id = it.time_entry_id JOIN techs u ON u.id = x.tech_id
                 JOIN invoice_lines l ON l.id = it.invoice_line_id JOIN invoices i ON i.id = l.invoice_id WHERE {in_range}
               UNION ALL
               SELECT ic.invoice_line_id, x.id, x.tech_id, u.name, x.started_at, x.ended_at, x.ticket_id FROM invoice_charges ic JOIN charges ch ON ch.id = ic.charge_id JOIN time_entries x ON x.id = ch.time_entry_id JOIN techs u ON u.id = x.tech_id
                 JOIN invoice_lines l ON l.id = ic.invoice_line_id JOIN invoices i ON i.id = l.invoice_id WHERE {in_range}
             ) ORDER BY 1, 2"
        ))?;
        let mut by_line: BTreeMap<Id, (Cents, Cents, i64, Option<Id>)> = BTreeMap::new(); // product-ish cost, labour cost, minutes, ticket
        for r in &charges {
            let (line, unit, qty, unit_cost, has_time, ticket) = (int(&r[0]), text(&r[1]), int(&r[2]), int(&r[3]), int(&r[4]) == 1, if let V::Integer(i) = &r[5] { Some(*i) } else { None });
            let e = by_line.entry(line).or_default();
            if !has_time {
                e.0 += if unit == "hour" { time_cost(qty, unit_cost) } else { unit_cost * qty };
            }
            e.3 = e.3.or(ticket);
        }
        let mut labour: BTreeMap<String, RepLabour> = BTreeMap::new();
        for r in &time {
            let (line, tech, name, start, end, ticket) = (int(&r[0]), int(&r[2]), text(&r[3]), int(&r[4]), int(&r[5]), int(&r[6]));
            let minutes = ((end - start).max(0) + 59) / 60;
            let day = date_text(date_in_zone(&zone, start));
            let rate = book.get(&tech).and_then(|v| rate_on(v, &day));
            let cost = rate.map(|x| time_cost(minutes, x)).unwrap_or(0);
            let e = by_line.entry(line).or_default();
            e.1 += cost;
            e.2 += minutes;
            e.3 = e.3.or(Some(ticket));
            let l = labour.entry(name.clone()).or_insert(RepLabour { tech: name, minutes: 0, cost: 0, unrated_entries: 0, unrated_minutes: 0 });
            l.minutes += minutes;
            l.cost += cost;
            if rate.is_none() {
                l.unrated_entries += 1;
                l.unrated_minutes += minutes;
            }
        }
        let lines = items
            .into_iter()
            .map(|l| {
                let (extra, labour_cost, minutes, ticket) = by_line.get(&l.line_id).copied().unwrap_or_default();
                RepProfitLine {
                    line_id: l.line_id,
                    invoice: l.invoice,
                    issued_on: l.issued_on,
                    client: l.client,
                    contract: contracts.get(&l.line_id).cloned().unwrap_or_else(|| "No contract".into()),
                    service: l.item_name,
                    project: ticket.and_then(|t| projects.get(&t).cloned()).unwrap_or_else(|| "No project".into()),
                    revenue: l.amount,
                    product_cost: kept.get(&l.line_id).copied().unwrap_or(0) + extra,
                    labour_cost,
                    labour_minutes: minutes,
                }
            })
            .collect();
        Ok(ProfitData { lines, labour: labour.into_values().collect() })
    }
}
