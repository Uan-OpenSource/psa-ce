//! Custom statuses per board and custom priorities (#77). Layout 61 adds the two row tables and
//! gives every ticket a `status_id` and `priority_id`, mapped from the fixed values it had (the
//! built-in rows have the fixed ids 1-6 and 1-4, see `psa_core::workflow`). The old text columns
//! stay and hold each row's base status key and, for priorities, the built-in key or `p<id>`, so
//! every older query and rule keeps working. Rows are never deleted while anything uses them.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};

/// Layout 61. See the module note.
pub(crate) fn layout61(tx: &Transaction) -> rusqlite::Result<()> {
    // The #30 pause setting becomes the pause flag of the built-in rows.
    let pause = crate::escalations::sla_pause_in(tx)?;
    tx.execute_batch(
        r#"
CREATE TABLE ticket_statuses (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  colour TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('open','waiting','resolved','closed')),
  base TEXT NOT NULL,
  pauses_sla INTEGER NOT NULL DEFAULT 0,
  position INTEGER NOT NULL,
  board_id INTEGER REFERENCES boards(id),
  retired INTEGER NOT NULL DEFAULT 0,
  builtin INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE ticket_priorities (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  colour TEXT NOT NULL,
  position INTEGER NOT NULL,
  retired INTEGER NOT NULL DEFAULT 0,
  builtin INTEGER NOT NULL DEFAULT 0
);
INSERT INTO ticket_priorities(id, name, colour, position, builtin) VALUES
  (1, 'Low', 'grey', 4, 1), (2, 'Normal', 'blue', 3, 1), (3, 'High', 'amber', 2, 1), (4, 'Urgent', 'red', 1, 1);
"#,
    )?;
    for (pos, s) in Status::ALL.iter().enumerate() {
        let d = builtin_status_defs().into_iter().find(|d| d.base == *s).unwrap();
        tx.execute(
            "INSERT INTO ticket_statuses(id, name, colour, kind, base, pauses_sla, position, builtin) VALUES (?1,?2,?3,?4,?5,?6,?7,1)",
            params![s.builtin_id(), d.name, d.colour, d.kind.key(), s.key(), pause.statuses.contains(s), pos as i64 + 1],
        )?;
    }
    tx.execute_batch(
        r#"
ALTER TABLE tickets ADD COLUMN status_id INTEGER REFERENCES ticket_statuses(id);
ALTER TABLE tickets ADD COLUMN priority_id INTEGER REFERENCES ticket_priorities(id);
ALTER TABLE status_changes ADD COLUMN from_status_id INTEGER;
ALTER TABLE status_changes ADD COLUMN to_status_id INTEGER;
ALTER TABLE boards ADD COLUMN default_priority_id INTEGER NOT NULL DEFAULT 2;
ALTER TABLE ticket_templates ADD COLUMN priority_id INTEGER REFERENCES ticket_priorities(id);
ALTER TABLE recurring_tickets ADD COLUMN priority_id INTEGER REFERENCES ticket_priorities(id);
UPDATE tickets SET
  status_id = CASE status WHEN 'new' THEN 1 WHEN 'open' THEN 2 WHEN 'waiting_on_client' THEN 3 WHEN 'waiting_on_vendor' THEN 4 WHEN 'resolved' THEN 5 ELSE 6 END,
  priority_id = CASE priority WHEN 'low' THEN 1 WHEN 'high' THEN 3 WHEN 'urgent' THEN 4 ELSE 2 END;
UPDATE tickets SET prio_rank = -(SELECT position FROM ticket_priorities p WHERE p.id=tickets.priority_id);
UPDATE boards SET default_priority_id = CASE default_priority WHEN 'low' THEN 1 WHEN 'high' THEN 3 WHEN 'urgent' THEN 4 ELSE 2 END;
UPDATE ticket_templates SET priority_id = CASE priority WHEN 'low' THEN 1 WHEN 'normal' THEN 2 WHEN 'high' THEN 3 WHEN 'urgent' THEN 4 END;
UPDATE recurring_tickets SET priority_id = CASE priority WHEN 'low' THEN 1 WHEN 'normal' THEN 2 WHEN 'high' THEN 3 WHEN 'urgent' THEN 4 END;
CREATE TABLE sla_targets_by_id (
  policy_id INTEGER NOT NULL REFERENCES sla_policies(id),
  priority_id INTEGER NOT NULL REFERENCES ticket_priorities(id),
  response_min INTEGER NOT NULL,
  resolution_min INTEGER NOT NULL,
  PRIMARY KEY (policy_id, priority_id)
);
INSERT INTO sla_targets_by_id(policy_id, priority_id, response_min, resolution_min)
  SELECT policy_id, CASE priority WHEN 'low' THEN 1 WHEN 'normal' THEN 2 WHEN 'high' THEN 3 ELSE 4 END, response_min, resolution_min FROM sla_targets;
DROP TABLE sla_targets;
ALTER TABLE sla_targets_by_id RENAME TO sla_targets;
CREATE INDEX tickets_status_id ON tickets(status_id);
CREATE INDEX tickets_priority_id ON tickets(priority_id);
CREATE INDEX ticket_statuses_board ON ticket_statuses(board_id, position);
-- A ticket written with only the old columns (an import, an older tool) gets the built-in rows.
CREATE TRIGGER tickets_default_ids AFTER INSERT ON tickets WHEN NEW.status_id IS NULL OR NEW.priority_id IS NULL
BEGIN
  UPDATE tickets SET
    status_id = COALESCE(NEW.status_id, CASE NEW.status WHEN 'new' THEN 1 WHEN 'open' THEN 2 WHEN 'waiting_on_client' THEN 3 WHEN 'waiting_on_vendor' THEN 4 WHEN 'resolved' THEN 5 ELSE 6 END),
    priority_id = COALESCE(NEW.priority_id, CASE NEW.priority WHEN 'low' THEN 1 WHEN 'high' THEN 3 WHEN 'urgent' THEN 4 ELSE 2 END)
  WHERE id = NEW.id;
END;
"#,
    )?;
    // Rules name statuses and priorities by key: they hold ids from now on.
    let rules: Vec<(Id, String, String)> = {
        let mut st = tx.prepare("SELECT id, conditions, actions FROM automation_rules")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
        v
    };
    for (id, c, a) in rules {
        let (c, a) = rewrite_rule_json(&c, &a, &|f, v| match f {
            Ref::Priority => priority_ref(v).map(|i| i.to_string()),
            Ref::Status => status_ref(v).map(|i| i.to_string()),
        });
        tx.execute("UPDATE automation_rules SET conditions=?2, actions=?3 WHERE id=?1", params![id, c, a])?;
    }
    // A recurring invoice plan lists the statuses whose charges it takes: ids now.
    let plans: Vec<(Id, String)> = {
        let mut st = tx.prepare("SELECT client_id, charge_statuses FROM recurring_plans")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        v
    };
    for (client, text) in plans {
        let ids = text.split_whitespace().filter_map(status_ref).map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
        tx.execute("UPDATE recurring_plans SET charge_statuses=?2 WHERE client_id=?1", params![client, ids])?;
    }
    Ok(())
}

pub(crate) enum Ref {
    Priority,
    Status,
}

/// Maps the priority and status values inside a rule's stored conditions and actions;
/// `f(kind, value)` returns the new value or None to leave it.
pub(crate) fn rewrite_rule_json(conditions: &str, actions: &str, f: &dyn Fn(Ref, &str) -> Option<String>) -> (String, String) {
    let mut conds: Vec<Condition> = serde_json::from_str(conditions).unwrap_or_default();
    let mut acts: Vec<AutoAction> = serde_json::from_str(actions).unwrap_or_default();
    let ok = serde_json::from_str::<Vec<Condition>>(conditions).is_ok() && serde_json::from_str::<Vec<AutoAction>>(actions).is_ok();
    if !ok {
        return (conditions.to_string(), actions.to_string());
    }
    for c in conds.iter_mut() {
        let k = match c.field {
            CondField::Priority => Ref::Priority,
            CondField::Status | CondField::FromStatus => Ref::Status,
            _ => continue,
        };
        if let Some(v) = f(k, &c.value) {
            c.value = v;
        }
    }
    for a in acts.iter_mut() {
        match a {
            AutoAction::SetPriority(v) => {
                if let Some(n) = f(Ref::Priority, v) {
                    *v = n;
                }
            }
            AutoAction::SetStatus(v) => {
                if let Some(n) = f(Ref::Status, v) {
                    *v = n;
                }
            }
            _ => {}
        }
    }
    (serde_json::to_string(&conds).unwrap_or_else(|_| conditions.to_string()), serde_json::to_string(&acts).unwrap_or_else(|_| actions.to_string()))
}

/// Whether layout 61 has run (older upgrade steps still use the fixed values).
pub(crate) fn ready(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name='ticket_priorities')", [], |r| r.get(0))
}

fn status_from_row(r: &Row) -> rusqlite::Result<StatusDef> {
    let kind: String = r.get("kind")?;
    let base: String = r.get("base")?;
    let kind = StatusKind::from_key(&kind).unwrap_or(StatusKind::Open);
    Ok(StatusDef {
        id: r.get("id")?,
        name: r.get("name")?,
        colour: r.get("colour")?,
        kind,
        base: Status::from_key(&base).unwrap_or_else(|| kind.base()),
        pauses_sla: r.get("pauses_sla")?,
        position: r.get("position")?,
        board_id: r.get("board_id")?,
        retired: r.get("retired")?,
        builtin: r.get("builtin")?,
    })
}

fn priority_from_row(r: &Row) -> rusqlite::Result<PriorityDef> {
    Ok(PriorityDef {
        id: r.get("id")?,
        name: r.get("name")?,
        colour: r.get("colour")?,
        position: r.get("position")?,
        retired: r.get("retired")?,
        builtin: r.get("builtin")?,
    })
}

/// Every status row, in order (retired ones too). Before layout 61 the six built-in rows.
pub(crate) fn status_defs_in(conn: &Connection) -> rusqlite::Result<Vec<StatusDef>> {
    if !ready(conn)? {
        return Ok(builtin_status_defs());
    }
    let mut st = conn.prepare("SELECT * FROM ticket_statuses ORDER BY position, id")?;
    let v = st.query_map([], status_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Every priority row, most urgent first (retired ones too).
pub(crate) fn priority_defs_in(conn: &Connection) -> rusqlite::Result<Vec<PriorityDef>> {
    if !ready(conn)? {
        return Ok(builtin_priority_defs());
    }
    let mut st = conn.prepare("SELECT * FROM ticket_priorities ORDER BY position, id")?;
    let v = st.query_map([], priority_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// The text kept in `tickets.priority`: the old key for a built-in row, `p<id>` for others.
pub(crate) fn priority_text(id: Id) -> String {
    Priority::from_builtin_id(id).map(|p| p.key().to_string()).unwrap_or_else(|| format!("p{id}"))
}

/// Rewrites every ticket's queue rank from the priority order.
pub(crate) fn recompute_ranks(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("UPDATE tickets SET prio_rank = -(SELECT position FROM ticket_priorities p WHERE p.id=tickets.priority_id)", [])?;
    Ok(())
}

fn renumber_priorities(conn: &Connection, order: &[Id]) -> rusqlite::Result<()> {
    for (i, id) in order.iter().enumerate() {
        conn.execute("UPDATE ticket_priorities SET position=?2 WHERE id=?1", params![id, i as i64 + 1])?;
    }
    recompute_ranks(conn)
}

fn renumber_statuses(conn: &Connection, order: &[Id]) -> rusqlite::Result<()> {
    for (i, id) in order.iter().enumerate() {
        conn.execute("UPDATE ticket_statuses SET position=?2 WHERE id=?1", params![id, i as i64 + 1])?;
    }
    Ok(())
}

/// The Level severity-to-priority map setting.
pub(crate) fn level_map_in(conn: &Connection) -> rusqlite::Result<LevelPriorityMap> {
    let v: Option<String> = conn.query_row("SELECT value FROM settings WHERE key='level_priority_map'", [], |r| r.get(0)).optional()?;
    Ok(v.map(|s| LevelPriorityMap::from_key(&s)).unwrap_or_default())
}

impl Desk {
    pub fn status_defs(&self) -> R<Vec<StatusDef>> {
        status_defs_in(&self.conn).map_err(e)
    }

    pub fn priority_defs(&self) -> R<Vec<PriorityDef>> {
        priority_defs_in(&self.conn).map_err(e)
    }

    pub fn workflow_choices(&self) -> R<WorkflowChoices> {
        Ok(WorkflowChoices { statuses: self.status_defs()?, priorities: self.priority_defs()? })
    }

    pub fn status_def(&self, id: Id) -> R<StatusDef> {
        self.status_defs()?.into_iter().find(|s| s.id == id).ok_or_else(|| "That status does not exist.".into())
    }

    pub fn priority_def(&self, id: Id) -> R<PriorityDef> {
        self.priority_defs()?.into_iter().find(|p| p.id == id).ok_or_else(|| "That priority does not exist.".into())
    }

    /// An active priority a ticket, board default or template may take.
    pub(crate) fn check_priority_usable(&self, id: Id) -> R<PriorityDef> {
        let p = self.priority_def(id)?;
        if p.retired {
            return Err(format!("The priority {} is retired.", p.name));
        }
        Ok(p)
    }

    fn open_tickets_with_status(&self, id: Id) -> R<i64> {
        self.conn.query_row("SELECT COUNT(*) FROM tickets WHERE status_id=?1 AND status NOT IN ('resolved','closed')", [id], |r| r.get(0)).map_err(e)
    }

    /// Everything that points at a status row, as a sentence, or None when nothing does.
    fn status_used_by(&self, id: Id) -> R<Option<String>> {
        let tickets: i64 = self.conn.query_row("SELECT COUNT(*) FROM tickets WHERE status_id=?1", [id], |r| r.get(0)).map_err(e)?;
        if tickets > 0 {
            return Ok(Some(format!("{tickets} ticket(s)")));
        }
        let hist: i64 = self.conn.query_row("SELECT COUNT(*) FROM status_changes WHERE to_status_id=?1 OR from_status_id=?1", [id], |r| r.get(0)).map_err(e)?;
        if hist > 0 {
            return Ok(Some("the history of some ticket".into()));
        }
        if self.rules_mention(Ref::Status, id)? {
            return Ok(Some("an automation rule".into()));
        }
        Ok(None)
    }

    fn priority_used_by(&self, id: Id) -> R<Option<String>> {
        let q = |sql: &str, what: &str| -> R<Option<String>> {
            let n: i64 = self.conn.query_row(sql, [id], |r| r.get(0)).map_err(e)?;
            Ok((n > 0).then(|| format!("{n} {what}")))
        };
        for (sql, what) in [
            ("SELECT COUNT(*) FROM tickets WHERE priority_id=?1", "ticket(s)"),
            ("SELECT COUNT(*) FROM boards WHERE default_priority_id=?1", "board default(s)"),
            ("SELECT COUNT(*) FROM ticket_templates WHERE priority_id=?1", "ticket template(s)"),
            ("SELECT COUNT(*) FROM recurring_tickets WHERE priority_id=?1 AND deleted=0", "recurring ticket(s)"),
        ] {
            if let Some(s) = q(sql, what)? {
                return Ok(Some(s));
            }
        }
        if self.level_map()?.ids.contains(&id) {
            return Ok(Some("the Level severity map".into()));
        }
        if self.rules_mention(Ref::Priority, id)? {
            return Ok(Some("an automation rule".into()));
        }
        Ok(None)
    }

    fn rules_mention(&self, kind: Ref, id: Id) -> R<bool> {
        let mut st = self.conn.prepare("SELECT conditions, actions FROM automation_rules").map_err(e)?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        let priority = matches!(kind, Ref::Priority);
        let hit = std::cell::Cell::new(false);
        for (c, a) in rows {
            rewrite_rule_json(&c, &a, &|k, v| {
                if matches!(k, Ref::Priority) == priority && (if priority { priority_ref(v) } else { status_ref(v) }) == Some(id) {
                    hit.set(true);
                }
                None
            });
        }
        Ok(hit.get())
    }

    fn rules_replace(tx: &Transaction, kind: Ref, from: Id, to: Id) -> R<()> {
        let priority = matches!(kind, Ref::Priority);
        let rules: Vec<(Id, String, String)> = {
            let mut st = tx.prepare("SELECT id, conditions, actions FROM automation_rules").map_err(e)?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        for (id, c, a) in rules {
            let (nc, na) = rewrite_rule_json(&c, &a, &|k, v| {
                if matches!(k, Ref::Priority) == priority && (if priority { priority_ref(v) } else { status_ref(v) }) == Some(from) {
                    Some(to.to_string())
                } else {
                    None
                }
            });
            if nc != c || na != a {
                tx.execute("UPDATE automation_rules SET conditions=?2, actions=?3 WHERE id=?1", params![id, nc, na]).map_err(e)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ statuses

    pub fn add_status(&mut self, input: &StatusInput) -> R<Id> {
        let all = self.status_defs()?;
        let name = validate_status(input, &all, None)?;
        if let Some(b) = input.board_id {
            self.board(b)?;
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO ticket_statuses(name, colour, kind, base, pauses_sla, position, board_id, builtin) VALUES (?1,?2,?3,?4,?5,0,?6,0)",
            params![name, input.colour, input.kind.key(), input.kind.base().key(), input.pauses_sla, input.board_id],
        )
        .map_err(e)?;
        let id = tx.last_insert_rowid();
        // Placed after the last row of its kind, so pick lists keep their lifecycle order.
        let mut order: Vec<Id> = all.iter().map(|s| s.id).collect();
        let after = all.iter().rposition(|s| s.kind == input.kind).map(|i| i + 1).unwrap_or(order.len());
        order.insert(after, id);
        renumber_statuses(&tx, &order).map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Rename, recolour, change whether it pauses the SLA, or its board. The kind of a row that
    /// tickets have cannot change (their meaning would change under them).
    pub fn update_status(&mut self, id: Id, input: &StatusInput) -> R<()> {
        let all = self.status_defs()?;
        let own = all.iter().find(|s| s.id == id).ok_or("That status does not exist.")?.clone();
        let name = validate_status(input, &all, Some(&own))?;
        if input.kind != own.kind {
            if let Some(used) = self.status_used_by(id)? {
                return Err(format!("{} is used by {used}: its kind cannot change. Add a new status and retire this one.", own.name));
            }
        }
        if input.board_id != own.board_id {
            if let Some(b) = input.board_id {
                self.board(b)?;
                let other: i64 = self.conn.query_row("SELECT COUNT(*) FROM tickets WHERE status_id=?1 AND board_id<>?2", params![id, b], |r| r.get(0)).map_err(e)?;
                if other > 0 {
                    return Err(format!("Tickets on other boards have {}: it cannot be limited to one board.", own.name));
                }
            }
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "UPDATE ticket_statuses SET name=?2, colour=?3, kind=?4, base=?5, pauses_sla=?6, board_id=?7 WHERE id=?1",
            params![id, name, input.colour, input.kind.key(), if own.builtin { own.base } else { input.kind.base() }.key(), input.pauses_sla, input.board_id],
        )
        .map_err(e)?;
        if input.pauses_sla != own.pauses_sla {
            crate::recompute_sla(&tx, None).map_err(e)?;
        }
        tx.commit().map_err(e)
    }

    /// Retires a status (hidden from pick lists; tickets keep it) or restores it. Retiring one
    /// that open tickets have needs the replacement they move to, with an ordinary status change.
    pub fn set_status_retired(&mut self, id: Id, retired: bool, replacement: Option<Id>, by: Option<Id>, now: Ts) -> R<()> {
        let all = self.status_defs()?;
        let s = all.iter().find(|s| s.id == id).ok_or("That status does not exist.")?.clone();
        if !retired {
            let input = StatusInput { name: s.name.clone(), colour: s.colour.clone(), kind: s.kind, pauses_sla: s.pauses_sla, board_id: s.board_id };
            validate_status(&input, &all, Some(&s))?;
            self.conn.execute("UPDATE ticket_statuses SET retired=0 WHERE id=?1", [id]).map_err(e)?;
            return Ok(());
        }
        let open = self.open_tickets_with_status(id)?;
        let repl = match replacement {
            Some(r) => Some(all.iter().find(|x| x.id == r).ok_or("That replacement status does not exist.")?.clone()),
            None => None,
        };
        validate_status_retire(&s, &all, open, repl.as_ref())?;
        let tx = self.conn.transaction().map_err(e)?;
        if let (Some(r), true) = (&repl, open > 0) {
            let ids: Vec<Id> = {
                let mut st = tx.prepare("SELECT id FROM tickets WHERE status_id=?1 AND status NOT IN ('resolved','closed')").map_err(e)?;
                let v = st.query_map([id], |x| x.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                v
            };
            for t in ids {
                tx.execute(
                    "INSERT INTO status_changes(ticket_id, by_id, from_status, to_status, at, from_status_id, to_status_id) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                    params![t, by, s.base.key(), r.base.key(), now, s.id, r.id],
                )
                .map_err(e)?;
                tx.execute("UPDATE tickets SET status=?2, status_id=?3, updated_at=?4 WHERE id=?1", params![t, r.base.key(), r.id, now]).map_err(e)?;
                crate::recompute_sla(&tx, Some(t)).map_err(e)?;
            }
        }
        if let Some(r) = &repl {
            Self::rules_replace(&tx, Ref::Status, id, r.id)?;
        }
        tx.execute("UPDATE ticket_statuses SET retired=1 WHERE id=?1", [id]).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// Deletes a status nothing has ever used (a typo, an experiment). Anything else: retire it.
    pub fn delete_status(&mut self, id: Id) -> R<()> {
        let s = self.status_def(id)?;
        if s.builtin {
            return Err(format!("{} is built in: retire it instead.", s.name));
        }
        if let Some(used) = self.status_used_by(id)? {
            return Err(format!("{} is used by {used}: retire it instead of deleting it.", s.name));
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("DELETE FROM ticket_statuses WHERE id=?1", [id]).map_err(e)?;
        let order: Vec<Id> = status_defs_in(&tx).map_err(e)?.iter().map(|x| x.id).collect();
        renumber_statuses(&tx, &order).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// Moves a row one place up (-1) or down (1) in the order.
    pub fn move_status_row(&mut self, id: Id, delta: i64) -> R<()> {
        let mut order: Vec<Id> = self.status_defs()?.iter().map(|s| s.id).collect();
        let at = order.iter().position(|x| *x == id).ok_or("That status does not exist.")?;
        let to = at as i64 + delta.signum();
        if to < 0 || to >= order.len() as i64 {
            return Ok(());
        }
        order.swap(at, to as usize);
        let tx = self.conn.transaction().map_err(e)?;
        renumber_statuses(&tx, &order).map_err(e)?;
        tx.commit().map_err(e)
    }

    // ------------------------------------------------------------ priorities

    /// A new priority just below `like`, taking a copy of its SLA targets in every policy.
    pub fn add_priority(&mut self, input: &PriorityInput, like: Option<Id>) -> R<Id> {
        let all = self.priority_defs()?;
        let name = validate_priority(input, &all, None)?;
        let like = match like {
            Some(l) => all.iter().find(|p| p.id == l).ok_or("The priority to copy the SLA targets from does not exist.")?.id,
            None => all.iter().find(|p| p.id == Priority::Normal.builtin_id() && !p.retired).or_else(|| all.iter().find(|p| !p.retired)).map(|p| p.id).unwrap_or(2),
        };
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("INSERT INTO ticket_priorities(name, colour, position, builtin) VALUES (?1,?2,0,0)", params![name, input.colour]).map_err(e)?;
        let id = tx.last_insert_rowid();
        let mut order: Vec<Id> = all.iter().map(|p| p.id).collect();
        let at = order.iter().position(|x| *x == like).map(|i| i + 1).unwrap_or(order.len());
        order.insert(at, id);
        renumber_priorities(&tx, &order).map_err(e)?;
        tx.execute(
            "INSERT INTO sla_targets(policy_id, priority_id, response_min, resolution_min)
             SELECT policy_id, ?1, response_min, resolution_min FROM sla_targets WHERE priority_id=?2",
            params![id, like],
        )
        .map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    pub fn update_priority(&mut self, id: Id, input: &PriorityInput) -> R<()> {
        let all = self.priority_defs()?;
        all.iter().find(|p| p.id == id).ok_or("That priority does not exist.")?;
        let name = validate_priority(input, &all, Some(id))?;
        self.conn.execute("UPDATE ticket_priorities SET name=?2, colour=?3 WHERE id=?1", params![id, name, input.colour]).map_err(e)?;
        Ok(())
    }

    pub fn set_priority_retired(&mut self, id: Id, retired: bool, replacement: Option<Id>, now: Ts) -> R<()> {
        let all = self.priority_defs()?;
        let p = all.iter().find(|p| p.id == id).ok_or("That priority does not exist.")?.clone();
        if !retired {
            let input = PriorityInput { name: p.name.clone(), colour: p.colour.clone() };
            validate_priority(&input, &all, Some(id))?;
            self.conn.execute("UPDATE ticket_priorities SET retired=0 WHERE id=?1", [id]).map_err(e)?;
            return Ok(());
        }
        let count = |sql: &str| -> R<i64> { self.conn.query_row(sql, [id], |r| r.get(0)).map_err(e) };
        let in_use = count("SELECT COUNT(*) FROM tickets WHERE priority_id=?1 AND status NOT IN ('resolved','closed')")?
            + count("SELECT COUNT(*) FROM boards WHERE default_priority_id=?1")?
            + count("SELECT COUNT(*) FROM ticket_templates WHERE priority_id=?1")?
            + count("SELECT COUNT(*) FROM recurring_tickets WHERE priority_id=?1 AND deleted=0")?
            + self.level_map()?.ids.iter().filter(|x| **x == id).count() as i64;
        let repl = match replacement {
            Some(r) => Some(all.iter().find(|x| x.id == r).ok_or("That replacement priority does not exist.")?.clone()),
            None => None,
        };
        validate_priority_retire(&p, &all, in_use, repl.as_ref())?;
        let tx = self.conn.transaction().map_err(e)?;
        if let Some(r) = &repl {
            let ids: Vec<Id> = {
                let mut st = tx.prepare("SELECT id FROM tickets WHERE priority_id=?1 AND status NOT IN ('resolved','closed')").map_err(e)?;
                let v = st.query_map([id], |x| x.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                v
            };
            tx.execute(
                "UPDATE tickets SET priority_id=?2, priority=?3, prio_rank=?4, updated_at=?5 WHERE priority_id=?1 AND status NOT IN ('resolved','closed')",
                params![id, r.id, priority_text(r.id), priority_rank(r.position), now],
            )
            .map_err(e)?;
            for t in ids {
                crate::recompute_sla(&tx, Some(t)).map_err(e)?;
            }
            tx.execute("UPDATE boards SET default_priority_id=?2 WHERE default_priority_id=?1", params![id, r.id]).map_err(e)?;
            tx.execute("UPDATE ticket_templates SET priority_id=?2 WHERE priority_id=?1", params![id, r.id]).map_err(e)?;
            tx.execute("UPDATE recurring_tickets SET priority_id=?2 WHERE priority_id=?1", params![id, r.id]).map_err(e)?;
            let m = level_map_in(&tx).map_err(e)?;
            if m.ids.contains(&id) {
                let n = LevelPriorityMap { ids: m.ids.map(|x| if x == id { r.id } else { x }) };
                tx.execute("INSERT INTO settings(key, value) VALUES ('level_priority_map', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [n.key()]).map_err(e)?;
            }
            Self::rules_replace(&tx, Ref::Priority, id, r.id)?;
        }
        tx.execute("UPDATE ticket_priorities SET retired=1 WHERE id=?1", [id]).map_err(e)?;
        tx.commit().map_err(e)
    }

    pub fn delete_priority(&mut self, id: Id) -> R<()> {
        let p = self.priority_def(id)?;
        if p.builtin {
            return Err(format!("{} is built in: retire it instead.", p.name));
        }
        if let Some(used) = self.priority_used_by(id)? {
            return Err(format!("{} is used by {used}: retire it instead of deleting it.", p.name));
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("DELETE FROM sla_targets WHERE priority_id=?1", [id]).map_err(e)?;
        tx.execute("DELETE FROM ticket_priorities WHERE id=?1", [id]).map_err(e)?;
        let order: Vec<Id> = priority_defs_in(&tx).map_err(e)?.iter().map(|x| x.id).collect();
        renumber_priorities(&tx, &order).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// Moves a priority one place up (-1: more urgent) or down (1). Every ticket's queue rank and
    /// every "at least" comparison follow at once.
    pub fn move_priority_row(&mut self, id: Id, delta: i64) -> R<()> {
        let mut order: Vec<Id> = self.priority_defs()?.iter().map(|p| p.id).collect();
        let at = order.iter().position(|x| *x == id).ok_or("That priority does not exist.")?;
        let to = at as i64 + delta.signum();
        if to < 0 || to >= order.len() as i64 {
            return Ok(());
        }
        order.swap(at, to as usize);
        let tx = self.conn.transaction().map_err(e)?;
        renumber_priorities(&tx, &order).map_err(e)?;
        tx.commit().map_err(e)
    }

    // ------------------------------------------------------------ Level severity map

    pub fn level_map(&self) -> R<LevelPriorityMap> {
        level_map_in(&self.conn).map_err(e)
    }

    /// Which priority each Level severity opens its ticket with.
    pub fn set_level_map(&mut self, m: &LevelPriorityMap) -> R<()> {
        for id in m.ids {
            self.check_priority_usable(id)?;
        }
        self.conn.execute("INSERT INTO settings(key, value) VALUES ('level_priority_map', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [m.key()]).map_err(e)?;
        Ok(())
    }

    /// The priority row for a Level alert of this severity.
    pub fn level_priority_id(&self, severity: &str) -> R<Id> {
        let id = self.level_map()?.priority_for(severity);
        Ok(if self.check_priority_usable(id).is_ok() { id } else { Priority::Normal.builtin_id() })
    }

    /// A rule with its priority and status values as row ids (the old keys read as the built-in
    /// rows), refusing a row that does not exist and, for actions, one that is retired.
    pub(crate) fn normalise_rule_refs(&self, rule: &Rule) -> R<Rule> {
        let mut r = rule.clone();
        for c in r.conditions.iter_mut() {
            match c.field {
                CondField::Priority => {
                    let id = priority_ref(&c.value).ok_or("A rule names a priority that does not exist.")?;
                    self.priority_def(id).map_err(|_| "A rule names a priority that does not exist.".to_string())?;
                    c.value = id.to_string();
                }
                CondField::Status | CondField::FromStatus => {
                    let id = status_ref(&c.value).ok_or("A rule names a status that does not exist.")?;
                    self.status_def(id).map_err(|_| "A rule names a status that does not exist.".to_string())?;
                    c.value = id.to_string();
                }
                _ => {}
            }
        }
        for a in r.actions.iter_mut() {
            match a {
                AutoAction::SetPriority(v) => {
                    let id = priority_ref(v).ok_or("A rule sets a priority that does not exist.")?;
                    self.check_priority_usable(id).map_err(|_| "A rule sets a priority that does not exist or is retired.".to_string())?;
                    *v = id.to_string();
                }
                AutoAction::SetStatus(v) => {
                    let id = status_ref(v).ok_or("A rule sets a status that does not exist.")?;
                    let d = self.status_def(id).map_err(|_| "A rule sets a status that does not exist.".to_string())?;
                    if d.retired {
                        return Err("A rule sets a status that is retired.".into());
                    }
                    *v = id.to_string();
                }
                _ => {}
            }
        }
        Ok(r)
    }

    // ------------------------------------------------------------ moving a ticket

    /// Moves a ticket to a status row of its board.
    pub fn move_to_status(&mut self, ticket_id: Id, to_id: Id, by: Option<Id>, now: Ts) -> R<()> {
        let t = self.ticket(ticket_id)?;
        let all = self.status_defs()?;
        let to = all.iter().find(|s| s.id == to_id).ok_or("That status does not exist.")?.clone();
        let from = all.iter().find(|s| s.id == t.status_id).cloned().unwrap_or_else(|| builtin_status_defs().into_iter().find(|d| d.base == t.status).unwrap());
        if to.retired {
            return Err(format!("The status {} is retired.", to.name));
        }
        if !status_on_board(&to, t.board_id) {
            return Err(format!("{} belongs to another board.", to.name));
        }
        validate_status_move(&from, &to)?;
        self.children_allow(ticket_id, to.base)?;
        let first = if t.first_response_at.is_none() && t.status == Status::New { Some(now) } else { t.first_response_at };
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO status_changes(ticket_id, by_id, from_status, to_status, at, from_status_id, to_status_id) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![ticket_id, by, from.base.key(), to.base.key(), now, from.id, to.id],
        )
        .map_err(e)?;
        tx.execute(
            "UPDATE tickets SET status=?2, status_id=?3, updated_at=?4, first_response_at=?5 WHERE id=?1",
            params![ticket_id, to.base.key(), to.id, now, first],
        )
        .map_err(e)?;
        crate::recompute_sla(&tx, Some(ticket_id)).map_err(e)?;
        tx.commit().map_err(e)?;
        if to.base == Status::Resolved {
            self.survey_after_resolve(ticket_id, now);
        }
        self.auto_emit(Trigger::StatusChanged, ticket_id, Some(from.id), now);
        Ok(())
    }

    /// A ticket changing board keeps its status when the new board shows it, else takes the
    /// first active global row of the same kind.
    pub(crate) fn status_after_board_change(tx: &Transaction, t: &Ticket, board_id: Id, now: Ts) -> R<()> {
        let all = status_defs_in(tx).map_err(e)?;
        let Some(cur) = all.iter().find(|s| s.id == t.status_id) else { return Ok(()) };
        if status_on_board(cur, board_id) {
            return Ok(());
        }
        let Some(to) = first_of_kind(&all, board_id, cur.kind) else { return Ok(()) };
        tx.execute(
            "INSERT INTO status_changes(ticket_id, by_id, from_status, to_status, at, from_status_id, to_status_id) VALUES (?1,NULL,?2,?3,?4,?5,?6)",
            params![t.id, cur.base.key(), to.base.key(), now, cur.id, to.id],
        )
        .map_err(e)?;
        tx.execute("UPDATE tickets SET status=?2, status_id=?3 WHERE id=?1", params![t.id, to.base.key(), to.id]).map_err(e)?;
        Ok(())
    }
}
