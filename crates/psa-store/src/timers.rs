//! Active timers (#60). Layout 30: the long-timer limit and `timer_stops`, the log of timers
//! stopped by someone else (never changed). Rules in words: `psa_core::timers`.

use crate::charges::grant_perms;
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Transaction};

pub(crate) fn layout30(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE timer_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  long_hours INTEGER NOT NULL DEFAULT 8 CHECK (long_hours BETWEEN 1 AND 24)
);
INSERT INTO timer_settings(id) VALUES (1);
CREATE TABLE timer_stops (
  id INTEGER PRIMARY KEY,
  entry_id INTEGER NOT NULL UNIQUE REFERENCES time_entries(id),
  tech_id INTEGER NOT NULL,
  stopped_by INTEGER,
  at INTEGER NOT NULL,
  note TEXT NOT NULL CHECK (length(trim(note)) > 0)
);
CREATE TRIGGER timer_stops_no_update BEFORE UPDATE ON timer_stops BEGIN SELECT RAISE(ABORT, 'timer stops are history'); END;
CREATE TRIGGER timer_stops_no_delete BEFORE DELETE ON timer_stops BEGIN SELECT RAISE(ABORT, 'timer stops are history'); END;
"#,
    )?;
    grant_perms(tx, &[(2, Permission::Do(Action::ManageTimers))])
}

/// One stop of someone else's timer, for the log.
#[derive(Debug, Clone, PartialEq)]
pub struct TimerStop {
    pub entry_id: Id,
    pub tech_id: Id,
    pub stopped_by: Option<Id>,
    pub at: Ts,
    pub note: String,
}

impl Desk {
    pub fn long_timer_hours(&self) -> R<i64> {
        self.conn.query_row("SELECT long_hours FROM timer_settings WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    pub fn set_long_timer_hours(&mut self, h: i64) -> R<()> {
        validate_long_timer_hours(h)?;
        self.conn.execute("UPDATE timer_settings SET long_hours=?1 WHERE id=1", [h]).map_err(e)?;
        Ok(())
    }

    /// Everyone's running timers, longest running first.
    pub fn active_timers(&self, now: Ts) -> R<Vec<ActiveTimer>> {
        let limit = self.long_timer_hours()?;
        let mut st = self
            .conn
            .prepare(
                "SELECT e.id, e.tech_id, COALESCE(u.name, ''), e.ticket_id, t.number, t.title, c.name, COALESCE(w.name, ''), e.started_at
                 FROM time_entries e JOIN tickets t ON t.id = e.ticket_id JOIN clients c ON c.id = t.client_id
                 LEFT JOIN techs u ON u.id = e.tech_id LEFT JOIN work_types w ON w.id = e.work_type_id
                 WHERE e.ended_at IS NULL ORDER BY e.started_at, e.id",
            )
            .map_err(e)?;
        let rows = st
            .query_map([], |r| {
                Ok((r.get::<_, Id>(0)?, r.get::<_, Id>(1)?, r.get::<_, String>(2)?, r.get::<_, Id>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, String>(7)?, r.get::<_, Ts>(8)?))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|(entry_id, tech_id, tech, ticket_id, number, title, client, work_type, started_at)| ActiveTimer {
                entry_id,
                tech_id,
                tech,
                ticket_id,
                reference: self.reference(number),
                title,
                client,
                work_type,
                started_at,
                minutes: (now - started_at).max(0) / 60,
                long: timer_is_long(started_at, now, limit),
            })
            .collect())
    }

    /// Stops another person's timer with a note: the time run is kept, the stop is logged, and
    /// the ticket gets an internal note.
    pub fn stop_timer_for(&mut self, tech_id: Id, by: Option<Id>, note: &str, now: Ts) -> R<TimeEntry> {
        validate_stop_note(note)?;
        if by == Some(tech_id) {
            return Err("That is your own timer; stop it from the ticket or the header.".into());
        }
        let who = self.tech_name(Some(tech_id)).unwrap_or_default();
        let stopper = by.and_then(|b| self.tech_name(Some(b))).unwrap_or_else(|| "The server".into());
        let entry = self.stop_timer_in(tech_id, now, None, None, false)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("INSERT INTO timer_stops(entry_id, tech_id, stopped_by, at, note) VALUES (?1,?2,?3,?4,?5)", params![entry.id, tech_id, by, now, note.trim()]).map_err(e)?;
        let mins = (entry.ended_at.unwrap_or(now) - entry.started_at).max(0) / 60;
        tx.execute(
            "INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (?1,?2,?3,1,?4)",
            params![entry.ticket_id, by, format!("{stopper} stopped {who}'s timer after {}: {}", fmt_minutes(mins), note.trim()), now],
        )
        .map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(entry)
    }

    /// The log of timers stopped by someone else, newest first.
    pub fn timer_stops(&self) -> R<Vec<TimerStop>> {
        let mut st = self.conn.prepare("SELECT entry_id, tech_id, stopped_by, at, note FROM timer_stops ORDER BY id DESC").map_err(e)?;
        let v = st
            .query_map([], |r| Ok(TimerStop { entry_id: r.get(0)?, tech_id: r.get(1)?, stopped_by: r.get(2)?, at: r.get(3)?, note: r.get(4)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }
}
