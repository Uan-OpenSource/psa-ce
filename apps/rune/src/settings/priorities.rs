//! Priorities: the company's own list, most urgent first, and the one a ticket opened for a Level
//! alert of each severity gets.

use super::statuses::COLOURS;
use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, field, grid, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

const SEVERITIES: [&str; 4] = ["Information", "Warning", "Critical", "Emergency"];

#[derive(Deserialize, Clone, PartialEq)]
pub struct Priority {
    id: i64,
    name: String,
    colour: String,
    retired: bool,
    builtin: bool,
}

#[derive(Deserialize)]
pub struct Workflow {
    priorities: Vec<Priority>,
}

#[derive(Deserialize)]
pub struct Map {
    ids: [i64; 4],
}

struct Row {
    from: Priority,
    name: TextEdit,
    colour: &'static str,
}

impl Row {
    fn new(p: Priority) -> Row {
        let colour = COLOURS.iter().find(|c| **c == p.colour).copied().unwrap_or("grey");
        Row { name: TextEdit::new(p.name.clone()), colour, from: p }
    }
}

#[derive(Default)]
pub struct Priorities {
    loaded: bool,
    rows: Vec<Row>,
    alerts: Option<[i64; 4]>,
    saved_alerts: Option<[i64; 4]>,
    new: TextEdit,
    /// Unset is pink.
    colour: Option<&'static str>,
    /// Whose targets and place a new one takes; unset is Normal.
    like: Option<i64>,
    /// The one being retired, and what takes its place.
    retiring: Option<(i64, Option<i64>)>,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

impl Priorities {
    fn normal(&self) -> Option<i64> {
        let active = || self.rows.iter().map(|r| &r.from).filter(|x| !x.retired);
        active().find(|x| x.name == "Normal").map(|x| x.id)
    }
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("workflow", json!({}), |s: &mut Settings, v: Workflow| {
            let page = &mut s.priorities;
            page.loaded = true;
            // What was typed on a priority that has not changed stays.
            let mut old = std::mem::take(&mut page.rows);
            page.rows = v.priorities.into_iter().map(|x| match old.iter().position(|r| r.from == x) {
                Some(i) => old.swap_remove(i),
                None => Row::new(x),
            }).collect();
        }),
        part("level_priority_map", json!({}), |s: &mut Settings, v: Map| (s.priorities.alerts, s.priorities.saved_alerts) = (Some(v.ids), Some(v.ids))),
    ]
}

fn act(s: &mut State, cmd: &'static str, args: Value, said: &'static str) {
    s.change(cmd, args, move |s, _: Value| {
        s.settings.priorities.retiring = None;
        s.note = Some(said.to_string());
        reload(s);
    });
}

fn add(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let f = &s.settings.priorities;
    let args = json!({ "input": { "name": f.new.text, "colour": f.colour.unwrap_or("pink") }, "likeId": f.like.or_else(|| f.normal()) });
    s.change("add_priority", args, |s, _: i64| {
        s.settings.priorities.new = TextEdit::default();
        s.note = Some("Priority added.".to_string());
        reload(s);
    });
}

fn colour_pick(s: &State, layer: &mut Vec<El>, id: i64, label: &str, colour: &'static str, p: &Pal) -> El {
    let dot = row().w(10.0).min_w(10.0).h(10.0).radius(5.0).fill(chip_colour(colour, p));
    let options = COLOURS.iter().map(|c| (c.to_string(), *c)).collect();
    let choose = pick(s, layer, format!("colour-{id}"), label, colour.to_string(), options, p, move |s, c: &'static str| {
        let page = &mut s.settings.priorities;
        if id == 0 {
            page.colour = Some(c);
        } else if let Some(r) = page.rows.iter_mut().find(|r| r.from.id == id) {
            r.colour = c;
        }
    });
    row().gap(5.0).items_center().child(dot).child(choose.w(90.0))
}

fn line(s: &State, layer: &mut Vec<El>, i: usize, r: &Row, p: &Pal) -> (String, Vec<El>) {
    let change = may_change(s);
    let count = s.settings.priorities.rows.len();
    let (id, was) = (r.from.id, r.from.name.as_str());
    let name = field(&r.name, format!("priority-name-{id}"), &format!("Name of priority {was}"), "", p, move |s: &mut State| {
        let page = &mut s.settings.priorities;
        match page.rows.iter_mut().find(|r| r.from.id == id) {
            Some(r) => &mut r.name,
            None => &mut page.lost,
        }
    }, |_| {}).w_full();
    let save = button(format!("save-priority-{id}"), "Save", false, p).on_press(move |s: &mut State| {
        let Some(r) = s.settings.priorities.rows.iter().find(|r| r.from.id == id) else { return };
        let args = json!({ "id": id, "input": { "name": r.name.text, "colour": r.colour } });
        act(s, "update_priority", args, "Priority saved.");
    });
    let arrow = |key: String, sign: &str, label: String, delta: i64| {
        button(key, sign, false, p).label(label).on_press(move |s: &mut State| act(s, "move_priority_row", json!({ "id": id, "delta": delta }), "Order changed."))
    };
    let retired = r.from.retired;
    let retire = button(format!("retire-priority-{id}"), if retired { "Restore" } else { "Retire" }, false, p)
        .label(format!("{} {was}", if retired { "Restore" } else { "Retire" }))
        .on_press(move |s: &mut State| {
            if retired {
                act(s, "set_priority_retired", json!({ "id": id, "retired": false, "replacementId": null }), "Priority restored.");
            } else {
                let page = &mut s.settings.priorities;
                page.retiring = if page.retiring.is_some_and(|x| x.0 == id) { None } else { Some((id, None)) };
            }
        });
    let delete = if r.from.builtin {
        row()
    } else {
        locked(button(format!("delete-priority-{id}"), "Delete", false, p).label(format!("Delete {was}"))
            .on_press(move |s: &mut State| act(s, "delete_priority", json!({ "id": id }), "Priority deleted.")), change)
    };
    let changed = r.name.text != r.from.name || r.colour != r.from.colour;
    let cells = vec![
        locked(name, change),
        locked(colour_pick(s, layer, id, &format!("Colour of priority {was}"), r.colour, p), change),
        t(if retired { "Retired" } else { "Active" }, BODY, p.muted),
        locked(save, change && changed),
        locked(arrow(format!("up-{id}"), "↑", format!("Move {was} up"), -1), change && i > 0),
        locked(arrow(format!("down-{id}"), "↓", format!("Move {was} down"), 1), change && i + 1 < count),
        locked(retire, change),
        delete,
    ];
    (format!("priority-{id}"), cells)
}

/// Asked before retiring: what takes its place.
fn retiring(s: &State, layer: &mut Vec<El>, p: &Pal) -> Option<El> {
    let page = &s.settings.priorities;
    let (id, chosen) = page.retiring?;
    let r = page.rows.iter().find(|r| r.from.id == id)?;
    let candidates: Vec<&Priority> = page.rows.iter().map(|r| &r.from).filter(|x| x.id != id && !x.retired).collect();
    let target = chosen.and_then(|c| candidates.iter().find(|x| x.id == c))
        .or_else(|| candidates.iter().find(|x| x.name == "Normal"))
        .or_else(|| candidates.first());
    let target_id = target.map(|x| x.id);
    let current = target.map_or_else(String::new, |x| x.name.clone());
    let options = candidates.iter().map(|x| (x.name.clone(), x.id)).collect();
    let name = r.from.name.clone();
    let replacement = pick(s, layer, "replacement", &format!("Replacement for {name}"), current, options, p, move |s, to: i64| {
        s.settings.priorities.retiring = Some((id, Some(to)));
    }).w(160.0);
    Some(card("Retire a priority", p)
        .child(t(format!("Open tickets, board defaults and templates with {name} move to"), BODY, p.ink).wrap())
        .child(row().gap(8.0).items_center()
            .child(replacement)
            .child(button("confirm-retire", &format!("Retire {name}"), true, p).h(28.0).on_press(move |s: &mut State| {
                act(s, "set_priority_retired", json!({ "id": id, "retired": true, "replacementId": target_id }), "Priority retired.");
            }))
            .child(button("cancel-retire", "Cancel", false, p).h(28.0).on_press(|s: &mut State| s.settings.priorities.retiring = None))))
}

fn alerts(s: &State, layer: &mut Vec<El>, ids: [i64; 4], p: &Pal) -> El {
    let page = &s.settings.priorities;
    let picks: Vec<El> = SEVERITIES.iter().enumerate().map(|(i, severity)| {
        let current = page.rows.iter().find(|r| r.from.id == ids[i]).map_or_else(String::new, |r| r.from.name.clone());
        let options = page.rows.iter().filter(|r| !r.from.retired || r.from.id == ids[i]).map(|r| (r.from.name.clone(), r.from.id)).collect();
        let choose = pick(s, layer, format!("alert-{i}"), &format!("{severity} alerts open with"), current, options, p, move |s, id: i64| {
            if let Some(ids) = &mut s.settings.priorities.alerts {
                ids[i] = id;
            }
        }).w(120.0);
        row().key(format!("severity-{severity}")).gap(5.0).items_center().child(t(*severity, BODY, p.ink)).child(choose)
    }).collect();
    card("Level alerts", p)
        .child(t("The priority a ticket opened for a Level alert of each severity gets.", BODY, p.muted))
        .child(row().key("severities").w_full().gap(14.0).flex_wrap().children(picks))
        .child(row().key("save-alerts-row").child(button("save-alerts", "Save alert priorities", false, p).on_press(|s: &mut State| {
            let Some(ids) = s.settings.priorities.alerts else { return };
            act(s, "set_level_priority_map", json!({ "map": { "ids": ids } }), "Level alert priorities saved.");
        })))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.priorities;
    let change = may_change(s);
    let out = col().key("priorities").w_full().max_w(860.0).gap(10.0).child(head("Priorities",
        "The most urgent priority is first. The order ranks the queue and the Priority sort, and an automation rule that says \"priority at least High\" means High and everything above it. Each priority has its own response and resolution targets in every SLA policy (Settings, SLA policies): a new priority starts with the targets of the one you pick below. Retiring a priority that open tickets, a board or a template use moves them to the priority you choose; finished tickets keep theirs.", p));
    if !page.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let rows = page.rows.iter().enumerate().map(|(i, r)| line(s, layer, i, r, p)).collect();
    let columns = [("Priority", 0.0), ("Colour", 110.0), ("State", 60.0), ("", 50.0), ("", 30.0), ("", 30.0), ("", 70.0), ("", 62.0)];
    let table = card("Priorities", p).child(t("Each row saves on its own.", BODY, p.muted)).child(grid(&columns, rows, p));
    let like = page.like.or_else(|| page.normal());
    let current = page.rows.iter().find(|r| Some(r.from.id) == like).map_or_else(String::new, |r| r.from.name.clone());
    let options = page.rows.iter().filter(|r| !r.from.retired).map(|r| (r.from.name.clone(), r.from.id)).collect();
    let like = pick(s, layer, "like", "New priority is like", current, options, p, |s, id: i64| s.settings.priorities.like = Some(id)).w(120.0);
    let adding = card("Add priority", p).child(row().w_full().gap(8.0).items_center()
        .child(field(&page.new, "new-priority", "New priority name", "Name", p, |s: &mut State| &mut s.settings.priorities.new, add).w(220.0))
        .child(colour_pick(s, layer, 0, "New priority colour", page.colour.unwrap_or("pink"), p))
        .child(t("Targets and place like", BODY, p.muted))
        .child(like)
        .child(button("add-priority", "Add priority", false, p).h(28.0).on_press(add)));
    let level = page.alerts.map(|ids| locked(alerts(s, layer, ids, p), change));
    out.child(table).children(retiring(s, layer, p)).child(locked(adding, change)).children(level)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.priorities;
    page.rows.iter().any(|r| r.name.text != r.from.name || r.colour != r.from.colour) || !page.new.text.trim().is_empty() || page.alerts != page.saved_alerts
}
