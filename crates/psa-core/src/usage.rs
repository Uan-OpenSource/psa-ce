//! Usage-based lines (#31): a contract line for a per-unit service (Microsoft 365 seats, backup
//! GB) bills its rate times the count of units recorded for each month. Rules, each tested here
//! or in the store:
//! - A count is for a calendar month ("2026-12") and stays until a later month's count: a
//!   month bills the latest count recorded for it or for the nearest month before it. Counts
//!   are kept, never changed: a correction is a new count for the same month (the newest wins).
//! - A new usage line starts with the count typed on the contract, from the contract's start
//!   month; changing the count on the contract records a new count from the current month.
//! - A count is 0 to 100,000 units; 0 bills nothing for that month.
//! - A count cannot be for a month the line has already billed (on a draft or a finalized
//!   invoice); it starts from the month after.
//! - Each month of the billing period is its own invoice line ("Microsoft 365, December 2026",
//!   quantity the count, unit price the rate), billed once (the same month table as fixed fees).
//! - Counts are entered by hand for now; the source is kept so an import from an RMM or a vendor
//!   (later) is recorded as such.

use crate::billing::{parse_date, QUANTITY_MAX};
use crate::{Id, Ts};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

/// Where a count came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageSource {
    /// Typed on the client page.
    Hand,
    /// The starting count typed on the contract, or a change made there.
    Contract,
    /// A per-unit line that existed before usage counts (#31): its quantity, from its start.
    Upgrade,
    /// Brought in from an RMM or a vendor (not built yet).
    Import,
}

impl UsageSource {
    pub const ALL: [UsageSource; 4] = [UsageSource::Hand, UsageSource::Contract, UsageSource::Upgrade, UsageSource::Import];
    pub fn key(self) -> &'static str {
        match self {
            UsageSource::Hand => "hand",
            UsageSource::Contract => "contract",
            UsageSource::Upgrade => "upgrade",
            UsageSource::Import => "import",
        }
    }
    pub fn from_key(s: &str) -> Option<UsageSource> {
        UsageSource::ALL.into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            UsageSource::Hand => "Entered",
            UsageSource::Contract => "On the contract",
            UsageSource::Upgrade => "Carried over",
            UsageSource::Import => "Imported",
        }
    }
}

/// One recorded count.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageCount {
    pub id: Id,
    pub line_id: Id,
    /// "2026-12".
    pub month: String,
    pub units: i64,
    pub source: UsageSource,
    pub note: String,
    pub entered_by: Option<Id>,
    pub entered_at: Ts,
}

/// The month a day is in: "2026-12".
pub fn usage_month(d: NaiveDate) -> String {
    format!("{:04}-{:02}", d.year(), d.month())
}

/// A month as typed: "2026-12" (or a whole date, "2026-12-01", whose month is taken).
pub fn parse_usage_month(text: &str) -> Result<String, String> {
    let t = text.trim();
    if t.len() == 7 {
        if let Ok(d) = parse_date(&format!("{t}-01")) {
            return Ok(usage_month(d));
        }
    }
    parse_date(t).map(usage_month).map_err(|_| format!("{} is not a month. Write it as 2026-12.", if t.is_empty() { "An empty box" } else { t }))
}

/// "December 2026".
pub fn fmt_usage_month(month: &str) -> String {
    match parse_date(&format!("{month}-01")) {
        Ok(d) => format!("{} {}", crate::billing::month_name(d.month()), d.year()),
        Err(_) => month.to_string(),
    }
}

pub fn validate_usage_units(units: i64) -> Result<(), String> {
    if !(0..=QUANTITY_MAX).contains(&units) {
        return Err(format!("Enter the count as a whole number from 0 to {QUANTITY_MAX}."));
    }
    Ok(())
}

pub fn validate_usage_note(note: &str) -> Result<(), String> {
    if note.trim().chars().count() > 200 {
        return Err("Keep the note to 200 characters.".into());
    }
    Ok(())
}

/// A count must come after the last month the line billed (`last_billed`, "2026-11").
pub fn validate_usage_month(month: &str, last_billed: Option<&str>) -> Result<(), String> {
    match last_billed {
        Some(b) if month <= b => Err(format!(
            "{} is already billed for this line. Record the count from {} on; the invoice keeps the count it billed.",
            fmt_usage_month(b),
            fmt_usage_month(&next_month(b))
        )),
        _ => Ok(()),
    }
}

/// The month after "2026-12": "2027-01".
pub fn next_month(month: &str) -> String {
    match parse_date(&format!("{month}-01")) {
        Ok(d) => usage_month(crate::billing::add_months(d, 1)),
        Err(_) => month.to_string(),
    }
}

/// The count a month bills: the newest count for the latest month on or before it. None: no
/// count yet (the month bills nothing).
pub fn units_for_month(counts: &[UsageCount], month: &str) -> Option<i64> {
    counts.iter().filter(|c| c.month.as_str() <= month).max_by(|a, b| a.month.cmp(&b.month).then(a.id.cmp(&b.id))).map(|c| c.units)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: Id, month: &str, units: i64) -> UsageCount {
        UsageCount { id, line_id: 1, month: month.into(), units, source: UsageSource::Hand, note: String::new(), entered_by: None, entered_at: 0 }
    }

    #[test]
    fn a_count_stays_until_a_later_one_and_the_newest_correction_wins() {
        let counts = vec![c(1, "2026-09", 10), c(2, "2026-11", 12), c(3, "2026-11", 14), c(4, "2027-02", 0)];
        assert_eq!(units_for_month(&counts, "2026-08"), None, "before the first count: nothing");
        assert_eq!(units_for_month(&counts, "2026-09"), Some(10));
        assert_eq!(units_for_month(&counts, "2026-10"), Some(10), "carried forward");
        assert_eq!(units_for_month(&counts, "2026-11"), Some(14), "the newest count for the month");
        assert_eq!(units_for_month(&counts, "2027-01"), Some(14));
        assert_eq!(units_for_month(&counts, "2027-03"), Some(0));
    }

    #[test]
    fn months_counts_and_the_billed_month_rule() {
        assert_eq!(parse_usage_month("2026-12").unwrap(), "2026-12");
        assert_eq!(parse_usage_month(" 2026-12-15 ").unwrap(), "2026-12");
        assert!(parse_usage_month("Dec").unwrap_err().contains("not a month"));
        assert!(parse_usage_month("2026-13").is_err());
        assert_eq!(fmt_usage_month("2026-12"), "December 2026");
        assert_eq!(next_month("2026-12"), "2027-01");
        assert!(validate_usage_units(-1).is_err() && validate_usage_units(100_001).is_err());
        assert!(validate_usage_units(0).is_ok());
        assert!(validate_usage_month("2026-12", None).is_ok());
        assert!(validate_usage_month("2027-01", Some("2026-12")).is_ok());
        let e = validate_usage_month("2026-12", Some("2026-12")).unwrap_err();
        assert!(e.contains("December 2026 is already billed") && e.contains("from January 2027"), "{e}");
        assert!(validate_usage_month("2026-10", Some("2026-12")).is_err());
    }
}
