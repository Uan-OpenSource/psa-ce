//! Contracts: a client's monthly fees, hourly rates and products. The list on the left, the chosen
//! contract or a new one on the right, with the client's unbilled time under it.

pub mod editor;
pub mod lines;

use crate::backend::Ask;
use crate::data::ClientRow;
use crate::theme::*;
use crate::widgets::pick;
use crate::{Screen, State};
use rune::{Cursor, El, ScrollSpec, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone)]
pub struct Row {
    pub id: i64,
    pub client_name: String,
    pub name: String,
    pub start: String,
    pub end: String,
    pub state: String,
    pub state_label: String,
    pub monthly: String,
}

#[derive(Default)]
pub struct Contracts {
    /// Only this client's.
    pub client: Option<i64>,
    pub rows: Vec<Row>,
    pub loaded: bool,
    pub clients: Vec<ClientRow>,
    /// Nothing while a new contract is typed.
    pub selected: Option<i64>,
    pub page: editor::Page,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

fn listed(v: &mut Contracts, rows: Vec<Row>) {
    let new = v.selected.is_none() && v.page.draft.as_ref().is_some_and(|d| d.id.is_none());
    if !new && !rows.iter().any(|r| Some(r.id) == v.selected) {
        v.selected = rows.first().map(|r| r.id);
    }
    v.rows = rows;
    v.loaded = true;
}

/// Reads the list and the chosen contract.
pub fn reload(s: &mut State) {
    editor::choices(s);
    let client = s.contracts.client;
    s.ask("contracts", json!({ "clientId": client }), move |s, rows: Vec<Row>| {
        if s.contracts.client == client {
            listed(&mut s.contracts, rows);
            editor::read(s);
        }
    });
}

pub fn load(s: &mut State) {
    if can(s, "clients.view") {
        s.ask("list_clients", json!({ "text": "" }), |s, c: Vec<ClientRow>| s.contracts.clients = c);
    }
    reload(s);
}

/// Someone else changed something: the list is read again, and the chosen contract unless it is
/// being changed.
pub fn refresh(s: &mut State) {
    if !editor::unsaved(&s.contracts.page) {
        return reload(s);
    }
    let client = s.contracts.client;
    s.ask("contracts", json!({ "clientId": client }), move |s, rows: Vec<Row>| {
        if s.contracts.client == client {
            listed(&mut s.contracts, rows);
        }
    });
}

fn choose(s: &mut State, id: i64) {
    // Pressing the one already open reads it again, which keeps what is typed.
    if s.contracts.selected != Some(id) && crate::leave::unsaved(s) {
        return crate::leave::ask(s, move |s, _| choose(s, id));
    }
    s.contracts.selected = Some(id);
    s.error = None;
    s.note = None;
    editor::read(s);
}

fn line(r: &Row, on: bool, p: &Pal) -> El {
    let id = r.id;
    let ink = if r.state == "ended" { p.muted } else { p.ink };
    let two = |a: String, b: String, f: rune::TextStyle| col().w_full().child(cut(a, f, ink)).child(cut(b, BODY, p.muted));
    let ends = if r.end.is_empty() { format!("From {}", r.start) } else { format!("{} to {}", r.start, r.end) };
    row().key(format!("contract-{id}")).w_full().py(4.0).px(10.0).gap(8.0).items_center().fill(if on { p.sel } else { p.panel })
        .border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("{} {}", r.client_name, r.name))
        .child(col().w(0.0).grow(1.0).shrink().child(two(r.client_name.clone(), r.name.clone(), if on { STRONG } else { BODY })))
        .child(col().w(170.0).min_w(170.0).child(two(r.state_label.clone(), ends, BODY)))
        .child(row().w(80.0).min_w(80.0).justify_end().child(t(r.monthly.clone(), STRONG, ink)))
        .on_press(move |s: &mut State| choose(s, id))
}

fn of_client(s: &mut State, client: Option<i64>) {
    if crate::leave::unsaved(s) {
        return crate::leave::ask(s, move |s, _| of_client(s, client));
    }
    s.contracts.client = client;
    s.contracts.selected = None;
    s.contracts.page = editor::Page::default();
    reload(s);
}

fn list(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let v = &s.contracts;
    let top = row().w_full().h(48.0).min_h(48.0).px(10.0).gap(8.0).items_center()
        .child(t("Contracts", TITLE, p.ink))
        .child(t(if v.loaded { format!("{} contract{}", v.rows.len(), if v.rows.len() == 1 { "" } else { "s" }) } else { "Loading…".into() }, BODY, p.muted))
        .child(row().grow(1.0))
        .children(can(s, "contracts.create").then(|| button("new-contract", "New contract", true, p).h(28.0).on_press(editor::new)));
    let current = v.clients.iter().find(|c| Some(c.id) == v.client).map(|c| c.name.clone()).unwrap_or_else(|| "All clients".into());
    let mut options = vec![("All clients".to_string(), None)];
    options.extend(v.clients.iter().map(|c| (c.name.clone(), Some(c.id))));
    let whose = pick(s, layer, "contracts-client", "Contracts of client", current, options, p, of_client);
    let none = (v.loaded && v.rows.is_empty()).then(|| row().key("none").padding(10.0).child(t("No contracts yet.", BODY, p.muted)));
    col().key("contract-list").w(440.0).min_w(440.0).h_full().fill(p.panel).border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(top)
        .child(row().w_full().px(10.0).pb(6.0).child(whose.w(0.0).grow(1.0).shrink()))
        .child(col().key("contract-rows").w_full().grow(1.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).scroll(ScrollSpec::default())
            .child(col().w_full().children(v.rows.iter().map(|r| line(r, Some(r.id) == v.selected, p))).children(none)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let list = list(s, p, layer);
    row().key("contracts").w_full().h_full().child(list).child(editor::view(s, p, layer))
}

/// The screen with this client's contracts.
pub fn open_on(s: &mut State, client: Option<i64>) {
    let v = &mut s.contracts;
    (v.client, v.selected, v.loaded, v.page) = (client, None, false, editor::Page::default());
    v.rows.clear();
    crate::shell::open(s, Screen::Contracts);
}

fn filled(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.contracts.clients = ask.get("list_clients", json!({ "text": "" }))?;
    let rows: Vec<Row> = ask.get("contracts", json!({ "clientId": null }))?;
    // One with products shows the most.
    s.contracts.selected = rows.iter().find(|r| r.client_name == "Evergreen Clinic").map(|r| r.id);
    listed(&mut s.contracts, rows);
    editor::scene(s, ask)
}

/// A contract as it is read.
pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    filled(s, ask)
}

/// The same, being changed.
pub fn scene_edit(s: &mut State, ask: &Ask) -> Result<(), String> {
    filled(s, ask)?;
    s.contracts.page.editing = true;
    Ok(())
}
