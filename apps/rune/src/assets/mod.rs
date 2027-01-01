//! Assets across clients: the list with its search and filters, sorted and paged by the server,
//! and on the right the asset that was pressed, or the form for a new or changed one.

mod form;
mod import;

use crate::backend::Ask;
use crate::theme::*;
use crate::widgets::{input_box, pick};
use crate::State;
use crate::files::{self, After, Dialog};
use crate::lists::{self, Of};
use rune::{col, row, text_input, Cursor, El, FileDialogOptions, Key, KeyEvent, ScrollSpec, TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

/// How many rows one page of the list asks for.
const PAGE: i64 = 200;

#[derive(Deserialize, Clone)]
pub struct Row {
    pub id: i64,
    pub client: String,
    pub name: String,
    pub type_name: String,
    pub billable: bool,
    pub serial: String,
    pub hostname: String,
    pub make_model: String,
    pub location: String,
    pub warranty: String,
    pub warranty_end: String,
    pub source_label: String,
    pub retired: bool,
    pub last_seen: String,
}

#[derive(Deserialize, Default)]
pub struct Page {
    pub rows: Vec<Row>,
    pub total: i64,
}

#[derive(Deserialize, Clone)]
pub struct Named {
    pub id: i64,
    pub name: String,
}

#[derive(Deserialize, Clone)]
pub struct Location {
    pub id: i64,
    pub client_id: i64,
    pub name: String,
}

#[derive(Deserialize, Clone)]
pub struct TypeField {
    pub name: String,
    pub kind: String,
    pub retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct AssetType {
    pub id: i64,
    pub name: String,
    pub fields: Vec<TypeField>,
    pub retired: bool,
}

/// What the filters and the form choose from.
#[derive(Deserialize, Default)]
pub struct Picks {
    pub clients: Vec<Named>,
    pub locations: Vec<Location>,
    pub types: Vec<AssetType>,
}

#[derive(Deserialize, Clone)]
pub struct Asset {
    pub id: i64,
    pub client_id: i64,
    pub type_id: i64,
    pub name: String,
    pub location_id: Option<i64>,
    pub serial: String,
    pub warranty_end: Option<String>,
    pub notes: String,
    pub external_source: Option<String>,
    pub external_id: Option<String>,
    pub retired: bool,
    pub hostname: String,
    pub manufacturer: String,
    pub model: String,
    pub source: String,
    pub import_batch_id: Option<i64>,
    pub hand_fields: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub struct FieldValue {
    pub name: String,
    pub kind: String,
    pub value: String,
}

#[derive(Deserialize, Clone)]
pub struct Alert {
    pub name: String,
    pub severity: String,
    pub first_seen: String,
}

/// One asset as `asset_detail` answers it.
#[derive(Deserialize, Clone)]
pub struct Detail {
    pub asset: Asset,
    pub type_name: String,
    pub location: String,
    pub warranty_text: String,
    pub fields: Vec<FieldValue>,
    pub alerts_below: Vec<Alert>,
}

#[derive(Default)]
pub struct Assets {
    pub search: TextEdit,
    pub client: Option<i64>,
    pub kind: Option<i64>,
    pub billable: Option<bool>,
    pub source: Option<&'static str>,
    /// "active", "retired" or "all".
    pub state: &'static str,
    pub warranty_days: Option<i64>,
    /// Empty is the server's own order: client, then name.
    pub sort: &'static str,
    pub descending: bool,
    pub offset: i64,
    pub page: Page,
    pub loaded: bool,
    /// Counts the questions asked, so an answer to an earlier one is dropped.
    asked: u64,
    pub picks: Picks,
    /// The asset whose details are wanted or showing.
    pub wanted: Option<i64>,
    pub open: Option<Detail>,
    pub form: Option<form::Form>,
    /// The import page, in place of the list.
    pub import: Option<import::Import>,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

fn request(a: &Assets) -> Value {
    json!({
        "query": {
            "text": a.search.text.clone(),
            "client_id": a.client,
            "type_id": a.kind,
            "billable": a.billable,
            "source": a.source,
            "state": if a.state.is_empty() { "active" } else { a.state },
            "warranty_days": a.warranty_days,
        },
        "sort": { "column": if a.sort.is_empty() { "default" } else { a.sort }, "descending": a.descending },
        "offset": a.offset,
        "limit": PAGE,
    })
}

/// The list as it is filtered and sorted, as CSV: in Exports, or where `to` says.
fn export(s: &mut State, to: Option<String>) {
    let mut args = request(&s.assets);
    args["saveTo"] = json!(to);
    files::save(s, "export_assets", args, "assets", After::Nothing);
}

fn export_to(s: &mut State) {
    files::in_documents(s, "Exports", |s, directory| {
        let options = FileDialogOptions { title: "Save the asset list as".to_string(), directory, file_name: Some("assets.csv".to_string()), ..Default::default() }.filter("CSV", &["csv"]);
        files::choose(s, Dialog::Save, options, |s, path| export(s, Some(path)));
    });
}

fn list(s: &mut State) {
    s.assets.asked += 1;
    let asked = s.assets.asked;
    s.ask("asset_list", request(&s.assets), move |s, page: Page| {
        if s.assets.asked == asked {
            // Fewer match than the page that was showing: back to the first one.
            if page.rows.is_empty() && s.assets.offset > 0 {
                s.assets.offset = 0;
                list(s);
            } else {
                s.assets.page = page;
                s.assets.loaded = true;
            }
        }
    });
}

/// A filter changed: the list starts from its first page.
pub(crate) fn filtered(s: &mut State) {
    s.assets.offset = 0;
    list(s);
}

fn detail(s: &mut State) {
    let Some(id) = s.assets.wanted else { return };
    s.ask("asset_detail", json!({ "id": id }), move |s, d: Detail| {
        if s.assets.wanted == Some(id) {
            s.assets.open = Some(d);
        }
    });
}

/// What a saved view keeps of the list's filters.
pub fn view_filters(s: &State) -> Value {
    request(&s.assets)["query"].take()
}

pub fn apply_view(s: &mut State, filters: &Value) {
    let a = &mut s.assets;
    a.search = TextEdit::new(filters["text"].as_str().unwrap_or_default().to_string());
    a.client = filters["client_id"].as_i64();
    a.kind = filters["type_id"].as_i64();
    a.billable = filters["billable"].as_bool();
    a.source = SOURCES.iter().find(|x| filters["source"] == x.1).map(|x| x.1);
    a.state = ["retired", "all"].into_iter().find(|x| filters["state"] == *x).unwrap_or("active");
    a.warranty_days = filters["warranty_days"].as_i64();
    filtered(s);
}

pub fn load(s: &mut State) {
    lists::load(s, Of::Assets);
    s.ask("asset_picks", json!({}), |s, picks: Picks| s.assets.picks = picks);
    list(s);
    detail(s);
    import::load(s);
}

fn open(s: &mut State, id: i64) {
    if crate::leave::unsaved(s) {
        return crate::leave::ask(s, move |s, _| open(s, id));
    }
    let a = &mut s.assets;
    if a.wanted != Some(id) {
        a.open = None;
    }
    a.wanted = Some(id);
    a.form = None;
    s.error = None;
    s.note = None;
    detail(s);
}

fn close(s: &mut State) {
    s.assets.wanted = None;
    s.assets.open = None;
    s.assets.form = None;
    s.error = None;
}

/// The form holds something that has not been saved.
pub fn unsaved(s: &State) -> bool {
    s.assets.form.as_ref().is_some_and(form::Form::changed)
}

pub fn discard(s: &mut State) {
    s.assets.form = None;
    s.error = None;
}

/// Escape: shuts the form, else the asset. False when neither is open.
pub fn escape(s: &mut State) -> bool {
    if unsaved(s) {
        // Dropping the changes shuts the form, which is all this Escape was for.
        crate::leave::ask(s, |_, _| {});
        return true;
    }
    if s.assets.import.take().is_some() {
        s.error = None;
        return true;
    }
    if s.assets.form.take().is_some() {
        s.error = None;
        return true;
    }
    let was = s.assets.wanted.is_some();
    close(s);
    was
}

fn set_retired(s: &mut State, id: i64, retired: bool, name: String) {
    s.change("set_asset_retired", json!({ "id": id, "retired": retired }), move |s, _: Value| {
        s.note = Some(format!("{name} {}.", if retired { "is retired" } else { "is active again" }));
        list(s);
        detail(s);
    });
}

fn retire(s: &mut State) {
    let Some(d) = &s.assets.open else { return };
    let (id, retired, name) = (d.asset.id, !d.asset.retired, d.asset.name.clone());
    set_retired(s, id, retired, name);
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.assets.picks = ask.get("asset_picks", json!({}))?;
    s.assets.page = ask.get("asset_list", request(&s.assets))?;
    s.assets.loaded = true;
    Ok(())
}

/// The list with one asset open, one with fields filled in.
pub fn scene_open(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene(s, ask)?;
    let id = s.assets.page.rows.iter().find(|r| r.name.ends_with("-WS-01")).or(s.assets.page.rows.first()).map(|r| r.id).ok_or("there are no assets")?;
    s.assets.wanted = Some(id);
    s.assets.open = Some(ask.get("asset_detail", json!({ "id": id }))?);
    Ok(())
}

pub fn scene_edit(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene_open(s, ask)?;
    s.assets.form = s.assets.open.as_ref().map(form::Form::of);
    Ok(())
}

/// The Assets screen on one client's assets, with `id` open: from the client page.
pub fn show(s: &mut State, client: i64, id: i64) {
    on_client(s, Some(client));
    open(s, id);
}

/// The Assets screen with the form for a new asset, of this client if one is given.
pub fn add_for(s: &mut State, client: Option<i64>) {
    on_client(s, client);
    // The form's node types come with the choices.
    s.ask("asset_picks", json!({}), |s, picks: Picks| {
        s.assets.picks = picks;
        form::blank(s);
    });
}

fn on_client(s: &mut State, client: Option<i64>) {
    s.assets = Assets { client, ..Default::default() };
    crate::shell::open(s, crate::Screen::Assets);
}

/// The import page with a file looked at.
pub fn scene_import(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene(s, ask)?;
    import::scene(s, ask)
}

fn search_key(s: &mut State, e: &KeyEvent, _: &mut Tx) -> bool {
    if e.key != Key::Escape || s.assets.search.text.is_empty() {
        return false;
    }
    s.assets.search = TextEdit::default();
    filtered(s);
    true
}

/// A filter's drop-down: "any" first, then the choices.
#[allow(clippy::too_many_arguments)]
fn filter<V: Clone + PartialEq + 'static>(
    s: &State,
    layer: &mut Vec<El>,
    id: &str,
    label: &str,
    any: &str,
    chosen: Option<V>,
    choices: Vec<(String, V)>,
    p: &Pal,
    set: fn(&mut Assets, Option<V>),
) -> El {
    let current = choices.iter().find(|c| Some(&c.1) == chosen.as_ref()).map(|c| c.0.clone()).unwrap_or_else(|| any.to_string());
    let mut options = vec![(any.to_string(), None)];
    options.extend(choices.into_iter().map(|(text, v)| (text, Some(v))));
    pick(s, layer, id, label, current, options, p, move |s, v| {
        set(&mut s.assets, v);
        filtered(s);
    })
}

const SOURCES: [(&str, &str); 4] = [("Manual", "manual"), ("Level", "level"), ("Action1", "action1"), ("Import", "import")];
const WARRANTIES: [(&str, i64); 4] = [("Ending in 30 days", 30), ("Ending in 60 days", 60), ("Ending in 90 days", 90), ("Ending in a year", 365)];

fn filters(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let tools = lists::toolbar(s, Of::Assets, layer, p);
    let a = &s.assets;
    let search = text_input(&a.search, BODY).key("asset-search").label("Search assets".to_string()).color(p.ink)
        .placeholder("Name, serial, hostname, IP or notes".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.assets.search)
        .on_input_change(|s: &mut State, _: &mut Tx| filtered(s))
        .on_input_key(search_key);
    let clients = a.picks.clients.iter().map(|c| (c.name.clone(), c.id)).collect();
    let types = a.picks.types.iter().map(|t| (if t.retired { format!("{} (retired)", t.name) } else { t.name.clone() }, t.id)).collect();
    let billable = vec![("Billable nodes".to_string(), true), ("Not billable".to_string(), false)];
    let state = if a.state.is_empty() { "active" } else { a.state };
    let choice = |value: &'static str, label: &str| {
        button(format!("state-{value}"), label, state == value, p).h(28.0).on_press(move |s: &mut State| {
            s.assets.state = value;
            filtered(s);
        })
    };
    row().key("filters").w_full().px(12.0).py(6.0).gap(8.0).items_center().flex_wrap()
        .child(input_box(search, p).w(260.0))
        .child(filter(s, layer, "asset-client", "Client filter", "All clients", a.client, clients, p, |a, v| a.client = v).w(190.0))
        .child(filter(s, layer, "asset-type", "Node type filter", "All node types", a.kind, types, p, |a, v| a.kind = v).w(160.0))
        .child(filter(s, layer, "asset-billable", "Billable filter", "Billable or not", a.billable, billable, p, |a, v| a.billable = v).w(140.0))
        .child(filter(s, layer, "asset-source", "Source filter", "Any source", a.source, SOURCES.map(|x| (x.0.to_string(), x.1)).to_vec(), p, |a, v| a.source = v).w(120.0))
        .child(filter(s, layer, "asset-warranty", "Warranty filter", "Any warranty", a.warranty_days, WARRANTIES.map(|x| (x.0.to_string(), x.1)).to_vec(), p, |a, v| a.warranty_days = v).w(160.0))
        .child(row().key("states").gap(4.0).child(choice("active", "Active")).child(choice("retired", "Retired")).child(choice("all", "All")))
        .child(tools)
}

/// The columns that give way while an asset is open beside the list.
const WIDE_ONLY: [&str; 5] = ["hostname", "model", "location", "source", "last_seen"];

fn cells(r: &Row, columns: &[&lists::Column], p: &Pal) -> Vec<El> {
    let ink = if r.retired { p.muted } else { p.ink };
    let word = |s: &str| cut(s.to_string(), BODY, ink);
    columns.iter().map(|c| match c.key {
        "name" => {
            let id = r.id;
            row().key(format!("open-asset-{}", r.id)).h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open asset {}", r.name))
                .child(cut(r.name.clone(), STRONG, ink))
                .on_press(move |s: &mut State| open(s, id))
        }
        "client" => word(&r.client),
        "type" => word(&if r.billable { format!("{} · node", r.type_name) } else { r.type_name.clone() }),
        "serial" => word(&r.serial),
        "hostname" => word(&r.hostname),
        "model" => word(&r.make_model),
        "location" => word(&r.location),
        "warranty" => {
            let colour = match r.warranty.as_str() {
                "expired" => p.bad,
                "none" => p.muted,
                _ => ink,
            };
            cut(if r.warranty_end.is_empty() { "None".to_string() } else { r.warranty_end.clone() }, if r.warranty == "ending_soon" { STRONG } else { BODY }, colour)
        }
        "source" => word(&r.source_label),
        "last_seen" => word(&r.last_seen),
        _ => word(if r.retired { "Retired" } else { "Active" }),
    }).collect()
}

fn row_menu(s: &State, layer: &mut Vec<El>, p: &Pal) {
    let Some(r) = lists::menu_row(s, Of::Assets).and_then(|id| s.assets.page.rows.iter().find(|r| r.id == id)) else { return };
    let (id, retired, name) = (r.id, r.retired, r.name.clone());
    let mut items = vec![("row-open", "Open", lists::act(move |s, _| open(s, id)))];
    if can(s, "assets.edit") {
        items.push(("row-retire", if retired { "Restore" } else { "Retire" }, lists::act(move |s, _| set_retired(s, id, !retired, name.clone()))));
    }
    lists::menu(s, layer, items, p);
}

fn table(s: &State, p: &Pal) -> El {
    let a = &s.assets;
    let narrow = a.wanted.is_some() || a.form.is_some();
    let columns: Vec<&lists::Column> = lists::shown(s, Of::Assets).into_iter().filter(|c| !narrow || !WIDE_ONLY.contains(&c.key)).collect();
    let head = row().key("head").w_full().h(28.0).min_h(28.0).px(12.0).gap(10.0).items_center().fill(p.panel).border_sides([1.0, 0.0, 1.0, 0.0], p.line);
    let head = lists::header(s, Of::Assets, head, &columns, p);
    let rows = a.page.rows.iter().map(|r| {
        let line = row().key(format!("asset-{}", r.id)).w_full().min_h(24.0).py(2.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line);
        lists::with_menu(lists::fill(line, &columns, cells(r, &columns, p)), Of::Assets, r.id)
    });
    let none = (a.loaded && a.page.rows.is_empty()).then(|| {
        let any = !a.search.text.is_empty() || a.client.is_some() || a.kind.is_some() || a.source.is_some() || a.warranty_days.is_some() || a.billable.is_some();
        row().key("none").padding(12.0).child(t(if any { "No assets match these filters." } else { "No assets yet." }, BODY, p.muted))
    });
    let pages = (a.page.total > PAGE).then(|| {
        let turn = |key: &'static str, label: &str, to: i64| {
            button(key, label, false, p).on_press(move |s: &mut State| {
                s.assets.offset = to;
                list(s);
            })
        };
        let last = a.offset + a.page.rows.len() as i64;
        row().key("pages").w_full().px(12.0).py(6.0).gap(8.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .child(t(format!("{} to {} of {}", a.offset + 1, last, a.page.total), BODY, p.muted))
            .children((a.offset > 0).then(|| turn("page-before", "Previous page", (a.offset - PAGE).max(0))))
            .children((last < a.page.total).then(|| turn("page-after", "Next page", a.offset + PAGE)))
    });
    col().key("asset-list").w(0.0).grow(1.0).shrink().h_full()
        .child(head)
        .children(files::saved(s, "assets", p))
        .child(col().key("asset-rows").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default())
            .child(col().w_full().px(12.0).child(col().key("table").w_full().children(rows)).children(none)))
        .children(pages)
}

fn fact(label: &str, value: &str, p: &Pal) -> El {
    row().key(format!("fact-{label}")).w_full().gap(8.0)
        .child(row().w(130.0).min_w(130.0).child(t(label, BODY, p.muted)))
        .child(col().w(0.0).grow(1.0).shrink().child(t(if value.is_empty() { "—" } else { value }, BODY, p.ink).wrap()))
}

fn shown(s: &State, d: &Detail, p: &Pal) -> El {
    let a = &d.asset;
    let client = s.assets.picks.clients.iter().find(|c| c.id == a.client_id).map(|c| c.name.clone()).unwrap_or_default();
    let edit = can(s, "assets.edit");
    let buttons = row().key("buttons").w_full().gap(8.0)
        .children(edit.then(|| button("edit-asset", "Edit", true, p).h(28.0).label("Edit asset".to_string()).on_press(|s: &mut State| {
            s.error = None;
            s.note = None;
            s.assets.form = s.assets.open.as_ref().map(form::Form::of);
        })))
        .children(edit.then(|| button("retire-asset", if a.retired { "Restore" } else { "Retire" }, false, p).h(28.0).on_press(retire)))
        .child(button("close-asset", "Close", false, p).h(28.0).on_press(close));
    let imported = if a.source == "import" { format!(" · Imported (batch {})", a.import_batch_id.map_or("?".into(), |b| b.to_string())) } else { String::new() };
    let alerts = (!d.alerts_below.is_empty()).then(|| {
        col().key("alerts").w_full().gap(2.0).child(t("Alerts below the minimum (no ticket was opened)", STRONG, p.ink).wrap())
            .children(d.alerts_below.iter().enumerate().map(|(i, x)| t(format!("{} ({}) since {}", x.name, x.severity, x.first_seen), BODY, p.muted).key(format!("alert-{i}")).wrap()))
    });
    let model = format!("{} {}", a.manufacturer, a.model);
    let fields = d.fields.iter().filter(|f| !f.value.is_empty()).map(|f| fact(&f.name, &f.value, p));
    col().key("asset-shown").w_full().padding(12.0).gap(6.0)
        .child(col().key("title").w_full().child(t(a.name.clone(), TITLE, p.ink).wrap()))
        .child(t(if a.retired { format!("{client} · Retired") } else { client }, BODY, p.muted).key("client"))
        .child(buttons)
        .children(alerts)
        .child(col().key("warranty").w_full().child(t(format!("{}{imported}", d.warranty_text), BODY, p.muted).wrap()))
        .child(fact("Node type", &d.type_name, p))
        .child(fact("Serial", &a.serial, p))
        .child(fact("Hostname", &a.hostname, p))
        .child(fact("Make and model", model.trim(), p))
        .child(fact("Location", &d.location, p))
        .child(fact("Notes", &a.notes, p))
        .children(fields)
}

fn side(s: &State, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let a = &s.assets;
    if a.wanted.is_none() && a.form.is_none() {
        return None;
    }
    let body = match (&a.form, &a.open) {
        (Some(f), _) => form::view(s, f, p, layer),
        (None, Some(d)) => shown(s, d, p),
        (None, None) => col().key("asset-loading").w_full().padding(12.0).child(t("Loading…", BODY, p.muted)),
    };
    Some(col().key("asset-side").w(440.0).min_w(440.0).h_full().fill(p.panel).border_sides([0.0, 0.0, 0.0, 1.0], p.line)
        .child(col().key(format!("asset-scroll-{}", a.wanted.unwrap_or(0))).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
        // Below the card, so a message never moves a button that was just pressed.
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(s.note.as_deref().map(|n| banner(n, false, p))))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let a = &s.assets;
    if let Some(i) = &a.import {
        return import::view(s, i, p, layer);
    }
    let count = if a.loaded { format!("{} asset{}", a.page.total, if a.page.total == 1 { "" } else { "s" }) } else { "Loading…".into() };
    let head = row().key("assets-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(10.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(t("Assets", TITLE, p.ink))
        .child(t(count, BODY, p.muted))
        .child(row().grow(1.0))
        .child(button("export-csv", "Export CSV", false, p).h(28.0).help("The list as it is filtered and sorted, to the documents folder's Exports").on_press(|s: &mut State| export(s, None)))
        .child(button("export-to", "Export to...", false, p).h(28.0).help("The same CSV, saved where you choose").on_press(export_to))
        .children(can(s, "action.import_assets").then(|| {
            button("import-template", "Import template", false, p).h(28.0).help("A CSV to fill in and import").on_press(|s: &mut State| files::save(s, "asset_import_template", json!({}), "assets", After::Nothing))
        }))
        .children(can(s, "action.import_assets").then(|| button("import-assets", "Import", false, p).h(28.0).help("Assets from a CSV or Excel file, and what was imported before").on_press(import::open)))
        .children(can(s, "assets.create").then(|| button("add-asset", "Add asset", true, p).h(28.0).on_press(form::new)));
    let side = side(s, p, layer);
    row_menu(s, layer, p);
    // A note about the list when no card is there to show it.
    let note = side.is_none().then_some(s.note.as_deref()).flatten().map(|n| banner(n, false, p));
    let closed = side.is_none();
    col().key("assets").w_full().h_full()
        .child(head)
        .children((closed && s.error.is_some()).then(|| banner(s.error.as_deref().unwrap_or_default(), true, p)))
        .child(filters(s, p, layer))
        .child(row().key("assets-body").w_full().grow(1.0).min_h(0.0).child(table(s, p)).children(side))
        .children(note)
}

#[cfg(test)]
mod tests {
    use crate::lists::Of;
    use psa_server::psa_store::psa_core::AssetSortColumn;

    /// #68: every column of the Assets page sorts, by a key the server knows.
    #[test]
    fn every_assets_page_column_sorts() {
        for c in Of::Assets.catalog() {
            assert!(serde_json::from_value::<AssetSortColumn>(c.key.into()).is_ok(), "the Assets column {} sorts by {}, which the server does not know", c.label, c.key);
        }
    }
}
