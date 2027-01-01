//! The client's timeline (#38): interactions, tickets opened and finished, and money, newest first,
//! and the form that logs a call, email, meeting or note.

use super::{can, reload};
use crate::{Screen, State};
use crate::theme::*;
use crate::widgets::{card, empty, field, pick};
use rune::{El, TextEdit, Tx, auto_grow, col, row, text_input};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone)]
pub struct Event {
    pub id: i64,
    pub at: i64,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub by: Option<String>,
    pub ticket_id: Option<i64>,
    pub invoice_id: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct Entry {
    pub event: Event,
    /// "interactions", "tickets" or "money".
    pub group: String,
    pub when: String,
}

#[derive(Deserialize, Clone)]
pub struct Timeline {
    pub events: Vec<Entry>,
    pub more: bool,
    pub groups: Vec<String>,
}

/// An interaction being written down.
#[derive(Default)]
pub struct Form {
    pub kind: &'static str,
    pub direction: &'static str,
    pub contact: Option<i64>,
    pub ticket: Option<i64>,
    pub subject: TextEdit,
    pub details: TextEdit,
    pub minutes: TextEdit,
    pub when: TextEdit,
    /// The client's tickets, for someone who may see them.
    pub tickets: Vec<crate::data::Row>,
}

const KINDS: [(&str, &str); 4] = [("Call", "call"), ("Email", "email"), ("Meeting", "meeting"), ("Note", "note")];
const DIRECTIONS: [(&str, &str); 2] = [("Outbound (we contacted them)", "outbound"), ("Inbound (they contacted us)", "inbound")];

impl Form {
    /// The form as it opens: a call we made.
    pub(crate) fn call() -> Form {
        Form { kind: "call", direction: "outbound", ..Default::default() }
    }
}

/// The form is shown on the client page and on a ticket: the one of the screen that is open.
fn slot(s: &mut State) -> &mut Option<Form> {
    if s.screen == Screen::Ticket { &mut s.ticket.around.form } else { &mut s.clients.page.interaction }
}

fn form(s: &mut State) -> &mut Form {
    slot(s).get_or_insert_default()
}

fn open(s: &mut State) {
    s.error = None;
    s.note = None;
    s.clients.page.interaction = Some(Form::call());
    if !can(s, "tickets.view") {
        return;
    }
    let client = s.clients.page.id;
    let query = json!({ "status_ids": [], "client_id": client, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null });
    let args = json!({ "query": query, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 50 });
    s.ask("list_tickets", args, move |s, page: crate::data::Page| {
        if s.clients.page.id == client && s.clients.page.interaction.is_some() {
            form(s).tickets = page.rows;
        }
    });
}

fn save(s: &mut State) {
    let on_ticket = s.screen == Screen::Ticket;
    let client = match &s.ticket.detail {
        Some(d) if on_ticket => d.client.id,
        _ => s.clients.page.id,
    };
    let shown = if on_ticket { &s.ticket.around.form } else { &s.clients.page.interaction };
    let Some(f) = shown else { return };
    let (call, meeting) = (f.kind == "call", f.kind == "meeting");
    let typed = f.minutes.text.trim();
    let minutes = match typed.parse::<i64>() {
        _ if !(call || meeting) || typed.is_empty() => None,
        Ok(n) => Some(n),
        Err(_) => {
            s.error = Some(format!("{typed} is not a number of minutes."));
            return;
        }
    };
    let when = f.when.text.trim();
    let at = match (!when.is_empty()).then(|| psa_server::parse_local_input(when)).transpose() {
        Ok(at) => at,
        Err(e) => {
            s.error = Some(e);
            return;
        }
    };
    let input = json!({
        "client_id": client,
        "contact_id": f.contact,
        "ticket_id": f.ticket,
        "kind": f.kind,
        "direction": (call || f.kind == "email").then_some(f.direction),
        "subject": f.subject.text,
        "details": f.details.text,
        "at": at,
        "minutes": minutes,
    });
    s.change("log_interaction", json!({ "input": input }), move |s, words: String| {
        s.note = Some(words);
        if on_ticket {
            s.ticket.around.form = None;
            crate::ticket::reload(s);
        } else {
            s.clients.page.interaction = None;
            reload(s);
        }
    });
}

/// `pick_ticket` offers the client's tickets; a ticket's own page has its ticket already.
pub(crate) fn form_view(s: &State, f: &Form, contacts: &[super::summary::Contact], pick_ticket: bool, p: &Pal, layer: &mut Vec<El>) -> El {
    let named = |all: &[(&str, &'static str)], key: &str| all.iter().find(|x| x.1 == key).map(|x| x.0.to_string()).unwrap_or_default();
    let choices = |all: &[(&str, &'static str)]| all.iter().map(|x| (x.0.to_string(), x.1)).collect();
    let contact = contacts.iter().find(|c| Some(c.id) == f.contact).map(|c| c.name.clone()).unwrap_or_else(|| "No contact".into());
    let contacts = std::iter::once(("No contact".to_string(), None)).chain(contacts.iter().map(|c| (c.name.clone(), Some(c.id)))).collect();
    let words = |r: &crate::data::Row| format!("{} {}", r.reference, r.title);
    let ticket = f.tickets.iter().find(|r| Some(r.id) == f.ticket).map(words).unwrap_or_else(|| "No ticket".into());
    let tickets = std::iter::once(("No ticket".to_string(), None)).chain(f.tickets.iter().map(|r| (words(r), Some(r.id)))).collect();
    let has_direction = f.kind == "call" || f.kind == "email";
    let has_minutes = f.kind == "call" || f.kind == "meeting";
    let details = col().key("box-li-details").w_full().px(8.0).py(6.0).radius(5.0).fill(p.bg).border(1.0, p.line).child(auto_grow(
        text_input(&f.details, BODY).key("li-details").label("Interaction details".to_string()).color(p.ink).placeholder("Details (optional)".to_string(), p.muted)
            .w_full().min_h(40.0).return_inserts_newline(true)
            .on_edit(|s: &mut State| &mut form(s).details)
            .on_submit(|s: &mut State, _: &mut Tx| save(s)),
        2,
        8,
    ));
    col().key("interaction-form").w_full().gap(6.0).padding(8.0).radius(5.0).border(1.0, p.accent)
        .child(t("LOG AN INTERACTION", SMALL, p.muted))
        .child(row().key("what").w_full().gap(8.0).items_center().flex_wrap()
            .child(pick(s, layer, "li-kind", "Interaction kind", named(&KINDS, f.kind), choices(&KINDS), p, |s, v| form(s).kind = v).w(120.0))
            .children(has_direction.then(|| pick(s, layer, "li-direction", "Direction", named(&DIRECTIONS, f.direction), choices(&DIRECTIONS), p, |s, v| form(s).direction = v).w(230.0)))
            .child(pick(s, layer, "li-contact", "Contact", contact, contacts, p, |s, v| form(s).contact = v).w(180.0))
            .children((pick_ticket && can(s, "tickets.view")).then(|| pick(s, layer, "li-ticket", "Ticket", ticket, tickets, p, |s, v| form(s).ticket = v).w(260.0))))
        .child(row().key("when").w_full().gap(8.0).items_center().flex_wrap()
            .child(t("When", BODY, p.muted))
            .child(field(&f.when, "li-when", "When it happened", "Now, or 2026-12-30 14:00", p, |s| &mut form(s).when, save).w(200.0))
            .children(has_minutes.then(|| field(&f.minutes, "li-minutes", "Interaction minutes", "Minutes", p, |s| &mut form(s).minutes, save).w(90.0))))
        .child(field(&f.subject, "li-subject", "Interaction subject", "Subject: what it was about", p, |s| &mut form(s).subject, save).w_full())
        .child(details)
        .child(row().key("buttons").w_full().gap(8.0).items_center()
            .child(button("li-save", "Log it", true, p).h(28.0).on_press(save))
            .child(button("li-cancel", "Cancel", false, p).h(28.0).on_press(|s: &mut State| {
                s.error = None;
                *slot(s) = None;
            }))
            .child(t("Kept as history: it cannot be changed later.", BODY, p.muted).wrap()))
}

fn label(group: &str) -> &str {
    match group {
        "" => "All",
        "interactions" => "Interactions",
        "tickets" => "Tickets",
        "money" => "Money",
        other => other,
    }
}

fn entry(x: &Entry, invoices: bool, p: &Pal) -> El {
    let e = &x.event;
    let mut what = e.title.clone();
    if !e.detail.is_empty() {
        what = format!("{what} · {}", e.detail);
    }
    if let Some(by) = &e.by {
        what = format!("{what} ({by})");
    }
    row().key(format!("{}-{}-{}", e.kind, e.id, e.at)).w_full().min_h(28.0).py(3.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(row().w(150.0).min_w(150.0).child(t(x.when.clone(), BODY, p.muted)))
        .child(col().w(0.0).grow(1.0).shrink().child(t(what, BODY, p.ink).wrap()))
        .children(match (e.ticket_id, e.invoice_id.filter(|_| invoices)) {
            (Some(id), _) => Some(button("open", "Open", false, p).label(format!("Open: {}", e.title)).on_press(move |s: &mut State| crate::ticket::open(s, id))),
            (None, Some(id)) => Some(button("open", "Open", false, p).label(format!("Open: {}", e.title)).on_press(move |s: &mut State| crate::invoices::open_on(s, None, "", Some(id)))),
            (None, None) => None,
        })
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let page = &s.clients.page;
    let v = page.timeline.as_ref()?;
    let filters = std::iter::once(String::new()).chain(v.groups.iter().cloned()).map(|g| {
        let on = page.filter == g;
        button(format!("filter-{g}"), label(&g), on, p).on_press(move |s: &mut State| s.clients.page.filter = g.clone())
    });
    let shown: Vec<El> = v.events.iter().filter(|x| page.filter.is_empty() || x.group == page.filter).map(|x| entry(x, can(s, "invoices.view"), p)).collect();
    let none = shown.is_empty().then(|| empty("Nothing here yet.", p));
    let more = v.more.then(|| {
        row().key("more").child(button("more", "Show more", false, p).on_press(|s: &mut State| {
            s.clients.page.limit += 100;
            reload(s);
        }))
    });
    Some(card("Timeline", p)
        .child(row().key("filters").gap(6.0).children(filters))
        .children((page.interaction.is_none() && can(s, "clients.create")).then(|| row().key("log").child(button("log-interaction", "Log interaction", false, p).h(28.0).on_press(open))))
        .children(page.interaction.as_ref().map(|f| {
            let contacts = page.summary.as_ref().map(|v| v.contacts.as_slice()).unwrap_or_default();
            form_view(s, f, contacts, true, p, layer)
        }))
        .children(none)
        .child(col().key("entries").w_full().children(shown))
        .children(more))
}
