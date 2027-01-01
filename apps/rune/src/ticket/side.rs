//! The right column: the timer and Log time first, where they never move, then status, priority
//! and assignee, all there without scrolling; then the details.

use super::{Detail, TicketPage, WorkType, act, around, charges, checklists, edit, links};
use crate::State;
use crate::files::{self, After};
use crate::theme::*;
use crate::widgets::{input_box, pick};
use rune::{El, ScrollSpec, Tx, col, row, text_input};
use serde_json::{Value, json};

fn heading(text: &str, p: &Pal) -> El {
    t(text.to_uppercase(), SMALL, p.muted)
}

fn section(p: &Pal) -> El {
    col().w_full().px(12.0).py(10.0).gap(6.0).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
}

/// The chosen work type, or the first one in use.
fn work_type(s: &State, chosen: Option<i64>) -> Option<&WorkType> {
    let mut active = s.lists.work_types.iter().filter(|w| !w.retired);
    let first = active.clone().next();
    active.find(|w| Some(w.id) == chosen).or(first)
}

fn work_types(s: &State) -> Vec<(String, i64)> {
    s.lists.work_types.iter().filter(|w| !w.retired).map(|w| (w.name.clone(), w.id)).collect()
}

/// "1:02:03".
pub(super) fn hms(secs: i64) -> String {
    let secs = secs.max(0);
    format!("{}:{:02}:{:02}", secs / 3600, secs % 3600 / 60, secs % 60)
}

fn start_timer(s: &mut State) {
    let args = json!({ "ticketId": s.ticket.id, "workTypeId": work_type(s, s.work_type).map(|w| w.id) });
    act(s, "start_timer", args, |s, said: Option<String>| s.note = said);
}

fn stop_timer(s: &mut State) {
    act(s, "stop_timer", json!({}), |s, said: String| s.note = Some(said));
}

fn log_time(s: &mut State) {
    // Text that is not a whole number goes as 0, so the server answers with its own sentence.
    let minutes: i64 = s.ticket.minutes.text.trim().parse().unwrap_or(0);
    let args = json!({
        "ticketId": s.ticket.id,
        "minutes": minutes,
        "billable": s.ticket.billable,
        "note": s.ticket.time_note.text.clone(),
        "workTypeId": work_type(s, s.work_type).map(|w| w.id),
    });
    act(s, "log_time", args, move |s, _: Value| {
        s.ticket.minutes = Default::default();
        s.ticket.time_note = Default::default();
        s.ticket.billable = None;
        s.note = Some(format!("Logged {minutes} min."));
    });
}

fn timer(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> El {
    let line = match &d.running_timer {
        Some(r) => row().w_full().gap(8.0).items_center()
            .child(t(hms(s.ticket.now - r.started_at), TITLE, p.good))
            .child(row().grow(1.0))
            .child(button("timer-stop", "Stop timer", true, p).on_press(stop_timer)),
        None => {
            let current = work_type(s, s.work_type).map(|w| w.name.clone()).unwrap_or_default();
            row().w_full().gap(8.0).items_center()
                .child(pick(s, layer, "timer-type", "Timer work type", current, work_types(s), p, |s, v| s.work_type = Some(v)).w(0.0).grow(1.0).shrink())
                .child(button("timer-start", "Start timer", true, p).h(28.0).on_press(start_timer))
        }
    };
    section(p).child(heading("Timer", p)).child(line).children(charges::timer_preview(s, p))
}

fn log(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page: &TicketPage = &s.ticket;
    let minutes = text_input(&page.minutes, BODY).key("log-minutes").label("Minutes".to_string()).color(p.ink).placeholder("Minutes".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.ticket.minutes).on_submit(|s: &mut State, _: &mut Tx| log_time(s));
    let note = text_input(&page.time_note, BODY).key("log-note").label("Time note".to_string()).color(p.ink).placeholder("What was done".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.ticket.time_note).on_submit(|s: &mut State, _: &mut Tx| log_time(s));
    let chosen = work_type(s, s.work_type);
    let current = chosen.map(|w| w.name.clone()).unwrap_or_default();
    let billable = page.billable.unwrap_or_else(|| chosen.is_none_or(|w| w.billable));
    let types = pick(s, layer, "log-type", "Work type", current, work_types(s), p, |s, v| {
        s.work_type = Some(v);
        s.ticket.billable = None;
    });
    section(p)
        .child(heading("Log time", p))
        .child(row().w_full().gap(8.0).items_center()
            .child(input_box(minutes, p).w(80.0))
            .child(types.w(0.0).grow(1.0).shrink())
            .child(button("log-billable", if billable { "Billable" } else { "Not billable" }, false, p).h(28.0).on_press(move |s: &mut State| s.ticket.billable = Some(!billable))))
        .child(row().w_full().gap(8.0).items_center()
            .child(input_box(note, p).w(0.0).grow(1.0).shrink())
            .child(button("log-save", "Log time", false, p).h(28.0).on_press(log_time)))
        .children(charges::log_preview(s, p))
}

fn change(s: &mut State, cmd: &'static str, field: &str, value: Value) {
    let mut args = json!({ "ticketId": s.ticket.id });
    args[field] = value;
    act(s, cmd, args, |_, _: Value| {});
}

fn standing(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> El {
    let can_edit = s.me.as_ref().is_some_and(|m| m.can("tickets.edit")) && d.merged_into.is_none();
    let out = section(p).child(heading(&format!("Status: {}", d.status.name), p));
    if !can_edit {
        return out
            .child(fact("Priority", words(d.priority.name.clone(), p), p))
            .child(fact("Assignee", words(d.assignee_name.clone().unwrap_or_else(|| "Unassigned".into()), p), p));
    }
    let moves = d.allowed.iter().map(|x| {
        let id = x.key;
        button(format!("status-{id}"), &x.label, false, p).on_press(move |s: &mut State| change(s, "move_status", "statusId", json!(id)))
    });
    let priorities = s.lists.priorities.iter().filter(|x| !x.retired || x.id == d.ticket.priority_id).map(|x| (x.name.clone(), x.id)).collect();
    let priority = pick(s, layer, "priority", "Priority", d.priority.name.clone(), priorities, p, |s, v| change(s, "set_priority", "priorityId", json!(v)));
    let mut people: Vec<(String, Option<i64>)> = vec![("Unassigned".into(), None)];
    people.extend(s.lists.techs.iter().map(|x| (x.name.clone(), Some(x.id))));
    let current = d.assignee_name.clone().unwrap_or_else(|| "Unassigned".into());
    let assignee = pick(s, layer, "assignee", "Assignee", current, people, p, |s, v| change(s, "assign", "assignee", json!(v)));
    out.child(row().w_full().gap(6.0).flex_wrap().children(moves))
        .child(row().w_full().gap(8.0).items_center().child(priority.w(140.0).min_w(140.0)).child(assignee.w(0.0).grow(1.0).shrink()))
}

fn fact(label: &str, value: El, p: &Pal) -> El {
    row().w_full().gap(8.0).child(row().w(104.0).min_w(104.0).child(t(label, BODY, p.muted))).child(col().w(0.0).grow(1.0).shrink().child(value))
}

fn words(text: impl Into<String>, p: &Pal) -> El {
    t(text, BODY, p.ink).wrap()
}

/// Whether this person may change the ticket: a merged one is read-only.
fn may_edit(s: &State, d: &Detail) -> bool {
    s.me.as_ref().is_some_and(|m| m.can("tickets.edit")) && d.merged_into.is_none()
}

fn details(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> El {
    let contact = d.contact.as_ref().map(|c| [c.name.as_str(), &c.email, &c.phone].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n"));
    let board = match &d.category_label {
        Some(c) => format!("{} · {c}", d.board.name),
        None => d.board.name.clone(),
    };
    let due = if d.due.is_empty() { words("Not set", p) } else { t(d.due.clone(), BODY, if d.due_overdue { p.bad } else { p.ink }) };
    let out = section(p)
        .child(heading("Details", p))
        .child(fact("Client", words(format!("{}  {}", d.client.name, d.client.phone), p), p))
        .child(fact("Contact", words(contact.unwrap_or_else(|| "None".into()), p), p))
        .children(survey(d, p));
    if may_edit(s, d) {
        return out.children(edit::rows(s, d, p, layer)).child(fact("Created", words(d.created.clone(), p), p));
    }
    out.child(fact("Board", words(board, p), p))
        .child(fact("Due", due, p))
        .child(fact("Tags", words(if d.tags.is_empty() { "None".into() } else { d.tags.join(", ") }, p), p))
        .child(fact("Waiting on", words(d.reply_label.clone(), p), p))
        .child(fact("Created", words(d.created.clone(), p), p))
}

/// The satisfaction survey, with the ticket opened after a low score.
fn survey(d: &Detail, p: &Pal) -> Option<El> {
    let follow = d.survey_follow_up.map(|id| {
        row().key("follow-up-line").child(button("follow-up", "Follow-up", false, p).h(22.0).label("Open the follow-up ticket".to_string()).on_press(move |s: &mut State| super::open(s, id)))
    });
    (!d.survey.is_empty()).then(|| fact("Satisfaction", col().w_full().gap(4.0).child(words(d.survey.clone(), p).key("survey")).children(follow), p))
}

fn people(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> El {
    section(p).child(heading("Team and watchers", p)).children(edit::people(s, d, may_edit(s, d), p, layer))
}

fn charged(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let may_see = s.me.as_ref().is_some_and(|m| m.can("charges.view"));
    (may_see || !d.charge_rows.is_empty() || d.prepaid.is_some()).then(|| section(p).child(heading("Charges", p)).children(charges::section_rows(s, d, p, layer)))
}

fn checks(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let rows = checklists::rows(s, may_edit(s, d), p, layer);
    (!rows.is_empty()).then(|| section(p).child(heading("Checklists", p)).children(rows))
}

fn linked(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let change = may_edit(s, d);
    let tickets = section(p).key("linked-tickets").child(heading("Linked tickets", p)).children(links::tickets(s, change, p));
    let rows = links::assets(s, change, p, layer);
    let assets = (!rows.is_empty()).then(|| section(p).key("linked-assets").child(heading("Assets", p)).children(rows));
    [Some(tickets), assets].into_iter().flatten().collect()
}

fn logged(d: &Detail, p: &Pal) -> El {
    let types = d.by_type.iter().map(|x| fact(&x.name, words(format!("{} logged, {} billable", x.logged, x.billable), p), p));
    section(p)
        .child(heading("Time", p))
        .child(fact("Logged", words(format!("{}, {} billable", d.logged, d.billable), p), p))
        .children(types)
}

fn sla(s: &State, d: &Detail, p: &Pal) -> El {
    section(p)
        .child(heading("SLA", p))
        .child(fact("Respond", words(d.respond.clone(), p), p))
        .child(fact("Resolve", words(d.resolve.clone(), p), p))
        .children(around::escalated(s).map(|x| fact("Escalated", t(x, BODY, p.bad).key("escalated").wrap(), p)))
        .child(fact("Policy", words(d.policy_text.clone(), p), p))
}

/// The files that came by email. Save puts one in the documents folder; nothing is opened.
fn attachments(s: &State, p: &Pal) -> Option<El> {
    let ticket = s.ticket.id;
    let list = &s.ticket.attachments;
    let rows = list.iter().map(|a| {
        let id = a.id;
        row().key(format!("attachment-{id}")).w_full().gap(8.0).items_center()
            .child(col().w(0.0).grow(1.0).shrink().child(cut(a.filename.clone(), STRONG, p.ink)).child(cut(format!("{} · {}", a.size, a.from), SMALL, p.muted)))
            .child(button(format!("save-attachment-{id}"), "Save", false, p).label(format!("Save {}", a.filename))
                .on_press(move |s: &mut State| files::save(s, "save_attachment", json!({ "id": id }), format!("ticket:{ticket}"), After::Nothing)))
    });
    (!list.is_empty()).then(|| section(p).child(heading("Attachments", p)).children(rows).children(files::saved(s, &format!("ticket:{ticket}"), p)))
}

pub fn view(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> El {
    let can_time = s.me.as_ref().is_some_and(|m| m.can("time.create")) && d.merged_into.is_none();
    let mut body = col().w_full();
    if can_time {
        body = body.child(timer(s, d, p, layer).key("timer")).child(log(s, p, layer).key("log"));
    }
    let logged_here = around::section(s, d, p, layer).map(|rows| section(p).key("interactions").child(heading("Interactions", p)).children(rows));
    body = body.child(standing(s, d, p, layer).key("standing"))
        .child(details(s, d, p, layer).key("details")).child(people(s, d, p, layer).key("people"))
        .children(charged(s, d, p, layer).map(|e| e.key("charges")))
        .children(checks(s, d, p, layer).map(|e| e.key("checklists"))).children(linked(s, d, p, layer)).children(attachments(s, p).map(|e| e.key("attachments"))).children(logged_here).child(logged(d, p).key("logged")).child(sla(s, d, p).key("sla"));
    col().w(440.0).min_w(440.0).h_full().fill(p.panel).border_sides([0.0, 0.0, 0.0, 1.0], p.line)
        .child(col().key(format!("side-{}", s.ticket.id)).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
}
