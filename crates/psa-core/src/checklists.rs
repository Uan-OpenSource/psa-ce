//! Checklists (worksheets) and ticket templates (#54). Rules, each tested here or in the store:
//! - A checklist template has a name and 1 to 50 items. Changing it changes only tickets that
//!   take it afterwards: a ticket keeps its own copy of the items.
//! - A ticket can take one or more checklists (not the same one twice).
//! - Ticking or unticking an item is history: who and when, never changed; the item's state is
//!   its latest tick.
//! - A ticket template prefills the new ticket's title, first note, board, category, priority
//!   and checklists; the person can change any of them before saving.

use crate::{Id, Ts, TITLE_MAX};
use serde::{Deserialize, Serialize};

pub const CHECKLIST_NAME_MAX: usize = 80;
pub const CHECKLIST_ITEMS_MAX: usize = 50;
pub const CHECKLIST_ITEM_MAX: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChecklistTemplate {
    /// 0 for a new one.
    pub id: Id,
    pub name: String,
    pub items: Vec<String>,
    pub retired: bool,
}

fn check_name(name: &str, what: &str) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(format!("Give the {what} a name."));
    }
    if n.chars().count() > CHECKLIST_NAME_MAX {
        return Err(format!("A {what} name is at most {CHECKLIST_NAME_MAX} characters."));
    }
    Ok(())
}

/// The items as typed: one per line, blank lines dropped.
pub fn checklist_items(text: &str) -> Vec<String> {
    text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

pub fn validate_checklist_template(t: &ChecklistTemplate) -> Result<(), String> {
    check_name(&t.name, "checklist")?;
    if t.items.iter().all(|i| i.trim().is_empty()) {
        return Err("A checklist needs at least one item.".into());
    }
    if t.items.len() > CHECKLIST_ITEMS_MAX {
        return Err(format!("A checklist has at most {CHECKLIST_ITEMS_MAX} items."));
    }
    if t.items.iter().any(|i| i.trim().chars().count() > CHECKLIST_ITEM_MAX) {
        return Err(format!("A checklist item is at most {CHECKLIST_ITEM_MAX} characters."));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TicketTemplate {
    /// 0 for a new one.
    pub id: Id,
    pub name: String,
    pub title: String,
    /// The ticket's first note.
    pub description: String,
    pub board_id: Option<Id>,
    pub category_id: Option<Id>,
    pub priority_id: Option<Id>,
    pub checklist_ids: Vec<Id>,
    pub retired: bool,
}

pub fn validate_ticket_template(t: &TicketTemplate) -> Result<(), String> {
    check_name(&t.name, "template")?;
    if t.title.trim().chars().count() > TITLE_MAX {
        return Err(format!("A title is at most {TITLE_MAX} characters."));
    }
    let mut ids = t.checklist_ids.clone();
    ids.sort();
    ids.dedup();
    if ids.len() != t.checklist_ids.len() {
        return Err("Each checklist appears once in a template.".into());
    }
    Ok(())
}

/// One tick or untick, for an item's history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tick {
    pub done: bool,
    pub by_name: String,
    pub at: Ts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub id: Id,
    pub text: String,
    /// Oldest first; the latest decides `done`.
    pub ticks: Vec<Tick>,
    pub done: bool,
}

/// A checklist on a ticket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TicketChecklist {
    pub id: Id,
    pub template_id: Option<Id>,
    pub name: String,
    pub items: Vec<ChecklistItem>,
    pub done: i64,
}

impl TicketChecklist {
    /// "3 of 5 done".
    pub fn progress(&self) -> String {
        format!("{} of {} done", self.done, self.items.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checklist_and_template_checks() {
        let mut c = ChecklistTemplate { id: 0, name: "New user setup".into(), items: checklist_items("Make the account\n\n  Licence  \nMailbox"), retired: false };
        assert_eq!(c.items, vec!["Make the account", "Licence", "Mailbox"]);
        assert!(validate_checklist_template(&c).is_ok());
        c.items = vec![];
        assert!(validate_checklist_template(&c).unwrap_err().contains("at least one item"));
        c.items = vec!["x".into(); 51];
        assert!(validate_checklist_template(&c).unwrap_err().contains("at most 50"));
        c.name = " ".into();
        assert!(validate_checklist_template(&c).unwrap_err().contains("name"));
        let t = TicketTemplate { id: 0, name: "New starter".into(), title: "New starter: ".into(), description: String::new(), board_id: None, category_id: None, priority_id: None, checklist_ids: vec![1, 1], retired: false };
        assert!(validate_ticket_template(&t).unwrap_err().contains("once"));
        let tc = TicketChecklist { id: 1, template_id: None, name: "x".into(), items: vec![], done: 0 };
        assert_eq!(tc.progress(), "0 of 0 done");
    }
}
