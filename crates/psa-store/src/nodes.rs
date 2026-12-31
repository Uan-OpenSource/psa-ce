//! Per-node billing (#67). Layout 44: node types are asset types with a `billable` flag (the
//! starting types added, Workstation and Phone or tablet renamed PC and Mobile); assets keep the
//! device kind and last check-in the RMM reported and whether a person chose their type; the
//! mapping table and default type; rate cards on contract and template lines; per client and
//! month snapshots of the assets counted (an asset once per month, the first snapshot wins) and
//! the assets left out; counts typed by hand; and which node type and month each invoice line
//! bills. Rules in words: `psa_core::nodes`.

use crate::charges::grant_new;
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

pub(crate) fn layout44(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
ALTER TABLE asset_types ADD COLUMN billable INTEGER NOT NULL DEFAULT 0;
ALTER TABLE assets ADD COLUMN type_by_hand INTEGER NOT NULL DEFAULT 0;
ALTER TABLE assets ADD COLUMN device_kind TEXT NOT NULL DEFAULT '';
ALTER TABLE assets ADD COLUMN last_seen_at INTEGER;
CREATE TABLE node_type_rules (
  id INTEGER PRIMARY KEY,
  source TEXT NOT NULL CHECK (source IN ('any','level','action1')),
  pattern TEXT NOT NULL CHECK (length(trim(pattern)) > 0),
  type_id INTEGER NOT NULL REFERENCES asset_types(id)
);
CREATE UNIQUE INDEX node_type_rules_one ON node_type_rules(source, pattern COLLATE NOCASE);
CREATE TABLE node_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  default_type_id INTEGER REFERENCES asset_types(id)
);
CREATE TABLE node_cards (
  owner TEXT NOT NULL CHECK (owner IN ('contract','template')),
  line_id INTEGER NOT NULL,
  checked_in_only INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (owner, line_id)
);
CREATE TABLE node_rates (
  owner TEXT NOT NULL CHECK (owner IN ('contract','template')),
  line_id INTEGER NOT NULL,
  type_id INTEGER NOT NULL REFERENCES asset_types(id),
  rate INTEGER NOT NULL CHECK (rate >= 0),
  PRIMARY KEY (owner, line_id, type_id)
);
CREATE TABLE node_snapshots (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  month TEXT NOT NULL CHECK (month GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
  month_start TEXT NOT NULL,
  contract_line_id INTEGER NOT NULL REFERENCES contract_lines(id),
  source TEXT NOT NULL DEFAULT 'assets' CHECK (source = 'assets'),
  checked_in_only INTEGER NOT NULL,
  checked_in_since INTEGER,
  taken_at INTEGER NOT NULL,
  UNIQUE (client_id, month)
);
-- An asset is counted in one snapshot per month: the first one wins.
CREATE TABLE node_snapshot_assets (
  snapshot_id INTEGER NOT NULL REFERENCES node_snapshots(id),
  month TEXT NOT NULL,
  asset_id INTEGER NOT NULL REFERENCES assets(id),
  asset_name TEXT NOT NULL,
  type_id INTEGER NOT NULL REFERENCES asset_types(id),
  type_name TEXT NOT NULL,
  PRIMARY KEY (snapshot_id, asset_id),
  UNIQUE (month, asset_id)
);
CREATE TABLE node_snapshot_skips (
  snapshot_id INTEGER NOT NULL REFERENCES node_snapshots(id),
  asset_id INTEGER NOT NULL REFERENCES assets(id),
  asset_name TEXT NOT NULL,
  type_id INTEGER NOT NULL REFERENCES asset_types(id),
  type_name TEXT NOT NULL,
  reason TEXT NOT NULL CHECK (reason IN ('counted_elsewhere','not_checked_in')),
  detail TEXT NOT NULL,
  PRIMARY KEY (snapshot_id, asset_id)
);
CREATE TRIGGER node_snapshots_no_update BEFORE UPDATE ON node_snapshots BEGIN SELECT RAISE(ABORT, 'a node snapshot is kept as taken'); END;
CREATE TRIGGER node_snapshots_no_delete BEFORE DELETE ON node_snapshots BEGIN SELECT RAISE(ABORT, 'a node snapshot is kept as taken'); END;
CREATE TRIGGER node_snapshot_assets_no_update BEFORE UPDATE ON node_snapshot_assets BEGIN SELECT RAISE(ABORT, 'a node snapshot is kept as taken'); END;
CREATE TRIGGER node_snapshot_assets_no_delete BEFORE DELETE ON node_snapshot_assets BEGIN SELECT RAISE(ABORT, 'a node snapshot is kept as taken'); END;
CREATE TRIGGER node_snapshot_skips_no_update BEFORE UPDATE ON node_snapshot_skips BEGIN SELECT RAISE(ABORT, 'a node snapshot is kept as taken'); END;
CREATE TRIGGER node_snapshot_skips_no_delete BEFORE DELETE ON node_snapshot_skips BEGIN SELECT RAISE(ABORT, 'a node snapshot is kept as taken'); END;
CREATE TABLE node_counts (
  id INTEGER PRIMARY KEY,
  contract_line_id INTEGER NOT NULL REFERENCES contract_lines(id),
  type_id INTEGER NOT NULL REFERENCES asset_types(id),
  month TEXT NOT NULL CHECK (month GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
  units INTEGER NOT NULL CHECK (units BETWEEN 0 AND 100000),
  note TEXT NOT NULL CHECK (length(trim(note)) > 0),
  entered_by INTEGER REFERENCES techs(id),
  entered_at INTEGER NOT NULL
);
CREATE INDEX node_counts_line ON node_counts(contract_line_id, month);
CREATE TRIGGER node_counts_no_update BEFORE UPDATE ON node_counts BEGIN SELECT RAISE(ABORT, 'node counts are history; record a new count'); END;
CREATE TRIGGER node_counts_no_delete BEFORE DELETE ON node_counts BEGIN SELECT RAISE(ABORT, 'node counts are history; record a new count'); END;
-- Which node type and month an invoice line bills; each (line, type, month) once.
CREATE TABLE invoice_node_months (
  invoice_line_id INTEGER PRIMARY KEY REFERENCES invoice_lines(id),
  contract_line_id INTEGER NOT NULL REFERENCES contract_lines(id),
  type_id INTEGER NOT NULL REFERENCES asset_types(id),
  month TEXT NOT NULL,
  month_start TEXT NOT NULL,
  snapshot_id INTEGER NOT NULL REFERENCES node_snapshots(id),
  asset_units INTEGER NOT NULL,
  typed_count_id INTEGER REFERENCES node_counts(id),
  UNIQUE (contract_line_id, type_id, month)
);
CREATE INDEX invoice_node_months_line ON invoice_node_months(contract_line_id, month);
CREATE TRIGGER invoice_node_months_locked_insert BEFORE INSERT ON invoice_node_months
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = NEW.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
CREATE TRIGGER invoice_node_months_locked_update BEFORE UPDATE ON invoice_node_months
BEGIN SELECT RAISE(ABORT, 'a billed node month stays on its line; remove the line from the draft instead'); END;
CREATE TRIGGER invoice_node_months_locked_delete BEFORE DELETE ON invoice_node_months
WHEN (SELECT i.state FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE l.id = OLD.invoice_line_id) = 'finalized'
BEGIN SELECT RAISE(ABORT, 'a finalized invoice cannot change'); END;
"#,
    )?;
    // The starting node types: the old starting Workstation and Phone or tablet become PC and
    // Mobile (same ids, same assets) unless a type has that name already; the rest are added.
    for (old, new) in [("Workstation", "PC"), ("Phone or tablet", "Mobile")] {
        tx.execute(
            "UPDATE asset_types SET name=?2 WHERE name=?1 COLLATE NOCASE AND NOT EXISTS (SELECT 1 FROM asset_types WHERE name=?2 COLLATE NOCASE)",
            params![old, new],
        )?;
    }
    for name in STARTING_NODE_TYPES {
        tx.execute("INSERT OR IGNORE INTO asset_types(name) VALUES (?1)", [name])?;
        tx.execute("UPDATE asset_types SET billable=1 WHERE name=?1 COLLATE NOCASE", [name])?;
    }
    // Assets the old sync made were Workstation (now PC) or Server; any other type on an RMM
    // asset was chosen by a person, and every hand-made asset's type is a person's choice.
    tx.execute(
        "UPDATE assets SET type_by_hand=1 WHERE external_source IS NULL OR external_source NOT IN ('level','action1')
           OR type_id NOT IN (SELECT id FROM asset_types WHERE name IN ('PC','Server') COLLATE NOCASE)",
        [],
    )?;
    for (source, pattern, type_name) in starting_node_rules() {
        tx.execute(
            "INSERT OR IGNORE INTO node_type_rules(source, pattern, type_id) SELECT ?1, ?2, id FROM asset_types WHERE name=?3 COLLATE NOCASE",
            params![source, pattern, type_name],
        )?;
    }
    tx.execute("INSERT INTO node_settings(id, default_type_id) VALUES (1, (SELECT id FROM asset_types WHERE name=?1 COLLATE NOCASE))", [NODE_DEFAULT_TYPE])?;
    grant_new(tx, &[(2, Area::Nodes, &[Verb::View, Verb::Edit]), (4, Area::Nodes, &[Verb::View, Verb::Edit])])
}

/// "contract" or "template": whose line a rate card belongs to.
pub(crate) fn card_in(conn: &Connection, owner: &str, line_id: Id) -> R<NodeCard> {
    let checked: Option<bool> = conn.query_row("SELECT checked_in_only FROM node_cards WHERE owner=?1 AND line_id=?2", params![owner, line_id], |r| r.get(0)).optional().map_err(e)?;
    let mut st = conn.prepare("SELECT type_id, rate FROM node_rates WHERE owner=?1 AND line_id=?2 ORDER BY type_id").map_err(e)?;
    let rates = st.query_map(params![owner, line_id], |r| Ok(NodeRate { type_id: r.get(0)?, rate: r.get(1)? })).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
    Ok(NodeCard { rates, checked_in_only: checked.unwrap_or(false) })
}

/// Fills the rate card of each Managed nodes line.
pub(crate) fn attach_cards(conn: &Connection, owner: &str, lines: &mut [ContractLine]) -> R<()> {
    for l in lines.iter_mut().filter(|l| l.kind == LineKind::Nodes) {
        l.nodes = card_in(conn, owner, l.id)?;
    }
    Ok(())
}

/// Replaces a line's rate card (none for other lines).
pub(crate) fn write_card(tx: &Transaction, owner: &str, line_id: Id, l: &ContractLine) -> R<()> {
    tx.execute("DELETE FROM node_rates WHERE owner=?1 AND line_id=?2", params![owner, line_id]).map_err(e)?;
    tx.execute("DELETE FROM node_cards WHERE owner=?1 AND line_id=?2", params![owner, line_id]).map_err(e)?;
    if l.kind != LineKind::Nodes {
        return Ok(());
    }
    tx.execute("INSERT INTO node_cards(owner, line_id, checked_in_only) VALUES (?1,?2,?3)", params![owner, line_id, l.nodes.checked_in_only]).map_err(e)?;
    for r in &l.nodes.rates {
        tx.execute("INSERT INTO node_rates(owner, line_id, type_id, rate) VALUES (?1,?2,?3,?4)", params![owner, line_id, r.type_id, r.rate]).map_err(e)?;
    }
    Ok(())
}

/// What a snapshot holds, read back.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeSnapshot {
    pub id: Id,
    pub client_id: Id,
    pub month: String,
    pub month_start: String,
    pub line_id: Id,
    pub checked_in_only: bool,
    pub checked_in_since: Option<Ts>,
    pub taken_at: Ts,
    /// (asset id, name, type id, type name), by type name then asset name.
    pub counted: Vec<(Id, String, Id, String)>,
    /// (asset id, name, type name, reason, sentence).
    pub skipped: Vec<(Id, String, String, NodeSkipReason, String)>,
}

/// A client's month of per-node billing: the snapshot, what it bills per type, and what
/// changed since the client's previous snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct NodePeriod {
    pub snapshot: NodeSnapshot,
    pub bills: Vec<NodeBill>,
    pub previous_month: Option<String>,
    pub changes: Vec<NodeChange>,
}

/// A Managed nodes line of a client's contract, with what this month would count now.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeLineState {
    pub contract_id: Id,
    pub contract: String,
    pub line: ContractLine,
    pub active: bool,
    /// The assets that would count if the snapshot were taken now, priced.
    pub preview: Vec<NodeBill>,
    /// Those assets: (asset id, name, type name).
    pub live: Vec<(Id, String, String)>,
    /// Months with a snapshot, newest first.
    pub months: Vec<String>,
    pub counts: Vec<NodeCount>,
    /// The last month billed ("2026-11").
    pub last_billed: Option<String>,
}

/// One month of a nodes line put on a draft.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NodeDraft {
    pub draft: DraftLine,
    pub bill: NodeBill,
    pub line_id: Id,
    pub month: String,
    pub month_start: NaiveDate,
    pub snapshot_id: Id,
}

fn snapshot_in(conn: &Connection, id: Id) -> R<NodeSnapshot> {
    let mut s = conn
        .query_row(
            "SELECT id, client_id, month, month_start, contract_line_id, checked_in_only, checked_in_since, taken_at FROM node_snapshots WHERE id=?1",
            [id],
            |r| {
                Ok(NodeSnapshot {
                    id: r.get(0)?,
                    client_id: r.get(1)?,
                    month: r.get(2)?,
                    month_start: r.get(3)?,
                    line_id: r.get(4)?,
                    checked_in_only: r.get(5)?,
                    checked_in_since: r.get(6)?,
                    taken_at: r.get(7)?,
                    counted: vec![],
                    skipped: vec![],
                })
            },
        )
        .optional()
        .map_err(e)?
        .ok_or("That node snapshot does not exist.")?;
    let mut st = conn.prepare("SELECT asset_id, asset_name, type_id, type_name FROM node_snapshot_assets WHERE snapshot_id=?1 ORDER BY type_name COLLATE NOCASE, asset_name COLLATE NOCASE, asset_id").map_err(e)?;
    s.counted = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
    let mut st = conn.prepare("SELECT asset_id, asset_name, type_name, reason, detail FROM node_snapshot_skips WHERE snapshot_id=?1 ORDER BY type_name COLLATE NOCASE, asset_name COLLATE NOCASE").map_err(e)?;
    s.skipped = st
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, NodeSkipReason::from_key(&r.get::<_, String>(3)?).unwrap_or(NodeSkipReason::NotCheckedIn), r.get(4)?)))
        .map_err(e)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e)?;
    Ok(s)
}

fn node_counts_in(conn: &Connection, line_id: Id) -> R<Vec<NodeCount>> {
    let mut st = conn.prepare("SELECT id, contract_line_id, type_id, month, units, note, entered_by, entered_at FROM node_counts WHERE contract_line_id=?1 ORDER BY month, id").map_err(e)?;
    let v = st
        .query_map([line_id], |r| Ok(NodeCount { id: r.get(0)?, line_id: r.get(1)?, type_id: r.get(2)?, month: r.get(3)?, units: r.get(4)?, note: r.get(5)?, entered_by: r.get(6)?, entered_at: r.get(7)? }))
        .map_err(e)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e)?;
    Ok(v)
}

fn last_node_month_in(conn: &Connection, line_id: Id) -> R<Option<String>> {
    conn.query_row("SELECT MAX(month) FROM invoice_node_months WHERE contract_line_id=?1", [line_id], |r| r.get::<_, Option<String>>(0)).map_err(e)
}

impl Desk {
    // ------------------------------------------------------------ node types and mapping

    /// Active assets of a type, every client.
    pub fn active_assets_of_type(&self, type_id: Id) -> R<i64> {
        self.conn.query_row("SELECT COUNT(*) FROM assets WHERE type_id=?1 AND retired=0", [type_id], |r| r.get(0)).map_err(e)
    }

    pub fn node_types(&self) -> R<Vec<NodeTypeInfo>> {
        Ok(self.asset_types()?.into_iter().map(|t| NodeTypeInfo { id: t.id, name: t.name, billable: t.billable, retired: t.retired }).collect())
    }

    /// Ticks or unticks a type as a billable node type.
    pub fn set_node_type_billable(&mut self, type_id: Id, billable: bool) -> R<()> {
        let t = self.asset_type(type_id)?;
        if billable && t.retired {
            return Err(format!("{} is retired. Restore it first (Settings > Node types or Asset types).", t.name));
        }
        self.conn.execute("UPDATE asset_types SET billable=?2 WHERE id=?1", params![type_id, billable]).map_err(e)?;
        Ok(())
    }

    pub fn node_rules(&self) -> R<Vec<NodeTypeRule>> {
        let mut st = self.conn.prepare("SELECT id, source, pattern, type_id FROM node_type_rules ORDER BY source = 'any', source, pattern COLLATE NOCASE").map_err(e)?;
        let v = st.query_map([], |r| Ok(NodeTypeRule { id: r.get(0)?, source: r.get(1)?, pattern: r.get(2)?, type_id: r.get(3)? })).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    fn active_type(&self, type_id: Id) -> R<AssetType> {
        let t = self.asset_type(type_id)?;
        if t.retired {
            return Err(format!("{} is retired. Choose another node type.", t.name));
        }
        Ok(t)
    }

    /// Adds (id 0) or changes a mapping rule.
    pub fn save_node_rule(&mut self, r: &NodeTypeRule) -> R<Id> {
        validate_node_rule(r)?;
        self.active_type(r.type_id)?;
        let dup = |x: rusqlite::Error| if x.to_string().contains("UNIQUE") { format!("There is already a rule for {} devices whose kind contains \"{}\".", node_source_label(&r.source), r.pattern.trim()) } else { e(x) };
        if r.id == 0 {
            self.conn.execute("INSERT INTO node_type_rules(source, pattern, type_id) VALUES (?1,?2,?3)", params![r.source, r.pattern.trim(), r.type_id]).map_err(dup)?;
            Ok(self.conn.last_insert_rowid())
        } else {
            if self.conn.execute("UPDATE node_type_rules SET source=?2, pattern=?3, type_id=?4 WHERE id=?1", params![r.id, r.source, r.pattern.trim(), r.type_id]).map_err(dup)? == 0 {
                return Err("That rule does not exist.".into());
            }
            Ok(r.id)
        }
    }

    /// Mapping rules are settings, not history: a rule can be taken out.
    pub fn remove_node_rule(&mut self, id: Id) -> R<()> {
        if self.conn.execute("DELETE FROM node_type_rules WHERE id=?1", [id]).map_err(e)? == 0 {
            return Err("That rule does not exist.".into());
        }
        Ok(())
    }

    pub fn node_default_type(&self) -> R<Option<Id>> {
        self.conn.query_row("SELECT default_type_id FROM node_settings WHERE id=1", [], |r| r.get(0)).optional().map_err(e).map(Option::flatten)
    }

    pub fn set_node_default_type(&mut self, type_id: Option<Id>) -> R<()> {
        if let Some(t) = type_id {
            self.active_type(t)?;
        }
        self.conn.execute("INSERT INTO node_settings(id, default_type_id) VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET default_type_id=excluded.default_type_id", [type_id]).map_err(e)?;
        Ok(())
    }

    /// The node type a device of `source` and `kind` maps to now (rules and default of active
    /// types only).
    pub fn node_type_for_device(&self, source: &str, kind: &str) -> R<Option<Id>> {
        let active: Vec<Id> = self.asset_types()?.into_iter().filter(|t| !t.retired).map(|t| t.id).collect();
        let rules: Vec<NodeTypeRule> = self.node_rules()?.into_iter().filter(|r| active.contains(&r.type_id)).collect();
        let default = self.node_default_type()?.filter(|d| active.contains(d));
        Ok(node_type_for(source, kind, &rules, default))
    }

    /// Device kinds the RMMs reported: (source, kind, assets, the type they map to now).
    pub fn node_kinds_seen(&self) -> R<Vec<(String, String, i64, Option<Id>)>> {
        let rows: Vec<(String, String, i64)> = {
            let mut st = self
                .conn
                .prepare("SELECT external_source, device_kind, COUNT(*) FROM assets WHERE device_kind <> '' AND external_source IS NOT NULL AND retired=0 GROUP BY external_source, device_kind ORDER BY external_source, device_kind COLLATE NOCASE")
                .map_err(e)?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        rows.into_iter().map(|(s, k, n)| Ok((s.clone(), k.clone(), n, self.node_type_for_device(&s, &k)?))).collect()
    }

    /// Maps every RMM asset whose type no person chose again from its device kind (after the
    /// mapping changed, without waiting for the next check). Returns how many changed type.
    pub fn apply_node_rules(&mut self, now: Ts) -> R<usize> {
        let rows: Vec<(Id, String, String, Id)> = {
            let mut st = self.conn.prepare("SELECT id, external_source, device_kind, type_id FROM assets WHERE type_by_hand=0 AND external_source IS NOT NULL AND device_kind <> ''").map_err(e)?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        let mut n = 0;
        for (id, source, kind, type_id) in rows {
            if let Some(t) = self.node_type_for_device(&source, &kind)?.filter(|t| *t != type_id) {
                self.conn.execute("UPDATE assets SET type_id=?2, updated_at=?3 WHERE id=?1", params![id, t, now]).map_err(e)?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// The asset's type follows the RMM again (the per-asset override taken off): mapped from
    /// the device kind now. Returns the type it has now.
    pub fn follow_rmm_type(&mut self, asset_id: Id, now: Ts) -> R<Id> {
        let a = self.asset(asset_id)?;
        let Some(source) = a.external_source.clone() else {
            return Err(format!("{} is not from an RMM, so its type is always the one chosen here.", a.name));
        };
        let t = self.node_type_for_device(&source, &a.device_kind)?.unwrap_or(a.type_id);
        self.conn.execute("UPDATE assets SET type_by_hand=0, hand_fields='', type_id=?2, updated_at=?3 WHERE id=?1", params![asset_id, t, now]).map_err(e)?;
        Ok(t)
    }

    // ------------------------------------------------------------ snapshots

    fn node_snapshot_for(&self, client_id: Id, month: &str) -> R<Option<Id>> {
        self.conn.query_row("SELECT id FROM node_snapshots WHERE client_id=?1 AND month=?2", params![client_id, month], |r| r.get(0)).optional().map_err(e)
    }

    pub fn node_snapshot(&self, id: Id) -> R<NodeSnapshot> {
        snapshot_in(&self.conn, id)
    }

    /// The client's assets that may count now, and who already counted each this month.
    fn node_candidates(&self, client_id: Id, month: &str) -> R<(Vec<NodeCandidate>, std::collections::HashMap<Id, String>)> {
        let mut st = self
            .conn
            .prepare(
                "SELECT a.id, a.name, a.type_id, t.name, a.last_seen_at FROM assets a JOIN asset_types t ON t.id = a.type_id
                 WHERE a.client_id=?1 AND a.retired=0 AND t.billable=1 ORDER BY t.name COLLATE NOCASE, a.name COLLATE NOCASE, a.id",
            )
            .map_err(e)?;
        let cands = st
            .query_map([client_id], |r| Ok(NodeCandidate { asset_id: r.get(0)?, name: r.get(1)?, type_id: r.get(2)?, type_name: r.get(3)?, last_seen_at: r.get(4)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut st = self
            .conn
            .prepare("SELECT a.asset_id, c.name FROM node_snapshot_assets a JOIN node_snapshots s ON s.id = a.snapshot_id JOIN clients c ON c.id = s.client_id WHERE a.month=?1 AND s.client_id <> ?2")
            .map_err(e)?;
        let elsewhere = st.query_map(params![month, client_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        Ok((cands, elsewhere))
    }

    fn checked_in_since(&self, month_start: NaiveDate) -> R<Ts> {
        Ok(day_start(&self.billing_zone()?, add_months(month_start, -1)))
    }

    /// The client's snapshot for the month slice starting `month_start`, taken now for the
    /// nodes line `line` if there is none yet (the first snapshot is kept for good).
    pub fn take_node_snapshot(&mut self, client_id: Id, month_start: NaiveDate, line: &ContractLine, now: Ts) -> R<Id> {
        let month = usage_month(month_start);
        if let Some(id) = self.node_snapshot_for(client_id, &month)? {
            return Ok(id);
        }
        let (cands, elsewhere) = self.node_candidates(client_id, &month)?;
        let since = if line.nodes.checked_in_only { Some(self.checked_in_since(month_start)?) } else { None };
        let pick = pick_nodes(&cands, &|a| elsewhere.get(&a).cloned(), since);
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO node_snapshots(client_id, month, month_start, contract_line_id, checked_in_only, checked_in_since, taken_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![client_id, month, date_text(month_start), line.id, line.nodes.checked_in_only, since, now],
        )
        .map_err(e)?;
        let id = tx.last_insert_rowid();
        for c in &pick.counted {
            tx.execute(
                "INSERT INTO node_snapshot_assets(snapshot_id, month, asset_id, asset_name, type_id, type_name) VALUES (?1,?2,?3,?4,?5,?6)",
                params![id, month, c.asset_id, c.name, c.type_id, c.type_name],
            )
            .map_err(e)?;
        }
        for (c, why, detail) in &pick.skipped {
            tx.execute(
                "INSERT INTO node_snapshot_skips(snapshot_id, asset_id, asset_name, type_id, type_name, reason, detail) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![id, c.asset_id, c.name, c.type_id, c.type_name, why.key(), detail],
            )
            .map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(id)
    }

    fn type_name_of(&self) -> R<impl Fn(Id) -> String> {
        let types = self.asset_types()?;
        Ok(move |id: Id| types.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_else(|| "Unknown type".into()))
    }

    /// What a snapshot bills on a nodes line, typed counts winning.
    pub fn node_bills_of(&self, line: &ContractLine, snap: &NodeSnapshot) -> R<Vec<NodeBill>> {
        let counted: Vec<(Id, String)> = snap.counted.iter().map(|c| (c.2, c.3.clone())).collect();
        Ok(node_bills(&counted, &node_counts_in(&self.conn, line.id)?, &snap.month, &line.nodes, line.rate, &self.type_name_of()?))
    }

    /// A client's month: its snapshot, what it bills on `line` and the changes since the
    /// client's previous snapshot. None: no snapshot for that month yet.
    pub fn node_period(&self, client_id: Id, month: &str, line: &ContractLine) -> R<Option<NodePeriod>> {
        let Some(id) = self.node_snapshot_for(client_id, month)? else { return Ok(None) };
        let snap = snapshot_in(&self.conn, id)?;
        let prev: Option<Id> = self
            .conn
            .query_row("SELECT id FROM node_snapshots WHERE client_id=?1 AND month < ?2 ORDER BY month DESC LIMIT 1", params![client_id, month], |r| r.get(0))
            .optional()
            .map_err(e)?;
        let prev = prev.map(|p| snapshot_in(&self.conn, p)).transpose()?;
        let flat = |s: &NodeSnapshot| s.counted.iter().map(|c| (c.0, c.1.clone(), c.3.clone())).collect::<Vec<_>>();
        let changes = match &prev {
            Some(p) => node_changes(&flat(p), &flat(&snap)),
            None => vec![],
        };
        Ok(Some(NodePeriod { bills: self.node_bills_of(line, &snap)?, previous_month: prev.map(|p| p.month), changes, snapshot: snap }))
    }

    /// The nodes line of a contract line id, with its card.
    pub fn node_line(&self, line_id: Id) -> R<(Contract, ContractLine)> {
        let cid: Option<Id> = self.conn.query_row("SELECT contract_id FROM contract_lines WHERE id=?1", [line_id], |r| r.get(0)).optional().map_err(e)?;
        let c = self.contract(cid.ok_or("That contract line does not exist.")?)?;
        let l = c.lines.iter().find(|l| l.id == line_id && l.kind == LineKind::Nodes).cloned().ok_or("That is not a Managed nodes line. Choose the line again.")?;
        Ok((c, l))
    }

    /// The Managed nodes lines of a client's contracts that have not ended, with what this
    /// month would count now.
    pub fn node_lines(&self, client_id: Id, today: NaiveDate) -> R<Vec<NodeLineState>> {
        let mut contracts = self.contracts(Some(client_id))?;
        contracts.sort_by(|a, b| a.start_on.cmp(&b.start_on).then(a.id.cmp(&b.id)));
        let month = usage_month(today);
        let (cands, elsewhere) = self.node_candidates(client_id, &month)?;
        let mut out = vec![];
        for c in contracts.into_iter().filter(|c| c.state(today) != ContractState::Ended) {
            for l in c.lines.iter().filter(|l| l.kind == LineKind::Nodes) {
                let since = if l.nodes.checked_in_only { Some(self.checked_in_since(clamped_date(today.year(), today.month(), 1))?) } else { None };
                let pick = pick_nodes(&cands, &|a| elsewhere.get(&a).cloned(), since);
                let counted: Vec<(Id, String)> = pick.counted.iter().map(|x| (x.type_id, x.type_name.clone())).collect();
                let counts = node_counts_in(&self.conn, l.id)?;
                let months: Vec<String> = {
                    let mut st = self.conn.prepare("SELECT month FROM node_snapshots WHERE client_id=?1 ORDER BY month DESC").map_err(e)?;
                    let v = st.query_map([client_id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                    v
                };
                out.push(NodeLineState {
                    live: pick.counted.iter().map(|x| (x.asset_id, x.name.clone(), x.type_name.clone())).collect(),
                    contract_id: c.id,
                    contract: c.name.clone(),
                    preview: node_bills(&counted, &counts, &month, &l.nodes, l.rate, &self.type_name_of()?),
                    active: c.active_on(today),
                    months,
                    counts,
                    last_billed: last_node_month_in(&self.conn, l.id)?,
                    line: l.clone(),
                });
            }
        }
        Ok(out)
    }

    /// Records a count typed by hand for a nodes line, node type and month; it wins over the
    /// asset count for that month only.
    pub fn record_node_count(&mut self, line_id: Id, type_id: Id, month: &str, units: i64, note: &str, by: Option<Id>, now: Ts) -> R<Id> {
        let month = parse_usage_month(month)?;
        validate_node_count(units, note)?;
        let (c, _) = self.node_line(line_id)?;
        let t = self.asset_type(type_id)?;
        if !t.billable {
            return Err(format!("{} is not a billable node type.", t.name));
        }
        if let Some(end) = &c.end_on {
            if month.as_str() > &end[..7] {
                return Err(format!("{} ends on {}; there is nothing to count after it.", c.name, fmt_date_short(parse_date(end)?)));
            }
        }
        if let Some(b) = last_node_month_in(&self.conn, line_id)? {
            validate_usage_month(&month, Some(&b))?;
        }
        self.conn
            .execute(
                "INSERT INTO node_counts(contract_line_id, type_id, month, units, note, entered_by, entered_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![line_id, type_id, month, units, note.trim(), by, now],
            )
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The months of nodes lines on an invoice: (contract line, month), in order.
    pub fn invoice_node_months(&self, invoice_id: Id) -> R<Vec<(Id, String)>> {
        let mut st = self
            .conn
            .prepare("SELECT DISTINCT m.contract_line_id, m.month FROM invoice_node_months m JOIN invoice_lines l ON l.id = m.invoice_line_id WHERE l.invoice_id=?1 ORDER BY m.month, m.contract_line_id")
            .map_err(e)?;
        let v = st.query_map([invoice_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// The node lines a new draft for `period` bills: for each month slice, the oldest active
    /// contract's nodes line, unless that month is billed; its snapshot is taken now if the
    /// client has none for the month (a later draft or a caught-up run uses the same one).
    pub(crate) fn node_drafts(&mut self, client_id: Id, contracts: &[Contract], schedule: &BillingSchedule, period: &Period, services: &[Service], tax_rate: Option<i64>, now: Ts) -> R<Vec<NodeDraft>> {
        let mut ordered: Vec<&Contract> = contracts.iter().collect();
        ordered.sort_by(|a, b| a.start_on.cmp(&b.start_on).then(a.id.cmp(&b.id)));
        let mut out = vec![];
        for m in month_starts(schedule, period) {
            let Some(l) = ordered.iter().filter(|c| c.active_on(m)).find_map(|c| c.lines.iter().find(|l| l.kind == LineKind::Nodes)) else { continue };
            let month = usage_month(m);
            let billed: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM invoice_node_months WHERE contract_line_id=?1 AND month=?2)", params![l.id, month], |r| r.get(0)).map_err(e)?;
            if billed {
                continue;
            }
            let snapshot_id = self.take_node_snapshot(client_id, m, l, now)?;
            let snap = snapshot_in(&self.conn, snapshot_id)?;
            let bills = self.node_bills_of(l, &snap)?;
            for (draft, bill) in node_draft_lines(l, services, m, &bills, tax_rate) {
                out.push(NodeDraft { draft, bill, line_id: l.id, month: month.clone(), month_start: m, snapshot_id });
            }
        }
        Ok(out)
    }
}

/// Puts a draft's node lines and what each bills.
pub(crate) fn put_node_lines(tx: &Transaction, invoice_id: Id, lines: &[NodeDraft]) -> R<()> {
    for n in lines {
        let line_id = crate::invoice::insert_line(tx, invoice_id, &n.draft.line)?;
        tx.execute(
            "INSERT INTO invoice_node_months(invoice_line_id, contract_line_id, type_id, month, month_start, snapshot_id, asset_units, typed_count_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![line_id, n.line_id, n.bill.type_id, n.month, date_text(n.month_start), n.snapshot_id, n.bill.assets, n.bill.typed.as_ref().map(|t| t.id)],
        )
        .map_err(e)?;
    }
    Ok(())
}
