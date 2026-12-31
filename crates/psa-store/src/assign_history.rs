//! Ticket assignment history (#93). Layout 65.
//!
//! `ticket_assignment_log` is append-only and written by triggers on `tickets`, so every path that
//! changes the assignee or the team is recorded (a screen, an automation, ticket creation, a
//! merge). The person who made the change is passed through the one-row `assign_ctx` by the
//! methods below; a change nobody passed (an automation) has no person. The beat's cursor
//! (`watch_cursor.assign_id`) lets the watcher digest (#79) include the changes.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Transaction};

pub(crate) fn layout65(tx: &Transaction) -> rusqlite::Result<()> {
    let log = |field: &str, col: &str, table: &str| {
        format!(
            "INSERT INTO ticket_assignment_log(ticket_id, field, from_id, to_id, from_name, to_name, by_id, at)
             VALUES (NEW.id, '{field}', {old}, NEW.{col}, {from_name}, (SELECT name FROM {table} WHERE id = NEW.{col}), (SELECT by_id FROM assign_ctx WHERE id = 1), NEW.updated_at);",
            old = if table == "techs" { "OLD.assignee_id" } else { "OLD.team_id" },
            from_name = format!("(SELECT name FROM {table} WHERE id = {})", if table == "techs" { "OLD.assignee_id" } else { "OLD.team_id" }),
        )
    };
    let insert_log = |field: &str, col: &str, table: &str| {
        format!(
            "INSERT INTO ticket_assignment_log(ticket_id, field, from_id, to_id, from_name, to_name, by_id, at)
             VALUES (NEW.id, '{field}', NULL, NEW.{col}, NULL, (SELECT name FROM {table} WHERE id = NEW.{col}), (SELECT by_id FROM assign_ctx WHERE id = 1), NEW.created_at);"
        )
    };
    tx.execute_batch(&format!(
        r#"
CREATE TABLE assign_ctx (id INTEGER PRIMARY KEY CHECK (id = 1), by_id INTEGER);
INSERT INTO assign_ctx(id, by_id) VALUES (1, NULL);
CREATE TABLE ticket_assignment_log (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  field TEXT NOT NULL CHECK (field IN ('assignee','team')),
  from_id INTEGER,
  to_id INTEGER,
  from_name TEXT,
  to_name TEXT,
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL,
  starting INTEGER NOT NULL DEFAULT 0 CHECK (starting IN (0,1))
);
CREATE INDEX ticket_assignment_log_ticket ON ticket_assignment_log(ticket_id, at, id);
CREATE INDEX ticket_assignment_log_at ON ticket_assignment_log(at);
CREATE TRIGGER ticket_assignment_log_no_update BEFORE UPDATE ON ticket_assignment_log BEGIN SELECT RAISE(ABORT, 'the assignment history is history'); END;
CREATE TRIGGER ticket_assignment_log_no_delete BEFORE DELETE ON ticket_assignment_log BEGIN SELECT RAISE(ABORT, 'the assignment history is history'); END;
CREATE TRIGGER tickets_log_assignee_insert AFTER INSERT ON tickets WHEN NEW.assignee_id IS NOT NULL
BEGIN {ins_assignee} END;
CREATE TRIGGER tickets_log_team_insert AFTER INSERT ON tickets WHEN NEW.team_id IS NOT NULL
BEGIN {ins_team} END;
CREATE TRIGGER tickets_log_assignee_update AFTER UPDATE OF assignee_id ON tickets WHEN NEW.assignee_id IS NOT OLD.assignee_id
BEGIN {upd_assignee} END;
CREATE TRIGGER tickets_log_team_update AFTER UPDATE OF team_id ON tickets WHEN NEW.team_id IS NOT OLD.team_id
BEGIN {upd_team} END;
-- What every ticket already has becomes its starting entry.
INSERT INTO ticket_assignment_log(ticket_id, field, from_id, to_id, from_name, to_name, by_id, at, starting)
  SELECT t.id, 'assignee', NULL, t.assignee_id, NULL, (SELECT name FROM techs WHERE id = t.assignee_id), NULL, t.created_at, 1 FROM tickets t WHERE t.assignee_id IS NOT NULL ORDER BY t.id;
INSERT INTO ticket_assignment_log(ticket_id, field, from_id, to_id, from_name, to_name, by_id, at, starting)
  SELECT t.id, 'team', NULL, t.team_id, NULL, (SELECT name FROM teams WHERE id = t.team_id), NULL, t.created_at, 1 FROM tickets t WHERE t.team_id IS NOT NULL ORDER BY t.id;
-- The watcher beat starts from what is there, so old tickets send no mail.
ALTER TABLE watch_cursor ADD COLUMN assign_id INTEGER NOT NULL DEFAULT 0;
UPDATE watch_cursor SET assign_id = (SELECT COALESCE(MAX(id), 0) FROM ticket_assignment_log);
"#,
        ins_assignee = insert_log("assignee", "assignee_id", "techs"),
        ins_team = insert_log("team", "team_id", "teams"),
        upd_assignee = log("assignee", "assignee_id", "techs"),
        upd_team = log("team", "team_id", "teams"),
    ))
}

fn change_from_row(r: &rusqlite::Row) -> rusqlite::Result<AssignmentChange> {
    Ok(AssignmentChange {
        id: r.get(0)?,
        ticket_id: r.get(1)?,
        field: AssignField::from_key(&r.get::<_, String>(2)?).unwrap_or(AssignField::Assignee),
        from_name: r.get(3)?,
        to_name: r.get(4)?,
        by_id: r.get(5)?,
        at: r.get(6)?,
        starting: r.get(7)?,
    })
}

impl Desk {
    /// Runs `f` with `by` recorded as the person behind any assignment change it makes.
    pub(crate) fn as_actor<T>(&mut self, by: Option<Id>, f: impl FnOnce(&mut Desk) -> R<T>) -> R<T> {
        self.conn.execute("UPDATE assign_ctx SET by_id=?1 WHERE id=1", [by]).map_err(e)?;
        let out = f(self);
        let _ = self.conn.execute("UPDATE assign_ctx SET by_id=NULL WHERE id=1", []);
        out
    }

    /// The ticket's assignment history, oldest first.
    pub fn assignment_log(&self, ticket: Id) -> R<Vec<AssignmentChange>> {
        let mut st = self
            .conn
            .prepare("SELECT id, ticket_id, field, from_name, to_name, by_id, at, starting FROM ticket_assignment_log WHERE ticket_id=?1 ORDER BY at, id")
            .map_err(e)?;
        let v = st.query_map([ticket], change_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// Changes (not starting entries) made in the range, oldest first, for the report.
    pub fn report_assignments(&self, from: NaiveDate, to: NaiveDate) -> R<Vec<RepAssignment>> {
        let (a, b) = self.report_bounds(from, to)?;
        let mut st = self
            .conn
            .prepare(
                "SELECT l.id, l.at, t.number, c.name, l.field, l.from_name, l.to_name, COALESCE(u.name, 'Automation or system')
                 FROM ticket_assignment_log l JOIN tickets t ON t.id = l.ticket_id JOIN clients c ON c.id = t.client_id LEFT JOIN techs u ON u.id = l.by_id
                 WHERE l.starting = 0 AND l.at >= ?1 AND l.at < ?2 ORDER BY l.at, l.id",
            )
            .map_err(e)?;
        let rows = st
            .query_map(params![a, b], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Ts>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, String>(7)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|(id, at, number, client, field, from, to, by)| RepAssignment { id, at, reference: self.reference(number), client, field: AssignField::from_key(&field).unwrap_or(AssignField::Assignee), from, to, by })
            .collect())
    }
}
