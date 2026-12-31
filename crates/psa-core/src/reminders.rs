//! Payment terms and overdue reminders (#57). Rules, each tested below:
//! - A client may have its own payment terms (Net 0 to Net 365 days); without them the
//!   company's terms apply. Finalizing sets the due date from the client's terms.
//! - Reminders follow one schedule for the company: days late at which a reminder goes (for
//!   example 3, 14 and 30). Each step is sent at most once per invoice. When several steps are
//!   due at once (the server was off, or the schedule was just turned on), only the latest is
//!   sent and the earlier ones are recorded as passed, so a client never gets a burst.
//! - Overdue means finalized, still owing, and past its due date (due today is not overdue).

use crate::{fmt_money, Cents, Id};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub const TERMS_MAX: i64 = 365;
pub const REMINDER_STEPS_MAX: usize = 6;

/// The reminder schedule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReminderSettings {
    pub enabled: bool,
    /// Days late, ascending ("3 14 30" by default).
    pub steps: Vec<i64>,
}

impl Default for ReminderSettings {
    fn default() -> Self {
        ReminderSettings { enabled: false, steps: vec![3, 14, 30] }
    }
}

pub fn validate_terms(days: i64) -> Result<(), String> {
    if !(0..=TERMS_MAX).contains(&days) {
        return Err(format!("Payment terms are 0 to {TERMS_MAX} days."));
    }
    Ok(())
}

/// The schedule as typed ("3, 14, 30"), checked and in order.
pub fn parse_reminder_steps(text: &str) -> Result<Vec<i64>, String> {
    let mut v = Vec::new();
    for part in text.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()) {
        let n: i64 = part.parse().map_err(|_| format!("\"{part}\" is not a number of days. Type days late, such as 3, 14, 30."))?;
        v.push(n);
    }
    validate_reminder_steps(&v)?;
    let mut v = v;
    v.sort();
    Ok(v)
}

pub fn validate_reminder_steps(steps: &[i64]) -> Result<(), String> {
    if steps.is_empty() {
        return Err("Give at least one day late to send a reminder on.".into());
    }
    if steps.len() > REMINDER_STEPS_MAX {
        return Err(format!("Up to {REMINDER_STEPS_MAX} reminders per invoice."));
    }
    if steps.iter().any(|d| !(1..=TERMS_MAX).contains(d)) {
        return Err(format!("Reminders go 1 to {TERMS_MAX} days late."));
    }
    let mut s = steps.to_vec();
    s.sort();
    s.dedup();
    if s.len() != steps.len() {
        return Err("Each day appears once in the reminder schedule.".into());
    }
    Ok(())
}

/// Days past the due date on `today` (0 or less: not late).
pub fn days_late(due: NaiveDate, today: NaiveDate) -> i64 {
    (today - due).num_days()
}

/// What to do for one overdue invoice now: the step to send (the latest one reached and not yet
/// done) and the earlier steps reached that are passed over. None when nothing is due.
pub fn reminder_due(steps: &[i64], late: i64, done: &[i64]) -> Option<(i64, Vec<i64>)> {
    let reached: Vec<i64> = steps.iter().copied().filter(|s| *s <= late && !done.contains(s)).collect();
    let send = *reached.iter().max()?;
    // A step below one already done is not sent late either.
    if done.iter().any(|d| *d > send) {
        return None;
    }
    Some((send, reached.into_iter().filter(|s| *s != send).collect()))
}

/// A client's overdue money, for the banner and the dashboard.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Overdue {
    pub invoices: i64,
    pub amount: Cents,
    /// Days the oldest is late.
    pub oldest_days: i64,
}

impl Overdue {
    /// "2 overdue invoices, $1,234.00, the oldest 45 days late." (`money`: show the amount).
    pub fn sentence(&self, client: &str, money: bool) -> String {
        let n = if self.invoices == 1 { "1 overdue invoice".to_string() } else { format!("{} overdue invoices", self.invoices) };
        let days = if self.oldest_days == 1 { "1 day".to_string() } else { format!("{} days", self.oldest_days) };
        if money {
            format!("{client} has {n} ({} owed), the oldest {days} late. Check with billing before doing more work.", fmt_money(self.amount))
        } else {
            format!("{client} has {n}, the oldest {days} late. Check with billing before doing more work.")
        }
    }
}

/// Who a client's invoices and reminders go to, and its own terms (None: the company's).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ClientTerms {
    pub client_id: Id,
    pub terms_days: Option<i64>,
    /// Where reminders go; empty: the address the invoice was emailed to, else the recurring
    /// plan's, else the first contact with an email address.
    pub billing_email: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_and_schedules_are_checked() {
        assert!(validate_terms(0).is_ok() && validate_terms(365).is_ok());
        assert!(validate_terms(-1).unwrap_err().contains("0 to 365"));
        assert_eq!(parse_reminder_steps("30, 3 14").unwrap(), vec![3, 14, 30]);
        assert!(parse_reminder_steps("3, soon").unwrap_err().contains("\"soon\" is not a number"));
        assert!(parse_reminder_steps("").unwrap_err().contains("at least one"));
        assert!(parse_reminder_steps("3 3").unwrap_err().contains("once"));
        assert!(parse_reminder_steps("0").unwrap_err().contains("1 to 365"));
        assert!(parse_reminder_steps("1 2 3 4 5 6 7").unwrap_err().contains("Up to 6"));
    }

    #[test]
    fn each_step_goes_once_and_a_backlog_sends_only_the_latest() {
        let s = [3, 14, 30];
        assert_eq!(reminder_due(&s, 0, &[]), None, "due today is not late");
        assert_eq!(reminder_due(&s, 2, &[]), None);
        assert_eq!(reminder_due(&s, 3, &[]), Some((3, vec![])));
        assert_eq!(reminder_due(&s, 10, &[3]), None, "sent once");
        assert_eq!(reminder_due(&s, 14, &[3]), Some((14, vec![])));
        assert_eq!(reminder_due(&s, 45, &[]), Some((30, vec![3, 14])), "off for weeks: one email, the latest");
        assert_eq!(reminder_due(&s, 45, &[3, 14, 30]), None);
        // A step added to the schedule below one already sent is not sent late.
        assert_eq!(reminder_due(&[3, 7, 14, 30], 20, &[3, 14]), None);
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(days_late(d("2026-12-01"), d("2026-12-14")), 13);
    }

    #[test]
    fn the_banner_says_it_plainly() {
        let o = Overdue { invoices: 2, amount: 123_400, oldest_days: 45 };
        assert_eq!(o.sentence("Acme", true), "Acme has 2 overdue invoices ($1,234.00 owed), the oldest 45 days late. Check with billing before doing more work.");
        assert_eq!(Overdue { invoices: 1, amount: 1, oldest_days: 1 }.sentence("Acme", false), "Acme has 1 overdue invoice, the oldest 1 day late. Check with billing before doing more work.");
    }
}
