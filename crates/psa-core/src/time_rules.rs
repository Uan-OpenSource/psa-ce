//! Labour-type time requirements (#84): rules per work type or charge item that shape the time
//! logged: a minimum time, rounding (to 5, 6, 10, 15, 30 or 60 minutes, up or to the nearest), a
//! minimum per visit and a required note. The rules, the same for every way of logging time
//! (Log time, a timer's Stop, an update with time):
//!
//! 1. A rule belongs to ONE work type or ONE charge item. When time is logged with both (an
//!    update charged as a labour item), the charge item's rule wins for each setting it sets
//!    (not zero); a note is required if either asks for one.
//! 2. The billed minutes of an entry = the minutes worked, rounded, then raised to the minimum
//!    time, then (for the first entry of a visit) raised to the minimum per visit.
//! 3. A visit is one tech's time on one ticket in one day (the billing time zone). The minimum per
//!    visit is met by the first entry of the visit; later entries of the same visit are only
//!    rounded and raised to the minimum time.
//! 4. The entry keeps the minutes actually worked (`actual_minutes`) when the rules changed them;
//!    every list and figure reads the billed minutes.
//! 5. Before saving, the screen asks `time_preview` which answers with these same functions.

use crate::Id;
use serde::{Deserialize, Serialize};

/// The rounding steps offered (0 is no rounding).
pub const TIME_ROUND_CHOICES: [i64; 7] = [0, 5, 6, 10, 15, 30, 60];
/// The longest minimum a rule may ask for.
pub const TIME_RULE_MAX_MINUTES: i64 = 8 * 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeRule {
    pub id: Id,
    pub work_type_id: Option<Id>,
    pub charge_item_id: Option<Id>,
    /// Billed minutes are at least this (0: none).
    pub min_minutes: i64,
    /// Round to a multiple of this many minutes (0: none).
    pub round_minutes: i64,
    /// Round up (true) or to the nearest step, halves up (false).
    pub round_up: bool,
    /// The first entry of a visit is raised to this (0: none).
    pub min_visit_minutes: i64,
    pub require_note: bool,
}

impl Default for TimeRule {
    fn default() -> Self {
        TimeRule { id: 0, work_type_id: None, charge_item_id: None, min_minutes: 0, round_minutes: 0, round_up: true, min_visit_minutes: 0, require_note: false }
    }
}

impl TimeRule {
    pub fn is_empty(&self) -> bool {
        self.min_minutes == 0 && self.round_minutes == 0 && self.min_visit_minutes == 0 && !self.require_note
    }
}

pub fn validate_time_rule(r: &TimeRule) -> Result<(), String> {
    match (r.work_type_id, r.charge_item_id) {
        (Some(_), None) | (None, Some(_)) => {}
        _ => return Err("A time rule is for one work type or one charge item.".into()),
    }
    if !TIME_ROUND_CHOICES.contains(&r.round_minutes) {
        return Err("Round to 5, 6, 10, 15, 30 or 60 minutes, or not at all.".into());
    }
    for (what, v) in [("minimum time", r.min_minutes), ("minimum per visit", r.min_visit_minutes)] {
        if !(0..=TIME_RULE_MAX_MINUTES).contains(&v) {
            return Err(format!("The {what} is between 0 and {TIME_RULE_MAX_MINUTES} minutes."));
        }
    }
    if r.is_empty() {
        return Err("Set at least one requirement, or delete the rule.".into());
    }
    Ok(())
}

/// The rule that applies when time is logged with a work type's rule and a charge item's rule.
pub fn merge_time_rules(work_type: Option<&TimeRule>, item: Option<&TimeRule>) -> TimeRule {
    let mut out = work_type.cloned().unwrap_or_default();
    if let Some(i) = item {
        if i.min_minutes > 0 {
            out.min_minutes = i.min_minutes;
        }
        if i.round_minutes > 0 {
            out.round_minutes = i.round_minutes;
            out.round_up = i.round_up;
        }
        if i.min_visit_minutes > 0 {
            out.min_visit_minutes = i.min_visit_minutes;
        }
        out.require_note |= i.require_note;
    }
    out.id = 0;
    out.work_type_id = work_type.and_then(|w| w.work_type_id);
    out.charge_item_id = item.and_then(|i| i.charge_item_id);
    out
}

/// What the rules do to one entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeAdjust {
    pub worked: i64,
    pub billed: i64,
    /// One plain sentence per rule that changed the minutes.
    pub lines: Vec<String>,
}

pub fn round_minutes_to(m: i64, step: i64, up: bool) -> i64 {
    if step <= 0 {
        return m;
    }
    if up {
        (m + step - 1) / step * step
    } else {
        (m + step / 2) / step * step
    }
}

pub fn apply_time_rule(rule: &TimeRule, worked: i64, first_of_visit: bool) -> TimeAdjust {
    let mut lines = vec![];
    let mut m = worked.max(0);
    if rule.round_minutes > 0 {
        let r = round_minutes_to(m, rule.round_minutes, rule.round_up);
        if r != m {
            lines.push(format!("Rounded {} {} minutes: {m} to {r}.", if rule.round_up { "up to the next" } else { "to the nearest" }, rule.round_minutes));
            m = r;
        }
    }
    if rule.min_minutes > m {
        lines.push(format!("Raised to the minimum time of {} minutes.", rule.min_minutes));
        m = rule.min_minutes;
    }
    if first_of_visit && rule.min_visit_minutes > m {
        lines.push(format!("Raised to the minimum for a visit of {} minutes.", rule.min_visit_minutes));
        m = rule.min_visit_minutes;
    }
    TimeAdjust { worked, billed: m, lines }
}

/// What the screen shows before time is saved (the answer of `time_preview`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimePreview {
    pub worked: i64,
    pub billed: i64,
    pub lines: Vec<String>,
    /// Some rule applies to this work type / charge item.
    pub has_rule: bool,
    pub note_required: bool,
    /// The refusal the save would give for the note typed so far.
    pub note_problem: Option<String>,
    /// One sentence for the screen: "45 minutes worked, 60 billed." or "No time rule applies."
    pub summary: String,
}

pub fn time_preview_of(rule: &TimeRule, adj: &TimeAdjust, note: &str, subject: &str) -> TimePreview {
    let summary = if rule.is_empty() {
        "No time rule applies.".to_string()
    } else if adj.billed == adj.worked {
        format!("{} minutes, no change from the time rules.", adj.billed)
    } else {
        format!("{} minutes worked, {} billed. {}", adj.worked, adj.billed, adj.lines.join(" "))
    };
    TimePreview { worked: adj.worked, billed: adj.billed, lines: adj.lines.clone(), has_rule: !rule.is_empty(), note_required: rule.require_note, note_problem: time_note_refusal(rule, note, subject), summary }
}

/// Why the entry cannot be saved without a note (None: fine).
pub fn time_note_refusal(rule: &TimeRule, note: &str, subject: &str) -> Option<String> {
    (rule.require_note && note.trim().is_empty()).then(|| format!("{subject} needs a note: say what was done."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> TimeRule {
        TimeRule { work_type_id: Some(1), ..Default::default() }
    }

    #[test]
    fn rounding_goes_up_or_to_the_nearest_step() {
        assert_eq!(round_minutes_to(1, 15, true), 15);
        assert_eq!(round_minutes_to(15, 15, true), 15);
        assert_eq!(round_minutes_to(16, 15, true), 30);
        assert_eq!(round_minutes_to(7, 15, false), 0);
        assert_eq!(round_minutes_to(8, 15, false), 15);
        assert_eq!(round_minutes_to(22, 15, false), 15);
        assert_eq!(round_minutes_to(23, 15, false), 30);
        assert_eq!(round_minutes_to(40, 0, true), 40);
    }

    #[test]
    fn rounding_then_minimum_time_then_the_visit_minimum_for_the_first_entry() {
        let r = TimeRule { round_minutes: 15, min_minutes: 30, min_visit_minutes: 60, ..rule() };
        let a = apply_time_rule(&r, 20, true);
        assert_eq!((a.billed, a.lines.len()), (60, 2), "{a:?}");
        let b = apply_time_rule(&r, 20, false);
        assert_eq!(b.billed, 30, "a later entry of the visit has no visit minimum");
        let c = apply_time_rule(&r, 75, true);
        assert_eq!((c.billed, c.lines.len()), (75, 0), "already a multiple of 15 and over every minimum: nothing said");
        assert_eq!(apply_time_rule(&r, 76, false).billed, 90);
        assert_eq!(apply_time_rule(&rule(), 7, true), TimeAdjust { worked: 7, billed: 7, lines: vec![] });
    }

    #[test]
    fn a_charge_items_settings_win_and_a_note_is_required_if_either_asks() {
        let wt = TimeRule { min_minutes: 15, round_minutes: 30, require_note: true, ..rule() };
        let ci = TimeRule { work_type_id: None, charge_item_id: Some(9), min_minutes: 45, round_minutes: 0, min_visit_minutes: 60, ..Default::default() };
        let m = merge_time_rules(Some(&wt), Some(&ci));
        assert_eq!((m.min_minutes, m.round_minutes, m.min_visit_minutes, m.require_note), (45, 30, 60, true));
        assert_eq!((m.work_type_id, m.charge_item_id), (Some(1), Some(9)));
        assert_eq!(merge_time_rules(None, None), TimeRule::default());
    }

    #[test]
    fn a_rule_is_checked() {
        assert!(validate_time_rule(&TimeRule { min_minutes: 15, ..rule() }).is_ok());
        assert!(validate_time_rule(&TimeRule { min_minutes: 15, work_type_id: None, ..Default::default() }).unwrap_err().contains("one work type or one charge item"));
        assert!(validate_time_rule(&TimeRule { min_minutes: 15, work_type_id: Some(1), charge_item_id: Some(2), ..Default::default() }).is_err());
        assert!(validate_time_rule(&rule()).unwrap_err().contains("at least one requirement"));
        assert!(validate_time_rule(&TimeRule { round_minutes: 7, ..rule() }).unwrap_err().contains("Round to"));
        assert!(validate_time_rule(&TimeRule { min_minutes: 9999, ..rule() }).unwrap_err().contains("minimum time"));
        assert!(validate_time_rule(&TimeRule { require_note: true, ..rule() }).is_ok());
    }

    #[test]
    fn a_note_is_required_only_when_the_rule_says_so() {
        let r = TimeRule { require_note: true, ..rule() };
        assert_eq!(time_note_refusal(&r, "  ", "Onsite time").unwrap(), "Onsite time needs a note: say what was done.");
        assert!(time_note_refusal(&r, "Swapped the drive", "Onsite time").is_none());
        assert!(time_note_refusal(&rule(), "", "Remote time").is_none());
    }
}
