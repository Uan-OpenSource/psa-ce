//! The client summary: money at a glance, then cards for tickets, money owed, unbilled work,
//! contracts, contacts, sites and notes.

use super::forms::{self, Kind};
use super::can;
use crate::State;
use crate::theme::*;
use crate::widgets::{card, empty};
use rune::{Cursor, El, Tx, col, row};
use serde::Deserialize;

#[derive(Deserialize, Clone)]
pub struct Ticket {
    pub id: i64,
    pub reference: String,
    pub title: String,
    pub age: String,
    pub late: bool,
}

#[derive(Deserialize, Clone)]
pub struct Owed {
    pub current: String,
    pub days_1_30: String,
    pub days_31_60: String,
    pub over_60: String,
    pub total: String,
}

#[derive(Deserialize, Clone)]
pub struct Contract {
    pub id: i64,
    pub name: String,
    pub monthly: String,
    pub ends: String,
}

#[derive(Deserialize, Clone)]
pub struct Contact {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub phone: String,
}

#[derive(Deserialize, Clone)]
pub struct Site {
    pub id: i64,
    pub name: String,
    pub address: String,
}

#[derive(Deserialize, Clone)]
pub struct Record {
    pub notes: String,
}

/// The parts of `client_summary` this page reads.
#[derive(Deserialize, Clone)]
pub struct Summary {
    pub client: Record,
    pub show_tickets: bool,
    pub show_money: bool,
    pub show_contracts: bool,
    pub open: i64,
    pub overdue: i64,
    pub oldest: Vec<Ticket>,
    pub late: Vec<Ticket>,
    pub owed: Owed,
    pub unbilled_hours: String,
    pub unbilled_amount: String,
    pub uncovered_hours: String,
    pub unbilled_pieces: i64,
    pub contracts: Vec<Contract>,
    pub contacts: Vec<Contact>,
    pub locations: Vec<Site>,
}

#[derive(Deserialize, Clone)]
pub struct Overdue {
    pub sentence: String,
}

#[derive(Deserialize, Clone)]
pub struct Glance {
    pub balance: String,
    pub prepaid: Option<String>,
    pub credit: String,
    pub invoiced: String,
    pub invoices: i64,
}

/// A card with a button at the end of its title.
fn card_with(title: &str, action: Option<El>, p: &Pal) -> El {
    let head = row().key("card-head").w_full().gap(8.0).items_center().child(t(title, STRONG, p.ink)).child(row().grow(1.0)).children(action);
    col().key(format!("card-{title}")).w_full().padding(10.0).gap(6.0).radius(6.0).fill(p.panel).border(1.0, p.line).child(head)
}

/// A label and a value on one line.
fn fact(label: &str, value: &str, f: rune::TextStyle, p: &Pal) -> El {
    let value = if value.is_empty() { "—" } else { value };
    row().key(format!("fact-{label}")).w_full().gap(8.0).child(row().w(100.0).min_w(100.0).child(t(label, BODY, p.muted))).child(t(value, f, p.ink))
}

fn tickets(label: &str, list: &[Ticket], p: &Pal) -> Vec<El> {
    if list.is_empty() {
        return Vec::new();
    }
    let mut out = vec![t(label, SMALL, p.muted).key(format!("{label}-head"))];
    out.extend(list.iter().map(|x| {
        let id = x.id;
        row().key(format!("{label}-{id}")).w_full().h(24.0).gap(8.0).items_center().radius(4.0).hover_fill(p.sunk)
            .cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open {}", x.reference))
            .child(row().w(76.0).min_w(76.0).child(t(x.reference.clone(), BODY, p.accent)))
            .child(row().w(0.0).grow(1.0).shrink().child(cut(x.title.clone(), BODY, p.ink)))
            .child(t(x.age.clone(), if x.late { STRONG } else { BODY }, if x.late { p.bad } else { p.muted }))
            .on_press(move |s: &mut State| crate::ticket::open(s, id))
    }));
    out
}

/// The client's invoices, all of them or one set.
fn invoices_of(client: i64, show: &'static str) -> impl Fn(&mut State) + 'static {
    move |s| crate::invoices::open_on(s, Some(client), show, None)
}

fn tiles(g: &Glance, client: i64, open: bool, p: &Pal) -> El {
    // Prepay hours and credit have a section further down; the tile goes to it.
    let to = |tile: El, section: &'static str| {
        tile.hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Go to {section}"))
            .on_press(move |_: &mut State, tx: &mut Tx| tx.scroll_into_view(format!("card-{section}")))
    };
    let tile = |key: &str, label: String, value: String| {
        col().key(format!("glance-{key}")).w(0.0).grow(1.0).shrink().px(10.0).py(6.0).gap(2.0).radius(6.0).fill(p.panel).border(1.0, p.line)
            .child(cut(value, TITLE, p.ink))
            .child(cut(label, BODY, p.muted))
    };
    // The balance and the total open the invoices behind them, for someone who may see them.
    let list = |tile: El, show: &'static str, said: &str| {
        if !open {
            return tile;
        }
        tile.hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label(said.to_string()).on_press(invoices_of(client, show))
    };
    row().key("glance").w_full().gap(8.0)
        .child(list(tile("balance", "Balance".into(), g.balance.clone()), "open", "Open invoices still owing"))
        .child(to(tile("prepaid", "Prepay hours".into(), g.prepaid.clone().unwrap_or_else(|| "None".into())), "Prepaid hours"))
        .child(to(tile("credit", "Credit".into(), g.credit.clone()), "Credit on account"))
        .child(list(tile("invoiced", format!("Total invoiced ({})", g.invoices), g.invoiced.clone()), "finalized", "Every finalized invoice"))
}

fn ticket_card(v: &Summary, p: &Pal) -> El {
    let late = t(format!("{} late", v.overdue), if v.overdue > 0 { STRONG } else { BODY }, if v.overdue > 0 { p.bad } else { p.ink });
    card("Tickets", p)
        .child(row().key("counts").gap(4.0).child(t(format!("{} open,", v.open), BODY, p.ink)).child(late))
        .children(tickets("LATE", &v.late, p))
        .children(tickets("OLDEST OPEN", &v.oldest, p))
}

fn money_cards(v: &Summary, client: i64, open: bool, contracts: bool, p: &Pal) -> [El; 2] {
    let o = &v.owed;
    let link = open.then(|| button("to-invoices", "Invoices", false, p).h(22.0).on_press(invoices_of(client, "")));
    let owed = card_with("Money owed", link, p)
        .child(fact("Current", &o.current, BODY, p))
        .child(fact("1–30 days", &o.days_1_30, BODY, p))
        .child(fact("31–60 days", &o.days_31_60, BODY, p))
        .child(fact("Over 60", &o.over_60, BODY, p))
        .child(fact("Owed", &o.total, STRONG, p));
    let unbilled = card_with("Unbilled work", to_contracts("to-unbilled", "Unbilled time", client, contracts && v.show_contracts, p), p)
        .child(t(format!("{} in {} pieces, {} at contract rates", v.unbilled_hours, v.unbilled_pieces, v.unbilled_amount), BODY, p.ink).wrap())
        .children((v.uncovered_hours != "0.00 h").then(|| empty(&format!("{} not covered by a contract", v.uncovered_hours), p)));
    [owed, unbilled]
}

/// A button to the client's contracts, for someone who may see them.
fn to_contracts(key: &str, label: &str, client: i64, open: bool, p: &Pal) -> Option<El> {
    open.then(|| button(key.to_string(), label, false, p).h(22.0).on_press(move |s: &mut State| crate::contracts::open_on(s, Some(client))))
}

fn contract_card(v: &Summary, client: i64, open: bool, p: &Pal) -> El {
    let rows = v.contracts.iter().map(|c| {
        row().key(format!("contract-{}", c.id)).w_full().gap(8.0)
            .child(row().w(0.0).grow(1.0).shrink().child(cut(c.name.clone(), BODY, p.ink)))
            .children((!c.monthly.is_empty()).then(|| t(format!("{}/mo", c.monthly), BODY, p.ink)))
            .child(t(c.ends.clone(), BODY, p.muted))
    });
    card_with("Contracts", to_contracts("to-contracts", "Contracts", client, open, p), p).children(v.contracts.is_empty().then(|| empty("No active contract.", p))).children(rows)
}

fn contact_card(s: &State, v: &Summary, p: &Pal) -> El {
    let edit = can(s, "clients.edit");
    let rows = v.contacts.iter().map(|c| {
        let picked = c.clone();
        row().key(format!("contact-{}", c.id)).w_full().h(26.0).gap(8.0).items_center()
            .child(row().w(0.0).grow(1.0).shrink().child(cut(c.name.clone(), BODY, p.ink)))
            .child(row().w(0.0).grow(1.6).shrink().child(cut(c.email.clone(), BODY, p.muted)))
            .child(row().w(84.0).min_w(84.0).child(cut(c.phone.clone(), BODY, p.ink)))
            .children(edit.then(|| {
                button("edit", "Edit", false, p).h(22.0).label(format!("Edit {}", c.name)).on_press(move |s: &mut State, tx: &mut Tx| forms::contact(s, Some(&picked), tx))
            }))
    });
    let add = can(s, "clients.create").then(|| button("new-contact", "New contact", false, p).h(22.0).on_press(|s: &mut State, tx: &mut Tx| forms::contact(s, None, tx)));
    card_with("Contacts", add, p)
        .children(v.contacts.is_empty().then(|| empty("No contacts yet.", p)))
        .children(rows)
        .children(forms::view(s, Kind::Contact, p))
}

fn site_card(s: &State, v: &Summary, p: &Pal) -> El {
    let edit = can(s, "clients.edit");
    let rows = v.locations.iter().map(|l| {
        let picked = l.clone();
        row().key(format!("site-{}", l.id)).w_full().gap(8.0).items_start()
            .child(col().w(0.0).grow(1.0).shrink().gap(2.0).child(t(l.name.clone(), STRONG, p.ink)).child(t(l.address.clone(), BODY, p.muted).wrap()))
            .children(edit.then(|| {
                button("edit", "Edit", false, p).h(22.0).label(format!("Edit {}", l.name)).on_press(move |s: &mut State, tx: &mut Tx| forms::site(s, Some(&picked), tx))
            }))
    });
    let add = edit.then(|| button("new-site", "New site", false, p).h(22.0).on_press(|s: &mut State, tx: &mut Tx| forms::site(s, None, tx)));
    card_with("Sites", add, p)
        .children(v.locations.is_empty().then(|| empty("No sites yet.", p)))
        .children(rows)
        .children(forms::view(s, Kind::Site, p))
}

fn notes_card(s: &State, v: &Summary, p: &Pal) -> El {
    let notes = &v.client.notes;
    let form = forms::view(s, Kind::Notes, p);
    let change = (can(s, "clients.edit") && form.is_none()).then(|| button("edit-notes", "Edit notes", false, p).h(22.0).on_press(forms::notes));
    let shown = form.is_none();
    card_with("Notes", change, p)
        .children((shown && notes.is_empty()).then(|| empty("Anything the team should know about this client goes here.", p)))
        .children((shown && !notes.is_empty()).then(|| t(notes.clone(), BODY, p.ink).key("notes").wrap()))
        .children(form)
}

pub fn view(s: &State, p: &Pal) -> Vec<El> {
    let page = &s.clients.page;
    let mut out = Vec::new();
    out.extend(page.overdue.as_ref().map(|o| banner(&o.sentence, true, p).key("client-overdue")));
    let invoices = can(s, "invoices.view");
    let contracts = can(s, "contracts.view");
    out.extend(page.glance.as_ref().map(|g| tiles(g, page.id, invoices, p)));
    let Some(v) = &page.summary else { return out };
    let half = || col().w(0.0).grow(1.0).shrink().gap(12.0);
    let mut left = half().key("left");
    if v.show_tickets {
        left = left.child(ticket_card(v, p));
    }
    if v.show_money {
        left = left.children(money_cards(v, page.id, invoices, contracts, p));
    }
    if v.show_contracts {
        left = left.child(contract_card(v, page.id, contracts, p));
    }
    let right = half().key("right").child(contact_card(s, v, p)).child(site_card(s, v, p)).child(notes_card(s, v, p));
    out.push(row().key("cards").w_full().gap(12.0).items_start().child(left).child(right));
    out
}
