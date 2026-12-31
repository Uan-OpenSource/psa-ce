//! Recurring tickets (#53). Layout 27: the schedules (`recurring_tickets`) and what each
//! occurrence did (`recurring_ticket_runs`, unique per schedule and day, never changed), so an
//! occurrence opens its ticket once however often the server's beat asks. Rules in words:
//! `psa_core::ticket_schedule`.

use crate::charges::grant_new;
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};

pub(crate) fn layout27(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE recurring_tickets (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  title TEXT NOT NULL CHECK (length(trim(title)) > 0),
  description TEXT NOT NULL DEFAULT '',
  board_id INTEGER REFERENCES boards(id),
  category_id INTEGER REFERENCES categories(id),
  priority TEXT,
  assignee_id INTEGER REFERENCES techs(id),
  repeat TEXT NOT NULL CHECK (repeat IN ('weekly','monthly','quarterly','annually')),
  day INTEGER NOT NULL CHECK (day BETWEEN 1 AND 28),
  start_on TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  checklist_id INTEGER,
  deleted INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX recurring_tickets_client ON recurring_tickets(client_id);
CREATE TABLE recurring_ticket_runs (
  id INTEGER PRIMARY KEY,
  recurring_id INTEGER NOT NULL REFERENCES recurring_tickets(id),
  occurs_on TEXT NOT NULL,
  at INTEGER NOT NULL,
  ticket_id INTEGER REFERENCES tickets(id),
  note TEXT NOT NULL DEFAULT '',
  UNIQUE (recurring_id, occurs_on)
);
CREATE TRIGGER recurring_ticket_runs_no_update BEFORE UPDATE ON recurring_ticket_runs BEGIN SELECT RAISE(ABORT, 'runs are history'); END;
CREATE TRIGGER recurring_ticket_runs_no_delete BEFORE DELETE ON recurring_ticket_runs BEGIN SELECT RAISE(ABORT, 'runs are history'); END;
"#,
    )?;
    // Ticket setup is a new area: Manager gets all of it, Technician may look.
    grant_new(tx, &[(2, Area::TicketSetup, &Verb::ALL), (3, Area::TicketSetup, &[Verb::View])])
}

fn from_row(r: &Row) -> rusqlite::Result<RecurringTicket> {
    let repeat: String = r.get("repeat")?;
    let priority_id: Option<Id> = r.get("priority_id")?;
    Ok(RecurringTicket {
        id: r.get("id")?,
        client_id: r.get("client_id")?,
        title: r.get("title")?,
        description: r.get("description")?,
        board_id: r.get("board_id")?,
        category_id: r.get("category_id")?,
        priority_id,
        assignee_id: r.get("assignee_id")?,
        repeat: Repeat::from_key(&repeat).unwrap_or(Repeat::Monthly),
        day: r.get("day")?,
        start_on: r.get("start_on")?,
        enabled: r.get("enabled")?,
        checklist_id: r.get("checklist_id")?,
    })
}

impl Desk {
    /// One client's recurring tickets, or everyone's, by client and title.
    pub fn recurring_tickets(&self, client_id: Option<Id>) -> R<Vec<RecurringTicket>> {
        let mut st = self
            .conn
            .prepare("SELECT * FROM recurring_tickets WHERE deleted = 0 AND (?1 IS NULL OR client_id = ?1) ORDER BY client_id, title COLLATE NOCASE, id")
            .map_err(e)?;
        let v = st.query_map([client_id], from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    pub fn recurring_ticket(&self, id: Id) -> R<RecurringTicket> {
        self.conn
            .query_row("SELECT * FROM recurring_tickets WHERE id = ?1 AND deleted = 0", [id], from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That recurring ticket no longer exists.".to_string())
    }

    /// Adds (id 0) or changes a recurring ticket. Returns its id.
    pub fn save_recurring_ticket(&mut self, r: &RecurringTicket) -> R<Id> {
        validate_recurring_ticket(r)?;
        self.client(r.client_id)?;
        if let Some(b) = r.board_id {
            self.board(b)?;
        }
        if let Some(c) = r.checklist_id {
            self.checklist_template(c)?;
        }
        if let Some(t) = r.assignee_id {
            if !self.techs()?.iter().any(|x| x.id == t) {
                return Err("That person is not a tech here any more.".into());
            }
        }
        let p = params![
            r.client_id,
            r.title.trim(),
            r.description,
            r.board_id,
            r.category_id,
            r.priority_id.map(crate::priority_text),
            r.priority_id,
            r.assignee_id,
            r.repeat.key(),
            r.day,
            r.start_on,
            r.enabled,
            r.checklist_id,
            r.id
        ];
        if r.id == 0 {
            self.conn
                .execute(
                    "INSERT INTO recurring_tickets(client_id, title, description, board_id, category_id, priority, priority_id, assignee_id, repeat, day, start_on, enabled, checklist_id)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                    &p[..13],
                )
                .map_err(e)?;
            Ok(self.conn.last_insert_rowid())
        } else {
            let old = self.recurring_ticket(r.id)?;
            if old.client_id != r.client_id {
                return Err("A recurring ticket stays with its client.".into());
            }
            self.conn
                .execute(
                    "UPDATE recurring_tickets SET client_id=?1, title=?2, description=?3, board_id=?4, category_id=?5, priority=?6, priority_id=?7, assignee_id=?8, repeat=?9, day=?10, start_on=?11, enabled=?12, checklist_id=?13 WHERE id=?14",
                    p,
                )
                .map_err(e)?;
            Ok(r.id)
        }
    }

    /// Removes a schedule; the tickets it opened and its history stay.
    pub fn delete_recurring_ticket(&mut self, id: Id) -> R<()> {
        self.recurring_ticket(id)?;
        self.conn.execute("UPDATE recurring_tickets SET deleted = 1, enabled = 0 WHERE id = ?1", [id]).map_err(e)?;
        Ok(())
    }

    /// What a schedule's occurrences did, newest first.
    pub fn recurring_ticket_runs(&self, id: Id) -> R<Vec<RecurringTicketRun>> {
        let mut st = self.conn.prepare("SELECT occurs_on, at, ticket_id, note FROM recurring_ticket_runs WHERE recurring_id=?1 ORDER BY occurs_on DESC").map_err(e)?;
        let v = st
            .query_map([id], |r| Ok(RecurringTicketRun { occurs_on: r.get(0)?, at: r.get(1)?, ticket_id: r.get(2)?, note: r.get(3)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// Opens every recurring ticket due now (the server's beat calls this). Returns the tickets
    /// opened.
    pub fn run_recurring_tickets_due(&mut self, now: Ts) -> R<Vec<Id>> {
        let today = self.today(now)?;
        let mut opened = vec![];
        for r in self.recurring_tickets(None)? {
            let last: Option<String> = self.conn.query_row("SELECT MAX(occurs_on) FROM recurring_ticket_runs WHERE recurring_id=?1", [r.id], |x| x.get(0)).map_err(e)?;
            let last = last.and_then(|s| parse_date(&s).ok());
            let Some((on, passed)) = occurrence_due(&r, today, last) else { continue };
            let made = self.create_ticket(&r.new_ticket(), None, now);
            let (ticket, note) = match made {
                Ok(id) => {
                    if let Some(c) = r.checklist_id {
                        // A checklist retired since does not stop the ticket opening.
                        let _ = self.add_checklist(id, c, None, now);
                    }
                    opened.push(id);
                    (Some(id), format!("Opened {}.", self.reference(self.ticket(id)?.number)))
                }
                Err(why) => (None, format!("Not opened: {why}")),
            };
            let tx = self.conn.transaction().map_err(e)?;
            for p in passed.iter().rev().take(52) {
                tx.execute(
                    "INSERT OR IGNORE INTO recurring_ticket_runs(recurring_id, occurs_on, at, note) VALUES (?1,?2,?3,?4)",
                    params![r.id, date_text(*p), now, format!("Skipped: the server was off; the {} occurrence opened instead.", fmt_date_short(on))],
                )
                .map_err(e)?;
            }
            tx.execute("INSERT INTO recurring_ticket_runs(recurring_id, occurs_on, at, ticket_id, note) VALUES (?1,?2,?3,?4,?5)", params![r.id, date_text(on), now, ticket, note]).map_err(e)?;
            tx.commit().map_err(e)?;
        }
        Ok(opened)
    }
}
