//! Checklists and ticket templates (#54). Layout 28. A ticket's checklist is a copy of the
//! template's items at the time (never changed); ticks are append-only history. The rules in
//! words: `psa_core::checklists`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout28(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE checklist_templates (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE checklist_template_items (
  id INTEGER PRIMARY KEY,
  template_id INTEGER NOT NULL REFERENCES checklist_templates(id),
  position INTEGER NOT NULL,
  text TEXT NOT NULL
);
CREATE TABLE ticket_checklists (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  template_id INTEGER REFERENCES checklist_templates(id),
  name TEXT NOT NULL,
  by_id INTEGER,
  at INTEGER NOT NULL,
  UNIQUE (ticket_id, template_id)
);
CREATE TABLE ticket_checklist_items (
  id INTEGER PRIMARY KEY,
  checklist_id INTEGER NOT NULL REFERENCES ticket_checklists(id),
  position INTEGER NOT NULL,
  text TEXT NOT NULL
);
CREATE TABLE checklist_ticks (
  id INTEGER PRIMARY KEY,
  item_id INTEGER NOT NULL REFERENCES ticket_checklist_items(id),
  done INTEGER NOT NULL CHECK (done IN (0,1)),
  by_id INTEGER,
  at INTEGER NOT NULL
);
CREATE INDEX checklist_ticks_item ON checklist_ticks(item_id);
CREATE TRIGGER ticket_checklists_no_update BEFORE UPDATE ON ticket_checklists BEGIN SELECT RAISE(ABORT, 'a ticket checklist is history'); END;
CREATE TRIGGER ticket_checklists_no_delete BEFORE DELETE ON ticket_checklists BEGIN SELECT RAISE(ABORT, 'a ticket checklist is history'); END;
CREATE TRIGGER ticket_checklist_items_no_update BEFORE UPDATE ON ticket_checklist_items BEGIN SELECT RAISE(ABORT, 'a ticket checklist is history'); END;
CREATE TRIGGER ticket_checklist_items_no_delete BEFORE DELETE ON ticket_checklist_items BEGIN SELECT RAISE(ABORT, 'a ticket checklist is history'); END;
CREATE TRIGGER checklist_ticks_no_update BEFORE UPDATE ON checklist_ticks BEGIN SELECT RAISE(ABORT, 'ticks are history'); END;
CREATE TRIGGER checklist_ticks_no_delete BEFORE DELETE ON checklist_ticks BEGIN SELECT RAISE(ABORT, 'ticks are history'); END;
CREATE TABLE ticket_templates (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  title TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '',
  board_id INTEGER REFERENCES boards(id),
  category_id INTEGER REFERENCES categories(id),
  priority TEXT,
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE ticket_template_checklists (
  template_id INTEGER NOT NULL REFERENCES ticket_templates(id),
  checklist_id INTEGER NOT NULL REFERENCES checklist_templates(id),
  position INTEGER NOT NULL,
  PRIMARY KEY (template_id, checklist_id)
);
"#,
    )
}

impl Desk {
    /// Checklist templates by name (retired ones too, marked).
    pub fn checklist_templates(&self) -> R<Vec<ChecklistTemplate>> {
        let mut st = self.conn.prepare("SELECT id FROM checklist_templates ORDER BY retired, name COLLATE NOCASE, id").map_err(e)?;
        let ids = st.query_map([], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        ids.into_iter().map(|i| self.checklist_template(i)).collect()
    }

    pub fn checklist_template(&self, id: Id) -> R<ChecklistTemplate> {
        let (name, retired): (String, bool) = self
            .conn
            .query_row("SELECT name, retired FROM checklist_templates WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That checklist no longer exists.".to_string())?;
        let mut st = self.conn.prepare("SELECT text FROM checklist_template_items WHERE template_id=?1 ORDER BY position").map_err(e)?;
        let items = st.query_map([id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<String>, _>>().map_err(e)?;
        Ok(ChecklistTemplate { id, name, items, retired })
    }

    /// Adds (id 0) or changes a checklist template; tickets that took it keep their copy.
    pub fn save_checklist_template(&mut self, t: &ChecklistTemplate) -> R<Id> {
        validate_checklist_template(t)?;
        let name = t.name.trim();
        let clash: Option<Id> = self
            .conn
            .query_row("SELECT id FROM checklist_templates WHERE name = ?1 COLLATE NOCASE AND id <> ?2", params![name, t.id], |r| r.get(0))
            .optional()
            .map_err(e)?;
        if clash.is_some() {
            return Err(format!("There is already a checklist called \"{name}\"."));
        }
        let tx = self.conn.transaction().map_err(e)?;
        let id = if t.id == 0 {
            tx.execute("INSERT INTO checklist_templates(name, retired) VALUES (?1, ?2)", params![name, t.retired]).map_err(e)?;
            tx.last_insert_rowid()
        } else {
            let n = tx.execute("UPDATE checklist_templates SET name=?1, retired=?2 WHERE id=?3", params![name, t.retired, t.id]).map_err(e)?;
            if n == 0 {
                return Err("That checklist no longer exists.".into());
            }
            tx.execute("DELETE FROM checklist_template_items WHERE template_id=?1", [t.id]).map_err(e)?;
            t.id
        };
        for (i, text) in t.items.iter().map(|x| x.trim()).filter(|x| !x.is_empty()).enumerate() {
            tx.execute("INSERT INTO checklist_template_items(template_id, position, text) VALUES (?1,?2,?3)", params![id, i as i64, text]).map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Gives a ticket a copy of a checklist. Refused for a retired checklist or one the ticket
    /// already has.
    pub fn add_checklist(&mut self, ticket_id: Id, template_id: Id, by: Option<Id>, now: Ts) -> R<Id> {
        self.ticket(ticket_id)?;
        let t = self.checklist_template(template_id)?;
        if t.retired {
            return Err(format!("The checklist \"{}\" is retired.", t.name));
        }
        let has: i64 = self.conn.query_row("SELECT COUNT(*) FROM ticket_checklists WHERE ticket_id=?1 AND template_id=?2", params![ticket_id, template_id], |r| r.get(0)).map_err(e)?;
        if has > 0 {
            return Err(format!("This ticket already has the checklist \"{}\".", t.name));
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("INSERT INTO ticket_checklists(ticket_id, template_id, name, by_id, at) VALUES (?1,?2,?3,?4,?5)", params![ticket_id, template_id, t.name, by, now]).map_err(e)?;
        let id = tx.last_insert_rowid();
        for (i, text) in t.items.iter().enumerate() {
            tx.execute("INSERT INTO ticket_checklist_items(checklist_id, position, text) VALUES (?1,?2,?3)", params![id, i as i64, text]).map_err(e)?;
        }
        tx.execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![ticket_id, now]).map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// A ticket's checklists with every item's history.
    pub fn ticket_checklists(&self, ticket_id: Id) -> R<Vec<TicketChecklist>> {
        let mut st = self.conn.prepare("SELECT id, template_id, name FROM ticket_checklists WHERE ticket_id=?1 ORDER BY id").map_err(e)?;
        let lists = st
            .query_map([ticket_id], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Option<Id>>(1)?, r.get::<_, String>(2)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut out = vec![];
        for (id, template_id, name) in lists {
            let mut st = self.conn.prepare("SELECT id, text FROM ticket_checklist_items WHERE checklist_id=?1 ORDER BY position").map_err(e)?;
            let rows = st.query_map([id], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            let mut items = vec![];
            for (item_id, text) in rows {
                let mut st = self
                    .conn
                    .prepare("SELECT k.done, COALESCE(u.name, 'The server'), k.at FROM checklist_ticks k LEFT JOIN techs u ON u.id = k.by_id WHERE k.item_id=?1 ORDER BY k.id")
                    .map_err(e)?;
                let ticks = st.query_map([item_id], |r| Ok(Tick { done: r.get(0)?, by_name: r.get(1)?, at: r.get(2)? })).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                let done = ticks.last().is_some_and(|t| t.done);
                items.push(ChecklistItem { id: item_id, text, ticks, done });
            }
            let done = items.iter().filter(|i| i.done).count() as i64;
            out.push(TicketChecklist { id, template_id, name, items, done });
        }
        Ok(out)
    }

    /// Ticks or unticks one item (a no-op tick is refused so the history says only what changed).
    pub fn tick_item(&mut self, item_id: Id, done: bool, by: Option<Id>, now: Ts) -> R<Id> {
        let ticket: Id = self
            .conn
            .query_row("SELECT c.ticket_id FROM ticket_checklist_items i JOIN ticket_checklists c ON c.id = i.checklist_id WHERE i.id=?1", [item_id], |r| r.get(0))
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That checklist item no longer exists.".to_string())?;
        let now_done: bool = self.conn.query_row("SELECT COALESCE((SELECT done FROM checklist_ticks WHERE item_id=?1 ORDER BY id DESC LIMIT 1), 0)", [item_id], |r| r.get(0)).map_err(e)?;
        if now_done == done {
            return Err(if done { "That item is already ticked." } else { "That item is not ticked." }.into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("INSERT INTO checklist_ticks(item_id, done, by_id, at) VALUES (?1,?2,?3,?4)", params![item_id, done, by, now]).map_err(e)?;
        tx.execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![ticket, now]).map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(ticket)
    }

    /// Ticket templates by name (retired ones too, marked).
    pub fn ticket_templates(&self) -> R<Vec<TicketTemplate>> {
        let mut st = self.conn.prepare("SELECT id FROM ticket_templates ORDER BY retired, name COLLATE NOCASE, id").map_err(e)?;
        let ids = st.query_map([], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        ids.into_iter().map(|i| self.ticket_template(i)).collect()
    }

    pub fn ticket_template(&self, id: Id) -> R<TicketTemplate> {
        let mut t = self
            .conn
            .query_row("SELECT id, name, title, description, board_id, category_id, priority_id, retired FROM ticket_templates WHERE id=?1", [id], |r| {
                let p: Option<Id> = r.get(6)?;
                Ok(TicketTemplate {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    title: r.get(2)?,
                    description: r.get(3)?,
                    board_id: r.get(4)?,
                    category_id: r.get(5)?,
                    priority_id: p,
                    checklist_ids: vec![],
                    retired: r.get(7)?,
                })
            })
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That ticket template no longer exists.".to_string())?;
        let mut st = self.conn.prepare("SELECT checklist_id FROM ticket_template_checklists WHERE template_id=?1 ORDER BY position").map_err(e)?;
        t.checklist_ids = st.query_map([id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<Id>, _>>().map_err(e)?;
        Ok(t)
    }

    pub fn save_ticket_template(&mut self, t: &TicketTemplate) -> R<Id> {
        validate_ticket_template(t)?;
        if let Some(b) = t.board_id {
            self.board(b)?;
        }
        for c in &t.checklist_ids {
            self.checklist_template(*c)?;
        }
        let tx = self.conn.transaction().map_err(e)?;
        let p = params![t.name.trim(), t.title.as_str(), t.description, t.board_id, t.category_id, t.priority_id.map(crate::priority_text), t.retired, t.priority_id];
        let id = if t.id == 0 {
            tx.execute("INSERT INTO ticket_templates(name, title, description, board_id, category_id, priority, retired, priority_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)", p).map_err(e)?;
            tx.last_insert_rowid()
        } else {
            let n = tx
                .execute(
                    "UPDATE ticket_templates SET name=?1, title=?2, description=?3, board_id=?4, category_id=?5, priority=?6, retired=?7, priority_id=?9 WHERE id=?8",
                    params![t.name.trim(), t.title.as_str(), t.description, t.board_id, t.category_id, t.priority_id.map(crate::priority_text), t.retired, t.id, t.priority_id],
                )
                .map_err(e)?;
            if n == 0 {
                return Err("That ticket template no longer exists.".into());
            }
            tx.execute("DELETE FROM ticket_template_checklists WHERE template_id=?1", [t.id]).map_err(e)?;
            t.id
        };
        for (i, c) in t.checklist_ids.iter().enumerate() {
            tx.execute("INSERT INTO ticket_template_checklists(template_id, checklist_id, position) VALUES (?1,?2,?3)", params![id, c, i as i64]).map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// A new ticket with the given checklists added, all or nothing.
    pub fn create_ticket_with_checklists(&mut self, t: &NewTicket, checklists: &[Id], by: Option<Id>, now: Ts) -> R<Id> {
        for c in checklists {
            let x = self.checklist_template(*c)?;
            if x.retired {
                return Err(format!("The checklist \"{}\" is retired.", x.name));
            }
        }
        let id = self.create_ticket(t, by, now)?;
        for c in checklists {
            self.add_checklist(id, *c, by, now)?;
        }
        Ok(id)
    }
}
