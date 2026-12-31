//! Merging duplicate tickets (#80). A merge puts one ticket (the source) into another (the
//! survivor) of the same client: the source is closed and points to the survivor, both get a
//! note, and the survivor's views include the source's timeline, time and charges. Nothing is
//! moved or rewritten, so locked time and invoiced charges stay as they were. Permanent.

use crate::{Id, StatusKind};
use serde::{Deserialize, Serialize};

/// What the rules need to know about one side of a merge.
#[derive(Debug, Clone, PartialEq)]
pub struct MergeSide {
    pub id: Id,
    pub reference: String,
    pub client_id: Id,
    pub client_name: String,
    /// The survivor it was merged into, when it has been.
    pub merged_into: Option<Id>,
    pub status_kind: StatusKind,
    /// Other tickets have been merged into it already.
    pub survivor_of_others: bool,
}

/// A ticket named for a link: the one a merged ticket points to, or one merged into this.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergedRef {
    pub id: Id,
    pub reference: String,
    pub title: String,
}

/// The refusal for merging `source` into `target`, or None when it may go ahead.
pub fn merge_refusal(source: &MergeSide, target: &MergeSide, source_timer_running: bool) -> Option<String> {
    if source.id == target.id {
        return Some("A ticket cannot be merged into itself.".into());
    }
    if source.merged_into.is_some() {
        return Some(format!("{} was merged into another ticket already; a merge is permanent.", source.reference));
    }
    if target.merged_into.is_some() {
        return Some(format!("{} was merged into another ticket; merge into the one it points to instead.", target.reference));
    }
    if source.survivor_of_others {
        return Some(format!("Tickets were merged into {} already. Merge the other ticket into {} instead.", source.reference, source.reference));
    }
    if source.client_id != target.client_id {
        return Some(format!("{} is {}'s and {} is {}'s. Only tickets of the same client can be merged.", source.reference, source.client_name, target.reference, target.client_name));
    }
    if target.status_kind == StatusKind::Closed {
        return Some(format!("{} is closed. Reopen it first, or merge into an open ticket.", target.reference));
    }
    if source_timer_running {
        return Some(format!("A timer is running on {}. Stop it first.", source.reference));
    }
    None
}

/// The note written on the survivor.
pub fn merge_note_survivor(source_ref: &str, source_title: &str, by: &str) -> String {
    format!("{source_ref} was merged into this ticket by {by}: {source_title}")
}

/// The note written on the merged ticket.
pub fn merge_note_source(target_ref: &str, target_title: &str, by: &str) -> String {
    format!("Merged into {target_ref} by {by}: {target_title}. Carry on there; this ticket is closed and read-only.")
}

/// What the preview shows before confirming.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeCounts {
    pub notes: i64,
    pub minutes: i64,
    pub charges: i64,
    pub charge_total: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(id: Id, client: Id, merged: Option<Id>, kind: StatusKind) -> MergeSide {
        MergeSide { id, reference: format!("T-{id:06}"), client_id: client, client_name: format!("Client {client}"), merged_into: merged, status_kind: kind, survivor_of_others: false }
    }

    #[test]
    fn only_two_open_tickets_of_one_client_merge_and_each_refusal_says_why() {
        let a = side(12, 1, None, StatusKind::Open);
        let b = side(10, 1, None, StatusKind::Waiting);
        assert_eq!(merge_refusal(&a, &b, false), None);
        assert!(merge_refusal(&a, &a, false).unwrap().contains("itself"));
        assert!(merge_refusal(&side(12, 1, Some(10), StatusKind::Closed), &b, false).unwrap().contains("merged into another ticket already"));
        assert!(merge_refusal(&a, &side(10, 1, Some(9), StatusKind::Closed), false).unwrap().contains("merge into the one it points to"));
        assert!(merge_refusal(&a, &side(10, 2, None, StatusKind::Open), false).unwrap().contains("same client"));
        assert!(merge_refusal(&a, &side(10, 1, None, StatusKind::Closed), false).unwrap().contains("Reopen it first"));
        assert_eq!(merge_refusal(&a, &side(10, 1, None, StatusKind::Resolved), false), None, "a resolved ticket can still take another");
        assert!(merge_refusal(&a, &b, true).unwrap().contains("Stop it first"));
        let survivor = MergeSide { survivor_of_others: true, ..side(12, 1, None, StatusKind::Open) };
        assert!(merge_refusal(&survivor, &b, false).unwrap().contains("Merge the other ticket into T-000012 instead"));
        assert_eq!(merge_refusal(&b, &survivor, false), None, "a survivor can take more");
        assert_eq!(merge_refusal(&side(12, 1, None, StatusKind::Closed), &b, false), None, "a closed duplicate can still be merged");
    }

    #[test]
    fn the_notes_name_both_tickets_and_who_did_it() {
        assert_eq!(merge_note_survivor("T-000012", "Printer jam", "Pat"), "T-000012 was merged into this ticket by Pat: Printer jam");
        assert!(merge_note_source("T-000010", "Printer down", "Pat").starts_with("Merged into T-000010 by Pat: Printer down."));
    }
}
