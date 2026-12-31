//! Queue columns (#80): the catalog of what the queue can show, and what a person may choose.
//!
//! - Every column has a key, a label, the sort that column uses (every column sorts, #66) and a
//!   starting width. The screen draws a cell for each key; this list is the one place that says
//!   which columns exist.
//! - A person chooses which columns show and in what order. Ref and Title cannot be hidden and
//!   Ref stays first; the same column cannot be listed twice; a key that is not a column is
//!   refused. What is saved is read again with the same rules, so a column that is gone is
//!   dropped and one added later is not forced on.

use crate::SortColumn;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueColumnDef {
    pub key: String,
    pub label: String,
    pub sort: SortColumn,
    /// Numbers and times line up on the right.
    pub right: bool,
    /// The width the column starts at, in rem. The Title column takes what is left.
    pub width_rem: f64,
    /// Ref and Title: always shown.
    pub required: bool,
    /// Shown in the standard queue (a person may add the others).
    pub standard: bool,
    /// The column holds a status or priority chip: it is sized to the longest name so nothing is cut off.
    pub sized_by_names: bool,
}

fn def(key: &str, label: &str, sort: SortColumn, right: bool, width_rem: f64) -> QueueColumnDef {
    QueueColumnDef { key: key.into(), label: label.into(), sort, right, width_rem, required: false, standard: true, sized_by_names: false }
}

/// Every column the queue can show, in the standard order.
pub fn queue_column_catalog() -> Vec<QueueColumnDef> {
    let mut v = vec![
        QueueColumnDef { required: true, ..def("ref", "Ref", SortColumn::Number, false, 5.6) },
        QueueColumnDef { sized_by_names: true, ..def("priority", "Priority", SortColumn::Priority, false, 5.0) },
        QueueColumnDef { required: true, ..def("title", "Title", SortColumn::Title, false, 8.0) },
        def("client", "Client", SortColumn::Client, false, 8.0),
        def("board", "Board", SortColumn::Board, false, 5.6),
        QueueColumnDef { sized_by_names: true, ..def("status", "Status", SortColumn::Status, false, 8.2) },
        def("reply", "Waiting on", SortColumn::Reply, false, 4.8),
        def("assignee", "Assignee", SortColumn::Assignee, false, 6.6),
        def("age", "Age", SortColumn::Age, true, 5.0),
        def("sla", "SLA", SortColumn::Sla, true, 8.4),
        def("due", "Due", SortColumn::Due, false, 8.4),
        def("logged", "Logged", SortColumn::Logged, true, 5.2),
        def("updated", "Updated", SortColumn::Updated, false, 8.4),
        def("charges", "Charges", SortColumn::Charges, true, 6.6),
        def("billing", "Billing", SortColumn::Billing, false, 7.8),
        QueueColumnDef { standard: false, ..def("team", "Team", SortColumn::Team, false, 8.4) },
    ];
    v.extend(extra_columns());
    v
}

/// Columns a later feature adds (shown only when chosen).
fn extra_columns() -> Vec<QueueColumnDef> {
    vec![]
}

/// The standard queue: every standard column, in catalog order.
pub fn standard_queue_columns() -> Vec<String> {
    queue_column_catalog().into_iter().filter(|c| c.standard).map(|c| c.key).collect()
}

/// A person's choice, checked: known keys only, no repeats, Ref first, Title present. Returns the
/// list to save, or the sentence that says what is wrong.
pub fn validate_queue_columns(keys: &[String]) -> Result<Vec<String>, String> {
    let catalog = queue_column_catalog();
    let mut out: Vec<String> = Vec::new();
    for k in keys {
        let k = k.trim();
        let Some(c) = catalog.iter().find(|c| c.key == k) else {
            return Err(format!("{k:?} is not a queue column."));
        };
        if out.contains(&c.key) {
            return Err(format!("{} is listed twice.", c.label));
        }
        out.push(c.key.clone());
    }
    for c in catalog.iter().filter(|c| c.required) {
        if !out.contains(&c.key) {
            return Err(format!("The {} column cannot be hidden.", c.label));
        }
    }
    if out.first().map(String::as_str) != Some("ref") {
        return Err("Ref stays the first column.".into());
    }
    Ok(out)
}

/// What was saved, read back: columns that no longer exist are dropped, repeats ignored, the
/// required ones put back, and an empty or unreadable save is the standard queue.
pub fn read_queue_columns(saved: &str) -> Vec<String> {
    let catalog = queue_column_catalog();
    let mut out: Vec<String> = Vec::new();
    for k in saved.split(',').map(str::trim).filter(|k| !k.is_empty()) {
        if catalog.iter().any(|c| c.key == k) && !out.iter().any(|o| o == k) {
            out.push(k.to_string());
        }
    }
    if out.is_empty() {
        return standard_queue_columns();
    }
    out.retain(|k| k != "ref");
    out.insert(0, "ref".into());
    if !out.iter().any(|k| k == "title") {
        out.insert(1, "title".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_catalog_has_fifteen_columns_that_each_sort_their_own_way() {
        let c = queue_column_catalog();
        assert_eq!(c.len(), 16);
        assert_eq!(c.iter().filter(|x| x.required).map(|x| x.key.as_str()).collect::<Vec<_>>(), ["ref", "title"]);
        let mut keys: Vec<&str> = c.iter().map(|x| x.key.as_str()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), c.len(), "keys are unique");
        let mut sorts: Vec<String> = c.iter().map(|x| serde_json::to_string(&x.sort).unwrap()).collect();
        sorts.sort();
        sorts.dedup();
        assert_eq!(sorts.len(), c.len(), "no two columns share a sort");
        assert!(c.iter().all(|x| x.sort != SortColumn::Queue), "every column sorts by something of its own");
        assert_eq!(c.iter().filter(|x| x.sized_by_names).map(|x| x.key.as_str()).collect::<Vec<_>>(), ["priority", "status"]);
        assert_eq!(standard_queue_columns().len(), 15, "a column added later (Team) is off until someone chooses it");
    }

    #[test]
    fn a_choice_needs_known_columns_once_each_with_ref_first_and_title_kept() {
        assert_eq!(validate_queue_columns(&keys(&["ref", "title", "status", "client"])).unwrap(), keys(&["ref", "title", "status", "client"]));
        assert_eq!(validate_queue_columns(&keys(&["ref", "client", "title"])).unwrap(), keys(&["ref", "client", "title"]), "any order after Ref");
        assert!(validate_queue_columns(&keys(&["ref", "title", "wat"])).unwrap_err().contains("not a queue column"));
        assert!(validate_queue_columns(&keys(&["ref", "title", "client", "client"])).unwrap_err().contains("Client is listed twice"));
        assert!(validate_queue_columns(&keys(&["ref", "client"])).unwrap_err().contains("Title column cannot be hidden"));
        assert!(validate_queue_columns(&keys(&["title", "client"])).unwrap_err().contains("Ref column cannot be hidden"));
        assert!(validate_queue_columns(&keys(&["title", "ref"])).unwrap_err().contains("Ref stays the first"));
        assert!(validate_queue_columns(&[]).is_err());
    }

    #[test]
    fn a_saved_list_is_read_back_forgivingly() {
        assert_eq!(read_queue_columns(""), standard_queue_columns());
        assert_eq!(read_queue_columns("garbage,,"), standard_queue_columns());
        assert_eq!(read_queue_columns("ref,title,gone,status,status"), keys(&["ref", "title", "status"]));
        assert_eq!(read_queue_columns("status,client"), keys(&["ref", "title", "status", "client"]), "the required ones are put back");
        assert_eq!(read_queue_columns("client,ref,title"), keys(&["ref", "client", "title"]));
    }
}
