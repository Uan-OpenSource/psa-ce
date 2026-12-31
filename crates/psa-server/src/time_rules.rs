//! Labour-type time requirements (#84), the server's commands: the rules, saving them, and the
//! preview shown before time is saved.

use super::*;

#[derive(Serialize)]
pub(crate) struct TimeRuleRow {
    rule: TimeRule,
    /// "work_type" or "charge_item".
    kind: String,
    /// The work type's or the charge item's name.
    target: String,
}

#[derive(Serialize)]
pub(crate) struct TimeRulesView {
    rules: Vec<TimeRuleRow>,
    /// Work types that have no rule yet (active ones).
    work_types: Vec<NamedRef>,
    /// Labour items charged by the hour that have no rule yet.
    items: Vec<NamedRef>,
    rounding: Vec<i64>,
}

pub(crate) fn time_rules(s: &Ctx) -> R<TimeRulesView> {
    let d = s.desk()?;
    let rules = d.time_rules()?;
    let types = d.work_types()?;
    let items = d.charge_items()?;
    let rows = rules
        .iter()
        .map(|r| {
            let (kind, target) = match (r.work_type_id, r.charge_item_id) {
                (Some(w), _) => ("work_type", types.iter().find(|t| t.id == w).map(|t| t.name.clone()).unwrap_or_default()),
                (_, Some(i)) => ("charge_item", items.iter().find(|t| t.id == i).map(|t| t.name.clone()).unwrap_or_default()),
                _ => ("", String::new()),
            };
            TimeRuleRow { rule: r.clone(), kind: kind.into(), target }
        })
        .collect();
    Ok(TimeRulesView {
        rules: rows,
        work_types: types.iter().filter(|t| !t.retired && !rules.iter().any(|r| r.work_type_id == Some(t.id))).map(|t| NamedRef { id: t.id, name: t.name.clone() }).collect(),
        items: items.iter().filter(|i| !i.retired && i.unit == ChargeUnit::Hour && !rules.iter().any(|r| r.charge_item_id == Some(i.id))).map(|i| NamedRef { id: i.id, name: i.name.clone() }).collect(),
        rounding: TIME_ROUND_CHOICES.to_vec(),
    })
}

pub(crate) fn save_time_rule(s: &Ctx, rule: TimeRule) -> R<Id> {
    s.desk()?.save_time_rule(&rule)
}

pub(crate) fn delete_time_rule(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.delete_time_rule(id)
}

/// What the rules would make of this time, before it is saved. `minutes` None: the person's
/// running timer, as if stopped now.
pub(crate) fn time_preview(s: &Ctx, ticket_id: Id, minutes: Option<i64>, work_type_id: Option<Id>, charge_item_id: Option<Id>, note: String) -> R<TimePreview> {
    let tech = s.user_id()?;
    s.desk()?.time_preview(ticket_id, tech, minutes, work_type_id, charge_item_id, &note, now())
}
