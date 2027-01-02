//! Business hours: calendars with working hours per weekday, a time zone and holidays, and a way
//! to try one before saving it.

use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, empty, field, grid};
use crate::State;
use rune::{Cursor, El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

#[derive(Deserialize, Clone)]
pub struct Calendar {
    id: i64,
    name: String,
    time_zone: String,
    holidays: Vec<String>,
    retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct Day {
    open: bool,
    start: String,
    end: String,
}

#[derive(Deserialize, Clone)]
pub struct View {
    calendar: Calendar,
    days: Vec<Day>,
    weekly: String,
}

struct DayEdit {
    open: bool,
    start: TextEdit,
    end: TextEdit,
}

/// The calendar as being changed. No id is one not yet added.
struct Form {
    id: Option<i64>,
    name: TextEdit,
    zone: TextEdit,
    days: Vec<DayEdit>,
    holidays: Vec<String>,
}

impl Form {
    fn of(v: &View) -> Form {
        Form {
            id: Some(v.calendar.id),
            name: TextEdit::new(v.calendar.name.clone()),
            zone: TextEdit::new(v.calendar.time_zone.clone()),
            days: v.days.iter().map(|d| DayEdit { open: d.open, start: TextEdit::new(d.start.clone()), end: TextEdit::new(d.end.clone()) }).collect(),
            holidays: v.calendar.holidays.clone(),
        }
    }

    fn json(&self) -> Value {
        let days: Vec<Value> = self.days.iter().map(|d| json!({ "open": d.open, "start": d.start.text, "end": d.end.text })).collect();
        json!({ "id": self.id, "name": self.name.text, "time_zone": self.zone.text, "days": days, "holidays": self.holidays })
    }
}

#[derive(Default)]
pub struct Calendars {
    list: Option<Vec<View>>,
    selected: Option<i64>,
    form: Option<Form>,
    holiday: TextEdit,
    from: TextEdit,
    to: TextEdit,
    counted: Option<String>,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("calendars", json!({}), |s: &mut Settings, list: Vec<View>| {
        let page = &mut s.calendars;
        let chosen = list.iter().find(|v| Some(v.calendar.id) == page.selected).or_else(|| list.first());
        if let Some(v) = chosen {
            page.selected = Some(v.calendar.id);
            page.form = Some(Form::of(v));
        }
        page.list = Some(list);
    })]
}

fn choose(s: &mut State, id: i64) {
    s.error = None;
    s.note = None;
    let page = &mut s.settings.calendars;
    let Some(v) = page.list.iter().flatten().find(|v| v.calendar.id == id) else { return };
    page.form = Some(Form::of(v));
    page.selected = Some(id);
    page.counted = None;
}

/// The form differs from what is stored; a calendar not yet added always does.
fn changed(s: &State) -> bool {
    let page = &s.settings.calendars;
    page.form.as_ref().is_some_and(|f| page.list.iter().flatten().find(|v| Some(v.calendar.id) == f.id).is_none_or(|v| Form::of(v).json() != f.json()))
}

fn press(s: &mut State, id: i64) {
    let lost = changed(s);
    crate::leave::swap(s, lost, move |s| choose(s, id));
}

fn save(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let Some(f) = &s.settings.calendars.form else { return };
    let said = if f.id.is_none() { "Calendar added." } else { "Calendar saved." };
    let args = json!({ "form": f.json() });
    s.change("save_calendar", args, move |s, id: i64| {
        s.settings.calendars.selected = Some(id);
        s.note = Some(said.to_string());
        reload(s);
    });
}

fn add_holiday(s: &mut State) {
    let page = &mut s.settings.calendars;
    let day = page.holiday.text.trim().to_string();
    let Some(f) = &mut page.form else { return };
    let shaped = day.len() == 10 && day.bytes().enumerate().all(|(i, c)| if i == 4 || i == 7 { c == b'-' } else { c.is_ascii_digit() });
    if !shaped {
        s.error = Some("Enter the holiday as 2027-01-31.".to_string());
        return;
    }
    if !f.holidays.contains(&day) {
        f.holidays.push(day);
        f.holidays.sort();
    }
    page.holiday = TextEdit::default();
    s.error = None;
}

fn count(s: &mut State) {
    let page = &s.settings.calendars;
    let Some(f) = &page.form else { return };
    let args = json!({ "form": f.json(), "from": page.from.text, "to": page.to.text });
    s.error = None;
    s.settings.calendars.counted = None;
    s.ask("try_calendar", args, |s, said: String| s.settings.calendars.counted = Some(said));
}

/// A box of the form; `at` finds it.
fn input(edit: &TextEdit, key: impl Into<String>, label: &str, hint: &str, p: &Pal, at: impl Fn(&mut Form) -> Option<&mut TextEdit> + 'static) -> El {
    field(edit, key, label, hint, p, move |s: &mut State| {
        let page = &mut s.settings.calendars;
        match page.form.as_mut().and_then(&at) {
            Some(edit) => edit,
            None => &mut page.lost,
        }
    }, |_| {})
}

fn list_card(s: &State, list: &[View], p: &Pal) -> El {
    let page = &s.settings.calendars;
    let change = may_change(s);
    let rows = list.iter().map(|v| {
        let id = v.calendar.id;
        let on = page.form.as_ref().is_some_and(|f| f.id == Some(id));
        let ink = if v.calendar.retired { p.muted } else { p.ink };
        let word = |w: &str| cut(w.to_string(), if on { STRONG } else { BODY }, ink);
        let name = row().key("open").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Calendar {}", v.calendar.name))
            .child(cut(v.calendar.name.clone(), STRONG, p.accent))
            .on_press(move |s: &mut State| press(s, id));
        (format!("calendar-{id}"), vec![name, word(&v.calendar.time_zone), word(&v.weekly), word(if v.calendar.retired { "Retired" } else { "Active" })])
    }).collect();
    let copy = button("copy-calendar", "New calendar from this one", false, p).on_press(|s: &mut State| {
        if let Some(f) = &mut s.settings.calendars.form {
            f.id = None;
            f.name = TextEdit::new(format!("{} (copy)", f.name.text));
            s.error = None;
            s.note = Some("New calendar: change it and press Add calendar.".to_string());
        }
    });
    col().key("list").w(380.0).min_w(380.0).child(card("Calendars", p)
        .child(grid(&[("Calendar", 0.0), ("Time zone", 110.0), ("Per week", 60.0), ("State", 50.0)], rows, p))
        .child(row().key("copy-row").child(locked(copy, change))))
}

fn editor(s: &State, f: &Form, p: &Pal) -> El {
    let page = &s.settings.calendars;
    let change = may_change(s);
    let stored = page.list.iter().flatten().find(|v| Some(v.calendar.id) == f.id);
    let retire = stored.map(|v| {
        let (id, retired) = (v.calendar.id, v.calendar.retired);
        button("retire-calendar", if retired { "Restore calendar" } else { "Retire calendar" }, false, p).h(28.0).on_press(move |s: &mut State| {
            super::save(s, "set_calendar_retired", json!({ "id": id, "retired": !retired }), if retired { "Calendar restored." } else { "Calendar retired." });
        })
    });
    let top = col().key("top").w_full().gap(6.0)
        .child(locked(input(&f.name, "calendar-name", "Calendar name", "Name", p, |f| Some(&mut f.name)).w(260.0), change))
        .child(locked(input(&f.zone, "time-zone", "Time zone", "America/Port_of_Spain", p, |f| Some(&mut f.zone)).w(260.0), change))
        .child(row().key("top-buttons").gap(8.0)
            .child(locked(button("save-calendar", if f.id.is_none() { "Add calendar" } else { "Save calendar" }, true, p).h(28.0).on_press(save), change))
            .children(retire.map(|b| locked(b, change))));
    let rows = f.days.iter().enumerate().take(7).map(|(i, d)| {
        let day = WEEKDAYS[i];
        let open = checkbox(format!("day-{i}"), &format!("{day} open"), "", d.open, p, move |s: &mut State| {
            if let Some(d) = s.settings.calendars.form.as_mut().and_then(|f| f.days.get_mut(i)) {
                d.open = !d.open;
            }
        });
        let from = input(&d.start, format!("from-{i}"), &format!("{day} from"), "", p, move |f| f.days.get_mut(i).map(|d| &mut d.start)).w(70.0);
        let to = input(&d.end, format!("to-{i}"), &format!("{day} to"), "", p, move |f| f.days.get_mut(i).map(|d| &mut d.end)).w(70.0);
        (format!("weekday-{i}"), vec![t(day, BODY, p.ink), locked(open, change), locked(from, change && d.open), locked(to, change && d.open)])
    }).collect();
    let hours = col().key("hours").w(300.0).min_w(300.0).child(grid(&[("Day", 80.0), ("Open", 40.0), ("From", 70.0), ("To", 70.0)], rows, p));
    let listed: Vec<El> = f.holidays.iter().map(|h| {
        let day = h.clone();
        let remove = button(format!("remove-holiday-{h}"), "×", false, p).h(20.0).label(format!("Remove holiday {h}")).on_press(move |s: &mut State| {
            if let Some(f) = &mut s.settings.calendars.form {
                f.holidays.retain(|x| *x != day);
            }
        });
        row().key(format!("holiday-{h}")).gap(8.0).items_center().child(t(h.clone(), BODY, p.ink)).child(locked(remove, change))
    }).collect();
    let holidays = col().key("holidays").w(0.0).grow(1.0).shrink().gap(4.0)
        .child(t("HOLIDAYS", SMALL, p.muted))
        .child(row().key("add-holiday-row").gap(6.0).items_center()
            .child(locked(field(&page.holiday, "holiday-date", "Holiday date", "2027-01-31", p, |s: &mut State| &mut s.settings.calendars.holiday, add_holiday).w(110.0), change))
            .children(change.then(|| crate::picker::button_for("holiday-date", &page.holiday.text, "", p, |s: &mut State| &mut s.settings.calendars.holiday, |_| {})))
            .child(locked(button("add-holiday", "Add holiday", false, p).h(28.0).on_press(add_holiday), change)))
        .child(t("Changes count once you save the calendar.", BODY, p.muted).wrap())
        .children(f.holidays.is_empty().then(|| empty("None.", p)))
        .children(listed);
    let tried = col().key("try").w_full().gap(6.0)
        .child(t("TRY IT", SMALL, p.muted))
        .child(row().key("try-row").gap(6.0).items_center()
            .child(t("From", BODY, p.muted))
            .child(field(&page.from, "try-from", "Try from", "2027-01-04 09:00", p, |s: &mut State| &mut s.settings.calendars.from, count).w(140.0))
            .child(t("to", BODY, p.muted))
            .child(field(&page.to, "try-to", "Try to", "2027-01-05 09:00", p, |s: &mut State| &mut s.settings.calendars.to, count).w(140.0))
            .child(button("count-time", "Count business time", false, p).h(28.0).on_press(count)))
        .children(page.counted.as_ref().map(|c| t(c.clone(), STRONG, p.ink).key("counted").wrap()))
        .child(t("Times here are this computer's local time; the count uses the calendar's own zone, hours and holidays as typed above.", BODY, p.muted).wrap());
    card("Calendar", p)
        .child(top)
        .child(row().key("hours-row").w_full().gap(16.0).items_start().child(hours).child(holidays))
        .child(tried)
}

pub fn view(s: &State, p: &Pal) -> El {
    let page = &s.settings.calendars;
    let out = col().key("calendars").w_full().gap(10.0).child(head("Business hours",
        "SLA time counts only inside a calendar's working hours, in its own time zone, and not on its holidays. An SLA policy says which calendar it uses.", p));
    let Some(list) = &page.list else { return out.child(t("Loading…", BODY, p.muted)) };
    let right = page.form.as_ref().map(|f| col().key("editor").w(0.0).grow(1.0).shrink().child(editor(s, f, p)));
    out.child(row().key("calendars-row").w_full().gap(12.0).items_start().child(list_card(s, list, p)).children(right))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.calendars;
    changed(s) || (page.form.is_some() && !page.holiday.text.trim().is_empty())
}
