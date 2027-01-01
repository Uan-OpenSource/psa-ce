//! Time rules: per work type or labour item, a minimum time, rounding, a minimum for a visit and a
//! required note.

use super::{Settings, head, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, empty, field, grid, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Rule {
    id: i64,
    min_minutes: i64,
    round_minutes: i64,
    round_up: bool,
    min_visit_minutes: i64,
    require_note: bool,
}

#[derive(Deserialize)]
pub struct RuleRow {
    rule: Rule,
    kind: String,
    target: String,
}

#[derive(Deserialize)]
pub struct Named {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
pub struct View {
    rules: Vec<RuleRow>,
    work_types: Vec<Named>,
    items: Vec<Named>,
    rounding: Vec<i64>,
}

/// The rule being written.
#[derive(Default)]
struct Draft {
    item: bool,
    target: Option<i64>,
    min: TextEdit,
    round: i64,
    nearest: bool,
    visit: TextEdit,
    note: bool,
}

#[derive(Default)]
pub struct TimeRules {
    view: Option<View>,
    draft: Draft,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("time_rules", json!({}), |s: &mut Settings, v: View| s.time_rules.view = Some(v))]
}

/// Nothing typed is none; anything but a whole number is refused by the server.
fn minutes(edit: &TextEdit) -> i64 {
    let text = edit.text.trim();
    if text.is_empty() { 0 } else { text.parse().unwrap_or(-1) }
}

fn submit(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let d = &s.settings.time_rules.draft;
    let rule = json!({
        "id": 0, "work_type_id": if d.item { None } else { d.target }, "charge_item_id": if d.item { d.target } else { None },
        "min_minutes": minutes(&d.min), "round_minutes": d.round, "round_up": !d.nearest, "min_visit_minutes": minutes(&d.visit), "require_note": d.note,
    });
    s.change("save_time_rule", json!({ "rule": rule }), |s, _: i64| {
        let d = &mut s.settings.time_rules.draft;
        *d = Draft { item: d.item, ..Default::default() };
        s.note = Some("The rule is saved.".to_string());
        reload(s);
    });
}

fn form(s: &State, v: &View, p: &Pal, layer: &mut Vec<El>) -> El {
    let d = &s.settings.time_rules.draft;
    let kinds = vec![("A work type".to_string(), false), ("A labour charge item".to_string(), true)];
    let kind = pick(s, layer, "rule-for", "Rule for", kinds[usize::from(d.item)].0.clone(), kinds.clone(), p, |s, item: bool| {
        let d = &mut s.settings.time_rules.draft;
        (d.item, d.target) = (item, None);
    }).w(180.0);
    let list = if d.item { &v.items } else { &v.work_types };
    let current = list.iter().find(|x| Some(x.id) == d.target).map_or("Choose...", |x| x.name.as_str()).to_string();
    let options = list.iter().map(|x| (x.name.clone(), x.id)).collect();
    let target = pick(s, layer, "rule-target", "Rule target", current, options, p, |s, id: i64| s.settings.time_rules.draft.target = Some(id)).w(220.0);
    let round_name = |r: i64| if r == 0 { "No rounding".to_string() } else { format!("{r} minutes") };
    let options = v.rounding.iter().map(|r| (round_name(*r), *r)).collect();
    let round = pick(s, layer, "round-to", "Round to", round_name(d.round), options, p, |s, r: i64| s.settings.time_rules.draft.round = r).w(130.0);
    let ways = vec![("Up".to_string(), false), ("To the nearest".to_string(), true)];
    let way = pick(s, layer, "rounding-way", "Rounding direction", ways[usize::from(d.nearest)].0.clone(), ways.clone(), p, |s, nearest: bool| s.settings.time_rules.draft.nearest = nearest).w(130.0);
    let min = field(&d.min, "min-time", "Minimum time", "None", p, |s: &mut State| &mut s.settings.time_rules.draft.min, submit).w(80.0);
    let visit = field(&d.visit, "min-visit", "Minimum per visit", "None", p, |s: &mut State| &mut s.settings.time_rules.draft.visit, submit).w(80.0);
    let note = checkbox("note-required", "Note required", "Note required", d.note, p, |s: &mut State| s.settings.time_rules.draft.note = !s.settings.time_rules.draft.note);
    let named = |label: &str, control: El| col().key(format!("f-{label}")).gap(2.0).child(t(label, SMALL, p.muted)).child(control);
    card("Add or change a rule", p)
        .child(t("Saving a rule for a work type or item that already has one changes that rule.", BODY, p.muted))
        .child(row().w_full().gap(10.0).items_end()
            .child(named("Rule for", kind))
            .child(named(if d.item { "Charge item" } else { "Work type" }, target))
            .child(named("Minimum time (min)", min)))
        .child(row().key("row-2").w_full().gap(10.0).items_end()
            .child(named("Round to", round))
            .child(named("Rounding", way))
            .child(named("Minimum per visit (min)", visit))
            .child(note)
            .child(button("save-rule", "Save rule", true, p).h(28.0).on_press(submit)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.time_rules;
    let change = may_change(s);
    let out = col().key("time-rules").w_full().max_w(900.0).gap(10.0).child(head("Time rules",
        "A rule shapes the time logged for a work type or a labour charge item: a minimum time, rounding (up, or to the nearest step), a minimum for a visit (one person's time on one ticket in one day: the first entry of the visit is raised to it) and a required note. They apply to Log time, a timer's Stop and an update with time; the person sees what will be saved before saving, and the entry keeps the minutes actually worked. When an update's time is charged as a labour item, the item's settings win over the work type's. Time already saved is never changed.", p));
    let Some(v) = &page.view else { return out.child(t("Loading…", BODY, p.muted)) };
    let or_none = |n: i64| if n == 0 { "None".to_string() } else { n.to_string() };
    let rows = v.rules.iter().map(|r| {
        let id = r.rule.id;
        let word = |w: String| cut(w, BODY, p.ink);
        let rounding = if r.rule.round_minutes == 0 { "None".to_string() } else { format!("{} {} min", if r.rule.round_up { "Up" } else { "Nearest" }, r.rule.round_minutes) };
        let target = r.target.clone();
        let delete = if change {
            button(format!("delete-rule-{id}"), "Delete", false, p).label(format!("Delete the rule for {target}")).on_press(move |s: &mut State| {
                super::save(s, "delete_time_rule", json!({ "id": id }), format!("The rule for {target} is deleted."));
            })
        } else {
            row()
        };
        let cells = vec![
            word(r.target.clone()),
            word(if r.kind == "work_type" { "Work type" } else { "Charge item" }.to_string()),
            word(or_none(r.rule.min_minutes)),
            word(rounding),
            word(or_none(r.rule.min_visit_minutes)),
            word(if r.rule.require_note { "Yes" } else { "No" }.to_string()),
            delete,
        ];
        (format!("rule-{id}"), cells)
    }).collect();
    let columns = [("For", 0.0), ("Kind", 90.0), ("Minimum time", 90.0), ("Rounding", 110.0), ("Per visit", 70.0), ("Note", 45.0), ("", 60.0)];
    let rules = card("Rules", p)
        .child(t("One rule per work type or labour item.", BODY, p.muted))
        .children(v.rules.is_empty().then(|| empty("No rules yet: time is saved as logged.", p)))
        .children((!v.rules.is_empty()).then(|| grid(&columns, rows, p)));
    // The form above the list, so it stays where it is however many rules there are.
    out.children(change.then(|| form(s, v, p, layer))).child(rules)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let d = &s.settings.time_rules.draft;
    d.target.is_some() || !d.min.text.trim().is_empty() || !d.visit.text.trim().is_empty() || d.note || d.round != 0 || d.nearest
}
