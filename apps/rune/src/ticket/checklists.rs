//! The ticket's checklists: ticking their items and adding another from a template.

use super::act;
use crate::State;
use crate::backend::Ask;
use crate::theme::*;
use crate::widgets::{checkbox, pick};
use rune::{El, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Item {
    pub id: i64,
    pub text: String,
    pub done: bool,
}

#[derive(Deserialize, Clone)]
pub struct Line {
    pub item: Item,
    /// "Ticked by Avery Tech, Dec 14 3:10 PM", or "".
    pub last: String,
}

#[derive(Deserialize, Clone)]
pub struct Checklist {
    pub id: i64,
    pub name: String,
    pub progress: String,
    pub items: Vec<Line>,
}

#[derive(Deserialize, Clone)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub retired: bool,
}

#[derive(Default)]
pub struct Checklists {
    pub mine: Vec<Checklist>,
    pub templates: Vec<Template>,
}

/// The templates, asked once as the ticket opens.
pub fn load(s: &mut State) {
    s.ask("checklist_templates", json!({}), |s, t: Vec<Template>| s.ticket.checklists.templates = t);
}

pub fn reload(s: &mut State) {
    let id = s.ticket.id;
    s.ask("ticket_checklists", json!({ "ticketId": id }), move |s, c: Vec<Checklist>| {
        if s.ticket.id == id {
            s.ticket.checklists.mine = c;
        }
    });
}

pub fn scene(out: &mut Checklists, ask: &Ask, ticket: i64) -> Result<(), String> {
    out.mine = ask.get("ticket_checklists", json!({ "ticketId": ticket }))?;
    out.templates = ask.get("checklist_templates", json!({}))?;
    Ok(())
}

/// The section's content; nothing when there is nothing to show or add.
pub fn rows(s: &State, change: bool, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let c = &s.ticket.checklists;
    let mut out: Vec<El> = c.mine.iter().map(|list| {
        let items = list.items.iter().map(|line| {
            let (id, done) = (line.item.id, line.item.done);
            let tick = if change {
                checkbox(format!("item-{id}"), &line.item.text, &line.item.text, done, p, move |s| {
                    act(s, "tick_item", json!({ "itemId": id, "done": !done }), |_, _: Value| {});
                })
            } else {
                row().key(format!("item-{id}")).child(t(format!("{} {}", if done { "✓" } else { "·" }, line.item.text), BODY, p.ink))
            };
            col().key(format!("line-{id}")).w_full().child(tick)
                .children((!line.last.is_empty()).then(|| row().pl(22.0).child(cut(line.last.clone(), BODY, p.muted))))
        });
        col().key(format!("checklist-{}", list.id)).w_full().gap(3.0)
            .child(row().w_full().gap(8.0).child(row().w(0.0).grow(1.0).shrink().child(cut(list.name.clone(), STRONG, p.ink))).child(t(list.progress.clone(), BODY, p.muted)))
            .children(items)
    }).collect();
    let options: Vec<(String, i64)> = c.templates.iter().filter(|x| !x.retired).map(|x| (x.name.clone(), x.id)).collect();
    if change && !options.is_empty() {
        out.push(pick(s, layer, "add-checklist", "Add checklist", "Add a checklist".into(), options, p, |s, id: i64| {
            act(s, "add_checklist", json!({ "ticketId": s.ticket.id, "checklistId": id }), |_, _: Value| {});
        }).w_full());
    }
    out
}
