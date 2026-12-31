//! Per-node billing (#67): node types and the mapping from the RMM (Settings > Node types), a
//! client's Managed nodes lines with this month's count and typed counts, and what each
//! invoice's node lines counted (the snapshot, the assets left out and the changes since the
//! client's previous period), shown before finalizing.

use super::*;
use psa_store::{NodeLineState, NodePeriod, NodeSnapshot};

#[derive(Serialize)]
pub(crate) struct NodeTypeRow {
    id: Id,
    name: String,
    billable: bool,
    retired: bool,
    /// Active assets of the type, all clients.
    assets: i64,
}

#[derive(Serialize)]
pub(crate) struct NodeRuleView {
    rule: NodeTypeRule,
    source_label: &'static str,
    type_name: String,
}

#[derive(Serialize)]
pub(crate) struct NodeKindSeen {
    source: String,
    source_label: &'static str,
    kind: String,
    assets: i64,
    /// The node type the kind maps to now.
    type_name: String,
}

#[derive(Serialize)]
pub(crate) struct NodeSettingsView {
    types: Vec<NodeTypeRow>,
    rules: Vec<NodeRuleView>,
    default_type_id: Option<Id>,
    kinds: Vec<NodeKindSeen>,
}

fn type_name(types: &[AssetType], id: Id) -> String {
    types.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_default()
}

pub(crate) fn node_settings(s: &Ctx) -> R<NodeSettingsView> {
    let d = s.desk()?;
    let types = d.asset_types()?;
    let counts: HashMap<Id, i64> = types.iter().map(|t| Ok((t.id, d.active_assets_of_type(t.id)?))).collect::<R<_>>()?;
    Ok(NodeSettingsView {
        types: types.iter().map(|t| NodeTypeRow { id: t.id, name: t.name.clone(), billable: t.billable, retired: t.retired, assets: counts.get(&t.id).copied().unwrap_or(0) }).collect(),
        rules: d.node_rules()?.into_iter().map(|r| NodeRuleView { source_label: node_source_label(&r.source), type_name: type_name(&types, r.type_id), rule: r }).collect(),
        default_type_id: d.node_default_type()?,
        kinds: d
            .node_kinds_seen()?
            .into_iter()
            .map(|(source, kind, assets, t)| NodeKindSeen { source_label: node_source_label(&source), type_name: t.map(|t| type_name(&types, t)).unwrap_or_else(|| "No type (no default)".into()), source, kind, assets })
            .collect(),
    })
}

pub(crate) fn set_node_type_billable(s: &Ctx, type_id: Id, billable: bool) -> R<()> {
    s.desk()?.set_node_type_billable(type_id, billable)
}

pub(crate) fn save_node_rule(s: &Ctx, rule: NodeTypeRule) -> R<Id> {
    s.desk()?.save_node_rule(&rule)
}

pub(crate) fn remove_node_rule(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.remove_node_rule(id)
}

pub(crate) fn set_node_default_type(s: &Ctx, type_id: Option<Id>) -> R<()> {
    s.desk()?.set_node_default_type(type_id)
}

pub(crate) fn apply_node_rules(s: &Ctx) -> R<String> {
    let n = s.desk()?.apply_node_rules(now())?;
    Ok(match n {
        0 => "Every RMM asset already has the type the mapping gives it.".into(),
        1 => "1 asset changed type. Types chosen by hand were kept.".into(),
        n => format!("{n} assets changed type. Types chosen by hand were kept."),
    })
}

pub(crate) fn follow_rmm_type(s: &Ctx, asset_id: Id) -> R<String> {
    let mut d = s.desk()?;
    let t = d.follow_rmm_type(asset_id, now())?;
    Ok(format!("The type follows the RMM again: {} now.", d.asset_type(t)?.name))
}

/// The node types a rate card can price: billable ones (a retired one only when on the card).
#[derive(Serialize)]
pub(crate) struct NodeTypeChoice {
    id: Id,
    name: String,
    retired: bool,
}

pub(crate) fn node_types(s: &Ctx) -> R<Vec<NodeTypeChoice>> {
    Ok(s.desk()?.node_types()?.into_iter().filter(|t| t.billable).map(|t| NodeTypeChoice { id: t.id, name: t.name, retired: t.retired }).collect())
}

// ---------------------------------------------------------------- a client's nodes

#[derive(Serialize)]
pub(crate) struct NodeBillView {
    bill: NodeBill,
    /// "$150.00", or "No rate (not billed)".
    rate_text: String,
    amount_text: String,
    /// "Typed 5 (assets counted 3): Two hosts not in Level yet", or empty.
    typed_text: String,
}

fn bill_view(b: NodeBill) -> NodeBillView {
    NodeBillView {
        rate_text: b.rate.map(fmt_money).unwrap_or_else(|| "No rate (not billed)".into()),
        amount_text: if b.rate.is_some() { fmt_money(b.amount) } else { String::new() },
        typed_text: b.typed.as_ref().map(|t| format!("Typed {} (assets counted {}): {}", t.units, b.assets, t.note)).unwrap_or_default(),
        bill: b,
    }
}

fn total_text(bills: &[NodeBill]) -> String {
    fmt_money(bills.iter().map(|b| b.amount).sum())
}

#[derive(Serialize)]
pub(crate) struct NodeCountView {
    count: NodeCount,
    type_name: String,
    month_text: String,
    by: String,
    when: String,
}

#[derive(Serialize)]
pub(crate) struct NodeLineView {
    line_id: Id,
    contract: String,
    description: String,
    /// "Types with no rate are not billed" or "Types with no rate: $5.00 a node".
    default_text: String,
    checked_in_only: bool,
    /// "December 2026".
    month_text: String,
    /// What this month counts: the snapshot when taken, else the assets now.
    bills: Vec<NodeBillView>,
    total: String,
    /// "Counted Dec 1 09:00 (the snapshot this month's invoice uses)" or "Not counted yet: the
    /// assets now. The count is taken when this month's invoice is drafted."
    counted_text: String,
    /// "Since November 2026", or empty when there is nothing to compare with.
    compared_with: String,
    changes: Vec<NodeChange>,
    next_month: String,
    billed_to: String,
    /// Node types a count can be typed for.
    types: Vec<NodeTypeChoice>,
    /// Newest first.
    counts: Vec<NodeCountView>,
}

pub(crate) fn client_nodes(s: &Ctx, client_id: Id) -> R<Vec<NodeLineView>> {
    let d = s.desk()?;
    let t = now();
    let today = d.today(t)?;
    let month = usage_month(today);
    let names: HashMap<Id, String> = d.techs()?.into_iter().map(|x| (x.id, x.name)).collect();
    let types = d.asset_types()?;
    let choices: Vec<NodeTypeChoice> = types.iter().filter(|t| t.billable && !t.retired).map(|t| NodeTypeChoice { id: t.id, name: t.name.clone(), retired: false }).collect();
    let mut out = vec![];
    for st in d.node_lines(client_id, today)? {
        let NodeLineState { line, contract, preview, live, months, counts, last_billed, .. } = st;
        let period: Option<NodePeriod> = if months.contains(&month) { d.node_period(client_id, &month, &line)? } else { None };
        let (bills, counted_text, compared_with, changes) = match period {
            Some(p) => (
                p.bills,
                format!("Counted {} (the snapshot this month's invoice uses).", short_local(p.snapshot.taken_at, t)),
                p.previous_month.map(|m| format!("Since {}", fmt_usage_month(&m))).unwrap_or_default(),
                p.changes,
            ),
            None => {
                let prev = months.iter().find(|m| **m < month).cloned();
                let changes = match &prev {
                    Some(m) => match d.node_period(client_id, m, &line)? {
                        Some(p) => node_changes(&p.snapshot.counted.iter().map(|c| (c.0, c.1.clone(), c.3.clone())).collect::<Vec<_>>(), &live),
                        None => vec![],
                    },
                    None => vec![],
                };
                (preview, "Not counted yet: the assets now. The count is kept when this month's invoice is drafted.".to_string(), prev.map(|m| format!("Since {}", fmt_usage_month(&m))).unwrap_or_default(), changes)
            }
        };
        let next = match &last_billed {
            Some(b) if *b >= month => next_month(b),
            _ => month.clone(),
        };
        out.push(NodeLineView {
            line_id: line.id,
            contract,
            description: line.description.clone(),
            default_text: if line.rate > 0 { format!("Types with no rate: {} a node", fmt_money(line.rate)) } else { "Types with no rate are not billed".into() },
            checked_in_only: line.nodes.checked_in_only,
            month_text: fmt_usage_month(&month),
            total: total_text(&bills),
            bills: bills.into_iter().map(bill_view).collect(),
            counted_text,
            compared_with,
            changes,
            next_month: next,
            billed_to: last_billed.as_deref().map(|b| format!("Billed up to {}", fmt_usage_month(b))).unwrap_or_default(),
            types: choices.iter().map(|c| NodeTypeChoice { id: c.id, name: c.name.clone(), retired: false }).collect(),
            counts: counts
                .into_iter()
                .rev()
                .map(|c| NodeCountView {
                    type_name: type_name(&types, c.type_id),
                    month_text: fmt_usage_month(&c.month),
                    by: c.entered_by.and_then(|b| names.get(&b).cloned()).unwrap_or_default(),
                    when: short_local(c.entered_at, t),
                    count: c,
                })
                .collect(),
        });
    }
    Ok(out)
}

pub(crate) fn record_node_count(s: &Ctx, line_id: Id, type_id: Id, month: String, units: String, note: String) -> R<String> {
    let n: i64 = units.trim().replace(',', "").parse().map_err(|_| "Enter the count as a whole number from 0 to 100000.".to_string())?;
    let by = s.me()?;
    let mut d = s.desk()?;
    d.record_node_count(line_id, type_id, &month, n, &note, by, now())?;
    let m = parse_usage_month(&month)?;
    Ok(format!("Recorded {n} {} for {}. It bills instead of the asset count for that month, with your note.", d.asset_type(type_id)?.name, fmt_usage_month(&m)))
}

// ---------------------------------------------------------------- an invoice's node months

#[derive(Serialize)]
pub(crate) struct NodeTypeAssets {
    type_name: String,
    names: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct NodeSkipView {
    name: String,
    type_name: String,
    detail: String,
}

#[derive(Serialize)]
pub(crate) struct NodeMonthView {
    month: String,
    month_text: String,
    line_id: Id,
    snapshot_id: Id,
    /// "Counted Dec 1 09:00 from the client's assets".
    taken_text: String,
    bills: Vec<NodeBillView>,
    total: String,
    counted: Vec<NodeTypeAssets>,
    skipped: Vec<NodeSkipView>,
    /// "Changes since November 2026" or "The first count: nothing earlier to compare with".
    compared_with: String,
    changes: Vec<NodeChange>,
}

fn by_type(snap: &NodeSnapshot) -> Vec<NodeTypeAssets> {
    let mut out: Vec<NodeTypeAssets> = vec![];
    for (_, name, _, t) in &snap.counted {
        match out.iter_mut().find(|x| &x.type_name == t) {
            Some(x) => x.names.push(name.clone()),
            None => out.push(NodeTypeAssets { type_name: t.clone(), names: vec![name.clone()] }),
        }
    }
    out
}

pub(crate) fn invoice_nodes(s: &Ctx, invoice_id: Id) -> R<Vec<NodeMonthView>> {
    let d = s.desk()?;
    let t = now();
    let inv = d.invoice(invoice_id)?;
    let mut out = vec![];
    for (line_id, month) in d.invoice_node_months(invoice_id)? {
        let (_, line) = match d.node_line(line_id) {
            Ok(x) => x,
            // A removed line: read it from the contract's stored lines is not possible; skip.
            Err(_) => continue,
        };
        let Some(p) = d.node_period(inv.client_id, &month, &line)? else { continue };
        out.push(NodeMonthView {
            month_text: fmt_usage_month(&month),
            line_id,
            snapshot_id: p.snapshot.id,
            taken_text: format!("Counted {} from the client's assets{}", short_local(p.snapshot.taken_at, t), if p.snapshot.checked_in_only { ", only nodes that checked in with the RMM" } else { "" }),
            total: total_text(&p.bills),
            bills: p.bills.into_iter().map(bill_view).collect(),
            counted: by_type(&p.snapshot),
            skipped: p.snapshot.skipped.iter().map(|x| NodeSkipView { name: x.1.clone(), type_name: x.2.clone(), detail: x.4.clone() }).collect(),
            compared_with: p.previous_month.map(|m| format!("Changes since {}", fmt_usage_month(&m))).unwrap_or_else(|| "The first count: nothing earlier to compare with".into()),
            changes: p.changes,
            month,
        });
    }
    Ok(out)
}
