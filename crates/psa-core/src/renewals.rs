//! Contract renewals and notice periods (#35). Rules, each tested here or in the store:
//! - A contract ends on its end date (the default), renews automatically every 1 to 60 months
//!   from its start, or is evergreen (runs until ended, reviewed every 12 months from its start).
//!   A renewing or evergreen contract given an end date is ending: it has no renewal.
//! - The next renewal date: the end date (until it passes), else the first start + k x term
//!   (k >= 1) on or after today.
//! - Notice by = renewal date - notice period (0 to 365 days, default 30).
//! - A renewal ticket opens 30 days before the renewal date, once per contract and date; never
//!   after the date. Recurring invoice runs never open one (one place only).
//! - Upcoming renewals are those within 90 days, soonest first.

use crate::billing::{add_months, fmt_date_short, parse_date, Contract};
use crate::Id;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub const RENEWAL_WINDOW_DAYS: i64 = 90;
pub const RENEWAL_TICKET_DAYS: i64 = 30;
pub const RENEWAL_TERM_MAX: i64 = 60;
pub const NOTICE_DAYS_MAX: i64 = 365;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenewalKind {
    Ends,
    Auto,
    Evergreen,
}

impl RenewalKind {
    pub const ALL: [RenewalKind; 3] = [RenewalKind::Ends, RenewalKind::Auto, RenewalKind::Evergreen];
    pub fn key(self) -> &'static str {
        match self {
            RenewalKind::Ends => "ends",
            RenewalKind::Auto => "auto",
            RenewalKind::Evergreen => "evergreen",
        }
    }
    pub fn from_key(s: &str) -> Option<RenewalKind> {
        RenewalKind::ALL.into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            RenewalKind::Ends => "Ends on its end date",
            RenewalKind::Auto => "Renews automatically",
            RenewalKind::Evergreen => "Evergreen (reviewed yearly)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenewalTerms {
    pub kind: RenewalKind,
    /// Renews automatically: every this many months from the start.
    pub term_months: i64,
    pub notice_days: i64,
}

impl Default for RenewalTerms {
    fn default() -> Self {
        RenewalTerms { kind: RenewalKind::Ends, term_months: 12, notice_days: 30 }
    }
}

pub fn validate_renewal(t: &RenewalTerms) -> Result<(), String> {
    if !(1..=RENEWAL_TERM_MAX).contains(&t.term_months) {
        return Err(format!("A renewal term is 1 to {RENEWAL_TERM_MAX} months."));
    }
    if !(0..=NOTICE_DAYS_MAX).contains(&t.notice_days) {
        return Err(format!("The notice period is 0 to {NOTICE_DAYS_MAX} days."));
    }
    Ok(())
}

/// The next renewal (or end, or review) date on or after `today`; None when there is none.
pub fn next_renewal(c: &Contract, t: &RenewalTerms, today: NaiveDate) -> Option<NaiveDate> {
    let start = parse_date(&c.start_on).ok()?;
    let end = c.end_on.as_deref().and_then(|e| parse_date(e).ok());
    match t.kind {
        RenewalKind::Ends => end.filter(|e| *e >= today),
        RenewalKind::Auto | RenewalKind::Evergreen if end.is_some() => None,
        RenewalKind::Auto | RenewalKind::Evergreen => {
            let step = if t.kind == RenewalKind::Auto { t.term_months.clamp(1, RENEWAL_TERM_MAX) as i32 } else { 12 };
            let mut k = 1;
            loop {
                let d = add_months(start, step * k);
                if d >= today {
                    return Some(d);
                }
                k += 1;
            }
        }
    }
}

pub fn notice_by(renewal: NaiveDate, notice_days: i64) -> NaiveDate {
    renewal - chrono::Duration::days(notice_days)
}

/// Whether the renewal ticket for `renewal` is due today (30 days before, up to the date).
pub fn renewal_ticket_due(renewal: NaiveDate, today: NaiveDate) -> bool {
    today >= renewal - chrono::Duration::days(RENEWAL_TICKET_DAYS) && today <= renewal
}

/// "renews", "ends", "review" for sentences.
pub fn renewal_word(k: RenewalKind) -> &'static str {
    match k {
        RenewalKind::Ends => "ends",
        RenewalKind::Auto => "renews",
        RenewalKind::Evergreen => "review due",
    }
}

/// A sentence for the contract page: "Renews automatically every 12 months; next Mar 1, 2027,
/// notice by Jan 30, 2027."
pub fn renewal_sentence(c: &Contract, t: &RenewalTerms, today: NaiveDate) -> String {
    let what = match t.kind {
        RenewalKind::Auto => format!("Renews automatically every {} month{}", t.term_months, if t.term_months == 1 { "" } else { "s" }),
        k => k.label().to_string(),
    };
    match next_renewal(c, t, today) {
        Some(d) => {
            let by = notice_by(d, t.notice_days);
            let passed = if by < today { " (notice period passed)" } else { "" };
            format!("{what}; {} {}, notice by {}{passed}.", renewal_word(t.kind), fmt_date_short(d), fmt_date_short(by))
        }
        None if t.kind == RenewalKind::Ends => format!("{what}; no end date, so no renewal."),
        None => format!("{what}; it has an end date, so it is ending."),
    }
}

/// A contract renewing within the window, for the list and the dashboard figure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpcomingRenewal {
    pub contract_id: Id,
    pub client_id: Id,
    pub client: String,
    pub contract: String,
    pub kind: RenewalKind,
    pub renewal_on: String,
    pub notice_by: String,
    pub days_left: i64,
    pub notice_passed: bool,
    /// The renewal ticket's reference, once opened.
    pub ticket: Option<String>,
    pub ticket_id: Option<Id>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::CURRENCY;

    fn d(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    fn k(start: &str, end: Option<&str>) -> Contract {
        Contract { id: 1, client_id: 1, name: "Care".into(), start_on: start.into(), end_on: end.map(Into::into), currency: CURRENCY.into(), lines: vec![] }
    }

    #[test]
    fn the_next_renewal_by_kind() {
        let today = d("2026-12-14");
        let ends = RenewalTerms::default();
        assert_eq!(next_renewal(&k("2026-01-01", Some("2027-01-31")), &ends, today), Some(d("2027-01-31")));
        assert_eq!(next_renewal(&k("2026-01-01", Some("2026-12-13")), &ends, today), None, "already ended");
        assert_eq!(next_renewal(&k("2026-01-01", None), &ends, today), None, "no end date");
        let auto = RenewalTerms { kind: RenewalKind::Auto, term_months: 12, notice_days: 30 };
        assert_eq!(next_renewal(&k("2025-03-01", None), &auto, today), Some(d("2027-03-01")));
        assert_eq!(next_renewal(&k("2025-12-14", None), &auto, today), Some(d("2026-12-14")), "today is a renewal date");
        let q = RenewalTerms { term_months: 3, ..auto };
        assert_eq!(next_renewal(&k("2026-02-01", None), &q, today), Some(d("2027-02-01")));
        assert_eq!(next_renewal(&k("2025-03-01", Some("2027-02-28")), &auto, today), None, "given an end date: ending");
        let ever = RenewalTerms { kind: RenewalKind::Evergreen, ..auto };
        assert_eq!(next_renewal(&k("2020-06-15", None), &ever, today), Some(d("2027-06-15")));
        assert_eq!(next_renewal(&k("2027-02-01", None), &ever, today), Some(d("2028-02-01")), "upcoming contract: its first year");
    }

    #[test]
    fn notice_ticket_window_and_sentences() {
        assert_eq!(notice_by(d("2027-03-01"), 30), d("2027-01-30"));
        assert!(!renewal_ticket_due(d("2027-03-01"), d("2027-01-29")));
        assert!(renewal_ticket_due(d("2027-03-01"), d("2027-01-30")), "30 days before");
        assert!(renewal_ticket_due(d("2027-03-01"), d("2027-03-01")));
        assert!(!renewal_ticket_due(d("2027-03-01"), d("2027-03-02")), "never after the date");
        assert!(validate_renewal(&RenewalTerms { term_months: 0, ..Default::default() }).unwrap_err().contains("1 to 60"));
        assert!(validate_renewal(&RenewalTerms { notice_days: 366, ..Default::default() }).unwrap_err().contains("0 to 365"));
        let auto = RenewalTerms { kind: RenewalKind::Auto, term_months: 12, notice_days: 30 };
        assert_eq!(renewal_sentence(&k("2025-03-01", None), &auto, d("2026-12-14")), "Renews automatically every 12 months; renews Mar 1, 2027, notice by Jan 30, 2027.");
        assert!(renewal_sentence(&k("2025-03-01", None), &auto, d("2027-02-10")).ends_with("(notice period passed)."));
        assert!(renewal_sentence(&k("2025-03-01", None), &RenewalTerms::default(), d("2026-12-14")).contains("no renewal"));
    }
}
