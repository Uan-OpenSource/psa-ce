//! Linked tickets (#55). Layout 29: `ticket_links` (a child's one parent), `ticket_link_log`
//! (every link and unlink, never changed) and the closing rule's setting. Rules in words:
//! `psa_core::links`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout29(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE ticket_links (
  child_id INTEGER PRIMARY KEY REFERENCES tickets(id),
  parent_id INTEGER NOT NULL REFERENCES tickets(id),
  by_id INTEGER,
  at INTEGER NOT NULL,
  CHECK (child_id <> parent_id)
);
CREATE INDEX ticket_links_parent ON ticket_links(parent_id);
CREATE TABLE ticket_link_log (
  id INTEGER PRIMARY KEY,
  child_id INTEGER NOT NULL REFERENCES tickets(id),
  parent_id INTEGER NOT NULL REFERENCES tickets(id),
  linked INTEGER NOT NULL CHECK (linked IN (0,1)),
  by_id INTEGER,
  at INTEGER NOT NULL
);
CREATE TRIGGER ticket_link_log_no_update BEFORE UPDATE ON ticket_link_log BEGIN SELECT RAISE(ABORT, 'link history'); END;
CREATE TRIGGER ticket_link_log_no_delete BEFORE DELETE ON ticket_link_log BEGIN SELECT RAISE(ABORT, 'link history'); END;
CREATE TABLE link_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  parent_waits INTEGER NOT NULL DEFAULT 0
);
INSERT INTO link_settings(id) VALUES (1);
"#,
    )
}

impl Desk {
    pub fn parent_waits(&self) -> R<bool> {
        self.conn.query_row("SELECT parent_waits FROM link_settings WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    pub fn set_parent_waits(&mut self, on: bool) -> R<()> {
        self.conn.execute("UPDATE link_settings SET parent_waits=?1 WHERE id=1", [on]).map_err(e)?;
        Ok(())
    }

    fn parent_of(&self, id: Id) -> R<Option<Id>> {
        self.conn.query_row("SELECT parent_id FROM ticket_links WHERE child_id=?1", [id], |r| r.get(0)).optional().map_err(e)
    }

    /// Makes `child` a child of `parent` (replacing an earlier parent).
    pub fn link_tickets(&mut self, parent: Id, child: Id, by: Option<Id>, now: Ts) -> R<()> {
        self.ticket(parent)?;
        self.ticket(child)?;
        let mut above = vec![];
        let mut at = self.parent_of(parent)?;
        while let Some(p) = at {
            if above.contains(&p) {
                break;
            }
            above.push(p);
            at = self.parent_of(p)?;
        }
        validate_link(parent, child, &above)?;
        if self.parent_of(child)? == Some(parent) {
            return Err("Those tickets are already linked.".into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        if let Some(old) = tx.query_row("SELECT parent_id FROM ticket_links WHERE child_id=?1", [child], |r| r.get::<_, Id>(0)).optional().map_err(e)? {
            tx.execute("INSERT INTO ticket_link_log(child_id, parent_id, linked, by_id, at) VALUES (?1,?2,0,?3,?4)", params![child, old, by, now]).map_err(e)?;
            tx.execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![old, now]).map_err(e)?;
        }
        tx.execute(
            "INSERT INTO ticket_links(child_id, parent_id, by_id, at) VALUES (?1,?2,?3,?4) ON CONFLICT(child_id) DO UPDATE SET parent_id=excluded.parent_id, by_id=excluded.by_id, at=excluded.at",
            params![child, parent, by, now],
        )
        .map_err(e)?;
        tx.execute("INSERT INTO ticket_link_log(child_id, parent_id, linked, by_id, at) VALUES (?1,?2,1,?3,?4)", params![child, parent, by, now]).map_err(e)?;
        tx.execute("UPDATE tickets SET updated_at=?3 WHERE id IN (?1, ?2)", params![child, parent, now]).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// Takes a child off its parent.
    pub fn unlink_ticket(&mut self, child: Id, by: Option<Id>, now: Ts) -> R<()> {
        let parent = self.parent_of(child)?.ok_or_else(|| "That ticket has no parent.".to_string())?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("DELETE FROM ticket_links WHERE child_id=?1", [child]).map_err(e)?;
        tx.execute("INSERT INTO ticket_link_log(child_id, parent_id, linked, by_id, at) VALUES (?1,?2,0,?3,?4)", params![child, parent, by, now]).map_err(e)?;
        tx.execute("UPDATE tickets SET updated_at=?3 WHERE id IN (?1, ?2)", params![child, parent, now]).map_err(e)?;
        tx.commit().map_err(e)
    }

    fn linked(&self, id: Id) -> R<LinkedTicket> {
        let t = self.ticket(id)?;
        Ok(LinkedTicket { id, reference: self.reference(t.number), title: t.title, status: t.status, status_chip: { let d = self.status_def(t.status_id)?; crate::Chip { id: d.id, name: d.name, colour: d.colour } }, client: self.client(t.client_id)?.name })
    }

    /// A ticket's parent and children (both ways).
    pub fn ticket_links(&self, id: Id) -> R<TicketLinks> {
        let parent = match self.parent_of(id)? {
            Some(p) => Some(self.linked(p)?),
            None => None,
        };
        let mut st = self.conn.prepare("SELECT l.child_id FROM ticket_links l JOIN tickets t ON t.id = l.child_id WHERE l.parent_id=?1 ORDER BY t.number").map_err(e)?;
        let ids = st.query_map([id], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        let children = ids.into_iter().map(|c| self.linked(c)).collect::<R<Vec<_>>>()?;
        let finished = children.iter().filter(|c| matches!(c.status, Status::Resolved | Status::Closed)).count();
        Ok(TicketLinks {
            parent,
            children_done: if children.is_empty() { String::new() } else { format!("{finished} of {} children finished", children.len()) },
            children,
            parent_waits: self.parent_waits()?,
        })
    }

    /// The closing rule, checked before a status change.
    pub(crate) fn children_allow(&self, id: Id, to: Status) -> R<()> {
        if !matches!(to, Status::Resolved | Status::Closed) {
            return Ok(());
        }
        let on = self.parent_waits()?;
        if !on {
            return Ok(());
        }
        let open: Vec<String> = self.ticket_links(id)?.children.into_iter().filter(|c| !matches!(c.status, Status::Resolved | Status::Closed)).map(|c| c.reference).collect();
        parent_must_wait(on, to, &open)
    }

    /// The ticket a typed reference ("T-000123" or "123") names.
    pub fn ticket_by_reference(&self, text: &str) -> R<Id> {
        let n = self.numbering.parse(text.trim()).ok_or_else(|| format!("\"{}\" is not a ticket number.", text.trim()))?;
        self.conn
            .query_row("SELECT id FROM tickets WHERE number=?1", [n], |r| r.get(0))
            .optional()
            .map_err(e)?
            .ok_or_else(|| format!("There is no ticket {}.", self.reference(n)))
    }

    /// Link history for a ticket (as parent or child), oldest first: (child, parent, linked, by, at).
    pub fn link_history(&self, id: Id) -> R<Vec<(Id, Id, bool, Option<Id>, Ts)>> {
        let mut st = self.conn.prepare("SELECT child_id, parent_id, linked, by_id, at FROM ticket_link_log WHERE child_id=?1 OR parent_id=?1 ORDER BY id").map_err(e)?;
        let v = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }
}
