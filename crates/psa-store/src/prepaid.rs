//! Prepaid hour blocks (#32). Layout 23: the ledger, append-only. The balance is its sum. Charges
//! call these hooks (#50): a charge of a "Prepay hours" item that bills is a purchase; a labour
//! charge that draws prepaid hours is a draw; removing either undoes it with a new entry. A
//! recurring run (#52) tops up with a charge of the client's Prepay hours item, so the top-up is
//! billed on the run's invoice like any purchase.

use crate::charges::add_charge_in;
use crate::{e, Desk, NewCharge, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};

pub(crate) fn layout23(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE prepaid_ledger (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  at INTEGER NOT NULL,
  on_date TEXT NOT NULL,
  minutes INTEGER NOT NULL CHECK (minutes <> 0),
  kind TEXT NOT NULL CHECK (kind IN ('purchase','top_up','draw','return','cancel')),
  charge_id INTEGER REFERENCES charges(id),
  note TEXT NOT NULL DEFAULT '',
  by_id INTEGER REFERENCES techs(id),
  CHECK ((kind IN ('purchase','top_up','return') AND minutes > 0) OR (kind IN ('draw','cancel') AND minutes < 0))
);
CREATE INDEX prepaid_ledger_client ON prepaid_ledger(client_id, at);
CREATE TRIGGER prepaid_ledger_no_delete BEFORE DELETE ON prepaid_ledger BEGIN SELECT RAISE(ABORT, 'the prepaid ledger is history'); END;
CREATE TRIGGER prepaid_ledger_no_update BEFORE UPDATE ON prepaid_ledger BEGIN SELECT RAISE(ABORT, 'the prepaid ledger is history'); END;
-- The balance never goes below zero.
CREATE TRIGGER prepaid_ledger_not_negative AFTER INSERT ON prepaid_ledger
WHEN (SELECT SUM(minutes) FROM prepaid_ledger WHERE client_id = NEW.client_id) < 0
BEGIN SELECT RAISE(ABORT, 'prepaid hours cannot go below zero'); END;
"#,
    )
}

fn entry_from_row(r: &Row) -> rusqlite::Result<PrepaidEntry> {
    Ok(PrepaidEntry {
        id: r.get(0)?,
        client_id: r.get(1)?,
        at: r.get(2)?,
        on: r.get(3)?,
        minutes: r.get(4)?,
        kind: PrepaidKind::from_key(&r.get::<_, String>(5)?).unwrap_or(PrepaidKind::Draw),
        charge_id: r.get(6)?,
        note: r.get(7)?,
    })
}

fn today_in(tx: &rusqlite::Connection, now: Ts) -> R<String> {
    let zone: String = tx.query_row("SELECT time_zone FROM company WHERE id=1", [], |r| r.get(0)).map_err(e)?;
    Ok(date_text(date_in_zone(&zone, now)))
}

fn add(tx: &Transaction, client_id: Id, minutes: i64, kind: PrepaidKind, charge_id: Option<Id>, note: &str, by: Option<Id>, now: Ts) -> R<()> {
    let on = today_in(tx, now)?;
    tx.execute(
        "INSERT INTO prepaid_ledger(client_id, at, on_date, minutes, kind, charge_id, note, by_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![client_id, now, on, minutes, kind.key(), charge_id, note, by],
    )
    .map_err(|x| {
        if x.to_string().contains("below zero") {
            "Prepaid hours cannot go below zero.".to_string()
        } else {
            e(x)
        }
    })?;
    Ok(())
}

/// The client's prepaid minutes left.
pub(crate) fn left_in(tx: &rusqlite::Connection, client_id: Id) -> R<i64> {
    tx.query_row("SELECT COALESCE(SUM(minutes), 0) FROM prepaid_ledger WHERE client_id=?1", [client_id], |r| r.get(0)).map_err(e)
}

/// A charge was made: it drew `drawn` minutes, and/or it is a purchase of prepaid hours.
pub(crate) fn charge_added(tx: &Transaction, charge_id: Id, client_id: Id, drawn: i64, purchase: Option<(i64, PrepaidKind)>, by: Option<Id>, now: Ts) -> R<()> {
    if drawn > 0 {
        add(tx, client_id, -drawn, PrepaidKind::Draw, Some(charge_id), "", by, now)?;
    }
    if let Some((minutes, kind)) = purchase {
        add(tx, client_id, minutes, kind, Some(charge_id), "", by, now)?;
    }
    Ok(())
}

/// A charge was removed: drawn hours come back; bought hours go, if they are not used yet.
pub(crate) fn charge_removed(tx: &Transaction, c: &Charge, by: Option<Id>, now: Ts) -> R<()> {
    if c.prepaid_minutes > 0 {
        add(tx, c.client_id, c.prepaid_minutes, PrepaidKind::Return, Some(c.id), "", by, now)?;
    }
    let bought: i64 = tx
        .query_row("SELECT COALESCE(SUM(minutes), 0) FROM prepaid_ledger WHERE charge_id=?1 AND kind IN ('purchase','top_up')", [c.id], |r| r.get(0))
        .map_err(e)?;
    if bought > 0 {
        if left_in(tx, c.client_id)? < bought {
            return Err("Some of these prepaid hours are already used, so the purchase cannot be taken back. Remove the charges that used them first.".into());
        }
        add(tx, c.client_id, -bought, PrepaidKind::Cancel, Some(c.id), "", by, now)?;
    }
    Ok(())
}

/// A recurring run's top-up: a charge of the client's Prepay hours item, billed on the run's
/// invoice. Sentences for the run's notes.
pub(crate) fn run_top_up(tx: &Transaction, p: &RecurringPlan, _period_start: &str, now: Ts) -> R<Vec<String>> {
    if p.prepaid_top_up_minutes <= 0 {
        return Ok(vec![]);
    }
    let item: Option<Id> = tx
        .query_row("SELECT id FROM charge_items WHERE category='prepay_hours' AND unit='hour' AND retired=0 ORDER BY id LIMIT 1", [], |r| r.get(0))
        .optional()
        .map_err(e)?;
    let Some(item) = item else {
        return Ok(vec!["Prepaid hours not topped up: there is no Prepay hours charge item (Settings > Charge items).".into()]);
    };
    add_charge_in(tx, &NewCharge { client_id: Some(p.client_id), item_id: item, quantity: Some(p.prepaid_top_up_minutes), description: "Prepaid hours top-up".into(), top_up: true, ..Default::default() }, None, now)?;
    Ok(vec![format!("Prepaid hours topped up by {}.", fmt_minutes(p.prepaid_top_up_minutes))])
}

impl Desk {
    pub fn prepaid_left(&self, client_id: Id) -> R<i64> {
        left_in(&self.conn, client_id)
    }

    /// The client's ledger, oldest first.
    pub fn prepaid_ledger(&self, client_id: Id) -> R<Vec<PrepaidEntry>> {
        let mut st = self.conn.prepare("SELECT id, client_id, at, on_date, minutes, kind, charge_id, note FROM prepaid_ledger WHERE client_id=?1 ORDER BY at, id").map_err(e)?;
        let rows = st.query_map([client_id], entry_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    /// Balance, statement and alert together (None when the client never had prepaid hours).
    pub fn prepaid_summary(&self, client_id: Id) -> R<Option<(i64, Vec<StatementRow>, Option<PrepaidAlert>)>> {
        let ledger = self.prepaid_ledger(client_id)?;
        if ledger.is_empty() {
            return Ok(None);
        }
        let statement = prepaid_statement(&ledger);
        let last_bought = ledger.iter().rev().find(|x| matches!(x.kind, PrepaidKind::Purchase | PrepaidKind::TopUp)).map(|x| x.minutes).unwrap_or(0);
        let alert = prepaid_alert(&statement, last_bought);
        Ok(Some((left_in(&self.conn, client_id)?, statement, alert)))
    }

    /// Clients whose prepaid hours raise an alert, with the alert.
    pub fn prepaid_alerts(&self) -> R<Vec<(Id, PrepaidAlert, i64)>> {
        let ids: Vec<Id> = {
            let mut st = self.conn.prepare("SELECT DISTINCT client_id FROM prepaid_ledger ORDER BY client_id").map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        let mut out = Vec::new();
        for id in ids {
            if let Some((left, _, Some(a))) = self.prepaid_summary(id)? {
                out.push((id, a, left));
            }
        }
        Ok(out)
    }
}
