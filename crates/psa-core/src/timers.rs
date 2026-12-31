//! Active timers (#60): everyone's running timers for a lead or dispatcher. Rules, each tested
//! here or in the store:
//! - Seeing and stopping other people's timers needs the action "See and stop everyone's
//!   timers" (Manager and Admin to start with).
//! - A timer running longer than the set limit (8 hours to start with, 1 to 24) is flagged.
//! - Stopping someone else's timer needs a note; the stop is logged (who stopped whose timer,
//!   when, why) and the ticket gets an internal note saying so. The time already run is kept.

use crate::{Id, Ts};
use serde::{Deserialize, Serialize};

pub const LONG_TIMER_HOURS_DEFAULT: i64 = 8;

pub fn validate_long_timer_hours(h: i64) -> Result<(), String> {
    if !(1..=24).contains(&h) {
        return Err("Flag timers after 1 to 24 hours.".into());
    }
    Ok(())
}

pub fn validate_stop_note(note: &str) -> Result<(), String> {
    let n = note.trim();
    if n.is_empty() {
        return Err("Say why you are stopping someone else's timer; they and the ticket will see it.".into());
    }
    if n.chars().count() > 200 {
        return Err("The note is at most 200 characters.".into());
    }
    Ok(())
}

/// Running for at least the limit.
pub fn timer_is_long(started_at: Ts, now: Ts, limit_hours: i64) -> bool {
    now - started_at >= limit_hours * 3600
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveTimer {
    pub entry_id: Id,
    pub tech_id: Id,
    pub tech: String,
    pub ticket_id: Id,
    pub reference: String,
    pub title: String,
    pub client: String,
    /// The work type ("Remote support"), the timer's labour item.
    pub work_type: String,
    pub started_at: Ts,
    pub minutes: i64,
    pub long: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_notes_and_the_flag() {
        assert!(validate_long_timer_hours(0).is_err() && validate_long_timer_hours(25).is_err() && validate_long_timer_hours(8).is_ok());
        assert!(validate_stop_note("  ").unwrap_err().contains("Say why"));
        assert!(validate_stop_note("Left running overnight").is_ok());
        assert!(timer_is_long(0, 8 * 3600, 8));
        assert!(!timer_is_long(0, 8 * 3600 - 1, 8));
    }
}
