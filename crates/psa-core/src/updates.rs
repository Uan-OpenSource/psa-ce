//! Ticket updates (#49): one composer writes the note, its time and the time's charge in one step.
//! An update has a kind (Syncro's list), who it is for (internal, a public reply, or the client's
//! own reply typed in), and may carry time (minutes typed, or the running timer's) and a labour
//! charge for that time. Canned responses are saved texts a tech inserts.
//!
//! Rules, each tested below:
//! - The body is required (as for any note); minutes are 1 to 24 hours when given.
//! - Time comes from typed minutes or the person's running timer on this ticket, not both.
//! - A charge item needs time to charge (the composer charges labour for its own time).

use crate::Id;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateKind {
    Issue,
    Diagnosis,
    Contacted,
    Approval,
    PartsOrder,
    PartsArrival,
    Update,
    Completed,
    Other,
}

impl UpdateKind {
    pub const ALL: [UpdateKind; 9] = [
        UpdateKind::Update,
        UpdateKind::Issue,
        UpdateKind::Diagnosis,
        UpdateKind::Contacted,
        UpdateKind::Approval,
        UpdateKind::PartsOrder,
        UpdateKind::PartsArrival,
        UpdateKind::Completed,
        UpdateKind::Other,
    ];
    pub fn key(self) -> &'static str {
        match self {
            UpdateKind::Issue => "issue",
            UpdateKind::Diagnosis => "diagnosis",
            UpdateKind::Contacted => "contacted",
            UpdateKind::Approval => "approval",
            UpdateKind::PartsOrder => "parts_order",
            UpdateKind::PartsArrival => "parts_arrival",
            UpdateKind::Update => "update",
            UpdateKind::Completed => "completed",
            UpdateKind::Other => "other",
        }
    }
    pub fn from_key(s: &str) -> Option<UpdateKind> {
        UpdateKind::ALL.into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            UpdateKind::Issue => "Issue",
            UpdateKind::Diagnosis => "Diagnosis",
            UpdateKind::Contacted => "Contacted",
            UpdateKind::Approval => "Approval",
            UpdateKind::PartsOrder => "Parts order",
            UpdateKind::PartsArrival => "Parts arrival",
            UpdateKind::Update => "Update",
            UpdateKind::Completed => "Completed",
            UpdateKind::Other => "Other",
        }
    }
}

/// Who an update is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateVisibility {
    /// Techs only.
    Internal,
    /// Our reply to the client: the first response, then waiting on the client.
    Public,
    /// What the client said, typed in: back to waiting on us.
    Client,
}

/// A saved text a tech inserts into an update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CannedResponse {
    pub id: Id,
    pub name: String,
    pub body: String,
    pub retired: bool,
}

pub const CANNED_MAX: usize = 4_000;

pub fn validate_canned(c: &CannedResponse) -> Result<(), String> {
    crate::validate_name("canned response", &c.name)?;
    if c.body.trim().is_empty() {
        return Err("Write the text the canned response inserts.".into());
    }
    if c.body.chars().count() > CANNED_MAX {
        return Err(format!("Keep a canned response under {CANNED_MAX} characters."));
    }
    Ok(())
}

/// Where an update's time comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateTime {
    None,
    Minutes(i64),
    /// The person's running timer on this ticket, stopped now.
    Timer,
}

/// Checks an update's parts together before anything is written.
pub fn validate_update(body: &str, minutes: Option<i64>, use_timer: bool, timer_running_here: bool, charge_item: Option<Id>) -> Result<UpdateTime, String> {
    crate::validate_note(body)?;
    let time = match (minutes, use_timer) {
        (Some(_), true) => return Err("Use either the minutes typed or the timer's time, not both.".into()),
        (Some(m), false) if !(1..=24 * 60).contains(&m) => return Err("Enter between 1 minute and 24 hours.".into()),
        (Some(m), false) => UpdateTime::Minutes(m),
        (None, true) if !timer_running_here => return Err("Your timer is not running on this ticket.".into()),
        (None, true) => UpdateTime::Timer,
        (None, false) => UpdateTime::None,
    };
    if charge_item.is_some() && time == UpdateTime::None {
        return Err("Add the time this charge is for (minutes, or the timer's time).".into());
    }
    Ok(time)
}

/// Reads the minutes box of the composer: empty means no time.
pub fn parse_update_minutes(text: &str) -> Result<Option<i64>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<i64>().map(Some).map_err(|_| "Enter between 1 minute and 24 hours.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_have_keys_and_labels() {
        for k in UpdateKind::ALL {
            assert_eq!(UpdateKind::from_key(k.key()), Some(k));
        }
        assert_eq!(UpdateKind::PartsArrival.label(), "Parts arrival");
        assert_eq!(UpdateKind::ALL[0], UpdateKind::Update, "the everyday kind comes first in the picker");
    }

    #[test]
    fn an_update_needs_a_body_and_one_source_of_time() {
        assert_eq!(validate_update("Rebooted", None, false, false, None), Ok(UpdateTime::None));
        assert_eq!(validate_update("Rebooted", Some(25), false, false, None), Ok(UpdateTime::Minutes(25)));
        assert_eq!(validate_update("Rebooted", None, true, true, Some(1)), Ok(UpdateTime::Timer));
        assert!(validate_update("  ", Some(25), false, false, None).unwrap_err().contains("Write something"));
        assert!(validate_update("x", Some(0), false, false, None).unwrap_err().contains("between 1 minute"));
        assert!(validate_update("x", Some(1441), false, false, None).unwrap_err().contains("between 1 minute"));
        assert!(validate_update("x", Some(5), true, true, None).unwrap_err().contains("not both"));
        assert!(validate_update("x", None, true, false, None).unwrap_err().contains("not running on this ticket"));
        assert!(validate_update("x", None, false, false, Some(3)).unwrap_err().contains("Add the time"));
        assert_eq!(parse_update_minutes(" "), Ok(None));
        assert_eq!(parse_update_minutes("45"), Ok(Some(45)));
        assert!(parse_update_minutes("abc").is_err());
    }

    #[test]
    fn canned_responses_need_a_name_and_text() {
        let c = CannedResponse { id: 0, name: "Rebooted".into(), body: "We restarted it.".into(), retired: false };
        assert!(validate_canned(&c).is_ok());
        assert!(validate_canned(&CannedResponse { name: " ".into(), ..c.clone() }).unwrap_err().contains("Give the canned response a name"));
        assert!(validate_canned(&CannedResponse { body: " ".into(), ..c.clone() }).unwrap_err().contains("Write the text"));
        assert!(validate_canned(&CannedResponse { body: "x".repeat(CANNED_MAX + 1), ..c }).is_err());
    }
}
