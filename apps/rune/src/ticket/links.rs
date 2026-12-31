//! What a ticket is linked to: its parent and child tickets, and the client's assets.

use super::act;
use crate::State;
use crate::backend::Ask;
use crate::theme::*;
use crate::widgets::{input_box, pick};
use rune::{Cursor, El, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Linked {
    pub id: i64,
    pub reference: String,
    pub title: String,
    pub status_chip: crate::data::Chip,
}

#[derive(Deserialize, Clone)]
pub struct Family {
    pub parent: Option<Linked>,
    pub children: Vec<Linked>,
    /// "2 of 3 children finished".
    pub children_done: String,
}

#[derive(Deserialize)]
struct Tickets {
    links: Family,
}

#[derive(Deserialize, Clone)]
pub struct AssetLink {
    pub asset_id: i64,
    pub asset: String,
    pub type_name: String,
    pub serial: String,
    pub said: String,
    pub current: bool,
}

#[derive(Deserialize, Clone)]
pub struct ClientAsset {
    pub asset: AssetName,
    pub type_name: String,
}

#[derive(Deserialize, Clone)]
pub struct AssetName {
    pub id: i64,
    pub name: String,
}

#[derive(Default)]
pub struct Links {
    pub family: Option<Family>,
    pub assets: Vec<AssetLink>,
    /// The client's assets, to link one.
    pub choices: Vec<ClientAsset>,
    /// A ticket's number as typed.
    reference: TextEdit,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

pub fn reload(s: &mut State) {
    let id = s.ticket.id;
    s.ask("ticket_links", json!({ "ticketId": id }), move |s, v: Tickets| {
        if s.ticket.id == id {
            s.ticket.links.family = Some(v.links);
        }
    });
    if can(s, "assets.view") {
        s.ask("ticket_assets", json!({ "ticketId": id }), move |s, v: Vec<AssetLink>| {
            if s.ticket.id == id {
                s.ticket.links.assets = v;
            }
        });
    }
}

/// The client's assets, once the ticket says who the client is.
pub fn choices(s: &mut State, client: i64) {
    if can(s, "assets.view") && can(s, "tickets.edit") {
        let id = s.ticket.id;
        s.ask("client_assets", json!({ "clientId": client, "retired": false, "text": "" }), move |s, v: Vec<ClientAsset>| {
            if s.ticket.id == id {
                s.ticket.links.choices = v;
            }
        });
    }
}

pub fn scene(out: &mut Links, ask: &Ask, ticket: i64, client: i64) -> Result<(), String> {
    out.family = Some(ask.get::<Tickets>("ticket_links", json!({ "ticketId": ticket }))?.links);
    out.assets = ask.get("ticket_assets", json!({ "ticketId": ticket }))?;
    out.choices = ask.get("client_assets", json!({ "clientId": client, "retired": false, "text": "" }))?;
    Ok(())
}

fn link(s: &mut State, as_parent: bool) {
    let other = s.ticket.links.reference.text.trim().to_string();
    if other.is_empty() {
        s.note = None;
        s.error = Some("Type the other ticket's number.".to_string());
        return;
    }
    act(s, "link_ticket", json!({ "ticketId": s.ticket.id, "other": other, "asParent": as_parent }), |s, said: String| {
        s.ticket.links.reference = TextEdit::default();
        s.note = Some(said);
    });
}

fn unlink(child: i64, label: String, p: &Pal) -> El {
    button(format!("unlink-{child}"), "Unlink", false, p).h(22.0).label(label)
        .on_press(move |s: &mut State| act(s, "unlink_ticket", json!({ "childId": child }), |_, _: Value| {}))
}

/// A linked ticket's row; pressing its words opens it.
fn ticket(l: &Linked, what: &str, p: &Pal) -> El {
    let id = l.id;
    row().key(format!("linked-{id}")).w_full().gap(8.0).items_center()
        .child(row().w(44.0).min_w(44.0).child(t(what, BODY, p.muted)))
        .child(row().key(format!("open-linked-{id}")).w(0.0).grow(1.0).shrink().cursor(Cursor::Pointer).focusable(true).role("button")
            .label(format!("Open {}", l.reference))
            .child(cut(format!("{} {}", l.reference, l.title), BODY, p.accent))
            .on_press(move |s: &mut State| crate::ticket::open(s, id)))
        .child(t(l.status_chip.name.clone(), BODY, chip_colour(&l.status_chip.colour, p)))
}

pub fn tickets(s: &State, change: bool, p: &Pal) -> Vec<El> {
    let v = &s.ticket.links;
    let here = s.ticket.id;
    let mut out = Vec::new();
    if let Some(f) = &v.family {
        if let Some(parent) = &f.parent {
            out.push(ticket(parent, "Parent", p).children(change.then(|| unlink(here, format!("Unlink parent {}", parent.reference), p))));
        }
        out.extend(f.children.iter().map(|c| ticket(c, "Child", p).children(change.then(|| unlink(c.id, format!("Unlink child {}", c.reference), p)))));
        if !f.children.is_empty() {
            out.push(t(f.children_done.clone(), BODY, p.muted).key("children-done"));
        }
    }
    if change {
        let input = text_input(&v.reference, BODY).key("link-ref").label("Ticket number to link".to_string()).color(p.ink)
            .placeholder("Ticket number".to_string(), p.muted).single_line()
            .on_edit(|s: &mut State| &mut s.ticket.links.reference)
            .on_submit(|s: &mut State, _: &mut Tx| link(s, false));
        out.push(row().key("linking").w_full().gap(6.0).items_center()
            .child(input_box(input, p).w(0.0).grow(1.0).shrink())
            .child(button("link-child", "Add as child", false, p).h(28.0).on_press(|s: &mut State| link(s, false)))
            .child(button("link-parent", "Make it the parent", false, p).h(28.0).on_press(|s: &mut State| link(s, true))));
    } else if out.is_empty() {
        out.push(t("None", BODY, p.muted).key("no-links"));
    }
    out
}

pub fn assets(s: &State, change: bool, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    if !can(s, "assets.view") {
        return Vec::new();
    }
    let v = &s.ticket.links;
    let mut out: Vec<El> = v.assets.iter().filter(|a| a.current).map(|a| {
        let id = a.asset_id;
        let about = [a.type_name.as_str(), &a.serial].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        row().key(format!("asset-{id}")).w_full().gap(8.0).items_center()
            .child(col().w(0.0).grow(1.0).shrink().child(cut(a.asset.clone(), BODY, p.ink)).child(cut(format!("{about} · {}", a.said), SMALL, p.muted)))
            .children(change.then(|| button(format!("unlink-asset-{id}"), "Unlink", false, p).h(22.0).label(format!("Unlink asset {}", a.asset))
                .on_press(move |s: &mut State| act(s, "unlink_asset", json!({ "ticketId": s.ticket.id, "assetId": id }), |_, _: Value| {}))))
    }).collect();
    let options: Vec<(String, i64)> = v.choices.iter().filter(|c| !v.assets.iter().any(|a| a.current && a.asset_id == c.asset.id))
        .map(|c| (format!("{} ({})", c.asset.name, c.type_name), c.asset.id)).collect();
    if change && !options.is_empty() {
        out.push(pick(s, layer, "link-asset", "Link asset", "Link an asset".into(), options, p, |s, id: i64| {
            act(s, "link_asset", json!({ "ticketId": s.ticket.id, "assetId": id }), |_, _: Value| {});
        }).w_full());
    } else if out.is_empty() {
        out.push(t("None", BODY, p.muted).key("no-assets"));
    }
    out
}
