//! What the lists of clients, assets, invoices and users share: which columns show and in what
//! order, sorting by a column, saved views, and the menu a right-click on a row opens.
//!
//! Saved views are the server's (`saved_views` and its changes), so they follow a person to another
//! computer. The choice of columns is this computer's, in `rune-ui.json`. A view's `config` is
//! `{ filters, sort: { column, descending }, columns }`, as the earlier app wrote it.

use crate::State;
use crate::backend::{SAVE_UI_PREFS, UI_PREFS};
use crate::schedule::sort::natural;
use crate::theme::*;
use crate::widgets::{checkbox, input_box};
use rune::{Align, Cursor, El, PointerPress, ScrollSpec, Side, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::cmp::Ordering;
use std::rc::Rc;

/// Which list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Of {
    Clients,
    Assets,
    Invoices,
    Users,
}

const ALL: [Of; 4] = [Of::Clients, Of::Assets, Of::Invoices, Of::Users];

impl Of {
    /// The server's name for the screen, and what the keys of its controls end in.
    pub fn name(self) -> &'static str {
        match self {
            Of::Clients => "clients",
            Of::Assets => "assets",
            Of::Invoices => "invoices",
            Of::Users => "users",
        }
    }

    /// Every column, in the usual order. The first cannot be hidden or moved.
    pub fn catalog(self) -> &'static [Column] {
        match self {
            Of::Clients => &CLIENTS,
            Of::Assets => &ASSETS,
            Of::Invoices => &INVOICES,
            Of::Users => &USERS,
        }
    }
}

pub struct Column {
    pub key: &'static str,
    pub label: &'static str,
    /// 0 takes what is left.
    pub width: f32,
    /// An amount or a count, set against the right edge.
    pub right: bool,
}

const fn column(key: &'static str, label: &'static str, width: f32) -> Column {
    Column { key, label, width, right: false }
}

const fn amount(key: &'static str, label: &'static str, width: f32) -> Column {
    Column { key, label, width, right: true }
}

const CLIENTS: [Column; 3] = [column("name", "Client", 0.0), column("phone", "Phone", 104.0), column("open", "Open", 40.0)];

const ASSETS: [Column; 11] = [
    column("name", "Name", 140.0),
    column("client", "Client", 0.0),
    column("type", "Node type", 130.0),
    column("serial", "Serial", 110.0),
    column("hostname", "Hostname", 110.0),
    column("model", "Make and model", 120.0),
    column("location", "Location", 90.0),
    column("warranty", "Warranty", 90.0),
    column("source", "Source", 60.0),
    column("last_seen", "Last seen", 90.0),
    column("active", "Active", 56.0),
];

const INVOICES: [Column; 5] = [
    column("number", "Number", 80.0),
    column("client", "Client", 0.0),
    column("period", "Period", 140.0),
    column("state", "State", 70.0),
    amount("total", "Total", 80.0),
];

const USERS: [Column; 6] = [
    column("name", "Name", 150.0),
    column("username", "Username", 100.0),
    column("roles", "Roles", 150.0),
    column("signin", "Can sign in", 130.0),
    column("email", "Email", 0.0),
    column("last", "Last signed in", 170.0),
];

/// A saved view, as the server lists it.
#[derive(Deserialize, Clone)]
pub struct Saved {
    id: i64,
    name: String,
    config: String,
    pinned: bool,
    shared: bool,
    mine: bool,
    owner: String,
}

#[derive(Default)]
struct One {
    /// The chosen columns in order; none is the usual ones.
    columns: Option<Vec<String>>,
    /// The sorted column and whether it descends; none is the list's own order. The asset list is
    /// sorted by the server and keeps its own.
    sort: Option<(&'static str, bool)>,
    saved: Vec<Saved>,
    active: Option<i64>,
}

#[derive(Default)]
struct Naming {
    name: TextEdit,
    share: bool,
}

#[derive(Default)]
pub struct Views {
    of: [One; 4],
    /// The view being named, in the open Views list.
    naming: Option<Naming>,
    /// The row the menu is about, and where it was asked for.
    at: (i64, f32, f32),
}

fn one(s: &State, of: Of) -> &One {
    &s.views.of[of as usize]
}

fn one_mut(s: &mut State, of: Of) -> &mut One {
    &mut s.views.of[of as usize]
}

/// Reads the column choices, once, when the app starts.
pub fn start(s: &mut State) {
    s.ask(UI_PREFS, json!({}), |s, prefs: Value| {
        for of in ALL {
            one_mut(s, of).columns = serde_json::from_value(prefs[format!("columns_{}", of.name())].clone()).ok();
        }
    });
}

/// Reads the saved views of a list, as its screen opens.
pub fn load(s: &mut State, of: Of) {
    s.ask("saved_views", json!({ "screen": of.name() }), move |s, saved: Vec<Saved>| {
        let one = one_mut(s, of);
        if !saved.iter().any(|v| Some(v.id) == one.active) {
            one.active = None;
        }
        one.saved = saved;
    });
}

// ------------------------------------------------------------------ columns

/// The shown columns' keys, in order.
fn keys(s: &State, of: Of) -> Vec<&'static str> {
    let catalog = of.catalog();
    let mut out: Vec<&'static str> = match &one(s, of).columns {
        Some(chosen) => chosen.iter().filter_map(|k| catalog.iter().find(|c| c.key == k)).map(|c| c.key).collect(),
        None => catalog.iter().map(|c| c.key).collect(),
    };
    out.retain(|k| *k != catalog[0].key);
    out.insert(0, catalog[0].key);
    out.dedup();
    out
}

/// The shown columns, in order.
pub fn shown(s: &State, of: Of) -> Vec<&'static Column> {
    keys(s, of).into_iter().filter_map(|k| of.catalog().iter().find(|c| c.key == k)).collect()
}

fn set_columns(s: &mut State, of: Of, columns: Option<Vec<String>>) {
    let mut kept = Map::new();
    kept.insert(format!("columns_{}", of.name()), json!(columns));
    one_mut(s, of).columns = columns;
    s.ask(SAVE_UI_PREFS, Value::Object(kept), |_, _: Value| {});
}

/// A cell as wide as its column; where no shown column takes what is left, the last one does.
fn cell(columns: &[&Column], i: usize, e: El) -> El {
    let c = columns[i];
    let width = if i + 1 == columns.len() && columns.iter().all(|c| c.width > 0.0) { 0.0 } else { c.width };
    let e = if c.right { row().w_full().justify_end().child(e) } else { e };
    let out = if width == 0.0 { col().w(0.0).grow(1.0).shrink() } else { col().w(width).min_w(width) };
    out.key(c.key).child(e)
}

/// Puts a row's cells into `row`, one for each shown column.
pub fn fill(row: El, columns: &[&Column], cells: Vec<El>) -> El {
    cells.into_iter().take(columns.len()).enumerate().fold(row, |out, (i, e)| out.child(cell(columns, i, e)))
}

// ------------------------------------------------------------------ sorting

fn sort(s: &State, of: Of) -> Option<(&'static str, bool)> {
    match of {
        Of::Assets => of.catalog().iter().find(|c| c.key == s.assets.sort).map(|c| (c.key, s.assets.descending)),
        _ => one(s, of).sort,
    }
}

fn set_sort(s: &mut State, of: Of, to: Option<(&'static str, bool)>) {
    match of {
        Of::Assets => (s.assets.sort, s.assets.descending) = to.unwrap_or(("", false)),
        _ => one_mut(s, of).sort = to,
    }
}

/// A press on a column's name: up, then down, then the list's own order again.
fn sort_by(s: &mut State, of: Of, key: &'static str) {
    let next = match sort(s, of) {
        Some((k, false)) if k == key => Some((key, true)),
        Some((k, true)) if k == key => None,
        _ => Some((key, false)),
    };
    set_sort(s, of, next);
    if of == Of::Assets {
        crate::assets::filtered(s);
    }
}

/// What a cell is sorted by.
pub enum By {
    Text(String),
    Number(i64),
}

/// Numbers as numbers, text as a person reads it, empty text last.
fn compare(a: &By, b: &By) -> Ordering {
    match (a, b) {
        (By::Number(a), By::Number(b)) => a.cmp(b),
        (By::Text(a), By::Text(b)) => a.is_empty().cmp(&b.is_empty()).then_with(|| natural(a, b)),
        _ => Ordering::Equal,
    }
}

/// The rows as the list draws them. Equal rows keep the server's order.
pub fn ordered<'a, T>(s: &State, of: Of, rows: &'a [T], by: impl Fn(&T, &str) -> By) -> Vec<&'a T> {
    let mut out: Vec<&T> = rows.iter().collect();
    if let Some((key, down)) = sort(s, of) {
        out.sort_by(|a, b| {
            let order = compare(&by(a, key), &by(b, key));
            if down { order.reverse() } else { order }
        });
    }
    out
}

/// The columns' names, each of which sorts. `row` is the heading row, without its cells.
pub fn header(s: &State, of: Of, row_: El, columns: &[&'static Column], p: &Pal) -> El {
    let sorted = sort(s, of);
    let names = columns.iter().map(|c| {
        let key = c.key;
        let mark = match sorted {
            Some((k, down)) if k == key => if down { " ▼" } else { " ▲" },
            _ => "",
        };
        row().key(format!("sort-{key}")).h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Sort by {}", c.label))
            .child(cut(format!("{}{mark}", c.label), SMALL, if mark.is_empty() { p.muted } else { p.ink }))
            .on_press(move |s: &mut State| sort_by(s, of, key))
    }).collect();
    fill(row_, columns, names)
}

// ------------------------------------------------------------------ saved views

/// The list as it is now, as a view keeps it.
fn config(s: &State, of: Of) -> String {
    let filters = match of {
        Of::Clients => crate::clients::view_filters(s),
        Of::Assets => crate::assets::view_filters(s),
        Of::Invoices => crate::invoices::view_filters(s),
        Of::Users => Value::Null,
    };
    let sort = sort(s, of).map_or_else(|| json!({ "column": "default", "descending": false }), |(c, d)| json!({ "column": c, "descending": d }));
    json!({ "filters": filters, "sort": sort, "columns": one(s, of).columns }).to_string()
}

/// Shows the list as a view keeps it; `Value::Null` is the usual list.
fn apply(s: &mut State, of: Of, view: &Value) {
    let column = view["sort"]["column"].as_str().and_then(|k| of.catalog().iter().find(|c| c.key == k));
    set_sort(s, of, column.map(|c| (c.key, view["sort"]["descending"] == true)));
    set_columns(s, of, serde_json::from_value(view["columns"].clone()).ok());
    match of {
        Of::Clients => crate::clients::apply_view(s, &view["filters"]),
        Of::Assets => crate::assets::apply_view(s, &view["filters"]),
        Of::Invoices => crate::invoices::apply_view(s, &view["filters"]),
        Of::Users => {}
    }
}

/// Chooses a saved view, or with none the usual list.
fn choose(s: &mut State, of: Of, id: Option<i64>) {
    s.error = None;
    s.note = None;
    let view = id.and_then(|id| one(s, of).saved.iter().find(|v| v.id == id)).map(|v| serde_json::from_str::<Value>(&v.config));
    one_mut(s, of).active = id;
    match view {
        Some(Ok(view)) => apply(s, of, &view),
        Some(Err(_)) => s.error = Some("That view could not be read.".to_string()),
        None => apply(s, of, &Value::Null),
    }
}

/// Sends a change to the saved views and reads them again.
fn change(s: &mut State, of: Of, cmd: &'static str, args: Value, said: String, done: impl FnOnce(&mut State, Value) + Send + 'static) {
    s.change(cmd, args, move |s, answer: Value| {
        s.note = Some(said);
        done(s, answer);
        load(s, of);
    });
}

fn save(s: &mut State, of: Of) {
    let Some(n) = &s.views.naming else { return };
    let name = n.name.text.trim().to_string();
    let args = json!({ "screen": of.name(), "name": name, "config": config(s, of), "shared": n.share });
    change(s, of, "save_view", args, format!("Saved the view {name}."), move |s, id| {
        s.views.naming = None;
        one_mut(s, of).active = id.as_i64();
    });
}

/// A button that opens a list under itself.
fn opener(s: &State, key: String, label: &str, words: String, id: String, p: &Pal) -> El {
    let open = s.menu.as_ref() == Some(&id);
    row().key(key).h(24.0).px(8.0).gap(4.0).items_center().radius(5.0).fill(if open { p.sel } else { p.panel }).border(1.0, p.line)
        .hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label(label.to_string())
        .child(t(words, BODY, p.ink))
        .on_press(move |s: &mut State| {
            s.views.naming = None;
            s.error = None;
            s.note = None;
            s.menu = if s.menu.as_ref() == Some(&id) { None } else { Some(id.clone()) };
        })
}

fn backdrop() -> El {
    row().key("menu-backdrop").absolute(0.0, 0.0).w_full().h_full()
        .on_press(|s: &mut State| s.menu = None)
        .on_secondary_press(|s: &mut State, _: PointerPress, _: &mut Tx| s.menu = None)
}

/// The list under a button, closed by Escape or a press outside it.
fn popover(layer: &mut Vec<El>, key: &'static str, anchor: String, width: f32, rows: El, p: &Pal) {
    layer.push(backdrop());
    layer.push(col().key(key).anchored_fit(anchor, Side::Bottom, Align::Start, 2.0).hit().w(width).max_h(520.0).padding(6.0).radius(6.0)
        .fill(p.panel).border(1.0, p.line).on_escape(|s: &mut State, _| s.menu = None)
        .child(col().min_h(0.0).shrink().w_full().scroll(ScrollSpec::default()).child(rows)));
}

fn item(key: impl Into<String>, label: &str, words: String, on: bool, p: &Pal) -> El {
    row().key(key.into()).w_full().h(26.0).min_h(26.0).px(8.0).items_center().radius(4.0).fill(if on { p.sel } else { p.panel }).hover_fill(p.sel)
        .cursor(Cursor::Pointer).focusable(true).role("button").label(label.to_string())
        .child(cut(words, if on { STRONG } else { BODY }, p.ink))
}

fn views_list(s: &State, of: Of, p: &Pal) -> El {
    let one = one(s, of);
    let standard = item("view-standard", "Standard view", "Standard".to_string(), one.active.is_none(), p).on_press(move |s: &mut State| choose(s, of, None));
    let saved = one.saved.iter().map(|v| {
        let id = v.id;
        let mut words = format!("{}{}", if v.pinned { "★ " } else { "" }, v.name);
        if !v.mine {
            words = format!("{words} (shared by {})", v.owner);
        } else if v.shared {
            words = format!("{words} (shared)");
        }
        item(format!("view-{id}"), &format!("View {}", v.name), words, one.active == Some(id), p).on_press(move |s: &mut State| choose(s, of, Some(id)))
    });
    // Only the person who made a view changes it.
    let mine = one.saved.iter().find(|v| Some(v.id) == one.active && v.mine).map(|v| {
        let (id, name, pinned, shared) = (v.id, v.name.clone(), v.pinned, v.shared);
        let act = move |key: &'static str, label: &str, cmd: &'static str, args: Value, said: String| {
            button(key, label, false, p).h(24.0).on_press(move |s: &mut State| change(s, of, cmd, args.clone(), said.clone(), |_, _| {}))
        };
        let update = button("update-view", "Update view", false, p).h(24.0).help("Replace this view with the list as it is now").on_press({
            let name = name.clone();
            move |s: &mut State| {
                let args = json!({ "id": id, "config": config(s, of) });
                change(s, of, "update_view", args, format!("Updated the view {name}."), |_, _| {});
            }
        });
        let delete = button("delete-view", "Delete view", false, p).h(24.0).on_press({
            let name = name.clone();
            move |s: &mut State| {
                change(s, of, "delete_view", json!({ "id": id }), format!("Deleted the view {name}."), move |s, _| choose(s, of, None));
            }
        });
        row().key("view-actions").w_full().py(4.0).gap(4.0).flex_wrap()
            .child(update)
            .child(act("pin-view", if pinned { "Unpin" } else { "Pin" }, "set_view_pinned", json!({ "id": id, "pinned": !pinned }),
                if pinned { format!("Unpinned {name}.") } else { format!("Pinned {name} above the list.") }))
            .child(act("share-view", if shared { "Stop sharing" } else { "Share" }, "set_view_shared", json!({ "id": id, "shared": !shared }),
                if shared { format!("{name} is private again.") } else { format!("{name} is shared with the team.") }))
            .child(delete)
    });
    let new = match &s.views.naming {
        None => row().key("new-view").w_full().pt(4.0).child(button("save-view", "Save view", false, p).h(24.0).on_press(|s: &mut State, tx: &mut Tx| {
            s.views.naming = Some(Naming::default());
            s.error = None;
            s.note = None;
            tx.focus_when_shown("view-name", false);
        })),
        Some(n) => {
            let name = text_input(&n.name, BODY).key("view-name").label("View name".to_string()).color(p.ink).placeholder("Name of the view".to_string(), p.muted).single_line()
                .on_edit(|s: &mut State| &mut s.views.naming.get_or_insert_default().name)
                .on_submit(move |s: &mut State, _: &mut Tx| save(s, of));
            col().key("new-view").w_full().pt(6.0).gap(6.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
                .child(t("Keeps the filters, the sort and the columns as they are now.", BODY, p.muted).wrap())
                .child(input_box(name, p).w_full())
                .child(checkbox("view-share", "Share with the team", "Share with the team", n.share, p, |s: &mut State| {
                    let n = s.views.naming.get_or_insert_default();
                    n.share = !n.share;
                }))
                .child(row().key("new-view-actions").gap(6.0)
                    .child(button("save-view-go", "Save the view", true, p).h(24.0).on_press(move |s: &mut State| save(s, of)))
                    .child(button("cancel-view", "Cancel", false, p).h(24.0).on_press(|s: &mut State| s.views.naming = None)))
        }
    };
    col().key("views-list").w_full().gap(1.0)
        .child(standard)
        .children(saved)
        .children(mine)
        .child(new)
        // The page behind has its own message line, but this list covers what it is about.
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(s.note.as_deref().map(|n| banner(n, false, p)))
}

// ------------------------------------------------------------------ the column choice

fn toggle_column(s: &mut State, of: Of, key: &'static str) {
    let mut chosen = keys(s, of);
    match chosen.iter().position(|k| *k == key) {
        Some(i) => {
            chosen.remove(i);
        }
        None => chosen.push(key),
    }
    set_columns(s, of, Some(chosen.into_iter().map(String::from).collect()));
}

fn move_column(s: &mut State, of: Of, key: &'static str, by: isize) {
    let mut chosen = keys(s, of);
    let Some(i) = chosen.iter().position(|k| *k == key) else { return };
    let j = i.saturating_add_signed(by);
    // The first column stays first.
    if j >= 1 && j < chosen.len() {
        chosen.swap(i, j);
        set_columns(s, of, Some(chosen.into_iter().map(String::from).collect()));
    }
}

fn columns_list(s: &State, of: Of, p: &Pal) -> El {
    let chosen = keys(s, of);
    // The shown ones in their order, then the rest.
    let hidden: Vec<&'static str> = of.catalog().iter().map(|c| c.key).filter(|k| !chosen.contains(k)).collect();
    let rows = chosen.iter().chain(&hidden).enumerate().filter_map(|(i, key)| {
        let c = of.catalog().iter().find(|c| c.key == *key)?;
        let key = c.key;
        let on = i < chosen.len();
        let required = i == 0;
        let mark = checkbox(format!("col-{key}"), &format!("Show {}", c.label), c.label, on, p, move |s: &mut State| {
            if !required {
                toggle_column(s, of, key);
            }
        });
        let step = |way: &'static str, label: &str, by: isize, may: bool| {
            let e = if may {
                button(format!("{way}-{key}"), label, false, p).h(22.0).label(format!("Move {} {way}", c.label)).on_press(move |s: &mut State| move_column(s, of, key, by))
            } else {
                row().key(format!("{way}-none"))
            };
            row().key(way).w(52.0).min_w(52.0).child(e)
        };
        Some(row().key(format!("column-{key}")).w_full().min_h(26.0).gap(4.0).items_center()
            .child(row().w(0.0).grow(1.0).shrink().child(if required { mark.opacity(0.55) } else { mark }))
            .child(step("up", "Up", -1, on && i > 1))
            .child(step("down", "Down", 1, on && i > 0 && i + 1 < chosen.len())))
    });
    col().key("columns-list").w_full().gap(1.0)
        .child(t("Kept on this computer. Save a view to share it.", BODY, p.muted).key("about").wrap())
        .children(rows)
        .child(row().key("standard").w_full().pt(4.0).child(button("standard-columns", "Standard columns", false, p).h(24.0).on_press(move |s: &mut State| set_columns(s, of, None))))
}

/// The pinned views, and the buttons for views and columns, above a list.
pub fn toolbar(s: &State, of: Of, layer: &mut Vec<El>, p: &Pal) -> El {
    let name = of.name();
    let active = one(s, of).active;
    let pinned = one(s, of).saved.iter().filter(|v| v.pinned).map(|v| {
        let id = v.id;
        let on = active == Some(id);
        let whose = if v.mine { "Your pinned view".to_string() } else { format!("Shared by {}", v.owner) };
        button(format!("pinned-{id}"), &v.name, on, p).h(24.0).label(format!("Pinned view {}", v.name)).help(whose)
            .on_press(move |s: &mut State| choose(s, of, (!on).then_some(id)))
    });
    let (views, columns) = (format!("views:{name}"), format!("cols:{name}"));
    let words = one(s, of).saved.iter().find(|v| Some(v.id) == active).map_or_else(|| "Views ▾".to_string(), |v| format!("View: {} ▾", v.name));
    let out = row().key(format!("list-tools-{name}")).gap(6.0).items_center().flex_wrap()
        .children(pinned)
        .child(opener(s, format!("views-{name}"), "Saved views", words, views.clone(), p))
        .child(opener(s, format!("cols-{name}"), "Choose columns", "Columns ▾".to_string(), columns.clone(), p));
    if s.menu.as_ref() == Some(&views) {
        popover(layer, "views-menu", format!("views-{name}"), 300.0, views_list(s, of, p), p);
    }
    if s.menu.as_ref() == Some(&columns) {
        popover(layer, "columns-menu", format!("cols-{name}"), 300.0, columns_list(s, of, p), p);
    }
    out
}

// ------------------------------------------------------------------ the menu on a row

/// A right-click on `e` (or the menu key while it has the keyboard) opens the menu for row `id`.
pub fn with_menu(e: El, of: Of, id: i64) -> El {
    e.on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
        s.views.at = (id, at.x, at.y);
        s.menu = Some(format!("row:{}", of.name()));
    })
}

/// The row whose menu is open.
pub fn menu_row(s: &State, of: Of) -> Option<i64> {
    (s.menu.as_deref().and_then(|m| m.strip_prefix("row:")) == Some(of.name())).then_some(s.views.at.0)
}

pub type Act = Rc<dyn Fn(&mut State, &mut Tx)>;

pub fn act(f: impl Fn(&mut State, &mut Tx) + 'static) -> Act {
    Rc::new(f)
}

/// The open menu of a row: each entry's key, words and what it does.
pub fn menu(s: &State, layer: &mut Vec<El>, items: Vec<(&'static str, &'static str, Act)>, p: &Pal) {
    let (_, x, y) = s.views.at;
    let rows = items.into_iter().map(|(key, label, act)| {
        item(key, label, label.to_string(), false, p).on_press(move |s: &mut State, tx: &mut Tx| {
            s.menu = None;
            act(s, tx);
        })
    });
    layer.push(backdrop());
    layer.push(row().key("row-menu-anchor").absolute(x, y).w(1.0).h(1.0));
    layer.push(col().key("row-menu").anchored_fit("row-menu-anchor", Side::Bottom, Align::Start, 0.0).hit().w(220.0).padding(4.0).radius(6.0)
        .fill(p.panel).border(1.0, p.line).on_escape(|s: &mut State, _| s.menu = None)
        .children(rows));
}
