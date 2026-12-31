//! The client's timeline (#38): interactions, tickets opened and finished, and money, newest first.

use super::{can, reload};
use crate::State;
use crate::theme::*;
use crate::widgets::{card, empty};
use rune::{El, col, row};
use serde::Deserialize;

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

pub fn view(s: &State, p: &Pal) -> Option<El> {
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
        .children(none)
        .child(col().key("entries").w_full().children(shown))
        .children(more))
}
