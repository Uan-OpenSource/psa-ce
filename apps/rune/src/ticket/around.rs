//! What the page says about things around the ticket: the client's overdue invoices, the SLA
//! escalations, a timer running on another ticket, and the calls, emails, meetings and notes
//! logged against it.

use super::Detail;
use crate::State;
use crate::clients::timeline::{self, Form};
use crate::theme::*;
use rune::{El, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone)]
pub struct Overdue {
    pub sentence: String,
}

#[derive(Deserialize, Clone)]
pub struct Escalation {
    /// "Resolution 90%".
    pub what: String,
    pub when: String,
}

/// The signed-in person's running timer.
#[derive(Deserialize, Clone)]
pub struct Timer {
    pub ticket_id: i64,
    pub reference: String,
    pub started_at: i64,
}

#[derive(Deserialize)]
struct Header {
    timer: Option<Timer>,
}

#[derive(Deserialize, Clone)]
pub struct Interaction {
    pub id: i64,
    pub subject: String,
    pub details: String,
}

#[derive(Deserialize, Clone)]
pub struct Logged {
    pub interaction: Interaction,
    pub headline: String,
    pub when: String,
}

#[derive(Default)]
pub struct Around {
    pub overdue: Option<Overdue>,
    pub escalations: Vec<Escalation>,
    /// A timer running on another ticket.
    pub elsewhere: Option<Timer>,
    pub interactions: Vec<Logged>,
    /// The interaction being written down.
    pub form: Option<Form>,
    pub contacts: Vec<crate::clients::summary::Contact>,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

/// The server asks for both rights to list a ticket's interactions.
fn may_see(s: &State) -> bool {
    can(s, "clients.view") && can(s, "tickets.view")
}

/// Asks for everything here but the overdue invoices, which need the client (`client`).
pub fn reload(s: &mut State) {
    let id = s.ticket.id;
    s.ask("ticket_escalations", json!({ "ticketId": id }), move |s, list: Vec<Escalation>| {
        if s.ticket.id == id {
            s.ticket.around.escalations = list;
        }
    });
    s.ask("header", json!({}), move |s, h: Header| {
        if s.ticket.id == id {
            s.ticket.around.elsewhere = h.timer.filter(|t| t.ticket_id != id);
        }
    });
    if may_see(s) {
        s.ask("ticket_interactions", json!({ "ticketId": id }), move |s, list: Vec<Logged>| {
            if s.ticket.id == id {
                s.ticket.around.interactions = list;
            }
        });
    }
}

pub fn client(s: &mut State, client: i64) {
    let id = s.ticket.id;
    s.ask("client_overdue", json!({ "clientId": client }), move |s, overdue: Option<Overdue>| {
        if s.ticket.id == id {
            s.ticket.around.overdue = overdue;
        }
    });
}

pub fn banner(s: &State, p: &Pal) -> Option<El> {
    let o = s.ticket.around.overdue.as_ref()?;
    Some(col().key("overdue-invoices").w_full().px(12.0).py(6.0).fill(p.bad_soft).child(t(o.sentence.clone(), STRONG, p.bad).wrap()))
}

/// "● T-000123 1:02:03": opens the ticket the timer runs on.
pub fn chip(s: &State, p: &Pal) -> Option<El> {
    let timer = s.ticket.around.elsewhere.as_ref()?;
    let id = timer.ticket_id;
    let words = format!("● {} {}", timer.reference, super::side::hms(s.ticket.now - timer.started_at));
    Some(button("timer-elsewhere", &words, false, p).label(format!("Open {}, where your timer runs", timer.reference))
        .on_press(move |s: &mut State| super::open(s, id)))
}

pub fn escalated(s: &State) -> Option<String> {
    let list = &s.ticket.around.escalations;
    (!list.is_empty()).then(|| list.iter().map(|x| format!("{} {}", x.what, x.when)).collect::<Vec<_>>().join("; "))
}

/// For the pictures of the ticket page.
pub fn scene(out: &mut Around, ask: &crate::backend::Ask, id: i64, client: i64) -> Result<(), String> {
    out.overdue = ask.get("client_overdue", json!({ "clientId": client }))?;
    out.escalations = ask.get("ticket_escalations", json!({ "ticketId": id }))?;
    out.interactions = ask.get("ticket_interactions", json!({ "ticketId": id }))?;
    let header: Header = ask.get("header", json!({}))?;
    out.elsewhere = header.timer.filter(|t| t.ticket_id != id);
    Ok(())
}

fn open_form(s: &mut State) {
    let Some(d) = &s.ticket.detail else { return };
    let (client, contact, ticket) = (d.client.id, d.contact.as_ref().map(|c| c.id), d.ticket.id);
    s.error = None;
    s.note = None;
    s.ticket.around.form = Some(Form { contact, ticket: Some(ticket), ..Form::call() });
    s.ask("contacts", json!({ "clientId": client }), move |s, contacts: Vec<crate::clients::summary::Contact>| {
        if s.ticket.id == ticket {
            s.ticket.around.contacts = contacts;
        }
    });
}

/// The Interactions section; nothing for a person who may not see them.
pub fn section(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> Option<Vec<El>> {
    if !may_see(s) {
        return None;
    }
    let a = &s.ticket.around;
    let mut out: Vec<El> = a.interactions.iter().map(|x| {
        let i = &x.interaction;
        col().key(format!("interaction-{}", i.id)).w_full().gap(2.0)
            .child(t(format!("{} · {}", x.headline, x.when), STRONG, p.ink).wrap())
            .child(t(i.subject.clone(), BODY, p.ink).wrap())
            .children((!i.details.is_empty()).then(|| t(i.details.clone(), BODY, p.muted).key("details").wrap()))
    }).collect();
    if out.is_empty() {
        out.push(t("No calls, emails, meetings or notes logged against this ticket.", BODY, p.muted).key("no-interactions").wrap());
    }
    match &a.form {
        Some(f) => out.push(timeline::form_view(s, f, &a.contacts, false, p, layer)),
        None if can(s, "clients.create") && d.merged_into.is_none() => {
            out.push(row().key("log").child(button("log-interaction", "Log interaction", false, p).h(28.0).on_press(open_form)));
        }
        None => {}
    }
    Some(out)
}
