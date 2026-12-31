//! Per-node billing by node type (#67). A contract's "Managed nodes" line bills each node type
//! (PC, Laptop, Server, ...) at its own rate, counted from the client's assets. Rules, each
//! tested here or in the store:
//! - Node types are asset types with a `billable node` flag. Types are added, renamed and
//!   retired, never deleted. A retired type keeps its assets counted at the card's rate until
//!   they are moved; it cannot be chosen for a new rate, a mapping or the default.
//! - An RMM device (Level, Action1) gets its node type from the mapping table: the rules of its
//!   own source before rules for any source, the longest text contained in the device kind
//!   first (case ignored), else the default type. A type a person chose on the asset is kept:
//!   the sync never overwrites it until "Follow the RMM" is pressed.
//! - The rate card: one rate per node type; a type with no rate bills at the line's default
//!   rate when that is more than $0.00, else is not billed. One Managed nodes line per
//!   contract; templates carry the card.
//! - Counting period: the calendar month of each month slice ("2026-12"). Each client's
//!   snapshot for a month is taken once, when its invoice for that month is first drafted (by
//!   hand or by the recurring run), and kept: a later draft or a caught-up run uses the same
//!   snapshot. It lists every asset counted with its type, and every asset left out and why.
//! - Counted: the client's active assets of a billable type at the moment of the snapshot;
//!   with "only nodes that checked in" set on the contract, only those whose RMM check-in is on
//!   or after the first day of the previous month slice (assets with no RMM never check in).
//! - An asset is counted in ONE snapshot per month, for the client it belongs to when that
//!   client's snapshot is taken: the first snapshot wins; a later snapshot of another client
//!   names it as counted for the first client.
//! - Invoice lines: one per node type and month with count x rate ("Managed nodes: Server,
//!   December 2026", 3 x $150.00). A count typed for that month and type (#31 style) wins over
//!   the asset count, with its note shown; the snapshot is kept as the explanation.
//! - Changes since the last period: per type, the assets added and removed by name against the
//!   client's previous snapshot (a type change shows as removed from one and added to another).

use crate::billing::{fmt_money, line_tax, Cents, ContractLine, Service, MONEY_MAX, QUANTITY_MAX};
use crate::invoice::{DraftLine, InvoiceLine, InvoiceLineKind};
use crate::{Id, Ts};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// The node types a file starts with (all billable).
pub const STARTING_NODE_TYPES: [&str; 11] = ["PC", "Laptop", "Server", "Virtual server", "Edge device", "Switch", "Firewall", "Access point", "Printer", "Mobile", "Other"];

/// Where an RMM device came from, as the mapping table names it ("any" for every source).
pub const NODE_SOURCES: [&str; 3] = ["any", "level", "action1"];

pub fn node_source_label(source: &str) -> &'static str {
    match source {
        "level" => "Level",
        "action1" => "Action1",
        _ => "Any RMM",
    }
}

/// The mapping rules a file starts with: (source, text the device kind contains, node type).
pub fn starting_node_rules() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("level", "workstation", "PC"),
        ("level", "laptop", "Laptop"),
        ("level", "server", "Server"),
        ("level", "domain_controller", "Server"),
        ("level", "virtual", "Virtual server"),
        ("action1", "windows server", "Server"),
        ("action1", "windows", "PC"),
        ("action1", "macos", "Laptop"),
        ("action1", "linux", "Server"),
        ("any", "firewall", "Firewall"),
        ("any", "switch", "Switch"),
        ("any", "access point", "Access point"),
        ("any", "printer", "Printer"),
        ("any", "android", "Mobile"),
        ("any", "iphone", "Mobile"),
    ]
}

/// The default type for a device no rule matches.
pub const NODE_DEFAULT_TYPE: &str = "Other";

/// One rate of a rate card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeRate {
    pub type_id: Id,
    pub rate: Cents,
}

/// A Managed nodes line's rate card (empty on every other line).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NodeCard {
    pub rates: Vec<NodeRate>,
    /// Count only nodes that checked in with the RMM since the previous month slice began.
    pub checked_in_only: bool,
}

impl NodeCard {
    /// What one node of a type bills: its own rate, else the default rate when above $0.00.
    pub fn rate_for(&self, type_id: Id, default_rate: Cents) -> Option<Cents> {
        self.rates.iter().find(|r| r.type_id == type_id).map(|r| r.rate).or(if default_rate > 0 { Some(default_rate) } else { None })
    }
}

/// A node type as the rules see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeTypeInfo {
    pub id: Id,
    pub name: String,
    pub billable: bool,
    pub retired: bool,
}

/// A rate card's own rules. `saved` is the card as saved before (a retired type stays on it).
pub fn validate_node_card(card: &NodeCard, types: &[NodeTypeInfo], saved: Option<&NodeCard>, n: usize) -> Result<(), String> {
    for (i, r) in card.rates.iter().enumerate() {
        let t = types.iter().find(|t| t.id == r.type_id).ok_or(format!("Line {n}: a rate is for a node type that does not exist."))?;
        if card.rates[..i].iter().any(|o| o.type_id == r.type_id) {
            return Err(format!("Line {n}: {} has two rates. Keep one.", t.name));
        }
        if !t.billable {
            return Err(format!("Line {n}: {} is not a billable node type. Tick it in Settings > Node types first.", t.name));
        }
        if t.retired && !saved.is_some_and(|s| s.rates.iter().any(|o| o.type_id == r.type_id)) {
            return Err(format!("Line {n}: {} is retired. Choose another node type.", t.name));
        }
        if !(0..=MONEY_MAX).contains(&r.rate) {
            return Err(format!("Line {n}: keep the rate for {} between $0.00 and {}.", t.name, fmt_money(MONEY_MAX)));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- mapping from the RMM

/// One row of the mapping table: devices of `source` whose kind contains `pattern` are `type_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeTypeRule {
    pub id: Id,
    pub source: String,
    pub pattern: String,
    pub type_id: Id,
}

pub fn validate_node_rule(r: &NodeTypeRule) -> Result<(), String> {
    if !NODE_SOURCES.contains(&r.source.as_str()) {
        return Err("Choose Level, Action1 or any RMM.".into());
    }
    let p = r.pattern.trim();
    if p.is_empty() {
        return Err("Type the text the device kind contains (server, laptop, Windows Server).".into());
    }
    if p.chars().count() > 60 {
        return Err("Keep the text to 60 characters.".into());
    }
    Ok(())
}

/// The node type a device of `source` and `kind` maps to. `rules` holds only rules whose type
/// is active; `default` is the default type (None: no default).
pub fn node_type_for(source: &str, kind: &str, rules: &[NodeTypeRule], default: Option<Id>) -> Option<Id> {
    let k = kind.trim().to_lowercase();
    if k.is_empty() {
        return default;
    }
    rules
        .iter()
        .filter(|r| (r.source == source || r.source == "any") && !r.pattern.trim().is_empty() && k.contains(&r.pattern.trim().to_lowercase()))
        .min_by(|a, b| (a.source == "any").cmp(&(b.source == "any")).then(b.pattern.trim().chars().count().cmp(&a.pattern.trim().chars().count())).then(a.id.cmp(&b.id)))
        .map(|r| r.type_id)
        .or(default)
}

/// An RMM's last check-in as it sends it: "2026-12-14T12:00:00.000Z" (Level) or
/// "2026-12-14_12-00-00" (Action1), in UTC. None: not a time.
pub fn parse_seen(text: &str) -> Option<Ts> {
    let t = text.trim();
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(t) {
        return Some(d.timestamp());
    }
    for f in ["%Y-%m-%d_%H-%M-%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(d) = chrono::NaiveDateTime::parse_from_str(t, f) {
            return Some(d.and_utc().timestamp());
        }
    }
    None
}

// ---------------------------------------------------------------- the snapshot

/// An asset that may be counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeCandidate {
    pub asset_id: Id,
    pub name: String,
    pub type_id: Id,
    pub type_name: String,
    pub last_seen_at: Option<Ts>,
}

/// Why an asset of a billable type was left out of a snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeSkipReason {
    /// Another client's snapshot already counted it this month.
    CountedElsewhere,
    /// The contract counts only nodes that checked in, and it did not.
    NotCheckedIn,
}

impl NodeSkipReason {
    pub fn key(self) -> &'static str {
        match self {
            NodeSkipReason::CountedElsewhere => "counted_elsewhere",
            NodeSkipReason::NotCheckedIn => "not_checked_in",
        }
    }
    pub fn from_key(s: &str) -> Option<NodeSkipReason> {
        [NodeSkipReason::CountedElsewhere, NodeSkipReason::NotCheckedIn].into_iter().find(|x| x.key() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodePick {
    pub counted: Vec<NodeCandidate>,
    /// With the reason and a sentence ("Counted for Acme this period").
    pub skipped: Vec<(NodeCandidate, NodeSkipReason, String)>,
}

/// Which candidates a snapshot counts. `counted_for(asset)` names the client whose snapshot
/// already counted the asset this month; `checked_in_since` is set when the contract counts only
/// nodes that checked in (the first moment that counts).
pub fn pick_nodes(candidates: &[NodeCandidate], counted_for: &dyn Fn(Id) -> Option<String>, checked_in_since: Option<Ts>) -> NodePick {
    let mut out = NodePick::default();
    for c in candidates {
        if let Some(other) = counted_for(c.asset_id) {
            out.skipped.push((c.clone(), NodeSkipReason::CountedElsewhere, format!("Counted for {other} this period")));
        } else if checked_in_since.is_some_and(|s| !c.last_seen_at.is_some_and(|t| t >= s)) {
            out.skipped.push((
                c.clone(),
                NodeSkipReason::NotCheckedIn,
                if c.last_seen_at.is_some() { "No check-in with the RMM since the previous month began".into() } else { "Never checked in with an RMM".into() },
            ));
        } else {
            out.counted.push(c.clone());
        }
    }
    out
}

/// A count typed by hand for a nodes line, node type and month; the newest for a month wins
/// for that month only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeCount {
    pub id: Id,
    pub line_id: Id,
    pub type_id: Id,
    /// "2026-12".
    pub month: String,
    pub units: i64,
    pub note: String,
    pub entered_by: Option<Id>,
    pub entered_at: Ts,
}

pub fn validate_node_count(units: i64, note: &str) -> Result<(), String> {
    if !(0..=QUANTITY_MAX).contains(&units) {
        return Err(format!("Enter the count as a whole number from 0 to {QUANTITY_MAX}."));
    }
    let n = note.trim().chars().count();
    if n == 0 {
        return Err("Say why the count differs from the assets (the note goes beside the invoice line).".into());
    }
    if n > 200 {
        return Err("Keep the note to 200 characters.".into());
    }
    Ok(())
}

/// The typed count for a type and month, if any: the newest.
pub fn typed_node_count<'a>(counts: &'a [NodeCount], type_id: Id, month: &str) -> Option<&'a NodeCount> {
    counts.iter().filter(|c| c.type_id == type_id && c.month == month).max_by_key(|c| c.id)
}

/// What a nodes line bills for one node type in one month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeBill {
    pub type_id: Id,
    pub type_name: String,
    /// Counted from assets in the snapshot.
    pub assets: i64,
    /// The typed count that wins, with its note.
    pub typed: Option<NodeCount>,
    /// What is billed: the typed count, else the asset count.
    pub units: i64,
    /// None: the type has no rate and there is no default rate (not billed).
    pub rate: Option<Cents>,
    pub amount: Cents,
}

/// Per type: the snapshot's counted assets `(type_id, type_name)` and the line's typed counts
/// for `month`, priced by the card. Ordered by type name.
pub fn node_bills(counted: &[(Id, String)], typed: &[NodeCount], month: &str, card: &NodeCard, default_rate: Cents, type_name: &dyn Fn(Id) -> String) -> Vec<NodeBill> {
    let mut types: Vec<(Id, String)> = vec![];
    for (id, name) in counted {
        if !types.iter().any(|t| t.0 == *id) {
            types.push((*id, name.clone()));
        }
    }
    for c in typed.iter().filter(|c| c.month == month) {
        if !types.iter().any(|t| t.0 == c.type_id) {
            types.push((c.type_id, type_name(c.type_id)));
        }
    }
    types.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
    types
        .into_iter()
        .map(|(type_id, type_name)| {
            let assets = counted.iter().filter(|c| c.0 == type_id).count() as i64;
            let typed = typed_node_count(typed, type_id, month).cloned();
            let units = typed.as_ref().map(|t| t.units).unwrap_or(assets);
            let rate = card.rate_for(type_id, default_rate);
            NodeBill { type_id, type_name, assets, units, amount: rate.map(|r| r * units).unwrap_or(0), rate, typed }
        })
        .collect()
}

/// The invoice lines of one month of a nodes line: one per billed type (a rate and a count above
/// 0), "Managed nodes: Server, December 2026", count x rate. Returned with the bill each makes.
pub fn node_draft_lines(l: &ContractLine, services: &[Service], month_start: NaiveDate, bills: &[NodeBill], tax_rate: Option<i64>) -> Vec<(DraftLine, NodeBill)> {
    let taxable = services.iter().find(|s| s.id == l.service_id).is_some_and(|s| s.taxable);
    let month = crate::fmt_usage_month(&crate::usage_month(month_start));
    bills
        .iter()
        .filter(|b| b.units > 0 && b.rate.is_some())
        .map(|b| {
            let rate = b.rate.unwrap_or(0);
            let amount = rate * b.units;
            (
                DraftLine {
                    line: InvoiceLine {
                        id: 0,
                        kind: InvoiceLineKind::Fixed,
                        description: format!("{}: {}, {}", crate::invoice::line_text(l, services), b.type_name, month),
                        contract_line_id: Some(l.id),
                        quantity: b.units,
                        unit_price: rate,
                        amount,
                        taxable,
                        tax: line_tax(amount, taxable, tax_rate),
                    },
                    months: vec![],
                    entries: vec![],
                },
                b.clone(),
            )
        })
        .collect()
}

// ---------------------------------------------------------------- changes since last period

/// One node type's changes against the previous snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeChange {
    pub type_name: String,
    pub before: i64,
    pub now: i64,
    /// Asset names, sorted.
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// Per type, what was added and removed between two snapshots' counted assets
/// `(asset_id, name, type_name)`. Only types with a change; ordered by type name.
pub fn node_changes(before: &[(Id, String, String)], now: &[(Id, String, String)]) -> Vec<NodeChange> {
    let mut types: Vec<String> = before.iter().chain(now.iter()).map(|a| a.2.clone()).collect();
    types.sort_by_key(|t| t.to_lowercase());
    types.dedup();
    types
        .into_iter()
        .filter_map(|t| {
            let b: Vec<&(Id, String, String)> = before.iter().filter(|a| a.2 == t).collect();
            let n: Vec<&(Id, String, String)> = now.iter().filter(|a| a.2 == t).collect();
            let mut added: Vec<String> = n.iter().filter(|a| !b.iter().any(|x| x.0 == a.0)).map(|a| a.1.clone()).collect();
            let mut removed: Vec<String> = b.iter().filter(|a| !n.iter().any(|x| x.0 == a.0)).map(|a| a.1.clone()).collect();
            added.sort_by_key(|x| x.to_lowercase());
            removed.sort_by_key(|x| x.to_lowercase());
            if added.is_empty() && removed.is_empty() {
                None
            } else {
                Some(NodeChange { type_name: t, before: b.len() as i64, now: n.len() as i64, added, removed })
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::{BillingMethod, LineKind, ServiceKind};

    fn rule(id: Id, source: &str, pattern: &str, type_id: Id) -> NodeTypeRule {
        NodeTypeRule { id, source: source.into(), pattern: pattern.into(), type_id }
    }

    fn cand(id: Id, name: &str, type_id: Id, seen: Option<Ts>) -> NodeCandidate {
        NodeCandidate { asset_id: id, name: name.into(), type_id, type_name: format!("T{type_id}"), last_seen_at: seen }
    }

    #[test]
    fn device_kinds_map_by_source_then_longest_text_then_default() {
        let (pc, server, laptop, other) = (1, 2, 3, 9);
        let rules = vec![rule(1, "action1", "windows", pc), rule(2, "action1", "windows server", server), rule(3, "level", "server", server), rule(4, "any", "book", laptop), rule(5, "level", "macbook", pc)];
        assert_eq!(node_type_for("action1", "Windows Server 2022 Standard", &rules, Some(other)), Some(server), "the longest text wins");
        assert_eq!(node_type_for("action1", "Windows 11 Pro", &rules, Some(other)), Some(pc));
        assert_eq!(node_type_for("level", "SERVER", &rules, Some(other)), Some(server), "case is ignored");
        assert_eq!(node_type_for("action1", "server", &rules, Some(other)), Some(other), "a Level rule does not map an Action1 device");
        assert_eq!(node_type_for("level", "MacBook Air", &rules, Some(other)), Some(pc), "the source's own rule before an any-RMM rule");
        assert_eq!(node_type_for("action1", "Chromebook", &rules, Some(other)), Some(laptop), "an any-RMM rule maps every source");
        assert_eq!(node_type_for("level", "toaster", &rules, Some(other)), Some(other), "nothing matches: the default");
        assert_eq!(node_type_for("level", "toaster", &rules, None), None);
        assert_eq!(node_type_for("level", "  ", &rules, Some(other)), Some(other));
        assert!(validate_node_rule(&rule(0, "kaseya", "x", 1)).is_err());
        assert!(validate_node_rule(&rule(0, "any", "  ", 1)).unwrap_err().contains("device kind contains"));
        assert!(validate_node_rule(&rule(0, "level", "server", 1)).is_ok());
        assert_eq!(starting_node_rules().iter().filter(|r| STARTING_NODE_TYPES.contains(&r.2)).count(), starting_node_rules().len(), "every starting rule names a starting type");
    }

    #[test]
    fn check_in_times_from_both_rmms() {
        assert_eq!(parse_seen("2026-12-14T12:00:00.000Z"), Some(1_797_249_600));
        assert_eq!(parse_seen("2026-12-14_12-00-00"), Some(1_797_249_600));
        assert_eq!(parse_seen("yesterday"), None);
        assert_eq!(parse_seen(""), None);
    }

    #[test]
    fn a_card_prices_each_type_or_the_default_or_nothing() {
        let card = NodeCard { rates: vec![NodeRate { type_id: 2, rate: 15_000 }, NodeRate { type_id: 1, rate: 4_500 }], checked_in_only: false };
        assert_eq!(card.rate_for(2, 0), Some(15_000));
        assert_eq!(card.rate_for(7, 0), None, "no rate and no default: not billed");
        assert_eq!(card.rate_for(7, 1_000), Some(1_000), "no rate: the default rate");
        let types = vec![
            NodeTypeInfo { id: 1, name: "PC".into(), billable: true, retired: false },
            NodeTypeInfo { id: 2, name: "Server".into(), billable: true, retired: false },
            NodeTypeInfo { id: 3, name: "Network device".into(), billable: false, retired: false },
            NodeTypeInfo { id: 4, name: "Tablet".into(), billable: true, retired: true },
        ];
        assert!(validate_node_card(&card, &types, None, 1).is_ok());
        let not_node = NodeCard { rates: vec![NodeRate { type_id: 3, rate: 1 }], checked_in_only: false };
        assert!(validate_node_card(&not_node, &types, None, 1).unwrap_err().contains("not a billable node type"));
        let twice = NodeCard { rates: vec![NodeRate { type_id: 1, rate: 1 }, NodeRate { type_id: 1, rate: 2 }], checked_in_only: false };
        assert!(validate_node_card(&twice, &types, None, 2).unwrap_err().contains("PC has two rates"));
        let retired = NodeCard { rates: vec![NodeRate { type_id: 4, rate: 1_000 }], checked_in_only: false };
        assert!(validate_node_card(&retired, &types, None, 1).unwrap_err().contains("Tablet is retired"), "a retired type takes no new rate");
        assert!(validate_node_card(&retired, &types, Some(&retired), 1).is_ok(), "a retired type keeps the rate it had");
        let big = NodeCard { rates: vec![NodeRate { type_id: 1, rate: MONEY_MAX + 1 }], checked_in_only: false };
        assert!(validate_node_card(&big, &types, None, 1).is_err());
    }

    #[test]
    fn a_snapshot_skips_assets_counted_elsewhere_and_those_not_checked_in() {
        let cs = vec![cand(1, "PC-1", 1, Some(1_000)), cand(2, "PC-2", 1, Some(10)), cand(3, "SRV", 2, None), cand(4, "MOVED", 1, Some(2_000))];
        let elsewhere = |a: Id| if a == 4 { Some("Acme".to_string()) } else { None };
        let all = pick_nodes(&cs, &elsewhere, None);
        assert_eq!(all.counted.iter().map(|c| c.asset_id).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert_eq!(all.skipped.len(), 1);
        assert_eq!((all.skipped[0].1, all.skipped[0].2.as_str()), (NodeSkipReason::CountedElsewhere, "Counted for Acme this period"));
        let seen = pick_nodes(&cs, &elsewhere, Some(500));
        assert_eq!(seen.counted.iter().map(|c| c.asset_id).collect::<Vec<_>>(), vec![1], "only assets that checked in since the window began");
        assert_eq!(seen.skipped.iter().map(|s| (s.0.asset_id, s.1)).collect::<Vec<_>>(), vec![(2, NodeSkipReason::NotCheckedIn), (3, NodeSkipReason::NotCheckedIn), (4, NodeSkipReason::CountedElsewhere)]);
        assert!(seen.skipped[1].2.contains("Never checked in"));
    }

    #[test]
    fn bills_per_type_with_a_typed_count_winning_and_money_in_cents() {
        let counted = vec![(2, "Server".to_string()), (1, "PC".to_string()), (1, "PC".to_string()), (1, "PC".to_string()), (5, "Printer".to_string())];
        let card = NodeCard { rates: vec![NodeRate { type_id: 1, rate: 4_500 }, NodeRate { type_id: 2, rate: 15_000 }, NodeRate { type_id: 3, rate: 3_999 }], checked_in_only: false };
        let typed = vec![
            NodeCount { id: 1, line_id: 9, type_id: 2, month: "2026-12".into(), units: 4, note: "Old count".into(), entered_by: None, entered_at: 0 },
            NodeCount { id: 2, line_id: 9, type_id: 2, month: "2026-12".into(), units: 5, note: "Two hosts not in Level yet".into(), entered_by: Some(2), entered_at: 0 },
            NodeCount { id: 3, line_id: 9, type_id: 3, month: "2026-12".into(), units: 2, note: "Laptops on loan".into(), entered_by: Some(2), entered_at: 0 },
            NodeCount { id: 4, line_id: 9, type_id: 1, month: "2026-11".into(), units: 50, note: "Last month only".into(), entered_by: Some(2), entered_at: 0 },
        ];
        let name = |id: Id| if id == 3 { "Laptop".to_string() } else { format!("T{id}") };
        let b = node_bills(&counted, &typed, "2026-12", &card, 0, &name);
        assert_eq!(b.iter().map(|x| x.type_name.as_str()).collect::<Vec<_>>(), vec!["Laptop", "PC", "Printer", "Server"]);
        let pc = &b[1];
        assert_eq!((pc.assets, pc.units, pc.rate, pc.amount, pc.typed.is_none()), (3, 3, Some(4_500), 13_500, true), "a typed count is for its own month only");
        let server = &b[3];
        assert_eq!((server.assets, server.units, server.amount), (1, 5, 75_000), "the newest typed count wins over the asset count");
        assert_eq!(server.typed.as_ref().unwrap().note, "Two hosts not in Level yet");
        let laptop = &b[0];
        assert_eq!((laptop.assets, laptop.units, laptop.amount), (0, 2, 7_998), "a type with no assets can be typed");
        assert_eq!((b[2].rate, b[2].amount), (None, 0), "Printer has no rate: not billed");
        // As invoice lines: one per billed type, tax per line in cents.
        let svc = vec![Service { id: 9, name: "Managed nodes".into(), kind: ServiceKind::ManagedServices, method: BillingMethod::PerNode, rate: 0, taxable: true, retired: false }];
        let l = ContractLine { id: 77, service_id: 9, kind: LineKind::Nodes, description: String::new(), rate: 0, quantity: 1, work_type_id: None, nodes: card.clone() };
        let lines = node_draft_lines(&l, &svc, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(), &b, Some(88_750));
        assert_eq!(lines.len(), 3, "Printer is left off");
        let s = &lines[2].0.line;
        assert_eq!((s.description.as_str(), s.quantity, s.unit_price, s.amount, s.tax), ("Managed nodes: Server, December 2026", 5, 15_000, 75_000, 6_656));
        assert_eq!(lines[0].0.line.contract_line_id, Some(77));
        // With a default rate, the printer bills too.
        let b = node_bills(&counted, &[], "2026-12", &card, 1_000, &name);
        assert_eq!(b.iter().find(|x| x.type_id == 5).unwrap().amount, 1_000);
        assert!(validate_node_count(-1, "x").is_err() && validate_node_count(1, " ").unwrap_err().contains("Say why"));
        assert!(validate_node_count(0, "None this month").is_ok());
    }

    #[test]
    fn changes_name_added_and_removed_nodes_per_type() {
        let before = vec![(1, "PC-1".to_string(), "PC".to_string()), (2, "PC-2".to_string(), "PC".to_string()), (3, "SRV".to_string(), "Server".to_string()), (4, "LT-OLD".to_string(), "Laptop".to_string())];
        let now = vec![(1, "PC-1".to_string(), "PC".to_string()), (5, "PC-5".to_string(), "PC".to_string()), (2, "PC-2".to_string(), "Virtual server".to_string()), (3, "SRV".to_string(), "Server".to_string())];
        let c = node_changes(&before, &now);
        assert_eq!(c.iter().map(|x| x.type_name.as_str()).collect::<Vec<_>>(), vec!["Laptop", "PC", "Virtual server"], "Server did not change");
        assert_eq!((c[0].before, c[0].now, c[0].removed.clone(), c[0].added.len()), (1, 0, vec!["LT-OLD".to_string()], 0));
        assert_eq!((c[1].added.clone(), c[1].removed.clone()), (vec!["PC-5".to_string()], vec!["PC-2".to_string()]), "a type change is removed from one type");
        assert_eq!(c[2].added, vec!["PC-2".to_string()], "and added to the other");
        assert!(node_changes(&now, &now).is_empty());
    }
}
