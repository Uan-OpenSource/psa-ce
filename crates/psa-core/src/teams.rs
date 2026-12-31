//! Teams and watchers (#79).
//!
//! A **team** is a named group of people a ticket can be assigned to; a ticket has an optional
//! team and an optional assignee, and when both are set the assignee is in the team. A
//! **watcher** follows a ticket and is told about its updates by one email per ticket per beat.

use crate::{Id, Ts};
use serde::{Deserialize, Serialize};

pub const TEAM_NAME_MAX: usize = 60;
/// Update lines in one watcher email; the rest are counted.
pub const WATCH_LINES_MAX: usize = 12;
/// How much of a note an update line shows.
pub const WATCH_NOTE_CHARS: usize = 200;

/// A team's name, trimmed and checked against the others (not case-sensitive).
pub fn validate_team_name(name: &str, others: &[String]) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("A team needs a name.".into());
    }
    if n.chars().count() > TEAM_NAME_MAX {
        return Err(format!("A team name is at most {TEAM_NAME_MAX} characters."));
    }
    if others.iter().any(|o| o.trim().eq_ignore_ascii_case(n)) {
        return Err(format!("There is a team called {n} already."));
    }
    Ok(n.to_string())
}

/// Why a person cannot be assigned a ticket of a team they are not in.
pub fn team_assign_refusal(person: &str, team: &str, is_member: bool) -> Option<String> {
    (!is_member).then(|| format!("{person} is not in {team}. Choose someone in the team, or take the ticket out of the team first."))
}

/// Why a person cannot leave a team while they hold its tickets.
pub fn team_leave_refusal(person: &str, team: &str, open_tickets: i64) -> Option<String> {
    (open_tickets > 0).then(|| format!("{person} holds {open_tickets} ticket{} of {team} that {} not closed; reassign {} first.", if open_tickets == 1 { "" } else { "s" }, if open_tickets == 1 { "is" } else { "are" }, if open_tickets == 1 { "it" } else { "them" }))
}

/// A team as the screens list it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Team {
    pub id: Id,
    pub name: String,
    pub retired: bool,
    /// The people in it, by id.
    pub members: Vec<Id>,
    /// How many tickets that are not closed are in it.
    pub open_tickets: i64,
}

/// A name and an id, for a ticket's team.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedRef {
    pub id: Id,
    pub name: String,
}

/// Which teams the queue shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TeamSel {
    /// One team's tickets.
    Team(Id),
    /// Every team the signed-in person is in (resolved by the server).
    Teams(Vec<Id>),
    /// Tickets with no team.
    NoTeam,
}

/// One follower of a ticket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Watcher {
    pub tech_id: Id,
    pub name: String,
    /// Who added them (themselves, or someone else).
    pub added_by: String,
    pub at: Ts,
}

/// One update a watcher is told about.
#[derive(Debug, Clone, PartialEq)]
pub struct WatchUpdate {
    pub by: Option<Id>,
    pub text: String,
}

/// The update lines of one email: one per update, the newest last; more than the limit is
/// counted instead of listed.
pub fn watch_lines(updates: &[WatchUpdate]) -> String {
    let mut out: Vec<String> = updates.iter().take(WATCH_LINES_MAX).map(|u| format!("- {}", u.text)).collect();
    if updates.len() > WATCH_LINES_MAX {
        out.push(format!("- and {} more", updates.len() - WATCH_LINES_MAX));
    }
    out.join("\n")
}

/// A note's text on one line, cut at the limit.
pub fn watch_excerpt(body: &str) -> String {
    let one: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= WATCH_NOTE_CHARS {
        one
    } else {
        format!("{}...", one.chars().take(WATCH_NOTE_CHARS).collect::<String>().trim_end())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_name_is_trimmed_unique_and_not_too_long() {
        let others = vec!["Support".to_string(), "Projects".to_string()];
        assert_eq!(validate_team_name("  Network  ", &others).unwrap(), "Network");
        assert!(validate_team_name("   ", &others).unwrap_err().contains("needs a name"));
        assert!(validate_team_name("support", &others).unwrap_err().contains("There is a team called support already"));
        assert!(validate_team_name(&"x".repeat(61), &others).unwrap_err().contains("at most 60"));
        assert!(validate_team_name(&"x".repeat(60), &others).is_ok());
    }

    #[test]
    fn the_refusals_name_the_person_and_the_team() {
        assert_eq!(team_assign_refusal("Pat", "Support", true), None);
        assert_eq!(team_assign_refusal("Pat", "Support", false).unwrap(), "Pat is not in Support. Choose someone in the team, or take the ticket out of the team first.");
        assert_eq!(team_leave_refusal("Pat", "Support", 0), None);
        assert_eq!(team_leave_refusal("Pat", "Support", 1).unwrap(), "Pat holds 1 ticket of Support that is not closed; reassign it first.");
        assert_eq!(team_leave_refusal("Pat", "Support", 3).unwrap(), "Pat holds 3 tickets of Support that are not closed; reassign them first.");
    }

    #[test]
    fn the_update_lines_are_listed_and_the_rest_counted() {
        let u = |t: &str| WatchUpdate { by: None, text: t.into() };
        assert_eq!(watch_lines(&[u("a"), u("b")]), "- a\n- b");
        let many: Vec<WatchUpdate> = (0..15).map(|i| u(&format!("n{i}"))).collect();
        let s = watch_lines(&many);
        assert_eq!(s.lines().count(), 13);
        assert!(s.ends_with("- and 3 more"));
        assert_eq!(watch_excerpt("  one\n two   three "), "one two three");
        let cut = watch_excerpt(&"word ".repeat(100));
        assert!(cut.ends_with("...") && cut.chars().count() <= WATCH_NOTE_CHARS + 3);
    }
}
