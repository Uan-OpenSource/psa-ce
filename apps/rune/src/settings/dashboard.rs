//! Dashboard: when a ticket counts as stale, whether a parent waits for its children, and when a
//! running timer is flagged.

use super::{Settings, head, locked, may_change, save};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde_json::json;

#[derive(Default)]
pub struct Dashboard {
    days: TextEdit,
    parent_waits: Option<bool>,
    hours: TextEdit,
    /// The two numbers as they were read.
    saved_days: String,
    saved_hours: String,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("stale_days", json!({}), |s: &mut Settings, days: i64| (s.dashboard.days, s.dashboard.saved_days) = (TextEdit::new(days.to_string()), days.to_string())),
        part("parent_waits", json!({}), |s: &mut Settings, on: bool| s.dashboard.parent_waits = Some(on)),
        part("long_timer_hours", json!({}), |s: &mut Settings, hours: i64| (s.dashboard.hours, s.dashboard.saved_hours) = (TextEdit::new(hours.to_string()), hours.to_string())),
    ]
}

/// Anything that is not a whole number goes as 0, so the server answers in its own words.
fn number(text: &str) -> i64 {
    text.trim().parse::<i64>().ok().filter(|n| *n >= 0).unwrap_or(0)
}

fn save_days(s: &mut State) {
    if may_change(s) {
        let days = number(&s.settings.dashboard.days.text);
        save(s, "set_stale_days", json!({ "days": days }), "Saved. The dashboard counts stale tickets with this from now on.");
    }
}

fn save_hours(s: &mut State) {
    if may_change(s) {
        let hours = number(&s.settings.dashboard.hours.text);
        save(s, "set_long_timer_hours", json!({ "hours": hours }), "Saved.");
    }
}

pub fn view(s: &State, p: &Pal) -> El {
    let f = &s.settings.dashboard;
    let change = may_change(s);
    let line = |before: &str, input: El, after: &str| {
        row().gap(8.0).items_center().child(t(before, BODY, p.muted)).child(locked(input.w(70.0), change)).child(t(after, BODY, p.muted))
    };
    let stale = card("Stale tickets", p)
        .child(t("An active ticket with no change (an update, a status, a reply, an assignment) for this many days counts as stale.", BODY, p.muted).wrap())
        .child(line("Stale after", field(&f.days, "stale-days", "Stale after days", "", p, |s: &mut State| &mut s.settings.dashboard.days, save_days), "days without an update")
            .child(locked(button("save-stale", "Save", true, p).h(28.0).label("Save stale days".to_string()).on_press(save_days), change)));
    let waits = f.parent_waits.map(|on| {
        card("Linked tickets", p)
            .child(t("The closing rule for parent and child tickets; the tick saves at once.", BODY, p.muted).wrap())
            .child(locked(checkbox("parent-waits", "A parent waits for its children", "A parent ticket cannot be resolved or closed while any of its child tickets is open", on, p,
                move |s: &mut State| save(s, "set_parent_waits", json!({ "on": !on }), "Saved.")), change))
    });
    let timers = card("Long timers", p)
        .child(t("When a running timer is flagged.", BODY, p.muted).wrap())
        .child(line("Flag a running timer after", field(&f.hours, "long-hours", "Long timer hours", "", p, |s: &mut State| &mut s.settings.dashboard.hours, save_hours), "hours")
            .child(locked(button("save-hours", "Save", false, p).h(28.0).label("Save long timer hours".to_string()).on_press(save_hours), change)));
    col().key("dashboard-settings").w_full().max_w(720.0).gap(10.0)
        .child(head("Dashboard", "What the dashboard counts, and two rules that go with it.", p))
        .child(stale)
        .children(waits)
        .child(timers)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let f = &s.settings.dashboard;
    f.days.text.trim() != f.saved_days || f.hours.text.trim() != f.saved_hours
}
