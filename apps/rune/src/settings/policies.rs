//! SLA policies: response and resolution targets per priority, counted in a calendar; which one is
//! the company's default; and the statuses the clock pauses in.

use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, grid, pick};
use crate::State;
use rune::{Cursor, El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Policy {
    id: i64,
    name: String,
    calendar_id: i64,
    retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct Target {
    priority_id: i64,
    priority_name: String,
    response: String,
    resolution: String,
}

#[derive(Deserialize, Clone)]
pub struct PolicyView {
    policy: Policy,
    targets: Vec<Target>,
    calendar_name: String,
    boards: Vec<String>,
}

#[derive(Deserialize)]
pub struct View {
    policies: Vec<PolicyView>,
    default_id: i64,
}

#[derive(Deserialize)]
pub struct Calendar {
    id: i64,
    name: String,
    retired: bool,
}

#[derive(Deserialize)]
pub struct CalendarRow {
    calendar: Calendar,
}

#[derive(Deserialize, Clone)]
pub struct Pause {
    status: String,
    label: String,
    pauses: bool,
}

struct TargetEdit {
    priority_id: i64,
    priority: String,
    response: TextEdit,
    resolution: TextEdit,
}

struct Form {
    id: Option<i64>,
    name: TextEdit,
    calendar: i64,
    targets: Vec<TargetEdit>,
}

impl Form {
    fn of(v: &PolicyView) -> Form {
        let targets = v.targets.iter().map(|x| TargetEdit { priority_id: x.priority_id, priority: x.priority_name.clone(), response: TextEdit::new(x.response.clone()), resolution: TextEdit::new(x.resolution.clone()) }).collect();
        Form { id: Some(v.policy.id), name: TextEdit::new(v.policy.name.clone()), calendar: v.policy.calendar_id, targets }
    }
}

#[derive(Default)]
pub struct Policies {
    view: Option<View>,
    calendars: Vec<CalendarRow>,
    pauses: Vec<Pause>,
    selected: Option<i64>,
    form: Option<Form>,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("sla_policies", json!({}), |s: &mut Settings, v: View| {
            let page = &mut s.policies;
            let chosen = v.policies.iter().find(|x| Some(x.policy.id) == page.selected).or_else(|| v.policies.first());
            if let Some(x) = chosen {
                page.selected = Some(x.policy.id);
                page.form = Some(Form::of(x));
            }
            page.view = Some(v);
        }),
        part("calendars", json!({}), |s: &mut Settings, v: Vec<CalendarRow>| s.policies.calendars = v),
        part("sla_pause", json!({}), |s: &mut Settings, v: Vec<Pause>| s.policies.pauses = v),
    ]
}

fn choose(s: &mut State, id: i64) {
    s.error = None;
    s.note = None;
    let page = &mut s.settings.policies;
    let Some(v) = page.view.iter().flat_map(|v| &v.policies).find(|v| v.policy.id == id) else { return };
    page.form = Some(Form::of(v));
    page.selected = Some(id);
}

fn press(s: &mut State, id: i64) {
    let lost = unsaved(s);
    crate::leave::swap(s, lost, move |s| choose(s, id));
}

fn save(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let Some(f) = &s.settings.policies.form else { return };
    let targets: Vec<Value> = f.targets.iter().map(|x| json!({ "priority_id": x.priority_id, "priority_name": x.priority, "response": x.response.text, "resolution": x.resolution.text })).collect();
    let said = if f.id.is_none() { "Policy added." } else { "Policy saved; open tickets' deadlines moved." };
    let args = json!({ "form": { "id": f.id, "name": f.name.text, "calendar_id": f.calendar, "targets": targets } });
    s.change("save_policy", args, move |s, id: i64| {
        s.settings.policies.selected = Some(id);
        s.note = Some(said.to_string());
        reload(s);
    });
}

/// A tick on the pause list saves the whole list at once.
fn toggle_pause(s: &mut State, i: usize) {
    if s.saving {
        return;
    }
    let pauses = &mut s.settings.policies.pauses;
    let Some(x) = pauses.get_mut(i) else { return };
    x.pauses = !x.pauses;
    let statuses: Vec<String> = pauses.iter().filter(|x| x.pauses).map(|x| x.status.clone()).collect();
    s.change("set_sla_pause", json!({ "statuses": statuses }), |s, said: String| {
        s.note = Some(said);
        reload(s);
    });
}

fn input(edit: &TextEdit, key: String, label: &str, p: &Pal, at: impl Fn(&mut Form) -> Option<&mut TextEdit> + 'static) -> El {
    field(edit, key, label, "", p, move |s: &mut State| {
        let page = &mut s.settings.policies;
        match page.form.as_mut().and_then(&at) {
            Some(edit) => edit,
            None => &mut page.lost,
        }
    }, |_| {})
}

fn pausing(s: &State, p: &Pal) -> El {
    let change = may_change(s);
    let boxes: Vec<El> = s.settings.policies.pauses.iter().enumerate().map(|(i, x)| {
        locked(checkbox(format!("pause-{i}"), &format!("Pause in {}", x.label), &x.label, x.pauses, p, move |s: &mut State| toggle_pause(s, i)), change)
    }).collect();
    card("Pausing the clock", p)
        .child(t("The ticks save at once.", BODY, p.muted))
        .child(row().key("pauses").w_full().gap(14.0).flex_wrap().children(boxes))
        .child(t("New always runs; Resolved and Closed stop it; waiting on the client's reply pauses it. Statuses you added pause the clock or not in Settings, Statuses.", BODY, p.muted).wrap())
}

fn list_card(s: &State, v: &View, p: &Pal) -> El {
    let page = &s.settings.policies;
    let change = may_change(s);
    let rows = v.policies.iter().map(|x| {
        let id = x.policy.id;
        let on = page.form.as_ref().is_some_and(|f| f.id == Some(id));
        let ink = if x.policy.retired { p.muted } else { p.ink };
        let word = |w: &str| cut(w.to_string(), if on { STRONG } else { BODY }, ink);
        let shown = if id == v.default_id { format!("{} (default)", x.policy.name) } else { x.policy.name.clone() };
        let name = row().key("open").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Policy {}", x.policy.name))
            .child(cut(shown, STRONG, p.accent))
            .on_press(move |s: &mut State| press(s, id));
        (format!("policy-{id}"), vec![name, word(&x.calendar_name), word(&x.boards.join(", ")), word(if x.policy.retired { "Retired" } else { "Active" })])
    }).collect();
    let copy = button("copy-policy", "New policy from this one", false, p).on_press(|s: &mut State| {
        if let Some(f) = &mut s.settings.policies.form {
            f.id = None;
            f.name = TextEdit::new(format!("{} (copy)", f.name.text));
            s.error = None;
            s.note = Some("New policy: change it and press Add policy.".to_string());
        }
    });
    card("Policies", p)
        .child(grid(&[("Policy", 0.0), ("Calendar", 90.0), ("Boards", 90.0), ("State", 50.0)], rows, p))
        .child(row().key("copy-row").child(locked(copy, change)))
}

fn editor(s: &State, v: &View, f: &Form, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.policies;
    let change = may_change(s);
    let current = page.calendars.iter().find(|c| c.calendar.id == f.calendar).map_or_else(String::new, |c| c.calendar.name.clone());
    let options = page.calendars.iter().filter(|c| !c.calendar.retired || c.calendar.id == f.calendar).map(|c| (c.calendar.name.clone(), c.calendar.id)).collect();
    let calendar = pick(s, layer, "policy-calendar", "Policy calendar", current, options, p, |s, id: i64| {
        if let Some(f) = &mut s.settings.policies.form {
            f.calendar = id;
        }
    }).w(260.0);
    let retire = v.policies.iter().find(|x| Some(x.policy.id) == f.id).map(|x| {
        let (id, retired) = (x.policy.id, x.policy.retired);
        button("retire-policy", if retired { "Restore policy" } else { "Retire policy" }, false, p).h(28.0).on_press(move |s: &mut State| {
            super::save(s, "set_policy_retired", json!({ "id": id, "retired": !retired }), if retired { "Policy restored." } else { "Policy retired." });
        })
    });
    let rows = f.targets.iter().enumerate().map(|(i, x)| {
        let response = input(&x.response, format!("response-{i}"), &format!("{} response", x.priority), p, move |f| f.targets.get_mut(i).map(|t| &mut t.response)).w(90.0);
        let resolution = input(&x.resolution, format!("resolution-{i}"), &format!("{} resolution", x.priority), p, move |f| f.targets.get_mut(i).map(|t| &mut t.resolution)).w(90.0);
        (format!("target-{}", x.priority_id), vec![t(x.priority.clone(), BODY, p.ink), locked(response, change), locked(resolution, change)])
    }).collect();
    card("Policy", p)
        .child(locked(input(&f.name, "policy-name".to_string(), "Policy name", p, |f| Some(&mut f.name)).w(260.0), change))
        .child(locked(calendar, change))
        .child(row().key("top-buttons").gap(8.0)
            .child(locked(button("save-policy", if f.id.is_none() { "Add policy" } else { "Save policy" }, true, p).h(28.0).on_press(save), change))
            .children(retire.map(|b| locked(b, change))))
        .child(grid(&[("Priority", 0.0), ("First response within", 130.0), ("Resolved within", 110.0)], rows, p))
        .child(t("Business time in the policy's calendar: 45m, 4h, 2h 30m, 3d (a day is 24 business hours, so on office hours use hours).", BODY, p.muted).wrap())
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.policies;
    let change = may_change(s);
    let out = col().key("policies").w_full().gap(10.0).child(head("SLA policies",
        "A policy sets how soon the first response and the resolution are due for each priority, counted in its calendar's business hours. A ticket uses its board's policy, else the company default (contracts come later). Changing a policy moves the deadlines of open tickets.", p));
    let Some(v) = &page.view else { return out.child(t("Loading…", BODY, p.muted)) };
    let current = v.policies.iter().find(|x| x.policy.id == v.default_id).map_or_else(String::new, |x| x.policy.name.clone());
    let options = v.policies.iter().filter(|x| !x.policy.retired || x.policy.id == v.default_id).map(|x| (x.policy.name.clone(), x.policy.id)).collect();
    let default = pick(s, layer, "default-policy", "Default SLA policy", current, options, p, |s, id: i64| {
        super::save(s, "set_default_policy", json!({ "id": id }), "Default policy set; open tickets' deadlines moved.");
    }).w(260.0);
    let left = col().key("list").w(380.0).min_w(380.0).child(list_card(s, v, p));
    let right = page.form.as_ref().map(|f| col().key("editor").w(0.0).grow(1.0).shrink().child(editor(s, v, f, p, layer)));
    out.child(pausing(s, p))
        .child(row().key("default-row").gap(8.0).items_center().child(t("Company default", BODY, p.muted)).child(locked(default, change)))
        .child(row().key("policies-row").w_full().gap(12.0).items_start().child(left).children(right))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.policies;
    let Some(f) = &page.form else { return false };
    let stored = page.view.iter().flat_map(|v| &v.policies).find(|v| Some(v.policy.id) == f.id);
    let typed = |f: &Form| (f.name.text.clone(), f.calendar, f.targets.iter().map(|t| (t.response.text.clone(), t.resolution.text.clone())).collect::<Vec<_>>());
    // A new one not yet added is unsaved as it stands.
    stored.is_none_or(|v| typed(&Form::of(v)) != typed(f))
}
