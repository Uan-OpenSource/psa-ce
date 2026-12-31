//! The Clients screen: the list with its search on the left, the chosen client's page on the right.

mod edit;
pub mod forms;
mod money;
mod recurring;
mod summary;
mod timeline;
mod work;

use crate::State;
use crate::backend::{self, Ask};
use crate::data::ClientRow;
use crate::theme::*;
use crate::widgets::input_box;
use rune::{Cursor, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, row, text_input};
use serde_json::json;

#[derive(Default)]
pub struct Clients {
    pub rows: Vec<ClientRow>,
    pub loaded: bool,
    pub search: TextEdit,
    pub selected: Option<i64>,
    pub page: Page,
    /// The new-or-change form that is open.
    pub form: Option<forms::Form>,
}

/// What the server has said about the chosen client. A part it has not answered yet is empty.
#[derive(Default)]
pub struct Page {
    pub id: i64,
    pub summary: Option<summary::Summary>,
    pub overdue: Option<summary::Overdue>,
    pub glance: Option<summary::Glance>,
    pub timeline: Option<timeline::Timeline>,
    pub money: money::Money,
    pub work: work::Work,
    /// The billing forms that are open.
    pub edit: edit::Edit,
    pub ticket_form: Option<recurring::Form>,
    /// Which timeline entries are shown ("" is all) and how many have been asked for.
    pub filter: String,
    pub limit: i64,
}

type Part = backend::Part<Page>;

fn part<T: serde::de::DeserializeOwned>(cmd: &'static str, args: serde_json::Value, put: impl FnOnce(&mut Page, T) + Send + 'static) -> Part {
    backend::part(cmd, args, put)
}

/// Asks for part of the chosen client's page. An answer is dropped if another client has been
/// chosen meanwhile.
fn ask(s: &mut State, parts: Vec<Part>) {
    let id = s.clients.page.id;
    s.ask_parts(parts, move |s| (s.clients.page.id == id).then_some(&mut s.clients.page));
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

/// Every part of the page this person may see.
fn parts(s: &State) -> Vec<Part> {
    let of = json!({ "clientId": s.clients.page.id });
    let mut out = vec![
        part("client_summary", of.clone(), |p, v| p.summary = Some(v)),
        part("client_overdue", of.clone(), |p, v| p.overdue = v),
        part("client_timeline", json!({ "clientId": s.clients.page.id, "limit": s.clients.page.limit }), |p, v| p.timeline = Some(v)),
    ];
    if can(s, "dashboard_money.view") {
        out.push(part("client_glance", of, |p, v| p.glance = Some(v)));
    }
    out.extend(money::parts(s));
    out.extend(work::parts(s));
    out
}

/// Reads the chosen client's page. What is showing for the same client stays until the new answers
/// are in.
pub fn reload(s: &mut State) {
    let Some(id) = s.clients.selected else {
        s.clients.page = Page::default();
        return;
    };
    if s.clients.page.id != id {
        s.clients.page = Page { id, limit: 100, ..Page::default() };
    }
    let wanted = parts(s);
    ask(s, wanted);
}

/// the first one that it does.
pub fn load(s: &mut State) {
    let text = s.clients.search.text.clone();
    s.ask("list_clients", json!({ "text": text }), move |s, rows: Vec<ClientRow>| {
        // Ignore the answer to letters that have since changed.
        if s.clients.search.text == text {
            listed(&mut s.clients, rows);
            reload(s);
        }
    });
}

fn listed(c: &mut Clients, rows: Vec<ClientRow>) {
    if !rows.iter().any(|r| Some(r.id) == c.selected) {
        c.selected = rows.first().map(|r| r.id);
    }
    c.rows = rows;
    c.loaded = true;
}

pub fn select(s: &mut State, id: i64) {
    s.clients.selected = Some(id);
    s.clients.form = None;
    s.error = None;
    s.note = None;
    reload(s);
}

pub fn selected(s: &State) -> Option<&ClientRow> {
    s.clients.rows.iter().find(|r| Some(r.id) == s.clients.selected)
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    let rows = ask.get("list_clients", json!({ "text": "" }))?;
    listed(&mut s.clients, rows);
    let id = s.clients.selected.ok_or("there are no clients")?;
    s.clients.page = Page { id, limit: 100, ..Page::default() };
    let wanted = parts(s);
    ask.fill(&mut s.clients.page, wanted)
}

/// The client page with the billing and plan forms open.
pub fn scene_edit(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene(s, ask)?;
    let m = &s.clients.page.money;
    let (billing, plan) = (edit::billing_form(m), m.recurring.as_ref().map(|r| edit::plan_form(&r.plan)));
    (s.clients.page.edit.billing, s.clients.page.edit.plan) = (billing, plan);
    Ok(())
}

fn search_key(s: &mut State, e: &KeyEvent, _: &mut Tx) -> bool {
    if e.key != Key::Escape || s.clients.search.text.is_empty() {
        return false;
    }
    s.clients.search = TextEdit::default();
    load(s);
    true
}

fn line(r: &ClientRow, on: bool, p: &Pal) -> El {
    let id = r.id;
    row().key(format!("client-{id}")).w_full().h(28.0).min_h(28.0).px(10.0).gap(8.0).items_center().fill(if on { p.sel } else { p.panel })
        .border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true).role("button").label(r.name.clone())
        .child(row().w(0.0).grow(1.0).shrink().child(cut(r.name.clone(), if on { STRONG } else { BODY }, p.ink)))
        .child(row().w(104.0).min_w(104.0).child(cut(r.phone.clone(), BODY, p.muted)))
        .child(row().w(28.0).min_w(28.0).child(t(r.open_tickets.to_string(), BODY, p.ink)))
        .on_press(move |s: &mut State| select(s, id))
}

fn list(s: &State, p: &Pal) -> El {
    let c = &s.clients;
    let search = text_input(&c.search, BODY).key("client-search").label("Search clients".to_string()).color(p.ink)
        .placeholder("Search clients".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.clients.search)
        .on_input_change(|s: &mut State, _: &mut Tx| load(s))
        .on_input_key(search_key);
    let top = row().w_full().h(48.0).min_h(48.0).px(10.0).gap(8.0).items_center()
        .child(t("Clients", TITLE, p.ink))
        .child(t(if c.loaded { format!("{} client{}", c.rows.len(), if c.rows.len() == 1 { "" } else { "s" }) } else { "Loading…".into() }, BODY, p.muted))
        .child(row().grow(1.0))
        .children(can(s, "clients.create").then(|| button("new-client", "New client", false, p).on_press(forms::new_client)));
    let head = row().w_full().h(26.0).min_h(26.0).px(10.0).gap(8.0).items_center().border_sides([1.0, 0.0, 1.0, 0.0], p.line)
        .child(row().w(0.0).grow(1.0).shrink().child(t("Client", SMALL, p.muted)))
        .child(row().w(104.0).min_w(104.0).child(t("Phone", SMALL, p.muted)))
        .child(row().w(28.0).min_w(28.0).child(t("Open", SMALL, p.muted)));
    let none = (c.loaded && c.rows.is_empty()).then(|| {
        row().key("none").padding(10.0).child(t(if c.search.text.is_empty() { "No clients yet." } else { "No clients match." }, BODY, p.muted))
    });
    col().key("client-list").w(340.0).min_w(340.0).h_full().fill(p.panel).border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(top)
        .child(col().w_full().px(10.0).py(4.0).child(input_box(search, p).w_full()))
        .child(head)
        .child(col().key("client-rows").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default())
            .child(col().w_full().children(c.rows.iter().map(|r| line(r, Some(r.id) == c.selected, p))).children(none)))
}

fn page(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    // A new client has no page yet: the form is all there is.
    if let Some(new) = s.clients.form.as_ref().filter(|f| f.kind == forms::Kind::Client && f.id == 0).and_then(|_| forms::view(s, forms::Kind::Client, p)) {
        return col().key("new-client-page").w(0.0).grow(1.0).shrink().h_full()
            .child(col().w(480.0).padding(12.0).child(new))
            .children(s.error.as_deref().map(|e| banner(e, true, p)));
    }
    let Some(c) = selected(s) else {
        return col().key("no-client").w(0.0).grow(1.0).shrink().h_full().padding(16.0)
            .children(s.error.as_deref().map(|e| banner(e, true, p)))
            .child(t(if s.clients.loaded { "Choose a client." } else { "Loading…" }, BODY, p.muted));
    };
    let head = row().key("client-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(12.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(row().key("name").shrink().child(cut(c.name.clone(), TITLE, p.ink)))
        .child(t(c.phone.clone(), BODY, p.muted))
        .child(t(format!("{} open tickets", c.open_tickets), BODY, p.muted))
        .child(row().grow(1.0))
        .children(can(s, "clients.edit").then(|| button("edit-client", "Edit", false, p).h(28.0).label("Edit client".to_string()).on_press(forms::edit_client)))
        .children(can(s, "tickets.create").then(|| button("client-new-ticket", "New ticket", true, p).h(28.0).on_press(new_ticket)))
        .children(can(s, "tickets.view").then(|| {
            let (id, name) = (c.id, c.name.clone());
            button("show-tickets", "Show tickets", false, p).h(28.0).on_press(move |s: &mut State| crate::queue::show_client(s, id, name.clone()))
        }));
    let mut body = col().w_full().padding(12.0).gap(12.0);
    if s.clients.page.id == c.id {
        body = body.children(forms::view(s, forms::Kind::Client, p))
            .children(summary::view(s, p))
            .children(money::view(s, p, layer))
            .children(work::view(s, p, layer))
            .children(timeline::view(s, p));
    }
    col().key("client-page").w(0.0).grow(1.0).shrink().h_full()
        .child(head)
        // The header stays; everything under it scrolls as one, so nothing is squeezed off the window.
        .child(col().key(format!("client-scroll-{}", c.id)).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
        // Below the page, so a message never moves what was just pressed.
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(s.note.as_deref().map(|n| banner(n, false, p)))
}

/// New ticket with the open client already chosen.
pub fn new_ticket(s: &mut State, tx: &mut Tx) {
    if let Some(client) = selected(s).cloned() {
        crate::new_ticket::open_for(s, client, tx);
    }
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    row().key("clients").w_full().h_full().child(list(s, p)).child(page(s, p, layer))
}
