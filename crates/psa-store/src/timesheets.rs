//! Timesheets and approval (#29). Layout 35: `timesheets` (one per person and period, with its
//! current state and the period's instants), `timesheet_steps` (every submit, approve and return;
//! never changed) and triggers on `time_entries` that refuse adding or changing time starting in a
//! submitted or approved timesheet, whatever path the change takes. Rules: `psa_core::timesheets`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout35(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE timesheets (
  id INTEGER PRIMARY KEY,
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  start_on TEXT NOT NULL,
  end_on TEXT NOT NULL,
  start_at INTEGER NOT NULL,
  end_at INTEGER NOT NULL CHECK (end_at > start_at),
  state TEXT NOT NULL CHECK (state IN ('submitted','approved','returned')),
  UNIQUE (tech_id, start_on)
);
CREATE TRIGGER timesheets_no_delete BEFORE DELETE ON timesheets BEGIN SELECT RAISE(ABORT, 'timesheets are history'); END;
CREATE TRIGGER timesheets_approved_fixed BEFORE UPDATE ON timesheets WHEN OLD.state = 'approved'
BEGIN SELECT RAISE(ABORT, 'an approved timesheet cannot change'); END;
CREATE TRIGGER timesheets_period_fixed BEFORE UPDATE OF tech_id, start_on, end_on, start_at, end_at ON timesheets
BEGIN SELECT RAISE(ABORT, 'a timesheet keeps its period'); END;
CREATE TABLE timesheet_steps (
  id INTEGER PRIMARY KEY,
  timesheet_id INTEGER NOT NULL REFERENCES timesheets(id),
  state TEXT NOT NULL CHECK (state IN ('submitted','approved','returned')),
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL,
  note TEXT NOT NULL DEFAULT ''
);
CREATE TRIGGER timesheet_steps_no_update BEFORE UPDATE ON timesheet_steps BEGIN SELECT RAISE(ABORT, 'timesheet steps are history'); END;
CREATE TRIGGER timesheet_steps_no_delete BEFORE DELETE ON timesheet_steps BEGIN SELECT RAISE(ABORT, 'timesheet steps are history'); END;
CREATE TRIGGER time_locked_insert BEFORE INSERT ON time_entries
WHEN EXISTS (SELECT 1 FROM timesheets s WHERE s.tech_id = NEW.tech_id AND s.state IN ('submitted','approved') AND NEW.started_at >= s.start_at AND NEW.started_at < s.end_at)
BEGIN SELECT RAISE(ABORT, 'TIMESHEET_LOCKED'); END;
CREATE TRIGGER time_locked_update BEFORE UPDATE ON time_entries
WHEN EXISTS (SELECT 1 FROM timesheets s WHERE s.state IN ('submitted','approved') AND (
  (s.tech_id = OLD.tech_id AND OLD.started_at >= s.start_at AND OLD.started_at < s.end_at) OR
  (s.tech_id = NEW.tech_id AND NEW.started_at >= s.start_at AND NEW.started_at < s.end_at)))
BEGIN SELECT RAISE(ABORT, 'TIMESHEET_LOCKED'); END;
"#,
    )?;
    crate::charges::grant_perms(tx, &[(2, Permission::Do(Action::ApproveTimesheets))])
}

/// A timesheet with its entries and steps.
pub struct SheetDetail {
    pub summary: SheetSummary,
    pub entries: Vec<TimeRow>,
    /// (state, who, when, note), oldest first.
    pub steps: Vec<(SheetState, Option<Id>, Ts, String)>,
    pub days: Vec<(NaiveDate, i64)>,
}

impl Desk {
    pub fn timesheet_kind(&self) -> R<TimesheetPeriodKind> {
        let v: Option<String> = self.conn.query_row("SELECT value FROM settings WHERE key='timesheet_period'", [], |r| r.get(0)).optional().map_err(e)?;
        Ok(v.and_then(|s| TimesheetPeriodKind::from_key(&s)).unwrap_or(TimesheetPeriodKind::WeeklyMonday))
    }

    pub fn set_timesheet_kind(&mut self, k: TimesheetPeriodKind) -> R<()> {
        let waiting: i64 = self.conn.query_row("SELECT COUNT(*) FROM timesheets WHERE state='submitted'", [], |r| r.get(0)).map_err(e)?;
        if waiting > 0 && k != self.timesheet_kind()? {
            return Err(format!("{waiting} timesheet{} waiting for approval. Approve or return them before changing the periods.", if waiting == 1 { " is" } else { "s are" }));
        }
        self.conn
            .execute("INSERT INTO settings(key, value) VALUES ('timesheet_period', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [k.key()])
            .map_err(e)?;
        Ok(())
    }

    /// The period containing `day`, as instants in the company's time zone.
    fn sheet_bounds(&self, day: NaiveDate) -> R<(SheetPeriod, Ts, Ts)> {
        let p = sheet_period(self.timesheet_kind()?, day);
        let tz = self.billing_zone()?;
        Ok((p, day_start(&tz, p.start), day_start(&tz, p.end)))
    }

    fn sheet_minutes(&self, tech: Id, from: Ts, to: Ts, now: Ts) -> R<(i64, i64)> {
        self.conn
            .query_row(
                "SELECT COALESCE(SUM((COALESCE(ended_at, ?4) - started_at + 59) / 60), 0), COALESCE(SUM(CASE WHEN billable THEN (COALESCE(ended_at, ?4) - started_at + 59) / 60 ELSE 0 END), 0)
                 FROM time_entries WHERE tech_id=?1 AND started_at >= ?2 AND started_at < ?3",
                params![tech, from, to, now],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(e)
    }

    fn summary_of(&self, id: Id, tech: Id, p: SheetPeriod, from: Ts, to: Ts, state: SheetState, now: Ts) -> R<SheetSummary> {
        let (minutes, billable) = self.sheet_minutes(tech, from, to, now)?;
        let tech_name: String = self.conn.query_row("SELECT name FROM techs WHERE id=?1", [tech], |r| r.get(0)).map_err(e)?;
        let (note, submitted_at) = if id > 0 {
            let note: String = self.conn.query_row("SELECT note FROM timesheet_steps WHERE timesheet_id=?1 ORDER BY id DESC LIMIT 1", [id], |r| r.get(0)).optional().map_err(e)?.unwrap_or_default();
            let at: Option<Ts> = self.conn.query_row("SELECT MAX(at) FROM timesheet_steps WHERE timesheet_id=?1 AND state='submitted'", [id], |r| r.get(0)).map_err(e)?;
            (note, at)
        } else {
            (String::new(), None)
        };
        Ok(SheetSummary {
            id,
            tech_id: tech,
            tech: tech_name,
            start_on: date_text(p.start),
            end_on: date_text(p.last_day()),
            period: p.label(),
            state,
            minutes,
            billable_minutes: billable,
            note,
            submitted_at,
        })
    }

    /// A person's timesheet for the period containing `day`.
    pub fn timesheet_for(&self, tech: Id, day: NaiveDate, now: Ts) -> R<SheetDetail> {
        let (p, from, to) = self.sheet_bounds(day)?;
        let row: Option<(Id, String)> = self
            .conn
            .query_row("SELECT id, state FROM timesheets WHERE tech_id=?1 AND start_on=?2", params![tech, date_text(p.start)], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(e)?;
        let (id, state) = row.map(|(i, s)| (i, SheetState::from_key(&s).unwrap_or(SheetState::Open))).unwrap_or((0, SheetState::Open));
        self.detail(id, tech, p, from, to, state, now)
    }

    /// One timesheet by id (for approvers).
    pub fn timesheet(&self, id: Id, now: Ts) -> R<SheetDetail> {
        let (tech, start, end, from, to, state): (Id, String, String, Ts, Ts, String) = self
            .conn
            .query_row("SELECT tech_id, start_on, end_on, start_at, end_at, state FROM timesheets WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .optional()
            .map_err(e)?
            .ok_or("That timesheet is not in the data file.")?;
        // The period it was made with, whatever the setting is now.
        let p = SheetPeriod { start: parse_date(&start)?, end: parse_date(&end)? };
        self.detail(id, tech, p, from, to, SheetState::from_key(&state).unwrap_or(SheetState::Open), now)
    }

    #[allow(clippy::too_many_arguments)]
    fn detail(&self, id: Id, tech: Id, p: SheetPeriod, from: Ts, to: Ts, state: SheetState, now: Ts) -> R<SheetDetail> {
        let summary = self.summary_of(id, tech, p, from, to, state, now)?;
        let entries: Vec<TimeRow> = self.time_list(tech, from, now)?.into_iter().filter(|r| r.started_at < to).collect();
        let tz = self.billing_zone()?;
        let days = p.days().into_iter().map(|d| (d, entries.iter().filter(|r| date_in_zone(&tz, r.started_at) == d).map(|r| r.minutes).sum())).collect();
        let steps = if id > 0 {
            let mut st = self.conn.prepare("SELECT state, by_id, at, note FROM timesheet_steps WHERE timesheet_id=?1 ORDER BY id").map_err(e)?;
            let v = st
                .query_map([id], |r| Ok((SheetState::from_key(&r.get::<_, String>(0)?).unwrap_or(SheetState::Open), r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
            v
        } else {
            vec![]
        };
        Ok(SheetDetail { summary, entries, steps, days })
    }

    /// Submits the person's timesheet for the period containing `day`. Returns its id.
    pub fn submit_timesheet(&mut self, tech: Id, day: NaiveDate, now: Ts) -> R<Id> {
        let (p, from, to) = self.sheet_bounds(day)?;
        if from > now {
            return Err("That period has not started yet.".into());
        }
        let current = self.timesheet_for(tech, day, now)?;
        check_sheet_step(current.summary.state, SheetState::Submitted, true, "")?;
        if current.entries.iter().any(|r| r.running) {
            return Err("A timer started in this period is still running. Stop it first.".into());
        }
        if current.entries.is_empty() {
            return Err("Nothing to submit: there is no time in this period.".into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        let id = if current.summary.id > 0 {
            tx.execute("UPDATE timesheets SET state='submitted' WHERE id=?1", [current.summary.id]).map_err(e)?;
            current.summary.id
        } else {
            tx.execute(
                "INSERT INTO timesheets(tech_id, start_on, end_on, start_at, end_at, state) VALUES (?1,?2,?3,?4,?5,'submitted')",
                params![tech, date_text(p.start), date_text(p.end), from, to],
            )
            .map_err(e)?;
            tx.last_insert_rowid()
        };
        tx.execute("INSERT INTO timesheet_steps(timesheet_id, state, by_id, at) VALUES (?1,'submitted',?2,?3)", params![id, tech, now]).map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Approves (`to` Approved) or returns (`to` Returned, with a note) a submitted timesheet.
    pub fn decide_timesheet(&mut self, id: Id, to: SheetState, by: Id, note: &str, now: Ts) -> R<()> {
        let (tech, state): (Id, String) = self
            .conn
            .query_row("SELECT tech_id, state FROM timesheets WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(e)?
            .ok_or("That timesheet is not in the data file.")?;
        check_sheet_step(SheetState::from_key(&state).unwrap_or(SheetState::Open), to, tech == by, note)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE timesheets SET state=?2 WHERE id=?1", params![id, to.key()]).map_err(e)?;
        tx.execute("INSERT INTO timesheet_steps(timesheet_id, state, by_id, at, note) VALUES (?1,?2,?3,?4,?5)", params![id, to.key(), by, now, note.trim()]).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// Submitted timesheets, oldest submission first.
    pub fn timesheets_to_approve(&self, now: Ts) -> R<Vec<SheetSummary>> {
        let ids: Vec<Id> = {
            let mut st = self
                .conn
                .prepare("SELECT s.id FROM timesheets s WHERE s.state='submitted' ORDER BY (SELECT MAX(at) FROM timesheet_steps WHERE timesheet_id=s.id), s.id")
                .map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        ids.into_iter().map(|id| self.timesheet(id, now).map(|d| d.summary)).collect()
    }
}
