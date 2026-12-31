//! Above the calendar: which view and day, whose, their working hours, and where the unscheduled
//! tickets are.

use super::{LAYOUTS, Mode, choose_layout, dates, form, go, load, tech};
use crate::State;
use crate::files::{self, After};
use crate::theme::*;
use crate::widgets::pick;
use rune::{El, col, row};
use serde_json::{Value, json};

/// The three rows: the drawer starts under them.
pub const HEIGHT: f32 = 106.0;

fn views(s: &State, p: &Pal) -> El {
    let choice = |key: &'static str, mode: Mode, label: &str| button(key, label, s.schedule.mode == mode, p).on_press(move |s: &mut State| go(s, |page| page.mode = mode));
    row().key("views").gap(4.0).child(choice("view-people", Mode::People, "People")).child(choice("view-day", Mode::Day, "Day")).child(choice("view-week", Mode::Week, "Week"))
}

fn days(s: &State, p: &Pal) -> El {
    let step = |key: &'static str, label: &str, name: &str, way: i64| {
        button(key, label, false, p).label(name.to_string()).on_press(move |s: &mut State| {
            go(s, |page| page.date = dates::add_days(&page.date, way * page.mode.days()));
        })
    };
    row().key("days").gap(4.0)
        .child(button("today", "Today", false, p).on_press(|s: &mut State| {
            let today = s.schedule.view.today.clone();
            go(s, |page| page.date = today);
        }))
        .child(step("earlier", "‹", "Earlier", -1))
        .child(step("later", "›", "Later", 1))
        // A day chosen on the calendar is the day shown.
        .child(crate::picker::button_for("sch-date", &s.schedule.date, "", p, |s| &mut s.schedule.jump, |s| {
            let day = s.schedule.jump.text.clone();
            go(s, |page| page.date = day);
        }))
}

/// The day shown, or the first and last of the week.
fn span(labels: &[String]) -> String {
    match labels {
        [] => String::new(),
        [one] => one.clone(),
        [first, .., last] => format!("{first} – {last}"),
    }
}

fn whose(s: &State, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let v = &s.schedule.view;
    if s.schedule.mode == Mode::People {
        return vec![];
    }
    let name = v.people.iter().find(|t| t.id == tech(s)).map(|t| t.name.clone()).unwrap_or_default();
    let people = v.people.iter().map(|t| (t.name.clone(), t.id)).collect();
    let mut out = vec![pick(s, layer, "sched-tech", "Schedule of", name, people, p, |s, id| go(s, |page| page.tech = Some(id))).w(170.0)];
    let Some(column) = v.techs.iter().find(|c| c.id == tech(s)) else { return out };
    out.push(t("Works to", BODY, p.muted).key("works-to"));
    if s.me.as_ref().is_some_and(|m| m.can("schedule.edit")) {
        let default = "The default business hours";
        let chosen = column.calendar_id.map_or_else(|| default.to_string(), |_| column.calendar.clone());
        let mut options = vec![(default.to_string(), None)];
        options.extend(v.calendars.iter().map(|c| (c.label.clone(), c.value.parse::<i64>().ok())));
        out.push(pick(s, layer, "sched-hours", "Working hours", chosen, options, p, set_hours).w(230.0));
    } else {
        out.push(t(column.calendar.clone(), BODY, p.ink).key("calendar-name"));
    }
    out
}

fn set_hours(s: &mut State, calendar: Option<i64>) {
    let id = tech(s);
    let name = s.schedule.view.people.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_default();
    s.error = None;
    s.ask("set_tech_calendar", json!({ "techId": id, "calendarId": calendar }), move |s, _: Value| {
        s.note = Some(format!("{name}'s working hours saved."));
        load(s);
    });
}

/// The shown person's bookings as an iCal file, in Exports.
fn export(s: &State, p: &Pal) -> Option<El> {
    if s.schedule.mode == Mode::People {
        return None;
    }
    let person = s.schedule.view.techs.iter().find(|c| c.id == tech(s))?.id;
    Some(button("export-ical", "Export iCal", false, p).help("Saved read-only, to import into a calendar app").on_press(move |s: &mut State| {
        s.note = None;
        files::save(s, "export_schedule_ics", json!({ "techId": person }), "schedule", After::Nothing);
    }))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let v = &s.schedule.view;
    let shown = !s.schedule.hidden;
    let top = row().key("tools").w_full().h(44.0).min_h(44.0).px(12.0).gap(12.0).items_center()
        .child(t("Schedule", TITLE, p.ink))
        .child(views(s, p))
        .child(days(s, p))
        .child(row().key("span").w(0.0).grow(1.0).shrink().child(cut(span(&v.day_labels), STRONG, p.ink)))
        .children(export(s, p))
        .children(s.me.as_ref().is_some_and(|m| m.can("schedule.create")).then(|| {
            button("new-entry", "New entry", true, p).on_press(|s: &mut State| {
                let date = s.schedule.date.clone();
                form::new(s, date, 9 * 60, String::new());
            })
        }));
    let toggle = button("show-unscheduled", &format!("Unscheduled {}", v.unscheduled.len()), false, p)
        .on_press(move |s: &mut State| s.schedule.hidden = shown);
    let layouts = row().key("layouts").gap(4.0).children(LAYOUTS.iter().map(|&(layout, key, label)| {
        button(format!("layout-{key}"), label, s.schedule.layout == layout, p).on_press(move |s: &mut State| choose_layout(s, layout))
    }));
    let second = row().key("tools-2").w_full().h(36.0).min_h(36.0).px(12.0).gap(8.0).items_center()
        .children(whose(s, p, layer))
        .child(row().key("gap").grow(1.0))
        .child(toggle)
        .child(layouts);
    // What was done or refused has a row of its own, so the calendar never moves under a drag.
    let said = s.error.as_deref().filter(|_| s.schedule.form.is_none()).map(|e| cut(e, STRONG, p.bad)).or_else(|| s.note.as_deref().map(|n| cut(n, BODY, p.accent)));
    let third = row().key("said").w_full().h(26.0).min_h(26.0).px(12.0).items_center().children(said)
        .children(files::saved(s, "schedule", p).filter(|_| s.error.is_none() && s.note.is_none()));
    col().key("toolbar").w_full().child(top).child(second).child(third)
}
