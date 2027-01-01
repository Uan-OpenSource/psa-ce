//! The top of the side menu: the search box that looks in everything this person may open (#98),
//! the "+ New" menu, and signing out at the bottom. The server decides what a search may return.

use crate::theme::*;
use crate::widgets::input_box;
use crate::{Screen, State};
use rune::{Align, Cursor, El, Key, KeyEvent, ScrollSpec, Side, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Hit {
    pub kind: String,
    pub id: i64,
    pub title: String,
    pub detail: String,
    pub client_id: Option<i64>,
}

#[derive(Default)]
pub struct Search {
    pub text: TextEdit,
    /// What answers the text now in the box; None while it is being looked for.
    pub hits: Option<Vec<Hit>>,
}

fn look(s: &mut State) {
    let text = s.search.text.text.trim().to_string();
    s.search.hits = None;
    if text.is_empty() {
        s.menu = None;
        return;
    }
    s.menu = Some("search".into());
    s.ask("search", json!({ "text": text }), move |s, hits: Vec<Hit>| {
        // Ignore the answer to letters that have since changed.
        if s.search.text.text.trim() == text {
            s.search.hits = Some(hits);
        }
    });
}

fn close(s: &mut State) {
    s.search = Search::default();
    s.menu = None;
}

/// Opens what was found, where it lives.
fn open(s: &mut State, hit: &Hit) {
    close(s);
    let client = hit.client_id.unwrap_or(0);
    match hit.kind.as_str() {
        "ticket" => crate::ticket::open(s, hit.id),
        "client" | "contact" => {
            s.clients.search = TextEdit::default();
            s.clients.selected = Some(if hit.kind == "client" { hit.id } else { client });
            s.clients.form = None;
            crate::shell::open(s, Screen::Clients);
        }
        "invoice" => crate::invoices::open_on(s, None, "", Some(hit.id)),
        "quote" => {
            (s.quotes.client, s.quotes.selected) = (None, Some(hit.id));
            s.quotes.page = Default::default();
            crate::shell::open(s, Screen::Quotes);
        }
        "asset" => crate::assets::show(s, client, hit.id),
        _ => {}
    }
}

fn search_key(s: &mut State, e: &KeyEvent, _: &mut Tx) -> bool {
    match e.key {
        Key::Escape if !s.search.text.text.is_empty() => close(s),
        Key::Enter => {
            if let Some(first) = s.search.hits.as_ref().and_then(|h| h.first().cloned()) {
                if crate::leave::unsaved(s) {
                    crate::leave::ask(s, move |s, _| open(s, &first));
                } else {
                    open(s, &first);
                }
            }
        }
        _ => return false,
    }
    true
}

fn results(s: &State, p: &Pal) -> El {
    let body = match &s.search.hits {
        None => vec![row().key("searching").px(10.0).h(26.0).items_center().child(t("Searching…", BODY, p.muted))],
        Some(h) if h.is_empty() => vec![row().key("no-hits").px(10.0).h(26.0).items_center().child(t("Nothing found.", BODY, p.muted))],
        Some(h) => h.iter().map(|hit| {
            let chosen = hit.clone();
            let kind = hit.kind[..1].to_uppercase() + &hit.kind[1..];
            row().key(format!("hit-{}-{}", hit.kind, hit.id)).w_full().py(3.0).px(10.0).gap(8.0).items_center().radius(4.0).hover_fill(p.sel)
                .cursor(Cursor::Pointer).focusable(true).role("button").label(format!("{kind}: {}", hit.title))
                .child(row().w(56.0).min_w(56.0).child(t(kind, SMALL, p.muted)))
                .child(col().w(0.0).grow(1.0).shrink().child(cut(hit.title.clone(), BODY, p.ink)).child(cut(hit.detail.clone(), SMALL, p.muted)))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    let hit = chosen.clone();
                    crate::leave::then(s, tx, move |s, _| open(s, &hit));
                })
        }).collect(),
    };
    col().key("search-results").anchored_fit("global-search", Side::Bottom, Align::Start, 6.0).w(440.0).max_h(460.0).padding(4.0).radius(6.0)
        .fill(p.panel).border(1.0, p.line)
        .child(col().min_h(0.0).shrink().w_full().scroll(ScrollSpec::default()).children(body))
}

const CREATE: [(&str, &str, &str); 6] = [
    ("ticket", "Ticket", "tickets.create"),
    ("client", "Client", "clients.create"),
    ("contact", "Contact", "clients.create"),
    ("quote", "Quote", "quotes.create"),
    ("project", "Project", "projects.create"),
    ("asset", "Asset", "assets.create"),
];

fn create(s: &mut State, what: &str, tx: &mut Tx) {
    s.menu = None;
    match what {
        "ticket" => crate::new_ticket::open(s, tx),
        "client" => {
            crate::shell::open(s, Screen::Clients);
            crate::clients::forms::new_client(s, tx);
        }
        // For the client open on the Clients screen, else the one last open there, else the first.
        "contact" => {
            if s.screen != Screen::Clients {
                s.clients.search = TextEdit::default();
                crate::shell::open(s, Screen::Clients);
            }
            crate::clients::forms::contact(s, None, tx);
        }
        // The form starts from the list of clients, so it opens when that has answered.
        "quote" => {
            crate::shell::open(s, Screen::Quotes);
            s.ask("list_clients", json!({ "text": "" }), |s, c| {
                s.quotes.clients = c;
                if s.screen == Screen::Quotes {
                    crate::quotes::detail::empty_draft(s);
                }
            });
        }
        "project" => {
            crate::shell::open(s, Screen::Projects);
            s.ask("list_clients", json!({ "text": "" }), |s, c| {
                s.projects.clients = c;
                if s.screen == Screen::Projects {
                    crate::projects::blank(s);
                }
            });
        }
        _ => crate::assets::add_for(s, None),
    }
}

/// The search box and "+ New", above the screens' names.
pub fn view(s: &State, p: &Pal) -> El {
    let input = text_input(&s.search.text, BODY).key("global-search").label("Search everything".to_string()).color(p.ink)
        .placeholder("Search (Ctrl+K)".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.search.text)
        .on_input_change(|s: &mut State, _: &mut Tx| look(s))
        .on_input_key(search_key);
    let may = CREATE.iter().any(|c| s.me.as_ref().is_some_and(|m| m.can(c.2)));
    col().key("topbar").w_full().gap(4.0).pb(4.0)
        .child(input_box(input, p).w_full())
        .children(may.then(|| button("new-menu", "+ New", false, p).w_full().h(28.0).on_press(|s: &mut State| {
            s.menu = if s.menu.as_deref() == Some("new") { None } else { Some("new".into()) };
        })))
}

/// The open drop-down of the box or the button, drawn over everything.
pub fn popups(s: &State, p: &Pal, layer: &mut Vec<El>) {
    let which = match s.menu.as_deref() {
        Some(m @ ("search" | "new")) => m,
        _ => return,
    };
    layer.push(row().key("menu-backdrop").absolute(0.0, 0.0).w_full().h_full().on_press(|s: &mut State| s.menu = None));
    if which == "search" {
        layer.push(results(s, p));
        return;
    }
    let items = CREATE.iter().filter(|c| s.me.as_ref().is_some_and(|m| m.can(c.2))).map(|(key, label, _)| {
        let key = *key;
        row().key(format!("create-{key}")).w_full().h(28.0).px(10.0).items_center().radius(4.0).hover_fill(p.sel)
            .cursor(Cursor::Pointer).focusable(true).role("button").label(format!("New {}", label.to_lowercase()))
            .child(t(*label, BODY, p.ink))
            .on_press(move |s: &mut State, tx: &mut Tx| crate::leave::then(s, tx, move |s, tx| create(s, key, tx)))
    });
    layer.push(col().key("new-list").anchored_fit("new-menu", Side::Bottom, Align::Start, 2.0).w(180.0).padding(4.0).radius(6.0)
        .fill(p.panel).border(1.0, p.line).on_escape(|s: &mut State, _| s.menu = None).children(items));
}

fn sign_out(s: &mut State) {
    s.change("sign_out", json!({}), |s, _: Value| crate::team::start_again(s));
}

pub fn sign_out_button(p: &Pal) -> El {
    button("sign-out", "Sign out", false, p).on_press(|s: &mut State, tx: &mut Tx| crate::leave::then(s, tx, |s, _| sign_out(s)))
}

/// The box with something typed and what was found.
pub fn scene(s: &mut State, ask: &crate::backend::Ask) -> Result<(), String> {
    crate::queue::scene(s, ask)?;
    s.search.text = TextEdit::new("acme".to_string());
    s.search.hits = Some(ask.get("search", json!({ "text": "acme" }))?);
    s.menu = Some("search".into());
    Ok(())
}
