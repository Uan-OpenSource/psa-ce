//! Recurring tickets (#53): a ticket a client gets on a schedule (monthly patching, a quarterly
//! backup test, a yearly licence review). The server's own beat opens it; no desktop needs to
//! be open. Rules, each tested below:
//! - Occurrences fall on the schedule from the start day on: every week on a weekday, or every
//!   1, 3 or 12 months on a day of the month (1 to 28, so every month has it), counted from the
//!   start day's month.
//! - On or after an occurrence's day (billing time zone), that occurrence opens one ticket, once.
//! - When several occurrences were missed (the server was off), only the latest opens; the
//!   missed ones are recorded as skipped, so nobody gets three patching tickets at once.

use crate::billing::add_months;
use crate::{Assign, Id, NewTicket, DESCRIPTION_MAX, TITLE_MAX};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    Weekly,
    Monthly,
    Quarterly,
    Annually,
}

impl Repeat {
    pub const ALL: [Repeat; 4] = [Repeat::Weekly, Repeat::Monthly, Repeat::Quarterly, Repeat::Annually];
    pub fn key(self) -> &'static str {
        match self {
            Repeat::Weekly => "weekly",
            Repeat::Monthly => "monthly",
            Repeat::Quarterly => "quarterly",
            Repeat::Annually => "annually",
        }
    }
    pub fn from_key(s: &str) -> Option<Repeat> {
        Repeat::ALL.into_iter().find(|r| r.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            Repeat::Weekly => "Every week",
            Repeat::Monthly => "Every month",
            Repeat::Quarterly => "Every 3 months",
            Repeat::Annually => "Every year",
        }
    }
    fn months(self) -> i32 {
        match self {
            Repeat::Weekly => 0,
            Repeat::Monthly => 1,
            Repeat::Quarterly => 3,
            Repeat::Annually => 12,
        }
    }
}

pub const WEEKDAY_NAMES: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecurringTicket {
    /// 0 for a new one.
    pub id: Id,
    pub client_id: Id,
    pub title: String,
    /// The ticket's first note (what to do).
    pub description: String,
    pub board_id: Option<Id>,
    pub category_id: Option<Id>,
    pub priority_id: Option<Id>,
    /// None: the board's default tech.
    pub assignee_id: Option<Id>,
    pub repeat: Repeat,
    /// Weekly: 1 (Monday) to 7 (Sunday). Otherwise the day of the month, 1 to 28.
    pub day: u32,
    /// "2026-12-01": no occurrence before this day.
    pub start_on: String,
    pub enabled: bool,
    /// A checklist the ticket gets (#54); None: no checklist.
    pub checklist_id: Option<Id>,
}

pub fn validate_recurring_ticket(r: &RecurringTicket) -> Result<(), String> {
    let t = r.title.trim();
    if t.is_empty() {
        return Err("Give the recurring ticket a title.".into());
    }
    if t.chars().count() > TITLE_MAX {
        return Err(format!("A title is at most {TITLE_MAX} characters."));
    }
    if r.description.chars().count() > DESCRIPTION_MAX * 20 {
        return Err(format!("The description is at most {} characters.", DESCRIPTION_MAX * 20));
    }
    match r.repeat {
        Repeat::Weekly if !(1..=7).contains(&r.day) => return Err("Choose the weekday the ticket opens on.".into()),
        Repeat::Monthly | Repeat::Quarterly | Repeat::Annually if !(1..=28).contains(&r.day) => {
            return Err("The ticket opens on day 1 to 28 of the month, so every month has that day.".into())
        }
        _ => {}
    }
    NaiveDate::parse_from_str(&r.start_on, "%Y-%m-%d").map_err(|_| "Choose the day the schedule starts.".to_string())?;
    Ok(())
}

/// The first occurrence on or after the start day.
fn first(r: &RecurringTicket, start: NaiveDate) -> Option<NaiveDate> {
    if r.repeat == Repeat::Weekly {
        let want = r.day.clamp(1, 7) - 1;
        let have = start.weekday().num_days_from_monday();
        return Some(start + chrono::Duration::days(((7 + want - have) % 7) as i64));
    }
    let this = NaiveDate::from_ymd_opt(start.year(), start.month(), r.day.clamp(1, 28))?;
    Some(if this >= start { this } else { add_months(this, 1) })
}

/// The occurrence after `d`.
fn next(r: &RecurringTicket, d: NaiveDate) -> NaiveDate {
    if r.repeat == Repeat::Weekly {
        d + chrono::Duration::days(7)
    } else {
        add_months(d, r.repeat.months())
    }
}

/// The next occurrence on or after `today` (for the screen).
pub fn next_occurrence(r: &RecurringTicket, today: NaiveDate) -> Option<NaiveDate> {
    let start = NaiveDate::parse_from_str(&r.start_on, "%Y-%m-%d").ok()?;
    let mut d = first(r, start)?;
    while d < today {
        d = next(r, d);
    }
    Some(d)
}

/// What to do now: the occurrence to open (the latest on or before today that has not been
/// handled), and the missed ones before it to record as skipped (only those after the last one
/// handled). None when nothing is due.
pub fn occurrence_due(r: &RecurringTicket, today: NaiveDate, last_done: Option<NaiveDate>) -> Option<(NaiveDate, Vec<NaiveDate>)> {
    if !r.enabled {
        return None;
    }
    let start = NaiveDate::parse_from_str(&r.start_on, "%Y-%m-%d").ok()?;
    let mut d = first(r, start)?;
    let mut passed = vec![];
    let mut latest = None;
    while d <= today {
        if last_done.is_none_or(|l| d > l) {
            if let Some(p) = latest.replace(d) {
                passed.push(p);
            }
        }
        d = next(r, d);
    }
    latest.map(|l| (l, passed))
}

/// What one occurrence did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecurringTicketRun {
    pub occurs_on: String,
    pub at: crate::Ts,
    pub ticket_id: Option<Id>,
    /// "Opened T-004901.", "Skipped: ...", "Not opened: ...".
    pub note: String,
}

/// "Every month on day 1", "Every week on Monday".
pub fn fmt_schedule(r: &RecurringTicket) -> String {
    match r.repeat {
        Repeat::Weekly => format!("Every week on {}", WEEKDAY_NAMES[(r.day.clamp(1, 7) - 1) as usize]),
        x => format!("{} on day {}", x.label(), r.day),
    }
}

impl RecurringTicket {
    /// The ticket an occurrence opens.
    pub fn new_ticket(&self) -> NewTicket {
        NewTicket {
            client_id: self.client_id,
            contact_id: None,
            title: self.title.trim().to_string(),
            priority_id: self.priority_id,
            assign: self.assignee_id.map(Assign::Tech).unwrap_or_default(),
            description: self.description.clone(),
            board_id: self.board_id,
            category_id: self.category_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn rt(repeat: Repeat, day: u32, start: &str) -> RecurringTicket {
        RecurringTicket {
            id: 1,
            client_id: 1,
            title: "Monthly patching".into(),
            description: String::new(),
            board_id: None,
            category_id: None,
            priority_id: None,
            assignee_id: None,
            repeat,
            day,
            start_on: start.into(),
            enabled: true,
            checklist_id: None,
        }
    }

    #[test]
    fn checks_say_what_is_wrong() {
        let mut r = rt(Repeat::Monthly, 29, "2026-12-01");
        assert!(validate_recurring_ticket(&r).unwrap_err().contains("1 to 28"));
        r.day = 1;
        r.title = " ".into();
        assert!(validate_recurring_ticket(&r).unwrap_err().contains("title"));
        let w = rt(Repeat::Weekly, 8, "2026-12-01");
        assert!(validate_recurring_ticket(&w).unwrap_err().contains("weekday"));
        assert!(validate_recurring_ticket(&rt(Repeat::Weekly, 1, "2026-12-01")).is_ok());
        assert_eq!(fmt_schedule(&rt(Repeat::Weekly, 1, "2026-12-01")), "Every week on Monday");
        assert_eq!(fmt_schedule(&rt(Repeat::Quarterly, 5, "2026-12-01")), "Every 3 months on day 5");
    }

    #[test]
    fn occurrences_open_once_on_their_day_and_a_backlog_opens_only_the_latest() {
        let r = rt(Repeat::Monthly, 1, "2026-12-01");
        assert_eq!(occurrence_due(&r, d("2026-11-30"), None), None, "before the start");
        assert_eq!(occurrence_due(&r, d("2026-12-01"), None), Some((d("2026-12-01"), vec![])), "on the day");
        assert_eq!(occurrence_due(&r, d("2026-12-14"), Some(d("2026-12-01"))), None, "once");
        assert_eq!(occurrence_due(&r, d("2027-01-01"), Some(d("2026-12-01"))), Some((d("2027-01-01"), vec![])));
        // Off from December to March: one ticket (March), January and February skipped.
        assert_eq!(occurrence_due(&r, d("2027-03-10"), Some(d("2026-12-01"))), Some((d("2027-03-01"), vec![d("2027-01-01"), d("2027-02-01")])));
        // Starting mid-month: the first is next month's day.
        let mid = rt(Repeat::Monthly, 1, "2026-12-14");
        assert_eq!(next_occurrence(&mid, d("2026-12-14")), Some(d("2027-01-01")));
        // Quarterly counts from the start's month; weekly on the weekday.
        let q = rt(Repeat::Quarterly, 15, "2026-12-01");
        assert_eq!(next_occurrence(&q, d("2026-12-16")), Some(d("2027-03-15")));
        let w = rt(Repeat::Weekly, 1, "2026-12-09");
        assert_eq!(next_occurrence(&w, d("2026-12-09")), Some(d("2026-12-14")), "the Monday after a Wednesday start");
        assert_eq!(occurrence_due(&w, d("2026-12-14"), None), Some((d("2026-12-14"), vec![])));
        let mut off = r.clone();
        off.enabled = false;
        assert_eq!(occurrence_due(&off, d("2027-03-10"), None), None);
    }
}
