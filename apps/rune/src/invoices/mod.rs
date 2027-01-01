//! Invoices: the figures, the generate line and the list on the left; on the right the chosen
//! invoice. A draft is edited and finalized there; a finalized one takes payments and credits.
//! Every amount is shown as the server wrote it and sent as it was typed.

mod detail;
mod money;

use crate::backend::Ask;
use crate::data::ClientRow;
use crate::lists::{self, By, Of};
use crate::theme::*;
use crate::widgets::{input_box, pick};
use crate::{Screen, State};
use rune::{Cursor, El, ScrollSpec, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Head {
    pub id: i64,
    pub client: String,
    pub state: String,
    pub period_start: String,
    pub total: i64,
}

#[derive(Deserialize, Clone)]
pub struct Row {
    pub summary: Head,
    pub number: String,
    pub period: String,
    pub issued: String,
    pub due: String,
    pub total: String,
    pub state_label: String,
}

#[derive(Deserialize, Clone)]
pub struct Figure {
    pub set: String,
    pub label: String,
    pub count: i64,
    pub amount: String,
}

#[derive(Default)]
pub struct Invoices {
    /// Only this client's.
    pub client: Option<i64>,
    /// "" (drafts and finalized), "draft", "finalized", or a set: "open", "overdue", "paid30".
    pub show: String,
    pub rows: Vec<Row>,
    pub loaded: bool,
    pub clients: Vec<ClientRow>,
    pub figures: Vec<Figure>,
    pub selected: Option<i64>,
    /// The day whose billing period is generated.
    pub day: TextEdit,
    pub page: detail::Page,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

fn request(v: &Invoices) -> Value {
    let (state, set) = match v.show.as_str() {
        "draft" | "finalized" => (json!(v.show), Value::Null),
        "" => (Value::Null, Value::Null),
        set => (Value::Null, json!(set)),
    };
    json!({ "clientId": v.client, "state": state, "set": set })
}

/// The one already chosen if it is listed, else the first.
fn listed(v: &mut Invoices, rows: Vec<Row>) {
    if !rows.iter().any(|r| Some(r.summary.id) == v.selected) {
        v.selected = rows.first().map(|r| r.summary.id);
    }
    v.rows = rows;
    v.loaded = true;
}

/// Reads the list, the figures above it and the chosen invoice.
pub fn reload(s: &mut State) {
    let asked = request(&s.invoices);
    let now = asked.clone();
    s.ask("invoices", asked, move |s, rows: Vec<Row>| {
        if request(&s.invoices) == now {
            listed(&mut s.invoices, rows);
            detail::read(s);
        }
    });
    let client = s.invoices.client;
    s.ask("invoice_glance", json!({ "clientId": client }), move |s, f: Vec<Figure>| {
        if s.invoices.client == client {
            s.invoices.figures = f;
        }
    });
}

/// Someone else changed something. What is being typed on the invoice stays; a question waiting
/// to be confirmed is asked again.
pub fn refresh(s: &mut State) {
    s.invoices.page.confirming = false;
    reload(s);
}

/// What a saved view keeps of the list's filters.
pub fn view_filters(s: &State) -> Value {
    let v = &s.invoices;
    let state = matches!(v.show.as_str(), "draft" | "finalized");
    json!({ "filter": v.client, "stateFilter": if state { v.show.as_str() } else { "" }, "setOf": if state { "" } else { v.show.as_str() } })
}

pub fn apply_view(s: &mut State, filters: &Value) {
    let word = |key: &str| filters[key].as_str().unwrap_or_default().to_string();
    s.invoices.client = filters["filter"].as_i64();
    s.invoices.show = Some(word("setOf")).filter(|x| !x.is_empty()).unwrap_or_else(|| word("stateFilter"));
    reload(s);
}

pub fn load(s: &mut State) {
    lists::load(s, Of::Invoices);
    s.invoices.page.confirming = false;
    if can(s, "clients.view") {
        s.ask("list_clients", json!({ "text": "" }), |s, c: Vec<ClientRow>| s.invoices.clients = c);
    }
    if s.invoices.day.text.is_empty() {
        s.ask("today", json!({}), |s, day: String| {
            if s.invoices.day.text.is_empty() {
                let mut day = TextEdit::new(day);
                crate::widgets::carry(&s.invoices.day, &mut day);
                s.invoices.day = day;
            }
        });
    }
    reload(s);
}

/// The screen showing one client's invoices, one set of them, or one invoice.
pub fn open_on(s: &mut State, client: Option<i64>, show: &str, invoice: Option<i64>) {
    let v = &mut s.invoices;
    (v.client, v.show, v.selected, v.loaded) = (client, show.to_string(), invoice, false);
    v.rows.clear();
    crate::shell::open(s, Screen::Invoices);
}

#[derive(Deserialize)]
struct Due {
    summary: DueHead,
}

#[derive(Deserialize)]
struct DueHead {
    id: i64,
    due_on: Option<String>,
}

/// One client's invoices at the unpaid one that has been due longest. A draft takes no payment,
/// so it is never the one.
pub fn open_oldest_unpaid(s: &mut State, client: i64) {
    let from = s.screen;
    s.ask("invoices", json!({ "clientId": client, "state": null, "set": "open" }), move |s, rows: Vec<Due>| {
        // The person has gone elsewhere meanwhile.
        if s.screen == from {
            // The dates as stored: the list's own are written for reading.
            let oldest = rows.iter().min_by_key(|r| (&r.summary.due_on, r.summary.id)).map(|r| r.summary.id);
            open_on(s, Some(client), "", oldest);
        }
    });
}

fn choose(s: &mut State, id: i64) {
    s.invoices.selected = Some(id);
    s.invoices.page.confirming = false;
    s.error = None;
    s.note = None;
    detail::read(s);
}

/// The next or previous invoice in the list, by the arrow keys or J and K.
pub fn step(s: &mut State, by: i64, tx: &mut Tx) {
    let v = &s.invoices;
    let rows = lists::ordered(s, Of::Invoices, &v.rows, sorted_by);
    let at = rows.iter().position(|r| Some(r.summary.id) == v.selected).map_or(0, |i| i as i64 + by);
    if let Some(id) = rows.get(at.clamp(0, rows.len().saturating_sub(1) as i64) as usize).map(|r| r.summary.id) {
        choose(s, id);
        tx.scroll_into_view(format!("invoice-{id}"));
    }
}

fn generate(s: &mut State) {
    if !can(s, "invoices.create") {
        return;
    }
    let on = s.invoices.day.text.clone();
    let done = |s: &mut State, answer: Value| {
        // One client's draft is chosen; for all of them the server says what it did.
        match answer {
            Value::String(said) => s.note = Some(said),
            made => {
                s.note = Some("Draft made.".into());
                s.invoices.selected = made.as_i64();
            }
        }
        reload(s);
    };
    match s.invoices.client {
        Some(client) => s.change("generate_invoice", json!({ "clientId": client, "on": on }), done),
        None => s.change("generate_invoices", json!({ "on": on }), done),
    }
}

/// One figure above the list. Pressing it shows its invoices; pressing it again shows all.
fn figure(f: &Figure, on: bool, p: &Pal) -> El {
    let set = f.set.clone();
    let amount = if f.set == "overdue" && f.count > 0 { p.bad } else { p.ink };
    col().key(format!("figure-{}", f.set)).w(0.0).grow(1.0).shrink().px(8.0).py(4.0).radius(6.0).border(1.0, if on { p.accent } else { p.line })
        .fill(if on { p.sel } else { p.panel }).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Show {}", f.label))
        .child(cut(f.amount.clone(), TITLE, amount))
        .child(cut(format!("{} ({})", if f.set == "paid30" { "Paid, 30 days" } else { f.label.as_str() }, f.count), rune::TextStyle::new(11.0, 400.0).family(rune::tok::Family::Named("Inter")), p.muted))
        .on_press(move |s: &mut State| {
            s.invoices.show = if on { String::new() } else { set.clone() };
            s.error = None;
            s.note = None;
            reload(s);
        })
}

fn sorted_by(r: &Row, column: &str) -> By {
    match column {
        "client" => By::Text(r.summary.client.clone()),
        "period" => By::Text(r.summary.period_start.clone()),
        "state" => By::Text(r.state_label.clone()),
        "total" => By::Number(r.summary.total),
        // A draft has no number: it counts as none.
        _ => By::Text(if r.summary.state == "draft" { String::new() } else { r.number.clone() }),
    }
}

fn line(r: &Row, on: bool, columns: &[&lists::Column], p: &Pal) -> El {
    let id = r.summary.id;
    let draft = r.summary.state == "draft";
    let out = row().key(format!("invoice-{id}")).w_full().h(30.0).min_h(30.0).px(10.0).gap(8.0).items_center().fill(if on { p.sel } else { p.panel })
        .border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("{} {}", r.number, r.summary.client))
        .on_press(move |s: &mut State| choose(s, id));
    let cells = columns.iter().map(|c| match c.key {
        "client" => cut(r.summary.client.clone(), if on { STRONG } else { BODY }, p.ink),
        "period" => cut(r.period.clone(), BODY, p.ink),
        "state" => cut(r.state_label.clone(), BODY, if draft { p.muted } else { p.ink }),
        "total" => t(r.total.clone(), STRONG, p.ink),
        _ => cut(r.number.clone(), BODY, if draft { p.muted } else { p.ink }),
    }).collect();
    lists::with_menu(lists::fill(out, columns, cells), Of::Invoices, id)
}

fn row_menu(s: &State, layer: &mut Vec<El>, p: &Pal) {
    let Some(r) = lists::menu_row(s, Of::Invoices).and_then(|id| s.invoices.rows.iter().find(|r| r.summary.id == id)) else { return };
    let (id, name) = (r.summary.id, r.summary.client.clone());
    let mut items = vec![("row-open", "Open", lists::act(move |s, _| choose(s, id)))];
    if r.summary.state != "draft" {
        items.push(("row-pdf", "Open PDF", lists::act(move |s, _| {
            choose(s, id);
            crate::files::save(s, "save_invoice_pdf", json!({ "invoiceId": id }), format!("invoice:{id}"), crate::files::After::Open);
        })));
    }
    if let Some(client) = s.invoices.clients.iter().find(|c| c.name == name).map(|c| c.id) {
        items.push(("row-client", "Only this client's invoices", lists::act(move |s, _| {
            s.invoices.client = Some(client);
            reload(s);
        })));
    }
    lists::menu(s, layer, items, p);
}

fn list(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let v = &s.invoices;
    let top = row().w_full().h(48.0).min_h(48.0).px(10.0).gap(8.0).items_center()
        .child(t("Invoices", TITLE, p.ink))
        .child(t(if v.loaded { format!("{} invoice{}", v.rows.len(), if v.rows.len() == 1 { "" } else { "s" }) } else { "Loading…".into() }, BODY, p.muted));
    let figures = row().key("figures").w_full().px(10.0).pb(6.0).gap(6.0).children(v.figures.iter().map(|f| figure(f, v.show == f.set, p)));
    let make = can(s, "invoices.create").then(|| {
        let day = text_input(&v.day, BODY).key("in-day").label("Generate for day".to_string()).color(p.ink).placeholder("2027-01-15".to_string(), p.muted).single_line()
            .on_edit(|s: &mut State| &mut s.invoices.day)
            .on_submit(|s: &mut State, _: &mut Tx| generate(s));
        row().key("generate").w_full().px(10.0).py(6.0).gap(8.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(t("Billing period of", BODY, p.muted))
            .child(crate::picker::beside(input_box(day, p).w(120.0), "in-day", &v.day.text, p, |s| &mut s.invoices.day))
            .child(button("generate-drafts", if v.client.is_some() { "Generate draft" } else { "Generate drafts" }, true, p).h(28.0).on_press(generate))
    });
    let current = v.clients.iter().find(|c| Some(c.id) == v.client).map(|c| c.name.clone()).unwrap_or_else(|| "All clients".into());
    let mut options = vec![("All clients".to_string(), None)];
    options.extend(v.clients.iter().map(|c| (c.name.clone(), Some(c.id))));
    let whose = pick(s, layer, "invoices-client", "Invoices of client", current, options, p, |s, v| {
        s.invoices.client = v;
        reload(s);
    });
    let shows = [("Drafts and finalized", ""), ("Drafts", "draft"), ("Finalized", "finalized"), ("Open", "open"), ("Overdue", "overdue"), ("Paid, last 30 days", "paid30")];
    let current = shows.iter().find(|x| x.1 == v.show).map(|x| x.0).unwrap_or_default().to_string();
    let state = pick(s, layer, "invoices-state", "Invoice state", current, shows.iter().map(|x| (x.0.to_string(), x.1)).collect(), p, |s, v: &str| {
        s.invoices.show = v.to_string();
        reload(s);
    });
    let tools = row().w_full().px(10.0).py(6.0).gap(8.0).items_center().border_sides([1.0, 0.0, 1.0, 0.0], p.line)
        .child(whose.w(0.0).grow(1.0).shrink())
        .child(state.w(190.0));
    let views = row().key("views-row").w_full().px(10.0).py(4.0).child(lists::toolbar(s, Of::Invoices, layer, p));
    let columns = lists::shown(s, Of::Invoices);
    let head = row().key("columns").w_full().h(26.0).min_h(26.0).px(10.0).gap(8.0).items_center().border_sides([1.0, 0.0, 1.0, 0.0], p.line);
    let head = lists::header(s, Of::Invoices, head, &columns, p);
    let rows = lists::ordered(s, Of::Invoices, &v.rows, sorted_by);
    row_menu(s, layer, p);
    let none = (v.loaded && v.rows.is_empty()).then(|| row().key("none").padding(10.0).child(t("No invoices yet. Choose a day and generate drafts.", BODY, p.muted).wrap()));
    col().key("invoice-list").w(540.0).min_w(540.0).h_full().fill(p.panel).border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(top)
        .child(figures)
        .children(make)
        .child(tools)
        .child(views)
        .child(head)
        .child(col().key("invoice-rows").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default())
            .child(col().w_full().children(rows.into_iter().map(|r| line(r, Some(r.summary.id) == v.selected, &columns, p))).children(none)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let list = list(s, p, layer);
    row().key("invoices").w_full().h_full().child(list).child(detail::view(s, p, layer))
}

/// The list with the invoice `wanted` picks from it open.
fn filled(s: &mut State, ask: &Ask, wanted: impl Fn(&Row) -> bool) -> Result<(), String> {
    s.invoices.clients = ask.get("list_clients", json!({ "text": "" }))?;
    s.invoices.day = TextEdit::new(ask.get::<String>("today", json!({}))?);
    s.invoices.figures = ask.get("invoice_glance", json!({ "clientId": null }))?;
    let rows: Vec<Row> = ask.get("invoices", request(&s.invoices))?;
    s.invoices.selected = rows.iter().find(|r| wanted(r)).map(|r| r.summary.id);
    listed(&mut s.invoices, rows);
    detail::scene(s, ask)
}

/// A finalized invoice with something still owed, as an administrator sees it.
pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.invoices.show = "open".into();
    filled(s, ask, |_| true)
}

/// A draft.
pub fn scene_draft(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.invoices.show = "draft".into();
    filled(s, ask, |_| true)
}
