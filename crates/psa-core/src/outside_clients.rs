//! Creating a client from an outside group (#88): an unmapped Level group, Action1 organization or
//! any connector's org. The rules are here, pure and tested: when an existing client counts as
//! the same one (so no duplicate is made), what each unmapped row would do, and how a child
//! group follows the group above it. Storage is the connector framework's mapping table.

use crate::{validate_client_name, Id};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Words that end a company name without telling two companies apart.
const COMPANY_WORDS: [&str; 12] = ["inc", "incorporated", "llc", "ltd", "limited", "corp", "corporation", "co", "company", "plc", "llp", "gmbh"];

/// What two names must share to be the same client: letters and digits only, lower case, a
/// leading "the" and trailing company words (Inc, LLC, Ltd, ...) dropped. "ACME, Inc." and
/// "Acme" are the same; "Acme Labs" is not.
pub fn client_match_key(name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    let mut w: &[String] = &words;
    if w.len() > 1 && w[0] == "the" {
        w = &w[1..];
    }
    while w.len() > 1 && COMPANY_WORDS.contains(&w[w.len() - 1].as_str()) {
        w = &w[..w.len() - 1];
    }
    w.concat()
}

/// The existing client that is the same as `name`, if one is (the first by id).
pub fn matching_client<'a>(name: &str, clients: &'a [(Id, String)]) -> Option<&'a (Id, String)> {
    let key = client_match_key(name);
    if key.is_empty() {
        return None;
    }
    clients.iter().find(|(_, n)| client_match_key(n) == key)
}

/// The name a new client may have.
pub fn validate_new_client_name(name: &str) -> Result<String, String> {
    validate_client_name(name)?;
    Ok(name.trim().to_string())
}

/// One outside group or organization as the mapping table lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideRow {
    pub id: String,
    pub name: String,
    /// The group it sits under (Level groups nest; organizations and most others do not).
    pub parent: Option<String>,
    pub client: Option<Id>,
}

/// What one unmapped row would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutsideAction {
    /// A new client with this name is made and the group maps to it.
    Create,
    /// A client already called (nearly) this exists: the group maps to it, nothing is made.
    Existing,
    /// Another row of this run makes the client this one would have made: it maps to that one.
    SameAsRow,
    /// A child group: it goes with the group above it (`anchor`).
    WithParent,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutsidePlanRow {
    pub outside_id: String,
    pub outside_name: String,
    pub action: OutsideAction,
    /// Create: the new name. Existing: the client's name. SameAsRow: the name made by the other
    /// row. WithParent: the anchor group's name.
    pub target_name: String,
    /// Existing: the client. WithParent: the client the anchor already has, when it has one.
    pub client_id: Option<Id>,
    /// SameAsRow and WithParent: the other row's id.
    pub anchor: Option<String>,
}

/// What to do for every unmapped row, in the order given (the plan's own order: parents before
/// the children that follow them is not needed, a child names its anchor).
///
/// With `with_parent`, a row under another row follows the top group above it (or the first
/// group above it that already has a client) instead of becoming a client of its own. A row
/// whose name matches an existing client maps to it; two rows with the same name in one run make
/// one client.
pub fn plan_outside_clients(rows: &[OutsideRow], clients: &[(Id, String)], with_parent: bool) -> Vec<OutsidePlanRow> {
    let by_id: BTreeMap<&str, &OutsideRow> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    // The group a row goes with: walk up while the row has no client of its own.
    let anchor_of = |r: &OutsideRow| -> String {
        let mut cur = r;
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        while with_parent && cur.client.is_none() {
            let Some(p) = cur.parent.as_deref().and_then(|p| by_id.get(p)) else { break };
            if !seen.insert(cur.id.as_str()) {
                break;
            }
            cur = p;
        }
        cur.id.clone()
    };
    let mut out = vec![];
    let mut made: BTreeMap<String, (String, String)> = BTreeMap::new(); // key -> (row id, name)
    for r in rows.iter().filter(|r| r.client.is_none()) {
        let anchor = anchor_of(r);
        if anchor != r.id {
            let a = by_id[anchor.as_str()];
            out.push(OutsidePlanRow { outside_id: r.id.clone(), outside_name: r.name.clone(), action: OutsideAction::WithParent, target_name: a.name.clone(), client_id: a.client, anchor: Some(anchor) });
            continue;
        }
        if let Some((cid, cname)) = matching_client(&r.name, clients) {
            out.push(OutsidePlanRow { outside_id: r.id.clone(), outside_name: r.name.clone(), action: OutsideAction::Existing, target_name: cname.clone(), client_id: Some(*cid), anchor: None });
            continue;
        }
        let key = client_match_key(&r.name);
        if let Some((rid, rname)) = made.get(&key) {
            out.push(OutsidePlanRow { outside_id: r.id.clone(), outside_name: r.name.clone(), action: OutsideAction::SameAsRow, target_name: rname.clone(), client_id: None, anchor: Some(rid.clone()) });
            continue;
        }
        made.insert(key, (r.id.clone(), r.name.trim().to_string()));
        out.push(OutsidePlanRow { outside_id: r.id.clone(), outside_name: r.name.clone(), action: OutsideAction::Create, target_name: r.name.trim().to_string(), client_id: None, anchor: None });
    }
    out
}

/// The sentence a new client's history opens with.
pub fn created_from_sentence(label: &str, outside_name: &str) -> String {
    format!("Created from {label} {outside_name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, name: &str, parent: Option<&str>, client: Option<Id>) -> OutsideRow {
        OutsideRow { id: id.into(), name: name.into(), parent: parent.map(String::from), client }
    }

    #[test]
    fn names_match_ignoring_case_punctuation_and_company_words() {
        assert_eq!(client_match_key("ACME, Inc."), client_match_key("acme"));
        assert_eq!(client_match_key("The Smith & Sons Co"), client_match_key("smith sons"));
        assert_ne!(client_match_key("Acme Labs"), client_match_key("Acme"));
        assert_eq!(client_match_key("Inc"), "inc", "a name that is only a company word keeps it");
        let clients = vec![(1, "Acme Corp".to_string()), (2, "Bolt".to_string())];
        assert_eq!(matching_client("ACME corp.", &clients).map(|c| c.0), Some(1));
        assert!(matching_client("Cobalt", &clients).is_none());
        assert!(matching_client("---", &clients).is_none());
    }

    #[test]
    fn unmapped_rows_create_map_to_an_existing_client_or_share_one_made_in_the_run() {
        let rows = vec![row("a", "Hartwell", None, None), row("b", "Acme, Inc.", None, None), row("c", "hartwell", None, None), row("d", "Done", None, Some(9)), row("e", "Zed", None, None)];
        let clients = vec![(1, "Acme".to_string())];
        let p = plan_outside_clients(&rows, &clients, true);
        assert_eq!(p.iter().map(|x| (x.outside_id.as_str(), x.action.clone())).collect::<Vec<_>>(), vec![("a", OutsideAction::Create), ("b", OutsideAction::Existing), ("c", OutsideAction::SameAsRow), ("e", OutsideAction::Create)], "the mapped row is not in the plan");
        assert_eq!((p[1].client_id, p[1].target_name.as_str()), (Some(1), "Acme"));
        assert_eq!((p[2].anchor.as_deref(), p[2].target_name.as_str()), (Some("a"), "Hartwell"));
    }

    #[test]
    fn a_child_group_goes_with_the_group_above_when_asked() {
        let rows = vec![row("p", "Hartwell", None, None), row("c1", "Head office", Some("p"), None), row("c2", "Lab", Some("c1"), None), row("m", "Mapped parent", None, Some(5)), row("m1", "Branch", Some("m"), None)];
        let p = plan_outside_clients(&rows, &[], true);
        let at = |id: &str| p.iter().find(|x| x.outside_id == id).unwrap().clone();
        assert_eq!(at("p").action, OutsideAction::Create);
        assert_eq!((at("c1").action, at("c1").anchor), (OutsideAction::WithParent, Some("p".into())));
        assert_eq!((at("c2").action, at("c2").anchor), (OutsideAction::WithParent, Some("p".into())), "to the top group, not the middle one");
        assert_eq!((at("m1").action, at("m1").client_id), (OutsideAction::WithParent, Some(5)), "a parent that already has a client");
        // Without the option every unmapped group is its own client.
        let q = plan_outside_clients(&rows, &[], false);
        assert!(q.iter().all(|x| x.action == OutsideAction::Create));
        assert_eq!(q.len(), 4);
    }

    #[test]
    fn a_new_client_needs_a_sensible_name() {
        assert_eq!(validate_new_client_name("  Hartwell  ").unwrap(), "Hartwell");
        assert!(validate_new_client_name("   ").is_err());
        assert!(validate_new_client_name(&"x".repeat(500)).is_err());
        assert_eq!(created_from_sentence("Level group", "Hartwell"), "Created from Level group Hartwell");
    }
}
