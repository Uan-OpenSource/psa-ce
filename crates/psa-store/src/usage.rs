//! Usage counts (#31). Layout 31: `usage_counts`, one row per count recorded for a usage line
//! (a per-unit service's contract line) and month, never changed. A per-unit line that existed
//! before gets its quantity as a count from its contract's start month, so it bills as before.
//! Rules in words: `psa_core::usage`.

use crate::billing::{contract_in, LINE_KIND, LINE_KIND_31};
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

pub(crate) fn layout31(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(&format!(
        r#"
CREATE TABLE usage_counts (
  id INTEGER PRIMARY KEY,
  contract_line_id INTEGER NOT NULL REFERENCES contract_lines(id),
  month TEXT NOT NULL CHECK (month GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
  units INTEGER NOT NULL CHECK (units BETWEEN 0 AND 100000),
  source TEXT NOT NULL CHECK (source IN ('hand','contract','upgrade','import')),
  note TEXT NOT NULL DEFAULT '',
  entered_by INTEGER REFERENCES techs(id),
  entered_at INTEGER NOT NULL
);
CREATE INDEX usage_counts_line ON usage_counts(contract_line_id, month);
CREATE TRIGGER usage_counts_no_update BEFORE UPDATE ON usage_counts BEGIN SELECT RAISE(ABORT, 'usage counts are history; record a new count'); END;
CREATE TRIGGER usage_counts_no_delete BEFORE DELETE ON usage_counts BEGIN SELECT RAISE(ABORT, 'usage counts are history; record a new count'); END;
INSERT INTO usage_counts(contract_line_id, month, units, source, entered_at)
  SELECT l.id, substr(c.start_on, 1, 7), l.quantity, 'upgrade', 0
  FROM contract_lines l JOIN contracts c ON c.id = l.contract_id
  WHERE l.removed = 0 AND ({LINE_KIND_31}) = 'usage';
"#
    ))
}

fn count_from_row(r: &rusqlite::Row) -> rusqlite::Result<UsageCount> {
    Ok(UsageCount {
        id: r.get(0)?,
        line_id: r.get(1)?,
        month: r.get(2)?,
        units: r.get(3)?,
        source: UsageSource::from_key(&r.get::<_, String>(4)?).unwrap_or(UsageSource::Hand),
        note: r.get(5)?,
        entered_by: r.get(6)?,
        entered_at: r.get(7)?,
    })
}

pub(crate) fn usage_counts_in(conn: &Connection, line_id: Id) -> R<Vec<UsageCount>> {
    let mut st = conn
        .prepare("SELECT id, contract_line_id, month, units, source, note, entered_by, entered_at FROM usage_counts WHERE contract_line_id=?1 ORDER BY month, id")
        .map_err(e)?;
    let v = st.query_map([line_id], count_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
    Ok(v)
}

/// The last month a line billed ("2026-11"), from the months charged on invoices.
pub(crate) fn last_billed_in(conn: &Connection, line_id: Id) -> R<Option<String>> {
    conn.query_row("SELECT substr(MAX(month_start), 1, 7) FROM invoice_months WHERE contract_line_id=?1", [line_id], |r| r.get::<_, Option<String>>(0))
        .optional()
        .map_err(e)
        .map(Option::flatten)
}

fn insert_count(tx: &Connection, line_id: Id, month: &str, units: i64, source: UsageSource, note: &str, by: Option<Id>, now: Ts) -> R<Id> {
    tx.execute(
        "INSERT INTO usage_counts(contract_line_id, month, units, source, note, entered_by, entered_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![line_id, month, units, source.key(), note.trim(), by, now],
    )
    .map_err(e)?;
    Ok(tx.last_insert_rowid())
}

/// After a contract is saved: a usage line with no count starts with the count typed on the
/// contract from the contract's start month; a saved line whose count was changed on the
/// contract gets that count from this month (or the month after the last one billed).
pub(crate) fn sync_contract_counts(tx: &Transaction, contract_id: Id, typed: &[(Id, i64)], today: NaiveDate, now: Ts) -> R<()> {
    let c = contract_in(tx, contract_id)?;
    let start = parse_date(&c.start_on).map(usage_month).unwrap_or_else(|_| usage_month(today));
    for l in c.lines.iter().filter(|l| l.kind == LineKind::Usage) {
        let counts = usage_counts_in(tx, l.id)?;
        let from_after_billed = |m: String| match last_billed_in(tx, l.id) {
            Ok(Some(b)) if m <= b => Ok(next_month(&b)),
            Ok(_) => Ok(m),
            Err(x) => Err(x),
        };
        if counts.is_empty() {
            insert_count(tx, l.id, &from_after_billed(start.clone())?, l.quantity, UsageSource::Contract, "", None, now)?;
        } else if let Some((_, q)) = typed.iter().find(|(id, _)| *id == l.id) {
            if units_for_month(&counts, "9999-12") != Some(*q) {
                insert_count(tx, l.id, &from_after_billed(usage_month(today))?, *q, UsageSource::Contract, "Changed on the contract", None, now)?;
            }
        }
    }
    Ok(())
}

/// A usage line of a client's contract, with its counts.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageLine {
    pub contract_id: Id,
    pub contract: String,
    pub line: ContractLine,
    pub counts: Vec<UsageCount>,
    pub last_billed: Option<String>,
    /// The contract is active this month.
    pub active: bool,
}

impl Desk {
    /// A line's counts, oldest month first.
    pub fn usage_counts(&self, line_id: Id) -> R<Vec<UsageCount>> {
        usage_counts_in(&self.conn, line_id)
    }

    /// The usage lines of a client's contracts that have not ended, oldest contract first.
    pub fn usage_lines(&self, client_id: Id, today: NaiveDate) -> R<Vec<UsageLine>> {
        let mut out = vec![];
        let mut contracts = self.contracts(Some(client_id))?;
        contracts.sort_by(|a, b| a.start_on.cmp(&b.start_on).then(a.id.cmp(&b.id)));
        for c in contracts.into_iter().filter(|c| c.state(today) != ContractState::Ended) {
            for l in c.lines.iter().filter(|l| l.kind == LineKind::Usage) {
                out.push(UsageLine {
                    contract_id: c.id,
                    contract: c.name.clone(),
                    counts: self.usage_counts(l.id)?,
                    last_billed: last_billed_in(&self.conn, l.id)?,
                    active: c.active_on(today),
                    line: l.clone(),
                });
            }
        }
        Ok(out)
    }

    /// Records a count for a usage line from a month on (typed "2026-12").
    pub fn record_usage(&mut self, line_id: Id, month: &str, units: i64, note: &str, source: UsageSource, by: Option<Id>, now: Ts) -> R<Id> {
        let month = parse_usage_month(month)?;
        validate_usage_units(units)?;
        validate_usage_note(note)?;
        let contract_id: Option<Id> = self
            .conn
            .query_row(&format!("SELECT contract_id FROM contract_lines WHERE id=?1 AND removed=0 AND ({LINE_KIND}) = 'usage'"), [line_id], |r| r.get(0))
            .optional()
            .map_err(e)?;
        let Some(contract_id) = contract_id else {
            return Err("That is not a per-unit line of a contract. Choose the line again.".into());
        };
        let c = self.contract(contract_id)?;
        if let Some(end) = &c.end_on {
            if month.as_str() > &end[..7] {
                return Err(format!("{} ends on {}; there is nothing to count after it.", c.name, fmt_date_short(parse_date(end)?)));
            }
        }
        validate_usage_month(&month, last_billed_in(&self.conn, line_id)?.as_deref())?;
        let tx = self.conn.transaction().map_err(e)?;
        let id = insert_count(&tx, line_id, &month, units, source, note, by, now)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }
}
