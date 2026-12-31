//! Ticket updates (#49): the composer's one step (note with a kind, its time, the time's charge)
//! and canned responses. Layout 20 adds `notes.kind`, `time_entries.note_id` and the
//! `canned_responses` table.

use crate::charges::add_charge_in;
use crate::{e, note_in, Desk, NewCharge, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout20(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
ALTER TABLE notes ADD COLUMN kind TEXT CHECK (kind IS NULL OR kind IN ('issue','diagnosis','contacted','approval','parts_order','parts_arrival','update','completed','other'));
ALTER TABLE time_entries ADD COLUMN note_id INTEGER REFERENCES notes(id);
CREATE INDEX time_entries_note ON time_entries(note_id);
CREATE TABLE canned_responses (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  body TEXT NOT NULL CHECK (length(trim(body)) > 0),
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX canned_responses_name ON canned_responses(name COLLATE NOCASE);
"#,
    )
}

/// What the composer sends.
#[derive(Debug, Clone)]
pub struct NewUpdate {
    pub ticket_id: Id,
    pub body: String,
    pub kind: UpdateKind,
    pub visibility: UpdateVisibility,
    /// Minutes typed, or None.
    pub minutes: Option<i64>,
    /// Stop the person's running timer on this ticket and log its time with the update.
    pub use_timer: bool,
    /// For typed minutes (the timer keeps its own).
    pub work_type_id: Option<Id>,
    /// None takes the work type's default.
    pub billable: Option<bool>,
    /// Charge the update's time with this labour item.
    pub charge_item_id: Option<Id>,
}

/// What one update wrote.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PostedUpdate {
    pub note_id: Id,
    pub time_entry_id: Option<Id>,
    pub minutes: i64,
    pub charge_id: Option<Id>,
}

impl Desk {
    /// Writes the note, its time and the time's charge in one transaction: all or nothing.
    pub fn post_update(&mut self, u: &NewUpdate, by: Option<Id>, now: Ts) -> R<PostedUpdate> {
        let t = self.ticket(u.ticket_id)?;
        let running = match by {
            Some(tech) => self.running_timer(tech)?,
            None => None,
        };
        let here = running.as_ref().is_some_and(|r| r.ticket_id == u.ticket_id);
        let time = validate_update(&u.body, u.minutes, u.use_timer, here, u.charge_item_id)?;
        if time != UpdateTime::None && by.is_none() {
            return Err("Choose who you are before logging time.".into());
        }
        let wt = match time {
            UpdateTime::Minutes(_) => {
                let wt = self.work_type_opt(u.work_type_id)?;
                Some(check_work_type(wt.as_ref())?.clone())
            }
            _ => None,
        };
        let from = match u.visibility {
            UpdateVisibility::Internal => NoteFrom::TechInternal,
            UpdateVisibility::Public => NoteFrom::TechPublic,
            UpdateVisibility::Client => NoteFrom::Client,
        };
        // The time rules (#84): the minutes billed, and a required note, before anything is written.
        let adjusted = match (&time, by) {
            (UpdateTime::Minutes(m), Some(tech)) => Some(self.adjust_entry(u.ticket_id, tech, wt.as_ref().map(|w| w.id), u.charge_item_id, *m, now, &u.body, None, true)?),
            (UpdateTime::Timer, Some(tech)) => {
                let r = running.as_ref().expect("checked above");
                let worked = (now.max(r.started_at) - r.started_at + 59) / 60;
                Some(self.adjust_entry(u.ticket_id, tech, r.work_type_id, u.charge_item_id, worked, now.max(r.started_at), &u.body, Some(r.id), true)?)
            }
            _ => None,
        };
        let tx = self.conn.transaction().map_err(e)?;
        let note_id = note_in(&tx, &t, by, &u.body, from, Some(u.kind), now)?;
        let mut out = PostedUpdate { note_id, ..Default::default() };
        match time {
            UpdateTime::None => {}
            UpdateTime::Minutes(m) => {
                let wt = wt.expect("checked above");
                let a = adjusted.as_ref().expect("computed above");
                tx.execute(
                    "INSERT INTO time_entries(ticket_id, tech_id, started_at, ended_at, billable, note, work_type_id, note_id, actual_minutes) VALUES (?1,?2,?3,?4,?5,'',?6,?7,?8)",
                    params![u.ticket_id, by, now - a.adj.billed * 60, now, entry_billable(&wt, u.billable), wt.id, note_id, (a.adj.billed != m).then_some(m)],
                )
                .map_err(e)?;
                out.time_entry_id = Some(tx.last_insert_rowid());
                out.minutes = a.adj.billed;
            }
            UpdateTime::Timer => {
                let r = running.expect("checked above");
                let end = now.max(r.started_at);
                let a = adjusted.as_ref().expect("computed above");
                let worked = ((end - r.started_at) + 59) / 60;
                let start = if a.adj.billed != worked { end - a.adj.billed * 60 } else { r.started_at };
                tx.execute(
                    "UPDATE time_entries SET started_at=?5, ended_at=?2, billable=COALESCE(?3, billable), note_id=?4, actual_minutes=?6 WHERE id=?1",
                    params![r.id, end, u.billable, note_id, start, (a.adj.billed != worked).then_some(worked)],
                )
                .map_err(e)?;
                out.time_entry_id = Some(r.id);
                out.minutes = a.adj.billed;
            }
        }
        if let (Some(item), Some(entry)) = (u.charge_item_id, out.time_entry_id) {
            if out.minutes < 1 {
                return Err("The timer ran for less than a minute; there is no time to charge.".into());
            }
            out.charge_id = Some(add_charge_in(&tx, &NewCharge { ticket_id: Some(u.ticket_id), item_id: item, time_entry_id: Some(entry), ..Default::default() }, by, now)?);
        }
        tx.commit().map_err(e)?;
        Ok(out)
    }

    // ------------------------------------------------------------ canned responses

    pub fn canned_responses(&self) -> R<Vec<CannedResponse>> {
        let mut st = self.conn.prepare("SELECT id, name, body, retired FROM canned_responses ORDER BY retired, name COLLATE NOCASE").map_err(e)?;
        let rows = st
            .query_map([], |r| Ok(CannedResponse { id: r.get(0)?, name: r.get(1)?, body: r.get(2)?, retired: r.get(3)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    fn check_canned_name(&self, name: &str, except: Id) -> R<()> {
        let n: Option<i64> = self
            .conn
            .query_row("SELECT id FROM canned_responses WHERE name=?1 COLLATE NOCASE AND id<>?2", params![name.trim(), except], |r| r.get(0))
            .optional()
            .map_err(e)?;
        if n.is_some() {
            return Err(format!("There is already a canned response called {}.", name.trim()));
        }
        Ok(())
    }

    pub fn add_canned_response(&self, c: &CannedResponse) -> R<Id> {
        validate_canned(c)?;
        self.check_canned_name(&c.name, 0)?;
        self.conn.execute("INSERT INTO canned_responses(name, body) VALUES (?1,?2)", params![c.name.trim(), c.body.trim()]).map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_canned_response(&self, c: &CannedResponse) -> R<()> {
        validate_canned(c)?;
        self.check_canned_name(&c.name, c.id)?;
        let n = self.conn.execute("UPDATE canned_responses SET name=?2, body=?3 WHERE id=?1", params![c.id, c.name.trim(), c.body.trim()]).map_err(e)?;
        if n == 0 {
            return Err("That canned response does not exist.".into());
        }
        Ok(())
    }

    pub fn set_canned_retired(&self, id: Id, retired: bool) -> R<()> {
        let n = self.conn.execute("UPDATE canned_responses SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        if n == 0 {
            return Err("That canned response does not exist.".into());
        }
        Ok(())
    }
}
