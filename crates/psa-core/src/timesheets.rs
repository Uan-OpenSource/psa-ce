//! Timesheets and approval (#29). Rules, each tested here or in the store:
//! - Periods are weekly (starting Monday, the default, or Sunday) or semi-monthly (1st to 15th,
//!   16th to the last day), in the company time zone. An entry belongs to the period of the day
//!   it starts.
//! - open -> submitted -> approved, or submitted -> returned (note required) -> submitted.
//! - Time starting in a submitted or approved timesheet cannot be added or changed.
//! - Nobody approves their own timesheet.

use crate::Id;
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimesheetPeriodKind {
    WeeklyMonday,
    WeeklySunday,
    SemiMonthly,
}

impl TimesheetPeriodKind {
    pub const ALL: [TimesheetPeriodKind; 3] = [TimesheetPeriodKind::WeeklyMonday, TimesheetPeriodKind::WeeklySunday, TimesheetPeriodKind::SemiMonthly];
    pub fn key(self) -> &'static str {
        match self {
            TimesheetPeriodKind::WeeklyMonday => "weekly_monday",
            TimesheetPeriodKind::WeeklySunday => "weekly_sunday",
            TimesheetPeriodKind::SemiMonthly => "semi_monthly",
        }
    }
    pub fn from_key(s: &str) -> Option<TimesheetPeriodKind> {
        TimesheetPeriodKind::ALL.into_iter().find(|k| k.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            TimesheetPeriodKind::WeeklyMonday => "Weekly, starting Monday",
            TimesheetPeriodKind::WeeklySunday => "Weekly, starting Sunday",
            TimesheetPeriodKind::SemiMonthly => "Semi-monthly (1st to 15th, 16th to the end)",
        }
    }
}

/// A timesheet period: its first day and the day after its last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetPeriod {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl SheetPeriod {
    pub fn last_day(&self) -> NaiveDate {
        self.end - Duration::days(1)
    }
    pub fn contains(&self, d: NaiveDate) -> bool {
        d >= self.start && d < self.end
    }
    pub fn days(&self) -> Vec<NaiveDate> {
        let mut v = vec![];
        let mut d = self.start;
        while d < self.end {
            v.push(d);
            d += Duration::days(1);
        }
        v
    }
    /// "Dec 14 to Dec 20, 2026".
    pub fn label(&self) -> String {
        const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let md = |d: NaiveDate| format!("{} {}", M[d.month0() as usize], d.day());
        let last = self.last_day();
        if self.start.year() == last.year() {
            format!("{} to {}, {}", md(self.start), md(last), last.year())
        } else {
            format!("{}, {} to {}, {}", md(self.start), self.start.year(), md(last), last.year())
        }
    }
}

/// The period containing `day`.
pub fn sheet_period(kind: TimesheetPeriodKind, day: NaiveDate) -> SheetPeriod {
    match kind {
        TimesheetPeriodKind::WeeklyMonday | TimesheetPeriodKind::WeeklySunday => {
            let first = if kind == TimesheetPeriodKind::WeeklyMonday { Weekday::Mon } else { Weekday::Sun };
            let back = (7 + day.weekday().num_days_from_monday() as i64 - first.num_days_from_monday() as i64) % 7;
            let start = day - Duration::days(back);
            SheetPeriod { start, end: start + Duration::days(7) }
        }
        TimesheetPeriodKind::SemiMonthly => {
            let (y, m) = (day.year(), day.month());
            let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap();
            let next_month = if m == 12 { NaiveDate::from_ymd_opt(y + 1, 1, 1) } else { NaiveDate::from_ymd_opt(y, m + 1, 1) }.unwrap();
            let mid = NaiveDate::from_ymd_opt(y, m, 16).unwrap();
            if day < mid {
                SheetPeriod { start: first, end: mid }
            } else {
                SheetPeriod { start: mid, end: next_month }
            }
        }
    }
}

/// The period's days in weeks, for the day cards (#105): a weekly period is one week whatever
/// day it starts on; a longer one (semi-monthly) starts a new week each Monday.
pub fn sheet_weeks(p: &SheetPeriod) -> Vec<Vec<NaiveDate>> {
    let days = p.days();
    if days.len() <= 7 {
        return vec![days];
    }
    let mut weeks: Vec<Vec<NaiveDate>> = vec![];
    for d in days {
        match weeks.last_mut() {
            Some(w) if d.weekday() != Weekday::Mon => w.push(d),
            _ => weeks.push(vec![d]),
        }
    }
    weeks
}

/// The period before `p`.
pub fn previous_sheet_period(kind: TimesheetPeriodKind, p: &SheetPeriod) -> SheetPeriod {
    sheet_period(kind, p.start - Duration::days(1))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetState {
    Open,
    Submitted,
    Approved,
    Returned,
}

impl SheetState {
    pub fn key(self) -> &'static str {
        match self {
            SheetState::Open => "open",
            SheetState::Submitted => "submitted",
            SheetState::Approved => "approved",
            SheetState::Returned => "returned",
        }
    }
    pub fn from_key(s: &str) -> Option<SheetState> {
        [SheetState::Open, SheetState::Submitted, SheetState::Approved, SheetState::Returned].into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            SheetState::Open => "Open",
            SheetState::Submitted => "Submitted, waiting for approval",
            SheetState::Approved => "Approved",
            SheetState::Returned => "Returned",
        }
    }
    /// Whether time in it is locked.
    pub fn locked(self) -> bool {
        matches!(self, SheetState::Submitted | SheetState::Approved)
    }
}

/// The message a time change gets when its timesheet is locked.
pub const SHEET_LOCKED: &str = "That time falls on a timesheet that is submitted or approved, so it cannot change. Ask for it to be returned first.";

/// Checks a step against the timesheet's state. `own`: the person acting is the timesheet's.
pub fn check_sheet_step(from: SheetState, to: SheetState, own: bool, note: &str) -> Result<(), String> {
    match (from, to) {
        (SheetState::Open | SheetState::Returned, SheetState::Submitted) if own => Ok(()),
        (SheetState::Open | SheetState::Returned, SheetState::Submitted) => Err("Only the person whose timesheet it is submits it.".into()),
        (SheetState::Submitted, SheetState::Approved | SheetState::Returned) if own => Err("Someone else approves your timesheet.".into()),
        (SheetState::Submitted, SheetState::Returned) if note.trim().is_empty() => Err("Say why it is returned, so they know what to fix.".into()),
        (SheetState::Submitted, SheetState::Approved | SheetState::Returned) => Ok(()),
        (SheetState::Approved, _) => Err("This timesheet is approved; it cannot change.".into()),
        (SheetState::Submitted, SheetState::Submitted) => Err("This timesheet is already submitted.".into()),
        (_, SheetState::Approved | SheetState::Returned) => Err("Only a submitted timesheet is approved or returned.".into()),
        _ => Err("That step is not possible.".into()),
    }
}

/// A timesheet waiting for approval, or the person's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetSummary {
    /// 0 when no step was taken yet (an open period).
    pub id: Id,
    pub tech_id: Id,
    pub tech: String,
    pub start_on: String,
    pub end_on: String,
    pub period: String,
    pub state: SheetState,
    pub minutes: i64,
    pub billable_minutes: i64,
    /// The latest step's note (a return's reason).
    pub note: String,
    pub submitted_at: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_period_splits_into_weeks_for_the_day_cards() {
        // A Sunday-start week stays one week.
        let w = sheet_weeks(&sheet_period(TimesheetPeriodKind::WeeklySunday, d("2026-12-14")));
        assert_eq!(w.iter().map(Vec::len).collect::<Vec<_>>(), [7]);
        // 16 to 31 December 2026: Wednesday to Sunday, then two weeks from Monday.
        let w = sheet_weeks(&sheet_period(TimesheetPeriodKind::SemiMonthly, d("2026-12-20")));
        assert_eq!(w.iter().map(Vec::len).collect::<Vec<_>>(), [5, 7, 4]);
        assert_eq!((w[0][0], w[1][0], w[2][3]), (d("2026-12-16"), d("2026-12-21"), d("2026-12-31")));
    }

    #[test]
    fn periods_by_kind() {
        let p = sheet_period(TimesheetPeriodKind::WeeklyMonday, d("2026-12-14"));
        assert_eq!((p.start, p.end), (d("2026-12-14"), d("2026-12-21")));
        assert_eq!(sheet_period(TimesheetPeriodKind::WeeklyMonday, d("2026-12-20")).start, d("2026-12-14"), "Sunday ends the week");
        assert_eq!(sheet_period(TimesheetPeriodKind::WeeklySunday, d("2026-12-14")).start, d("2026-12-13"));
        assert_eq!(sheet_period(TimesheetPeriodKind::WeeklySunday, d("2026-12-13")).start, d("2026-12-13"));
        let a = sheet_period(TimesheetPeriodKind::SemiMonthly, d("2026-12-15"));
        assert_eq!((a.start, a.end), (d("2026-12-01"), d("2026-12-16")));
        let b = sheet_period(TimesheetPeriodKind::SemiMonthly, d("2026-12-16"));
        assert_eq!((b.start, b.last_day()), (d("2026-12-16"), d("2026-12-31")));
        assert_eq!(sheet_period(TimesheetPeriodKind::SemiMonthly, d("2027-02-20")).last_day(), d("2027-02-28"));
        assert_eq!(previous_sheet_period(TimesheetPeriodKind::SemiMonthly, &a).start, d("2026-11-16"));
        assert_eq!(p.label(), "Dec 14 to Dec 20, 2026");
        assert_eq!(p.days().len(), 7);
        assert_eq!(TimesheetPeriodKind::from_key("semi_monthly"), Some(TimesheetPeriodKind::SemiMonthly));
    }

    #[test]
    fn steps_and_who_takes_them() {
        use SheetState::*;
        assert!(check_sheet_step(Open, Submitted, true, "").is_ok());
        assert!(check_sheet_step(Returned, Submitted, true, "").is_ok());
        assert!(check_sheet_step(Open, Submitted, false, "").unwrap_err().contains("Only the person"));
        assert!(check_sheet_step(Submitted, Approved, true, "").unwrap_err().contains("Someone else"));
        assert!(check_sheet_step(Submitted, Approved, false, "").is_ok());
        assert!(check_sheet_step(Submitted, Returned, false, " ").unwrap_err().contains("Say why"));
        assert!(check_sheet_step(Submitted, Returned, false, "Monday is missing").is_ok());
        assert!(check_sheet_step(Approved, Returned, false, "x").unwrap_err().contains("approved"));
        assert!(check_sheet_step(Open, Approved, false, "").unwrap_err().contains("Only a submitted"));
        assert!(Submitted.locked() && Approved.locked() && !Returned.locked() && !Open.locked());
    }
}
