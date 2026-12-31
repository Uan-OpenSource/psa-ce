//! Linked tickets (#55): a parent and its children. Rules, each tested here or in the store:
//! - A ticket has at most one parent; a parent can have many children.
//! - A ticket cannot be its own parent, nor the parent of one of its ancestors (no loops).
//! - Linking and unlinking are kept as history (who and when).
//! - With the setting "a parent waits for its children" on, a parent cannot be resolved or
//!   closed while any child is still active; the refusal names the open children.

use crate::{Id, Status};
use serde::{Deserialize, Serialize};

/// Refuses a link that would make a loop. `ancestors` are the would-be parent's parent, its
/// parent, and so on.
pub fn validate_link(parent: Id, child: Id, ancestors_of_parent: &[Id]) -> Result<(), String> {
    if parent == child {
        return Err("A ticket cannot be its own parent.".into());
    }
    if ancestors_of_parent.contains(&child) {
        return Err("That would make a loop: the child is already above the parent.".into());
    }
    Ok(())
}

/// Whether moving a parent to `to` must wait for its open children (references given).
pub fn parent_must_wait(rule_on: bool, to: Status, open_children: &[String]) -> Result<(), String> {
    if !rule_on || !matches!(to, Status::Resolved | Status::Closed) || open_children.is_empty() {
        return Ok(());
    }
    let n = open_children.len();
    let which = open_children.join(", ");
    Err(if n == 1 {
        format!("This ticket has an open child ticket ({which}). Resolve or close it first.")
    } else {
        format!("This ticket has {n} open child tickets ({which}). Resolve or close them first.")
    })
}

/// A linked ticket as the ticket page shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkedTicket {
    pub id: Id,
    pub reference: String,
    pub title: String,
    pub status: Status,
    /// The ticket's status row as the screen shows it (#77).
    pub status_chip: crate::Chip,
    pub client: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TicketLinks {
    pub parent: Option<LinkedTicket>,
    pub children: Vec<LinkedTicket>,
    /// "2 of 3 children finished".
    pub children_done: String,
    /// The setting is on: this ticket cannot be resolved or closed while a child is open.
    pub parent_waits: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_self_links_no_loops_and_the_closing_rule() {
        assert!(validate_link(1, 1, &[]).unwrap_err().contains("own parent"));
        assert!(validate_link(2, 1, &[1]).unwrap_err().contains("loop"), "1 is above 2");
        assert!(validate_link(2, 3, &[1]).is_ok());
        let open = vec!["T-000002".to_string(), "T-000003".to_string()];
        assert!(parent_must_wait(true, Status::Resolved, &open).unwrap_err().contains("2 open child tickets (T-000002, T-000003)"));
        assert!(parent_must_wait(true, Status::Closed, &open[..1]).unwrap_err().contains("an open child ticket (T-000002)"));
        assert!(parent_must_wait(false, Status::Closed, &open).is_ok(), "rule off");
        assert!(parent_must_wait(true, Status::Open, &open).is_ok(), "only resolving or closing waits");
        assert!(parent_must_wait(true, Status::Closed, &[]).is_ok());
    }
}
