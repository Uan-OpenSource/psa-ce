//! Labour-type time requirements (#84), the storage. Layout 66.
//!
//! `time_rules` holds at most one rule per work type and one per charge item; the rules and how
//! they combine are in `psa_core::time_rules`. Every way of logging time asks `adjust_entry` here
//! first, so Log time, a timer's Stop and an update with time cannot disagree, and `time_preview`
//! answers with the same function. `time_entries.actual_minutes` keeps what was worked when a rule
//! changed it (the entry's start/end give the billed minutes, so every list and figure agrees).

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout66(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE time_rules (
  id INTEGER PRIMARY KEY,
  work_type_id INTEGER UNIQUE REFERENCES work_types(id),
  charge_item_id INTEGER UNIQUE REFERENCES charge_items(id),
  min_minutes INTEGER NOT NULL DEFAULT 0 CHECK (min_minutes BETWEEN 0 AND 480),
  round_minutes INTEGER NOT NULL DEFAULT 0 CHECK (round_minutes IN (0,5,6,10,15,30,60)),
  round_up INTEGER NOT NULL DEFAULT 1 CHECK (round_up IN (0,1)),
  min_visit_minutes INTEGER NOT NULL DEFAULT 0 CHECK (min_visit_minutes BETWEEN 0 AND 480),
  require_note INTEGER NOT NULL DEFAULT 0 CHECK (require_note IN (0,1)),
  CHECK ((work_type_id IS NULL) <> (charge_item_id IS NULL))
);
ALTER TABLE time_entries ADD COLUMN actual_minutes INTEGER;
"#,
    )?;
    crate::charges::grant_perms(tx, &[(2, Permission::Do(Action::ManageTimeRules))])
}

fn rule_from_row(r: &rusqlite::Row) -> rusqlite::Result<TimeRule> {
    Ok(TimeRule { id: r.get(0)?, work_type_id: r.get(1)?, charge_item_id: r.get(2)?, min_minutes: r.get(3)?, round_minutes: r.get(4)?, round_up: r.get(5)?, min_visit_minutes: r.get(6)?, require_note: r.get(7)? })
}

const RULE_COLS: &str = "id, work_type_id, charge_item_id, min_minutes, round_minutes, round_up, min_visit_minutes, require_note";

/// What one entry about to be saved will hold.
pub(crate) struct Adjusted {
    pub adj: TimeAdjust,
}

impl Desk {
    pub fn time_rules(&self) -> R<Vec<TimeRule>> {
        let mut st = self.conn.prepare(&format!("SELECT {RULE_COLS} FROM time_rules ORDER BY (work_type_id IS NULL), COALESCE(work_type_id, charge_item_id)")).map_err(e)?;
        let v = st.query_map([], rule_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// Adds the rule, or changes the work type's / charge item's existing one. Returns its id.
    pub fn save_time_rule(&mut self, r: &TimeRule) -> R<Id> {
        validate_time_rule(r)?;
        if let Some(w) = r.work_type_id {
            self.work_type_opt(Some(w))?;
        }
        if let Some(i) = r.charge_item_id {
            let unit: Option<String> = self.conn.query_row("SELECT unit FROM charge_items WHERE id=?1", [i], |x| x.get(0)).optional().map_err(e)?;
            match unit.as_deref() {
                None => return Err("That charge item does not exist.".into()),
                Some("hour") => {}
                Some(_) => return Err("Time rules are for labour items charged by the hour.".into()),
            }
        }
        let (col, target) = match (r.work_type_id, r.charge_item_id) {
            (Some(w), _) => ("work_type_id", w),
            (_, Some(i)) => ("charge_item_id", i),
            _ => unreachable!("validated"),
        };
        self.conn
            .execute(
                &format!(
                    "INSERT INTO time_rules({col}, min_minutes, round_minutes, round_up, min_visit_minutes, require_note) VALUES (?1,?2,?3,?4,?5,?6)
                     ON CONFLICT({col}) DO UPDATE SET min_minutes=excluded.min_minutes, round_minutes=excluded.round_minutes, round_up=excluded.round_up, min_visit_minutes=excluded.min_visit_minutes, require_note=excluded.require_note"
                ),
                params![target, r.min_minutes, r.round_minutes, r.round_up, r.min_visit_minutes, r.require_note],
            )
            .map_err(e)?;
        let id = self.conn.query_row(&format!("SELECT id FROM time_rules WHERE {col}=?1"), [target], |x| x.get(0)).map_err(e)?;
        Ok(id)
    }

    /// Removes a rule; time already saved keeps what it holds.
    pub fn delete_time_rule(&mut self, id: Id) -> R<()> {
        let n = self.conn.execute("DELETE FROM time_rules WHERE id=?1", [id]).map_err(e)?;
        if n == 0 {
            return Err("That time rule does not exist.".into());
        }
        Ok(())
    }

    fn rule_of(&self, work_type: Option<Id>, item: Option<Id>) -> R<(TimeRule, String)> {
        let by = |col: &str, id: Option<Id>| -> R<Option<TimeRule>> {
            let Some(id) = id else { return Ok(None) };
            self.conn.query_row(&format!("SELECT {RULE_COLS} FROM time_rules WHERE {col}=?1"), [id], rule_from_row).optional().map_err(e)
        };
        let wt = by("work_type_id", work_type)?;
        let ci = by("charge_item_id", item)?;
        let subject = match (work_type, item) {
            (Some(w), _) => format!("{} time", self.work_type_opt(Some(w))?.map(|w| w.name).unwrap_or_else(|| "This".into())),
            _ => "This time".into(),
        };
        Ok((merge_time_rules(wt.as_ref(), ci.as_ref()), subject))
    }

    /// True when the tech has no other finished time on the ticket on the day `end` falls in.
    fn first_of_visit(&self, ticket: Id, tech: Id, end: Ts, except: Option<Id>) -> R<bool> {
        let zone = self.billing_zone()?;
        let day = date_in_zone(&zone, end);
        let (a, b) = self.report_bounds(day, day)?;
        let n: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM time_entries WHERE ticket_id=?1 AND tech_id=?2 AND ended_at IS NOT NULL AND ended_at >= ?3 AND ended_at < ?4 AND id <> ?5",
                params![ticket, tech, a, b, except.unwrap_or(0)],
                |r| r.get(0),
            )
            .map_err(e)?;
        Ok(n == 0)
    }

    /// The rules applied to `worked` minutes ending at `end`; refuses a missing required note.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn adjust_entry(&self, ticket: Id, tech: Id, work_type: Option<Id>, item: Option<Id>, worked: i64, end: Ts, note: &str, except: Option<Id>, enforce_note: bool) -> R<Adjusted> {
        let (rule, subject) = self.rule_of(work_type, item)?;
        if enforce_note {
            if let Some(why) = time_note_refusal(&rule, note, &subject) {
                return Err(why);
            }
        }
        let first = if rule.min_visit_minutes > 0 { self.first_of_visit(ticket, tech, end, except)? } else { true };
        Ok(Adjusted { adj: apply_time_rule(&rule, worked, first) })
    }

    /// Before saving: what the rules would make of this time. `minutes` None previews the
    /// person's running timer (as if stopped now).
    #[allow(clippy::too_many_arguments)]
    pub fn time_preview(&self, ticket: Id, tech: Id, minutes: Option<i64>, work_type: Option<Id>, item: Option<Id>, note: &str, now: Ts) -> R<TimePreview> {
        self.ticket(ticket)?;
        let (worked, wt, except) = match minutes {
            Some(m) => (m.max(0), work_type, None),
            None => {
                let r = self.running_timer(tech)?.ok_or("Your timer is not running.")?;
                (r.minutes(now), work_type.or(r.work_type_id), Some(r.id))
            }
        };
        let (rule, subject) = self.rule_of(wt, item)?;
        let first = if rule.min_visit_minutes > 0 { self.first_of_visit(ticket, tech, now, except)? } else { true };
        let adj = apply_time_rule(&rule, worked, first);
        Ok(time_preview_of(&rule, &adj, note, &subject))
    }
}
