//! The entry form (new, change, remove) under the calendar, and what a booking sends when it is
//! saved, moved or made longer. A clash is shown, never refused.

use super::answers::Entry;
use super::{Schedule, clock, dates, load, tech};
use crate::State;
use crate::theme::*;
use crate::widgets::{input_box, pick};
use rune::{El, TextEdit, Tx, col, row, text_input};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Form {
    pub id: Option<i64>,
    pub tech: i64,
    pub kind: String,
    /// The ticket the entry was for when the form was opened.
    pub ticket_id: Option<i64>,
    pub ticket: TextEdit,
    pub title: TextEdit,
    /// "2026-12-29 09:30".
    pub start: TextEdit,
    pub end: TextEdit,
    pub before: TextEdit,
    pub after: TextEdit,
    pub note: TextEdit,
}

/// "2026-12-29T09:30" as the box shows it, and back.
fn shown(time: &str) -> TextEdit {
    TextEdit::new(time.replace('T', " "))
}

fn sent(time: &TextEdit) -> String {
    time.text.trim().replace(' ', "T")
}

fn minutes_box(minutes: i64) -> TextEdit {
    TextEdit::new(if minutes == 0 { String::new() } else { minutes.to_string() })
}

impl Form {
    fn of(e: &Entry) -> Form {
        Form {
            id: Some(e.entry.id),
            tech: e.entry.tech_id,
            kind: e.entry.kind.clone(),
            ticket_id: e.entry.ticket_id,
            ticket: TextEdit::new(e.ticket_ref.clone()),
            title: TextEdit::new(e.entry.title.clone()),
            start: shown(&e.start_input),
            end: shown(&e.end_input),
            before: minutes_box(e.entry.travel_before_min),
            after: minutes_box(e.entry.travel_after_min),
            note: TextEdit::new(e.entry.note.clone()),
        }
    }

    /// The server's `EntryForm`.
    fn args(&self) -> Value {
        json!({ "form": {
            "id": self.id,
            "tech_id": self.tech,
            "kind": self.kind,
            "ticket": self.ticket.text,
            "title": self.title.text,
            "start": sent(&self.start),
            "end": sent(&self.end),
            "travel_before": self.before.text,
            "travel_after": self.after.text,
            "note": self.note.text,
        } })
    }
}

fn opened(s: &mut State, form: Form) {
    s.schedule.form = Some(form);
    s.error = None;
    s.note = None;
    s.menu = None;
    // The drawer would cover the form.
    if s.schedule.layout == super::Layout::Drawer {
        s.schedule.hidden = true;
    }
}

/// A new hour of work on the day shown, for `ticket` when it is not empty.
pub fn new(s: &mut State, date: String, minute: i64, ticket: String) {
    let form = Form {
        tech: tech(s),
        kind: "work".into(),
        ticket: TextEdit::new(ticket),
        start: shown(&format!("{date}T{}", clock(minute))),
        end: shown(&format!("{date}T{}", clock(minute + 60))),
        ..Default::default()
    };
    opened(s, form);
}

pub fn edit(s: &mut State, id: i64) {
    if let Some(form) = s.schedule.view.entries.iter().find(|e| e.entry.id == id).map(Form::of) {
        opened(s, form);
    }
}

/// Sends a change to the schedule; once it is accepted the form for that entry is put away.
fn send(s: &mut State, cmd: &'static str, args: Value, id: Option<i64>, said: String) {
    if s.saving {
        return;
    }
    s.saving = true;
    s.error = None;
    s.note = None;
    s.ask(cmd, args, move |s, _: Value| {
        s.saving = false;
        if s.schedule.form.as_ref().is_some_and(|f| f.id == id) {
            s.schedule.form = None;
        }
        s.note = Some(said);
        load(s);
    });
}

fn save(s: &mut State) {
    let Some(f) = &s.schedule.form else { return };
    let (args, id) = (f.args(), f.id);
    let said = if id.is_some() { "Entry saved." } else { "Entry added." };
    send(s, "save_schedule_entry", args, id, said.into());
}

fn remove(s: &mut State) {
    let Some(id) = s.schedule.form.as_ref().and_then(|f| f.id) else { return };
    send(s, "remove_schedule_entry", json!({ "id": id }), Some(id), "Entry removed.".into());
}

fn entry(page: &Schedule, id: i64) -> Option<&Entry> {
    page.view.entries.iter().find(|e| e.entry.id == id)
}

/// The same length, starting where it was dropped, for the person whose row or column it landed on.
pub fn move_to(s: &mut State, id: i64, tech: i64, date: &str, minute: i64) {
    let Some(e) = entry(&s.schedule, id) else { return };
    let mut f = Form::of(e);
    let start = format!("{date}T{}", clock(minute));
    let length = dates::minutes_between(&e.start_input, &e.end_input);
    (f.tech, f.start, f.end) = (tech, shown(&start), shown(&dates::plus_minutes(&start, length)));
    send(s, "save_schedule_entry", f.args(), Some(id), format!("Moved to {}.", clock(minute)));
}

/// Ends it `more` minutes later (earlier when negative).
pub fn stretch(s: &mut State, id: i64, more: i64) {
    let Some(e) = entry(&s.schedule, id) else { return };
    let mut f = Form::of(e);
    let end = dates::plus_minutes(&e.end_input, more);
    f.end = shown(&end);
    let said = format!("Now ends at {}.", end.get(11..).unwrap_or_default());
    send(s, "save_schedule_entry", f.args(), Some(id), said);
}

macro_rules! field {
    ($s:ident, $f:ident, $p:ident, $name:ident, $label:literal, $hint:expr) => {
        input_box(
            text_input(&$f.$name, BODY).key(concat!("entry-", stringify!($name))).label($label.to_string()).color($p.ink).placeholder($hint.to_string(), $p.muted).single_line()
                .on_edit(|s: &mut State| &mut s.schedule.form.get_or_insert_default().$name)
                .on_submit(|s: &mut State, _: &mut Tx| save(s)),
            $p,
        )
        .key(concat!("box-", stringify!($name)))
    };
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let f = s.schedule.form.as_ref()?;
    let v = &s.schedule.view;
    let can = |what: &str| s.me.as_ref().is_some_and(|m| m.can(what));
    let time_off = f.kind == "time_off";

    let head = row().key("head").w_full().gap(10.0).items_center()
        .child(t(if f.id.is_some() { "CHANGE THE ENTRY" } else { "NEW ENTRY" }, SMALL, p.muted))
        .child(row().key("said").w(0.0).grow(1.0).shrink().children(s.error.as_deref().map(|e| cut(e, STRONG, p.bad))));

    let kind = v.kinds.iter().find(|k| k.key == f.kind).map(|k| k.label.clone()).unwrap_or_default();
    let kinds = v.kinds.iter().map(|k| (k.label.clone(), k.key.clone())).collect();
    let kind = pick(s, layer, "entry-kind", "Entry kind", kind, kinds, p, |s, kind: String| {
        let Some(f) = &mut s.schedule.form else { return };
        (f.before, f.after) = Default::default();
        if kind == "time_off" {
            f.ticket = Default::default();
        }
        f.kind = kind;
    });
    let who = v.people.iter().find(|t| t.id == f.tech).map(|t| t.name.clone()).unwrap_or_default();
    let people = v.people.iter().map(|t| (t.name.clone(), t.id)).collect();
    let who = pick(s, layer, "entry-tech", "Entry for", who, people, p, |s, id| s.schedule.form.get_or_insert_default().tech = id);
    let title_hint = if time_off { "Holiday, sick, training" } else { "Title (the ticket's when blank)" };
    let what = row().key("what").w_full().gap(8.0).items_center()
        .child(kind.w(140.0))
        .child(who.w(170.0))
        .children((!time_off).then(|| field!(s, f, p, ticket, "Entry ticket", "T-004821").w(110.0)))
        .child(field!(s, f, p, title, "Entry title", title_hint).w(0.0).grow(1.0).shrink());

    let label = |text: &str| t(text, BODY, p.muted).key(format!("label-{text}"));
    let mut when = row().key("when").w_full().gap(8.0).items_center()
        .child(label("From"))
        .child(field!(s, f, p, start, "Entry start", "2026-12-29 09:00").w(150.0))
        .child(crate::picker::button_for("entry-start", &f.start.text, " 09:00", p, |s| &mut s.schedule.form.get_or_insert_default().start, |_| {}))
        .child(label("To"))
        .child(field!(s, f, p, end, "Entry end", "2026-12-29 10:00").w(150.0))
        .child(crate::picker::button_for("entry-end", &f.end.text, " 10:00", p, |s| &mut s.schedule.form.get_or_insert_default().end, |_| {}));
    if f.kind == "on_site" {
        when = when.child(label("Travel"))
            .child(field!(s, f, p, before, "Travel before", "0").w(56.0))
            .child(label("min there,"))
            .child(field!(s, f, p, after, "Travel after", "0").w(56.0))
            .child(label("min back"));
    }

    let note = field!(s, f, p, note, "Entry note", "Note (what to bring, who to ask for)").w_full();
    let conflicts = f.id.and_then(|id| entry(&s.schedule, id)).map(|e| &e.conflicts);
    let conflicts = conflicts.into_iter().flatten().enumerate().map(|(i, c)| t(format!("⚠ {c}"), BODY, p.bad).key(format!("clash-{i}")).wrap());

    let allowed = can(if f.id.is_some() { "schedule.edit" } else { "schedule.create" });
    let buttons = row().key("buttons").w_full().gap(8.0).items_center()
        .children(allowed.then(|| button("save-entry", if f.id.is_some() { "Save entry" } else { "Add entry" }, true, p).on_press(save)))
        .child(button("close-entry", "Close", false, p).on_press(|s: &mut State| s.schedule.form = None))
        .children((f.id.is_some() && can("schedule.delete")).then(|| button("remove-entry", "Remove entry", false, p).on_press(remove)))
        .child(row().key("hint").w(0.0).grow(1.0).shrink().child(cut("A clash is shown, not refused: the entry is saved either way.", BODY, p.muted)))
        .children(f.ticket_id.map(|id| button("open-ticket", "Open ticket", false, p).on_press(move |s: &mut State| crate::ticket::open(s, id))));

    Some(col().key("entry-form").w_full().px(12.0).py(10.0).gap(8.0).fill(p.panel).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(head)
        .child(what)
        .child(when)
        .child(note)
        .children(conflicts)
        .child(buttons))
}
