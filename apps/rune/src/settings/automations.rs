//! Automations: rules of when, if and then, in running order, with a run log that says why each
//! fired or did not, and a dry run against recent tickets. The server runs the rules; this page
//! only edits them.

use super::{Settings, head, labelled, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, empty, field, grid, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

mod editor;

#[derive(Deserialize, Clone)]
pub struct Choice {
    key: String,
    label: String,
}

#[derive(Deserialize)]
pub struct FieldChoice {
    key: String,
    label: String,
    ops: Vec<Choice>,
    values: String,
}

#[derive(Deserialize)]
pub struct ChargeChoice {
    key: String,
    label: String,
    hourly: bool,
}

#[derive(Deserialize, Clone)]
pub struct Pair {
    #[serde(default)]
    field: String,
    #[serde(default)]
    op: String,
    #[serde(default)]
    kind: String,
    value: String,
}

#[derive(Deserialize, Clone)]
pub struct Rule {
    id: i64,
    name: String,
    enabled: bool,
    trigger: String,
    board_id: Option<i64>,
    position: i64,
    stop_after: bool,
    conditions: Vec<Pair>,
    actions: Vec<Pair>,
}

#[derive(Deserialize)]
pub struct RuleView {
    rule: Rule,
    trigger_label: String,
    board_name: String,
    when_text: String,
    then_text: String,
    last_ran: String,
    ran: i64,
}

#[derive(Deserialize)]
pub struct View {
    rules: Vec<RuleView>,
    triggers: Vec<Choice>,
    fields: Vec<FieldChoice>,
    actions: Vec<Choice>,
    boards: Vec<Choice>,
    clients: Vec<Choice>,
    techs: Vec<Choice>,
    priorities: Vec<Choice>,
    statuses: Vec<Choice>,
    email_templates: Vec<Choice>,
    canned: Vec<Choice>,
    charge_items: Vec<ChargeChoice>,
    max_depth: i64,
    keep_days: i64,
}

#[derive(Deserialize)]
pub struct Logged {
    id: i64,
    at: String,
    rule: String,
    ticket_ref: String,
    outcome_label: String,
    why: String,
    done: String,
    facts: String,
    caught_up: bool,
}

#[derive(Deserialize)]
pub struct Dry {
    ticket_ref: String,
    title: String,
    fires: bool,
    why: String,
    would: Vec<String>,
}

#[derive(Default)]
pub struct Automations {
    view: Option<View>,
    log: Vec<Logged>,
    log_rule: Option<i64>,
    edit: Option<editor::Edit>,
    dry: Option<Vec<Dry>>,
    keep: TextEdit,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("automations", json!({}), |s: &mut Settings, v: View| {
            s.automations.keep = TextEdit::new(v.keep_days.to_string());
            s.automations.view = Some(v);
        }),
        part("automation_log", json!({ "ruleId": null }), |s: &mut Settings, v: Vec<Logged>| s.automations.log = v),
    ]
}

/// Reads the rules and the log again. The log keeps to the rule it was narrowed to.
fn refresh(s: &mut State) {
    let id = s.settings.automations.log_rule;
    reload(s);
    if id.is_some() {
        read_log(s, id);
    }
}

fn read_log(s: &mut State, rule: Option<i64>) {
    s.settings.automations.log_rule = rule;
    // Asked after anything `refresh` asked, so this answer is the one left.
    s.ask("automation_log", json!({ "ruleId": rule }), |s, v: Vec<Logged>| s.settings.automations.log = v);
}

fn act(s: &mut State, cmd: &'static str, args: Value, said: impl Into<String>) {
    let said = said.into();
    s.change(cmd, args, move |s, _: Value| {
        s.note = Some(said);
        refresh(s);
    });
}

fn save_keep(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let days: i64 = s.settings.automations.keep.text.trim().parse().unwrap_or(0);
    act(s, "save_automation_settings", json!({ "keepDays": days }), "Log window saved.");
}

fn rules_card(s: &State, v: &View, p: &Pal) -> El {
    let change = may_change(s);
    let count = v.rules.len();
    let rows = v.rules.iter().enumerate().map(|(i, r)| {
        let (id, name, on) = (r.rule.id, r.rule.name.clone(), r.rule.enabled);
        let said = format!("{name} is {}.", if on { "off" } else { "on" });
        let toggle = checkbox(format!("rule-on-{id}"), &format!("Switch {name} on"), "", on, p, move |s: &mut State| {
            act(s, "set_automation_enabled", json!({ "id": id, "enabled": !on }), said.clone());
        });
        let title = col().w_full().child(t(name.clone(), STRONG, p.ink).wrap()).child(t(r.board_name.clone(), BODY, p.muted).wrap());
        let ran = col().w_full().child(t(r.last_ran.clone(), BODY, p.ink).wrap()).child(t(format!("{} runs", r.ran), BODY, p.muted));
        let arrow = |key: &str, sign: &str, label: String, earlier: bool| {
            button(format!("{key}-{id}"), sign, false, p).label(label).on_press(move |s: &mut State| act(s, "move_automation", json!({ "id": id, "earlier": earlier }), "Moved."))
        };
        let edit = button(format!("edit-rule-{id}"), "Edit", false, p).label(format!("Edit {name}")).on_press(move |s: &mut State| {
            let lost = s.settings.automations.edit.as_ref().is_some_and(editor::Edit::changed);
            crate::leave::swap(s, lost, move |s| editor::open(s, Some(id)));
        });
        let gone = format!("{name} deleted; its log lines stay.");
        let delete = button(format!("delete-rule-{id}"), "Delete", false, p).label(format!("Delete {name}")).on_press(move |s: &mut State| {
            if s.settings.automations.log_rule == Some(id) {
                s.settings.automations.log_rule = None;
            }
            act(s, "delete_automation", json!({ "id": id }), gone.clone());
        });
        let log = button(format!("log-rule-{id}"), "Log", false, p).label(format!("Log of {name}")).on_press(move |s: &mut State| read_log(s, Some(id)));
        let mut buttons = row().gap(3.0).justify_end().w_full();
        if change {
            buttons = buttons.child(locked(arrow("up", "↑", format!("Move {name} earlier"), true), i > 0))
                .child(locked(arrow("down", "↓", format!("Move {name} later"), false), i + 1 < count))
                .child(edit).child(delete);
        }
        let words = |w: &str| t(w.to_string(), BODY, p.ink).wrap();
        (format!("rule-{id}"), vec![locked(toggle, change), title, words(&r.trigger_label), words(&r.when_text), words(&r.then_text), ran, buttons.child(log)])
    }).collect();
    let columns = [("On", 24.0), ("Rule", 130.0), ("When", 100.0), ("If", 0.0), ("Then", 0.0), ("Last ran", 90.0), ("", 210.0)];
    card("Rules", p)
        .child(t("Run in this order, from the top.", BODY, p.muted))
        .child(grid(&columns, rows, p))
        .children(v.rules.is_empty().then(|| empty("No rules yet.", p)))
        .children((change && s.settings.automations.edit.is_none()).then(|| {
            row().key("new-rule-row").child(button("new-rule", "New rule", true, p).h(28.0).on_press(|s: &mut State| editor::open(s, None)))
        }))
}

fn log_card(s: &State, v: &View, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.automations;
    let change = may_change(s);
    let current = v.rules.iter().find(|r| Some(r.rule.id) == page.log_rule).map_or("Every rule", |r| r.rule.name.as_str()).to_string();
    let options = std::iter::once(("Every rule".to_string(), None)).chain(v.rules.iter().map(|r| (r.rule.name.clone(), Some(r.rule.id)))).collect();
    let which = pick(s, layer, "log-rule", "Log rule", current, options, p, read_log).w(220.0);
    let keep = field(&page.keep, "keep-days", "Days to keep the log", "", p, |s: &mut State| &mut s.settings.automations.keep, save_keep).w(70.0);
    let changed = page.keep.text.trim() != v.keep_days.to_string();
    let top = row().key("log-top").w_full().gap(8.0).items_center()
        .child(button("refresh-log", "Refresh", false, p).h(28.0).on_press(|s: &mut State| refresh(s)))
        .child(which)
        .child(t("Keep the log for", BODY, p.ink))
        .child(locked(keep, change))
        .child(t("days", BODY, p.ink))
        .children((change && changed).then(|| button("save-keep", "Save log window", false, p).h(28.0).on_press(save_keep)));
    let rows = page.log.iter().map(|l| {
        let word = |w: &str| t(w.to_string(), BODY, p.ink).wrap();
        let mut detail = if l.done.is_empty() { l.why.clone() } else { format!("{} ({})", l.done, l.why) };
        if l.caught_up {
            detail = format!("Caught up: {detail}");
        }
        let detail = col().w_full().child(t(detail, BODY, p.muted).wrap())
            .children((!l.facts.is_empty()).then(|| t(format!("Ticket then: {}", l.facts), BODY, p.muted).wrap()));
        (format!("log-{}", l.id), vec![word(&l.at), word(&l.rule), word(&l.ticket_ref), word(&l.outcome_label), detail])
    }).collect();
    card("Run log", p)
        .child(t("What each rule did, and why.", BODY, p.muted))
        .child(top)
        .children(page.log.is_empty().then(|| empty("Nothing has run yet.", p)))
        .children((!page.log.is_empty()).then(|| grid(&[("", 130.0), ("", 160.0), ("", 90.0), ("", 90.0), ("", 0.0)], rows, p)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.automations;
    let out = col().key("automations").w_full().gap(10.0);
    let Some(v) = &page.view else { return out.child(head("Automations", "", p)).child(t("Loading…", BODY, p.muted)) };
    let out = out.child(head("Automations", format!("Rules run on the server when something happens to a ticket (or an invoice goes overdue), in the order below (rules for one board and for every board together). A rule's own action never makes it run again, and a chain of rules stops {} deep. Switch a new rule on after a dry run.", v.max_depth), p));
    let editing = page.edit.as_ref().map(|e| editor::view(s, v, e, p, layer));
    out.child(rules_card(s, v, p)).children(editing).child(log_card(s, v, p, layer))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.automations;
    let keep = page.view.as_ref().is_some_and(|v| page.keep.text.trim() != v.keep_days.to_string());
    keep || page.edit.as_ref().is_some_and(editor::Edit::changed)
}
