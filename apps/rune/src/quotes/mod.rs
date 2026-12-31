//! Quotes: the list on the left; on the right the chosen quote with its newest version, what can
//! be done in its state, and every version. Totals and the margin come from the server.

pub mod detail;

use crate::backend::Ask;
use crate::data::ClientRow;
use crate::theme::*;
use crate::widgets::pick;
use crate::State;
use rune::{Cursor, El, ScrollSpec, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone)]
pub struct Row {
    pub id: i64,
    pub client: String,
    pub reference: String,
    pub title: String,
    pub state: String,
    pub state_label: String,
    pub one_off: String,
    pub monthly: String,
    pub became: String,
}

#[derive(Default)]
pub struct Quotes {
    /// Only this client's.
    pub client: Option<i64>,
    pub rows: Vec<Row>,
    pub loaded: bool,
    pub clients: Vec<ClientRow>,
    /// Nothing while a new quote is typed.
    pub selected: Option<i64>,
    pub page: detail::Page,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

fn listed(v: &mut Quotes, rows: Vec<Row>) {
    let new = v.selected.is_none() && v.page.draft.as_ref().is_some_and(|d| d.id.is_none());
    if !new && !rows.iter().any(|r| Some(r.id) == v.selected) {
        v.selected = rows.first().map(|r| r.id);
    }
    v.rows = rows;
    v.loaded = true;
}

/// Reads the list and the chosen quote.
pub fn reload(s: &mut State) {
    let client = s.quotes.client;
    s.ask("quotes", json!({ "clientId": client }), move |s, rows: Vec<Row>| {
        if s.quotes.client == client {
            listed(&mut s.quotes, rows);
            detail::read(s);
        }
    });
    detail::picks(s);
}

pub fn load(s: &mut State) {
    if can(s, "clients.view") {
        s.ask("list_clients", json!({ "text": "" }), |s, c: Vec<ClientRow>| s.quotes.clients = c);
    }
    reload(s);
}

/// Someone else changed something: the list is read again, and the chosen quote unless its draft
/// holds something not yet saved.
pub fn refresh(s: &mut State) {
    if !detail::unsaved(&s.quotes.page) {
        return reload(s);
    }
    let client = s.quotes.client;
    s.ask("quotes", json!({ "clientId": client }), move |s, rows: Vec<Row>| {
        if s.quotes.client == client {
            listed(&mut s.quotes, rows);
        }
    });
}

fn choose(s: &mut State, id: i64) {
    s.quotes.selected = Some(id);
    s.error = None;
    s.note = None;
    detail::read(s);
}

fn line(r: &Row, on: bool, p: &Pal) -> El {
    let id = r.id;
    let dim = r.state == "declined" || r.state == "expired";
    let ink = if dim { p.muted } else { p.ink };
    let two = |a: String, b: String, f: rune::TextStyle| col().w_full().child(cut(a, f, ink)).child(cut(b, BODY, p.muted));
    let monthly = if r.monthly.is_empty() { String::new() } else { format!("{}/mo", r.monthly) };
    row().key(format!("quote-{id}")).w_full().py(4.0).px(10.0).gap(8.0).items_center().fill(if on { p.sel } else { p.panel })
        .border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("{} {}", r.reference, r.title))
        .child(col().w(0.0).grow(1.0).shrink().child(two(r.title.clone(), format!("{} · {}", r.reference, r.client), if on { STRONG } else { BODY })))
        .child(col().w(90.0).min_w(90.0).child(two(r.state_label.clone(), r.became.clone(), BODY)))
        .child(col().w(90.0).min_w(90.0)
            .child(row().w_full().justify_end().child(t(r.one_off.clone(), STRONG, ink)))
            .child(row().w_full().justify_end().child(t(monthly, BODY, p.muted))))
        .on_press(move |s: &mut State| choose(s, id))
}

fn list(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let v = &s.quotes;
    let top = row().w_full().h(48.0).min_h(48.0).px(10.0).gap(8.0).items_center()
        .child(t("Quotes", TITLE, p.ink))
        .child(t(if v.loaded { format!("{} quote{}", v.rows.len(), if v.rows.len() == 1 { "" } else { "s" }) } else { "Loading…".into() }, BODY, p.muted))
        .child(row().grow(1.0))
        .children(can(s, "quotes.create").then(|| button("new-quote", "New quote", true, p).h(28.0).on_press(detail::new)));
    let current = v.clients.iter().find(|c| Some(c.id) == v.client).map(|c| c.name.clone()).unwrap_or_else(|| "All clients".into());
    let mut options = vec![("All clients".to_string(), None)];
    options.extend(v.clients.iter().map(|c| (c.name.clone(), Some(c.id))));
    let whose = pick(s, layer, "quotes-client", "Quotes of client", current, options, p, |s, v| {
        s.quotes.client = v;
        s.quotes.selected = None;
        s.quotes.page = detail::Page::default();
        reload(s);
    });
    let none = (v.loaded && v.rows.is_empty()).then(|| row().key("none").padding(10.0).child(t("No quotes yet.", BODY, p.muted)));
    col().key("quote-list").w(440.0).min_w(440.0).h_full().fill(p.panel).border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(top)
        .child(row().w_full().px(10.0).pb(6.0).child(whose.w(0.0).grow(1.0).shrink()))
        .child(col().key("quote-rows").w_full().grow(1.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).scroll(ScrollSpec::default())
            .child(col().w_full().children(v.rows.iter().map(|r| line(r, Some(r.id) == v.selected, p))).children(none)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let list = list(s, p, layer);
    row().key("quotes").w_full().h_full().child(list).child(detail::view(s, p, layer))
}

fn filled(s: &mut State, ask: &Ask, wanted: &str) -> Result<(), String> {
    s.quotes.clients = ask.get("list_clients", json!({ "text": "" }))?;
    let rows: Vec<Row> = ask.get("quotes", json!({ "clientId": null }))?;
    s.quotes.selected = rows.iter().find(|r| r.state == wanted).map(|r| r.id);
    listed(&mut s.quotes, rows);
    detail::scene(s, ask)
}

/// A draft, being edited.
pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    filled(s, ask, "draft")
}

/// An accepted one, ready to be converted.
pub fn scene_accepted(s: &mut State, ask: &Ask) -> Result<(), String> {
    filled(s, ask, "accepted")
}
