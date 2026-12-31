//! Recurring invoice runs (#52): one plan per client on its billing schedule. The server's
//! schedule makes the period's invoice when the period starts; a run the server missed (it was
//! off) is caught up once, never twice.
//!
//! Rules, each tested below:
//! - A period is due when it starts on or before today, on or after the plan's start, and has no
//!   run yet. At most `CATCH_UP_MAX` missed periods are caught up, oldest first.
//! - An emailed run needs an address and publishing (a draft is never emailed).

use crate::billing::{period_containing, BillingSchedule, Period};
use crate::{Id, Status, Ts};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// The most missed periods one tick makes up (a server off for a year does not flood anyone).
pub const CATCH_UP_MAX: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecurringPlan {
    pub client_id: Id,
    pub enabled: bool,
    /// "2026-12-01": no period starting before this is run.
    pub start_on: String,
    /// Finalize the invoice (number, date) instead of leaving a draft.
    pub publish: bool,
    /// Email the finalized invoice here; empty: do not email.
    pub email_to: String,
    /// Pending ticket charges taken: those whose ticket is in one of these status rows (#77;
    /// empty: all).
    pub charge_status_ids: Vec<Id>,
    /// Apply the client's credit on account to the new invoice, when there is any.
    pub apply_credit: bool,
    /// Prepaid hours added to the client's block at each run (#32); 0: none.
    pub prepaid_top_up_minutes: i64,
}

impl RecurringPlan {
    pub fn new(client_id: Id, start_on: &str) -> RecurringPlan {
        RecurringPlan {
            client_id,
            enabled: false,
            start_on: start_on.into(),
            publish: true,
            email_to: String::new(),
            charge_status_ids: vec![Status::Resolved.builtin_id(), Status::Closed.builtin_id()],
            apply_credit: true,
            prepaid_top_up_minutes: 0,
        }
    }
}

pub fn validate_plan(p: &RecurringPlan) -> Result<(), String> {
    NaiveDate::parse_from_str(&p.start_on, "%Y-%m-%d").map_err(|_| "Choose the day the runs start.".to_string())?;
    if !p.email_to.trim().is_empty() {
        crate::validate_address(&p.email_to)?;
        if !p.publish {
            return Err("A draft is not emailed. Turn on publishing to email the invoice.".into());
        }
    }
    if !(0..=1_000 * 60).contains(&p.prepaid_top_up_minutes) {
        return Err("Top up between 0 and 1,000 hours.".into());
    }
    Ok(())
}

/// The periods to run now, oldest first.
pub fn due_periods(s: &BillingSchedule, start_on: NaiveDate, today: NaiveDate, done: &dyn Fn(NaiveDate) -> bool) -> Vec<Period> {
    let mut out = Vec::new();
    let mut p = period_containing(s, today);
    // Walk back from today's period while periods start on or after the plan's start.
    while p.start >= start_on && out.len() < CATCH_UP_MAX {
        if p.start <= today && !done(p.start) {
            out.push(p.clone());
        }
        let before = p.start.pred_opt().expect("a day before");
        p = period_containing(s, before);
    }
    out.reverse();
    out
}

/// What a run did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    /// Made the invoice (finalized or draft).
    Made,
    /// The period already had an invoice (made by hand); the run links to it.
    Existing,
    /// Nothing to bill.
    Nothing,
    /// The run was refused (the reason is kept); it is not tried again by itself.
    Failed,
}

impl RunOutcome {
    pub fn key(self) -> &'static str {
        match self {
            RunOutcome::Made => "made",
            RunOutcome::Existing => "existing",
            RunOutcome::Nothing => "nothing",
            RunOutcome::Failed => "failed",
        }
    }
    pub fn from_key(s: &str) -> Option<RunOutcome> {
        [RunOutcome::Made, RunOutcome::Existing, RunOutcome::Nothing, RunOutcome::Failed].into_iter().find(|x| x.key() == s)
    }
}

/// One run in the history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecurringRun {
    pub id: Id,
    pub client_id: Id,
    pub period_start: String,
    pub period_end: String,
    pub ran_at: Ts,
    pub outcome: RunOutcome,
    pub invoice_id: Option<Id>,
    /// What else happened, in sentences ("Emailed to ...", "No credit on account to apply.").
    pub notes: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::Frequency;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn the_current_period_is_due_once_and_missed_ones_are_caught_up_once() {
        let monthly = BillingSchedule { frequency: Frequency::Monthly, day: 1, anchor_month: 1 };
        let starts = |v: Vec<Period>| v.iter().map(|p| p.start.to_string()).collect::<Vec<_>>();
        // The first run of December.
        assert_eq!(starts(due_periods(&monthly, d("2026-12-01"), d("2026-12-14"), &|_| false)), vec!["2026-12-01"]);
        // Done: nothing more this month.
        assert!(due_periods(&monthly, d("2026-12-01"), d("2026-12-31"), &|s| s == d("2026-12-01")).is_empty());
        // The server was off from Oct 20 to Dec 14: November and December, each once.
        let done = |s: NaiveDate| s <= d("2026-10-01");
        assert_eq!(starts(due_periods(&monthly, d("2026-06-01"), d("2026-12-14"), &done)), vec!["2026-11-01", "2026-12-01"]);
        // Off for a year: only the last few.
        assert_eq!(due_periods(&monthly, d("2025-01-01"), d("2026-12-14"), &|_| false).len(), CATCH_UP_MAX);
        // Nothing before the plan's start.
        assert!(due_periods(&monthly, d("2027-01-01"), d("2026-12-14"), &|_| false).is_empty());
        // Quarterly on the 15th, anchored in January: Oct 15 is the period of Dec 14.
        let q = BillingSchedule { frequency: Frequency::Quarterly, day: 15, anchor_month: 1 };
        assert_eq!(starts(due_periods(&q, d("2026-01-01"), d("2026-12-14"), &|s| s < d("2026-10-15"))), vec!["2026-10-15"]);
    }

    #[test]
    fn plans_are_checked() {
        let p = RecurringPlan::new(1, "2026-12-01");
        assert!(validate_plan(&p).is_ok());
        assert!(validate_plan(&RecurringPlan { start_on: "soon".into(), ..p.clone() }).unwrap_err().contains("day the runs start"));
        assert!(validate_plan(&RecurringPlan { email_to: "pat".into(), ..p.clone() }).unwrap_err().contains("not an email address"));
        assert!(validate_plan(&RecurringPlan { email_to: "pat@example.com".into(), publish: false, ..p.clone() }).unwrap_err().contains("A draft is not emailed"));
        assert!(validate_plan(&RecurringPlan { prepaid_top_up_minutes: -1, ..p }).is_err());
    }
}
