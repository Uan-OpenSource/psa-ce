//! Timesheets: your own, a period at a time, submitted for approval; and, with "Approve
//! timesheets", the ones waiting, which are approved or returned with a note.

use crate::backend::Ask;
use crate::theme::*;
use crate::widgets::{card, empty, field, grid, pick, table};
use crate::State;
use rune::{Cursor, El, ScrollSpec, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Summary {
    pub id: i64,
    pub tech: String,
    pub start_on: String,
    pub period: String,
    pub state: String,
    pub minutes: i64,
    pub billable_minutes: i64,
    pub note: String,
}

#[derive(Deserialize, Clone)]
pub struct Day {
    pub date: String,
    pub label: String,
    pub minutes: i64,
    pub text: String,
}

#[derive(Deserialize, Clone)]
pub struct Week {
    pub label: String,
    pub minutes: i64,
    pub billable_minutes: i64,
    pub total: String,
    pub days: Vec<Day>,
}

#[derive(Deserialize, Clone)]
pub struct Time {
    pub id: i64,
    pub ticket_id: i64,
    pub reference: String,
    pub title: String,
    pub billable: bool,
    pub work_type: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct Entry {
    pub entry: Time,
    pub started: String,
    pub time: String,
    pub day: String,
}

#[derive(Deserialize, Clone)]
pub struct Step {
    pub what: String,
    pub by: String,
    pub when: String,
    pub note: String,
}

/// One period of one person, as `my_timesheet` and `timesheet` answer it.
#[derive(Deserialize, Clone)]
pub struct Sheet {
    pub summary: Summary,
    pub state_label: String,
    pub total: String,
    pub weeks: Vec<Week>,
    pub entries: Vec<Entry>,
    pub steps: Vec<Step>,
    pub prev_day: String,
    pub next_day: String,
    pub can_submit: bool,
}

#[derive(Deserialize, Clone)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

#[derive(Default)]
pub struct Timesheets {
    /// Showing the ones to approve rather than your own.
    pub approving: bool,
    /// A day in the period shown; today when unset.
    pub day: Option<String>,
    pub mine: Option<Sheet>,
    pub waiting: Option<Vec<Summary>>,
    /// The one of them that is open.
    pub selected: Option<i64>,
    pub theirs: Option<Sheet>,
    /// Why it goes back.
    pub why: TextEdit,
    /// How long a period is, and what it may be; asked only for someone who may change it.
    pub period: Option<(String, Vec<Choice>)>,
    /// "All entries" is open.
    pub all: bool,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

fn mine(s: &mut State) {
    let day = s.timesheets.day.clone();
    s.ask("my_timesheet", json!({ "day": day }), move |s, sheet: Sheet| {
        if s.timesheets.day == day {
            s.timesheets.mine = Some(sheet);
        }
    });
}

fn waiting(s: &mut State) {
    if can(s, "action.approve_timesheets") {
        s.ask("timesheets_to_approve", json!({}), |s, list: Vec<Summary>| s.timesheets.waiting = Some(list));
    }
}

fn theirs(s: &mut State) {
    let Some(id) = s.timesheets.selected else { return };
    s.ask("timesheet", json!({ "id": id }), move |s, sheet: Sheet| {
        if s.timesheets.selected == Some(id) {
            s.timesheets.theirs = Some(sheet);
        }
    });
}

pub fn load(s: &mut State) {
    mine(s);
    waiting(s);
    theirs(s);
    if can(s, "action.change_settings") {
        s.ask("timesheet_periods", json!({}), |s, p: (String, Vec<Choice>)| s.timesheets.period = Some(p));
    }
}

fn turn(s: &mut State, day: String) {
    s.timesheets.day = Some(day);
    s.error = None;
    s.note = None;
    mine(s);
}

fn submit(s: &mut State) {
    let Some(v) = &s.timesheets.mine else { return };
    let day = v.summary.start_on.clone();
    s.change("submit_timesheet", json!({ "day": day }), |s, said: String| {
        s.note = Some(said);
        mine(s);
        waiting(s);
    });
}

/// Approves or returns the open one; it then leaves the list.
fn decide(s: &mut State, approve: bool) {
    let Some(v) = &s.timesheets.theirs else { return };
    let (id, who) = (v.summary.id, v.summary.tech.clone());
    let (cmd, args, said) = if approve {
        ("approve_timesheet", json!({ "id": id }), format!("Approved {who}'s timesheet; its time is locked."))
    } else {
        ("return_timesheet", json!({ "id": id, "note": s.timesheets.why.text.clone() }), format!("Returned to {who} with your note."))
    };
    s.change(cmd, args, move |s, _: Value| {
        let t = &mut s.timesheets;
        (t.selected, t.theirs, t.why) = Default::default();
        s.note = Some(said);
        waiting(s);
        mine(s);
    });
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    // Last week, which in the sample data has time on it.
    let now: Sheet = ask.get("my_timesheet", json!({ "day": null }))?;
    s.timesheets.day = Some(now.prev_day.clone());
    s.timesheets.mine = Some(ask.get("my_timesheet", json!({ "day": now.prev_day }))?);
    Ok(())
}

/// The list to approve, with the first one open.
pub fn scene_approve(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.timesheets.approving = true;
    let list: Vec<Summary> = ask.get("timesheets_to_approve", json!({}))?;
    let id = list.first().ok_or("nothing is waiting")?.id;
    s.timesheets.waiting = Some(list);
    s.timesheets.selected = Some(id);
    s.timesheets.theirs = Some(ask.get("timesheet", json!({ "id": id }))?);
    Ok(())
}

fn entry(e: &Entry, p: &Pal) -> El {
    let ticket = e.entry.ticket_id;
    col().key(format!("entry-{}", e.entry.id)).w_full().px(4.0).py(2.0).radius(4.0).hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true).role("button")
        .label(format!("Open {} {}", e.entry.reference, e.time))
        .child(row().w_full().gap(4.0).child(t(e.entry.reference.clone(), BODY, p.accent)).child(row().grow(1.0)).child(t(e.time.clone(), BODY, p.ink)))
        .child(col().w_full().child(cut(e.entry.title.clone(), BODY, p.ink)))
        .children((!e.entry.billable).then(|| t("Not billable", BODY, p.muted)))
        .on_press(move |s: &mut State| crate::ticket::open(s, ticket))
}

fn day(d: &Day, v: &Sheet, p: &Pal) -> El {
    // The server lists the newest first; a day reads from the morning.
    let entries = v.entries.iter().rev().filter(|e| e.day == d.date).map(|e| entry(e, p));
    col().key(format!("day-{}", d.date)).w(0.0).grow(1.0).shrink().radius(6.0).fill(p.panel).border(1.0, p.line)
        .child(row().w_full().px(6.0).py(4.0).gap(4.0).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
            .child(t(d.label.clone(), STRONG, p.ink)).child(row().grow(1.0)).child(t(d.text.clone(), STRONG, p.ink)))
        .child(col().w_full().padding(3.0).gap(2.0)
            .children((d.minutes == 0).then(|| t("No time.", BODY, p.muted).key("none")))
            .children(entries))
}

/// One week: its total, with the billable share as a bar, and a card for each day.
fn week(w: &Week, v: &Sheet, p: &Pal) -> El {
    const BAR: f32 = 240.0;
    let share = if w.minutes > 0 { BAR * w.billable_minutes as f32 / w.minutes as f32 } else { 0.0 };
    col().key(format!("week-{}", w.label)).w_full().gap(6.0)
        .child(row().w_full().px(10.0).py(6.0).gap(10.0).items_center().radius(6.0).fill(p.panel).border(1.0, p.line)
            .child(t("WEEK TOTAL", SMALL, p.muted))
            .child(t(w.label.clone(), STRONG, p.ink))
            .child(t(w.total.clone(), BODY, p.ink))
            .child(row().grow(1.0))
            .child(row().w(BAR).h(8.0).radius(4.0).fill(p.line).child(row().w(share).h(8.0).radius(4.0).fill(p.fill))))
        .child(w.days.iter().fold(row().w_full().gap(6.0).items_start(), |out, d| out.child(day(d, v, p))))
}

/// The weeks, every entry on request, and who did what.
fn sheet(s: &State, v: &Sheet, p: &Pal) -> El {
    let all = s.timesheets.all;
    let rows: Vec<(String, Vec<El>)> = v.entries.iter().map(|e| {
        let ticket = e.entry.ticket_id;
        let word = |w: &str| cut(w.to_string(), BODY, p.ink);
        let title = row().key("open").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open entry {}", e.entry.reference))
            .child(cut(format!("{} {}", e.entry.reference, e.entry.title), BODY, p.accent))
            .on_press(move |s: &mut State| crate::ticket::open(s, ticket));
        let cells = vec![word(&e.started), title, word(e.entry.work_type.as_deref().unwrap_or("No type")), word(if e.entry.billable { "Yes" } else { "No" }), word(&e.time)];
        (format!("row-{}", e.entry.id), cells)
    }).collect();
    let entries = all.then(|| {
        card("Entries", p)
            .children(v.entries.is_empty().then(|| empty("No time in this period.", p)))
            .children((!v.entries.is_empty()).then(|| grid(&[("Started", 120.0), ("Ticket", 0.0), ("Work type", 130.0), ("Billable", 70.0), ("Time", 110.0)], rows, p)))
    });
    let steps = (!v.steps.is_empty()).then(|| {
        let rows = v.steps.iter().map(|x| vec![x.what.clone(), x.by.clone(), x.when.clone(), x.note.clone()]).collect();
        card("History", p).child(table(&[("Step", 100.0), ("By", 140.0), ("When", 130.0), ("Note", 0.0)], rows, p))
    });
    col().key("sheet").w_full().gap(10.0)
        .children(v.weeks.iter().map(|w| week(w, v, p)))
        .child(row().key("all-row").child(button("all-entries", if all { "Hide the entry list" } else { "All entries" }, all, p).on_press(move |s: &mut State| s.timesheets.all = !all)))
        .children(entries)
        .children(steps)
}

fn own(s: &State, p: &Pal) -> El {
    let out = col().key("own").w_full().gap(10.0);
    let Some(v) = &s.timesheets.mine else { return out.child(t("Loading…", BODY, p.muted)) };
    let (before, after) = (v.prev_day.clone(), v.next_day.clone());
    let returned = v.summary.state == "returned";
    let tools = row().key("period").w_full().h(28.0).gap(10.0).items_center()
        .child(button("period-before", "◀", false, p).h(28.0).label("Previous period".to_string()).on_press(move |s: &mut State| turn(s, before.clone())))
        .child(row().w(250.0).center().child(t(v.summary.period.clone(), STRONG, p.ink)))
        .child(button("period-after", "▶", false, p).h(28.0).label("Next period".to_string()).on_press(move |s: &mut State| turn(s, after.clone())))
        .child(t(v.state_label.clone(), STRONG, if returned { p.bad } else { p.muted }).key("state"))
        .children((v.weeks.len() > 1).then(|| t(v.total.clone(), BODY, p.ink).key("total")))
        .child(row().key("gap").grow(1.0))
        .children(v.can_submit.then(|| button("submit", "Submit for approval", true, p).h(28.0).on_press(submit)));
    out.child(tools)
        .children((returned && !v.summary.note.is_empty()).then(|| banner(&format!("Returned: {}", v.summary.note), true, p).key("returned")))
        .child(sheet(s, v, p))
}

fn approving(s: &State, p: &Pal) -> El {
    let page = &s.timesheets;
    let out = col().key("approving").w_full().gap(10.0);
    let Some(list) = &page.waiting else { return out.child(t("Loading…", BODY, p.muted)) };
    let hours = |m: i64| format!("{:.2}", m as f64 / 60.0);
    let rows = list.iter().map(|x| {
        let id = x.id;
        let on = page.selected == Some(id);
        let word = |w: String| cut(w, if on { STRONG } else { BODY }, p.ink);
        let who = row().key(format!("open-sheet-{id}")).h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Timesheet of {}, {}", x.tech, x.period))
            .child(cut(x.tech.clone(), STRONG, p.accent))
            .on_press(move |s: &mut State| {
                if s.timesheets.selected != Some(id) {
                    (s.timesheets.theirs, s.timesheets.why) = Default::default();
                }
                s.timesheets.selected = Some(id);
                s.error = None;
                s.note = None;
                theirs(s);
            });
        (format!("sheet-{id}"), vec![who, word(x.period.clone()), word(hours(x.minutes)), word(hours(x.billable_minutes))])
    }).collect();
    let waiting = card("Waiting for approval", p)
        .children(list.is_empty().then(|| empty("Nothing waiting for approval.", p)))
        .children((!list.is_empty()).then(|| grid(&[("Person", 200.0), ("Period", 0.0), ("Hours", 90.0), ("Billable", 90.0)], rows, p)));
    let open = page.theirs.as_ref().map(|v| {
        let head = row().key("decide").w_full().gap(10.0).items_center()
            .child(t(format!("{}, {}", v.summary.tech, v.summary.period), TITLE, p.ink))
            .children((v.weeks.len() > 1).then(|| t(v.total.clone(), BODY, p.ink).key("total")))
            .child(row().key("gap").grow(1.0))
            .child(button("approve", "Approve", true, p).h(28.0).on_press(|s: &mut State| decide(s, true)))
            .child(field(&page.why, "return-note", "Return note", "Why it goes back", p, |s: &mut State| &mut s.timesheets.why, |s| decide(s, false)).w(320.0))
            .child(button("return", "Return", false, p).h(28.0).on_press(|s: &mut State| decide(s, false)));
        col().key("theirs").w_full().gap(10.0).child(head).child(sheet(s, v, p))
    });
    out.child(waiting).children(open)
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let v = &s.timesheets;
    let approver = can(s, "action.approve_timesheets");
    let tab = |key: &'static str, label: &str, approving: bool| {
        button(key, label, v.approving == approving, p).h(28.0).on_press(move |s: &mut State| {
            s.timesheets.approving = approving;
            s.error = None;
            s.note = None;
        })
    };
    let period = v.period.as_ref().filter(|_| can(s, "action.change_settings")).map(|(kind, choices)| {
        let current = choices.iter().find(|c| &c.key == kind).map(|c| c.label.clone()).unwrap_or_default();
        let options = choices.iter().map(|c| (c.label.clone(), c.key.clone())).collect();
        row().key("periods").gap(8.0).items_center()
            .child(t("Periods", BODY, p.muted))
            .child(pick(s, layer, "periods", "Timesheet periods", current, options, p, |s, kind: String| {
                s.change("set_timesheet_period", json!({ "kind": kind }), |s, _: Value| load(s));
            }).w(180.0))
    });
    let waiting = v.waiting.as_ref().map_or(0, Vec::len);
    let head = row().key("timesheets-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(10.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(t("Timesheets", TITLE, p.ink))
        .child(tab("tab-mine", "My timesheet", false))
        .children(approver.then(|| tab("tab-approve", &if waiting > 0 { format!("To approve ({waiting})") } else { "To approve".to_string() }, true)))
        .child(row().grow(1.0))
        .children(period);
    let body = if v.approving && approver { approving(s, p) } else { own(s, p) };
    col().key("timesheets").w_full().h_full()
        .child(head)
        .child(col().key(if v.approving { "scroll-approve" } else { "scroll-own" }).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default())
            .child(col().w_full().padding(12.0).child(body)))
        // Below the page, so a message never moves what was just pressed.
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(s.note.as_deref().map(|n| banner(n, false, p)))
}
