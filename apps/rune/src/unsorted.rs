//! Unsorted mail: email from senders who are no client's contact. Each one is given to a client,
//! which opens a ticket, or discarded. The menu names this screen only while something waits.

use crate::backend::Ask;
use crate::data::ClientRow;
use crate::theme::*;
use crate::widgets::{card, empty, pick};
use crate::{Screen, State};
use rune::{El, ScrollSpec, col, row};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Deserialize, Clone)]
pub struct Mail {
    pub id: i64,
    pub received: String,
    pub from: String,
    pub subject: String,
    pub body: String,
    pub why: String,
    pub attachments: i64,
}

#[derive(Default)]
pub struct Unsorted {
    /// How many wait, for the menu.
    pub count: i64,
    list: Option<Vec<Mail>>,
    clients: Vec<ClientRow>,
    /// The client chosen for each message.
    chosen: HashMap<i64, i64>,
}

#[derive(Deserialize)]
struct Head {
    unsorted_mail: i64,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

/// Asks how many wait; the server says none to a person who may not sort them.
pub fn count(s: &mut State) {
    s.ask("header", json!({}), |s, h: Head| s.unsorted.count = h.unsorted_mail);
}

pub fn load(s: &mut State) {
    s.ask("unsorted_mail", json!({}), |s, list: Vec<Mail>| {
        s.unsorted.count = list.len() as i64;
        s.unsorted.list = Some(list);
    });
    if can(s, "clients.view") {
        s.ask("list_clients", json!({ "text": "" }), |s, c: Vec<ClientRow>| s.unsorted.clients = c);
    }
}

/// Two made-up messages: the sample data has no mailbox.
pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.unsorted.clients = ask.get("list_clients", json!({ "text": "" }))?;
    let mail = |id, from: &str, subject: &str, body: &str, attachments| Mail {
        id,
        received: "09:12".into(),
        from: from.into(),
        subject: subject.into(),
        body: body.into(),
        why: "The sender is not a contact of any client.".into(),
        attachments,
    };
    s.unsorted.list = Some(vec![
        mail(1, "Dana Reyes <dana@newdentist.example>", "Printer will not print", "Hello,\n\nThe front desk printer stopped this morning. Can somebody look?\n\nThanks,\nDana", 1),
        mail(2, "info@parcel.example", "Your parcel is on its way", "Track it with the number below.", 0),
    ]);
    s.unsorted.count = 2;
    Ok(())
}

fn assign(s: &mut State, id: i64) {
    let Some(client) = s.unsorted.chosen.get(&id).copied() else {
        s.error = Some("Choose the client the email is from.".to_string());
        return;
    };
    s.change("assign_mail", json!({ "id": id, "clientId": client }), |s, ticket: i64| {
        crate::ticket::open(s, ticket);
        s.note = Some("Ticket opened from the email.".to_string());
    });
}

fn discard(s: &mut State, id: i64) {
    s.change("discard_mail", json!({ "id": id }), |s, _: Value| {
        s.note = Some("Email discarded.".to_string());
        load(s);
    });
}

fn message(s: &State, m: &Mail, p: &Pal, layer: &mut Vec<El>) -> El {
    let id = m.id;
    let files = match m.attachments {
        0 => String::new(),
        1 => " · 1 attachment".to_string(),
        n => format!(" · {n} attachments"),
    };
    let sorting = can(s, "tickets.create").then(|| {
        let chosen = s.unsorted.chosen.get(&id).copied();
        let current = s.unsorted.clients.iter().find(|c| Some(c.id) == chosen).map_or("Choose a client".to_string(), |c| c.name.clone());
        let options = s.unsorted.clients.iter().map(|c| (c.name.clone(), c.id)).collect();
        let which = pick(s, layer, format!("mail-client-{id}"), "Client", current, options, p, move |s, client: i64| {
            s.error = None;
            s.unsorted.chosen.insert(id, client);
        });
        row().key("sorting").w_full().gap(8.0).items_center()
            .child(which.w(260.0))
            .child(button(format!("assign-{id}"), "Open a ticket", chosen.is_some(), p).h(28.0).on_press(move |s: &mut State| assign(s, id)))
            .child(button(format!("discard-{id}"), "Discard", false, p).h(28.0).on_press(move |s: &mut State| discard(s, id)))
    });
    col().key(format!("mail-{id}")).w_full().padding(10.0).gap(6.0).radius(6.0).fill(p.panel).border(1.0, p.line)
        .child(row().key("top").w_full().gap(8.0).items_center()
            .child(row().w(0.0).grow(1.0).shrink().child(cut(m.subject.clone(), STRONG, p.ink)))
            .child(t(m.received.clone(), BODY, p.muted)))
        .child(t(format!("From {}{files}", m.from), BODY, p.ink).wrap())
        .child(t(m.why.clone(), BODY, p.muted).wrap())
        .child(col().key("body").w_full().max_h(120.0).scroll(ScrollSpec::default()).child(t(m.body.clone(), BODY, p.ink).wrap().selectable(true)))
        .children(sorting)
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let v = &s.unsorted;
    let head = row().key("unsorted-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(12.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(t("Unsorted mail", TITLE, p.ink))
        .child(t("Email from senders who are not a client's contact.", BODY, p.muted));
    let body = match &v.list {
        None => col().child(t("Loading…", BODY, p.muted)),
        Some(list) if list.is_empty() => card("Nothing waits", p).child(empty("Every email has been sorted.", p)),
        Some(list) => col().gap(10.0).children(list.iter().map(|m| message(s, m, p, layer))),
    };
    col().key("unsorted").w_full().h_full()
        .child(head)
        .child(col().key("unsorted-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(col().w_full().padding(12.0).child(body.w(820.0))))
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(s.note.as_deref().map(|n| banner(n, false, p)))
}

/// The menu entry: there while mail waits, or while the screen is showing.
pub fn waiting(s: &State) -> Option<String> {
    (s.unsorted.count > 0 || s.screen == Screen::Unsorted).then(|| format!("Unsorted mail ({})", s.unsorted.count))
}
