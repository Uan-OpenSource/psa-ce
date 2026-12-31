//! Schedule and dispatch (#40). Layout 48: `schedule_entries` (a tech's booked time: work on a
//! ticket, an on-site visit with travel, time off or blocked time; changed in place with who
//! changed it last, removed with who and when, never deleted) and `tech_hours` (the business-hours
//! calendar a tech works to; none: the default SLA policy's calendar). Rules: `psa_core::schedule`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};

pub(crate) fn layout48(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE schedule_entries (
  id INTEGER PRIMARY KEY,
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  kind TEXT NOT NULL CHECK (kind IN ('work','on_site','time_off','blocked')),
  ticket_id INTEGER REFERENCES tickets(id),
  title TEXT NOT NULL DEFAULT '',
  start_at INTEGER NOT NULL,
  end_at INTEGER NOT NULL,
  travel_before INTEGER NOT NULL DEFAULT 0 CHECK (travel_before BETWEEN 0 AND 480),
  travel_after INTEGER NOT NULL DEFAULT 0 CHECK (travel_after BETWEEN 0 AND 480),
  note TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  created_by INTEGER REFERENCES techs(id),
  updated_at INTEGER NOT NULL,
  updated_by INTEGER REFERENCES techs(id),
  removed_at INTEGER,
  removed_by INTEGER REFERENCES techs(id),
  CHECK (end_at > start_at),
  CHECK (kind <> 'time_off' OR ticket_id IS NULL)
);
CREATE INDEX schedule_entries_tech ON schedule_entries(tech_id, start_at);
CREATE INDEX schedule_entries_ticket ON schedule_entries(ticket_id);
CREATE TRIGGER schedule_entries_no_delete BEFORE DELETE ON schedule_entries BEGIN SELECT RAISE(ABORT, 'schedule entries are removed, not deleted'); END;
CREATE TRIGGER schedule_entries_removed_kept BEFORE UPDATE ON schedule_entries WHEN OLD.removed_at IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'a removed schedule entry is kept as it was'); END;
CREATE TABLE tech_hours (
  tech_id INTEGER PRIMARY KEY REFERENCES techs(id),
  calendar_id INTEGER NOT NULL REFERENCES calendars(id)
);
"#,
    )?;
    // Schedule (#40): managers all of it; technicians see, book and move; Finance none.
    crate::charges::grant_new(tx, &[(2, Area::Schedule, Area::Schedule.verbs()), (3, Area::Schedule, &[Verb::View, Verb::Create, Verb::Edit])])
}

const COLS: &str = "id, tech_id, kind, ticket_id, title, start_at, end_at, travel_before, travel_after, note, updated_at";

fn entry_from_row(r: &Row) -> rusqlite::Result<(ScheduleEntry, Ts)> {
    Ok((
        ScheduleEntry {
            id: r.get(0)?,
            tech_id: r.get(1)?,
            kind: EntryKind::from_key(&r.get::<_, String>(2)?),
            ticket_id: r.get(3)?,
            title: r.get(4)?,
            start: r.get(5)?,
            end: r.get(6)?,
            travel_before_min: r.get(7)?,
            travel_after_min: r.get(8)?,
            note: r.get(9)?,
        },
        r.get(10)?,
    ))
}

/// An active ticket nobody has booked from now on.
#[derive(Debug, Clone, PartialEq)]
pub struct UnscheduledTicket {
    pub id: Id,
    pub number: i64,
    pub title: String,
    pub client: String,
    pub priority: String,
    pub assignee_id: Option<Id>,
    /// The nearer of the two SLA clocks still running.
    pub sla_due_at: Option<Ts>,
    pub sla_kind: Option<SlaKind>,
}

impl Desk {
    /// A ticket's id from its number.
    pub fn ticket_id_by_number(&self, number: i64) -> R<Option<Id>> {
        self.conn.query_row("SELECT id FROM tickets WHERE number=?1", [number], |r| r.get(0)).optional().map_err(e)
    }

    pub fn schedule_entry(&self, id: Id) -> R<ScheduleEntry> {
        self.conn
            .query_row(&format!("SELECT {COLS} FROM schedule_entries WHERE id=?1 AND removed_at IS NULL"), [id], entry_from_row)
            .optional()
            .map_err(e)?
            .map(|x| x.0)
            .ok_or_else(|| "That schedule entry does not exist (it may have been removed).".into())
    }

    /// Live entries whose busy time (travel included) touches [from, to), for some techs (empty:
    /// everyone), by start; with when each was last changed.
    pub fn schedule_entries(&self, techs: &[Id], from: Ts, to: Ts) -> R<Vec<(ScheduleEntry, Ts)>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {COLS} FROM schedule_entries WHERE removed_at IS NULL AND start_at - travel_before * 60 < ?2 AND end_at + travel_after * 60 > ?1 ORDER BY start_at, id"))
            .map_err(e)?;
        let all = st.query_map(params![from, to], entry_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(all.into_iter().filter(|(x, _)| techs.is_empty() || techs.contains(&x.tech_id)).collect())
    }

    /// Entries on a ticket, from now on unless `all`.
    pub fn ticket_schedule(&self, ticket_id: Id) -> R<Vec<ScheduleEntry>> {
        let mut st = self.conn.prepare(&format!("SELECT {COLS} FROM schedule_entries WHERE removed_at IS NULL AND ticket_id=?1 ORDER BY start_at")).map_err(e)?;
        let v = st.query_map([ticket_id], entry_from_row).map_err(e)?.map(|x| x.map(|y| y.0)).collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    fn check_entry(&self, en: &ScheduleEntry) -> R<()> {
        validate_entry(en)?;
        if !self.techs()?.iter().any(|t| t.id == en.tech_id) {
            return Err("Choose someone active to book.".into());
        }
        if let Some(t) = en.ticket_id {
            self.ticket(t)?;
        }
        Ok(())
    }

    /// A new entry (`id` 0) or a change to one; returns its id.
    pub fn save_schedule_entry(&mut self, en: &ScheduleEntry, by: Option<Id>, now: Ts) -> R<Id> {
        self.check_entry(en)?;
        if en.id == 0 {
            self.conn
                .execute(
                    "INSERT INTO schedule_entries(tech_id, kind, ticket_id, title, start_at, end_at, travel_before, travel_after, note, created_at, created_by, updated_at, updated_by) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?10,?11)",
                    params![en.tech_id, en.kind.key(), en.ticket_id, en.title.trim(), en.start, en.end, en.travel_before_min, en.travel_after_min, en.note.trim(), now, by],
                )
                .map_err(e)?;
            Ok(self.conn.last_insert_rowid())
        } else {
            self.schedule_entry(en.id)?;
            self.conn
                .execute(
                    "UPDATE schedule_entries SET tech_id=?2, kind=?3, ticket_id=?4, title=?5, start_at=?6, end_at=?7, travel_before=?8, travel_after=?9, note=?10, updated_at=?11, updated_by=?12 WHERE id=?1",
                    params![en.id, en.tech_id, en.kind.key(), en.ticket_id, en.title.trim(), en.start, en.end, en.travel_before_min, en.travel_after_min, en.note.trim(), now, by],
                )
                .map_err(e)?;
            Ok(en.id)
        }
    }

    pub fn remove_schedule_entry(&mut self, id: Id, by: Option<Id>, now: Ts) -> R<()> {
        self.schedule_entry(id)?;
        self.conn.execute("UPDATE schedule_entries SET removed_at=?2, removed_by=?3 WHERE id=?1", params![id, now, by]).map_err(e)?;
        Ok(())
    }

    /// The calendar a tech works to: theirs, else the default SLA policy's.
    pub fn tech_calendar(&self, tech_id: Id) -> R<Calendar> {
        let own: Option<Id> = self.conn.query_row("SELECT calendar_id FROM tech_hours WHERE tech_id=?1", [tech_id], |r| r.get(0)).optional().map_err(e)?;
        match own {
            Some(c) => self.calendar(c),
            None => {
                let p = self.sla_policy(self.default_policy()?)?;
                self.calendar(p.calendar_id)
            }
        }
    }

    /// The tech's own calendar choice (None: the default).
    pub fn tech_calendar_choice(&self, tech_id: Id) -> R<Option<Id>> {
        self.conn.query_row("SELECT calendar_id FROM tech_hours WHERE tech_id=?1", [tech_id], |r| r.get(0)).optional().map_err(e)
    }

    pub fn set_tech_calendar(&mut self, tech_id: Id, calendar_id: Option<Id>) -> R<()> {
        match calendar_id {
            Some(c) => {
                let cal = self.calendar(c)?;
                if cal.retired {
                    return Err(format!("The {} calendar is retired. Choose another.", cal.name));
                }
                self.conn
                    .execute("INSERT INTO tech_hours(tech_id, calendar_id) VALUES (?1,?2) ON CONFLICT(tech_id) DO UPDATE SET calendar_id=excluded.calendar_id", params![tech_id, c])
                    .map_err(e)?;
            }
            None => {
                self.conn.execute("DELETE FROM tech_hours WHERE tech_id=?1", [tech_id]).map_err(e)?;
            }
        }
        Ok(())
    }

    /// Conflicts among the entries of the techs in [from, to) (a day either side is read so an
    /// entry at the edge is compared with its neighbours).
    pub fn schedule_conflicts(&self, techs: &[Id], from: Ts, to: Ts) -> R<Vec<Conflict>> {
        let all = self.schedule_entries(techs, from - 86_400, to + 86_400)?;
        let mut ids: Vec<Id> = all.iter().map(|x| x.0.tech_id).collect();
        ids.sort();
        ids.dedup();
        let mut out = vec![];
        for t in ids {
            let mine: Vec<ScheduleEntry> = all.iter().filter(|x| x.0.tech_id == t).map(|x| x.0.clone()).collect();
            let cal = self.tech_calendar(t).ok();
            out.extend(conflicts(&mine, cal.as_ref()).into_iter().filter(|c| mine.iter().any(|m| m.id == c.entry_id && m.busy().0 < to && m.busy().1 > from)));
        }
        Ok(out)
    }

    /// Active tickets with no entry ending after `now`: the tech's own first (when given), then
    /// unassigned, then the rest, each by priority then age. At most `limit`.
    pub fn unscheduled_tickets(&self, tech: Option<Id>, now: Ts, limit: usize) -> R<Vec<UnscheduledTicket>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT t.id, t.number, t.title, c.name, (SELECT name FROM ticket_priorities p WHERE p.id=t.priority_id), t.assignee_id, t.status, t.response_due_at, t.resolution_due_at FROM tickets t JOIN clients c ON c.id = t.client_id
                 WHERE NOT EXISTS (SELECT 1 FROM schedule_entries s WHERE s.ticket_id = t.id AND s.removed_at IS NULL AND s.end_at > ?1)
                 ORDER BY (t.assignee_id IS NOT ?2), (t.assignee_id IS NOT NULL), t.prio_rank DESC, t.created_at, t.number",
            )
            .map_err(e)?;
        let rows = st
            .query_map(params![now, tech], |r| {
                let due = crate::next_due(r.get(7)?, r.get(8)?);
                Ok((UnscheduledTicket { id: r.get(0)?, number: r.get(1)?, title: r.get(2)?, client: r.get(3)?, priority: r.get(4)?, assignee_id: r.get(5)?, sla_due_at: due.map(|x| x.0), sla_kind: due.map(|x| x.1) }, r.get::<_, String>(6)?))
            })
            .map_err(e)?;
        let mut out = vec![];
        for row in rows {
            let (t, status) = row.map_err(e)?;
            if Status::from_key(&status).is_some_and(|s| s.is_active()) {
                out.push(t);
                if out.len() >= limit {
                    break;
                }
            }
        }
        Ok(out)
    }
}
