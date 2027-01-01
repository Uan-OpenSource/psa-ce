//! Importing assets from a CSV or Excel file (#68): choose the file and how to read it, see what
//! every row would do, then save it all at once. The history lists each import; the last one can
//! be undone while none of its assets has changed since. The rules are the server's.

use super::{Picks, list};
use crate::State;
use crate::backend::Ask;
use crate::files::{self, After, Dialog};
use crate::theme::*;
use crate::widgets::{card, checkbox, empty, grid, pick};
use rune::{El, FileDialogOptions, ScrollSpec, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

/// The most preview rows drawn; the counts and their filters cover the rest.
const SHOWN: usize = 200;

#[derive(Deserialize, Clone)]
pub struct File {
    pub name: String,
    pub data: String,
}

#[derive(Deserialize, Clone, Copy, Default)]
pub struct Counts {
    pub new: i64,
    pub updated: i64,
    pub unchanged: i64,
    pub skipped: i64,
    pub errors: i64,
    pub conflicts: i64,
}

impl Counts {
    fn json(&self) -> Value {
        json!({ "new": self.new, "updated": self.updated, "unchanged": self.unchanged, "skipped": self.skipped, "errors": self.errors, "conflicts": self.conflicts })
    }
}

#[derive(Deserialize, Clone)]
pub struct RowView {
    pub row: i64,
    pub status: String,
    pub client: String,
    pub name: String,
    pub reason: String,
}

#[derive(Deserialize, Clone)]
pub struct Preview {
    /// Where each column goes, kept as the server wrote it.
    pub mapping: Vec<Value>,
    pub mapping_from: String,
    pub problem: Option<String>,
    pub counts: Counts,
    pub rows: Vec<RowView>,
    pub types_to_add: Vec<String>,
    pub clients_to_add: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub struct Batch {
    pub id: i64,
    pub who_when: String,
    pub file_name: String,
    pub counts: Counts,
    pub undone: String,
    pub can_undo: bool,
    pub undo_blocked: Option<String>,
}

#[derive(Deserialize)]
struct Done {
    said: String,
}

pub struct Import {
    file: Option<File>,
    client: Option<i64>,
    mode: &'static str,
    create_types: bool,
    create_clients: bool,
    dates: &'static str,
    refuse: bool,
    move_all: bool,
    move_rows: Vec<i64>,
    /// The mapping chosen here; None takes the remembered or automatic one.
    mapping: Option<Vec<Value>>,
    preview: Option<Preview>,
    /// The kind of row shown; empty is all.
    show: &'static str,
    show_mapping: bool,
    batches: Option<Vec<Batch>>,
    /// Counts the previews asked for, so an answer to an earlier one is dropped.
    asked: u64,
}

impl Default for Import {
    fn default() -> Self {
        Import {
            file: None,
            client: None,
            mode: "update",
            create_types: false,
            create_clients: false,
            dates: "month_first",
            refuse: false,
            move_all: false,
            move_rows: vec![],
            mapping: None,
            preview: None,
            show: "",
            show_mapping: false,
            batches: None,
            asked: 0,
        }
    }
}

const MODES: [(&str, &str); 3] = [("Update them", "update"), ("Leave them as they are", "skip"), ("Always add new assets", "add")];
const DATES: [(&str, &str); 3] = [("MM/DD/YYYY (US)", "month_first"), ("DD/MM/YYYY (Caribbean, UK)", "day_first"), ("YYYY-MM-DD only", "iso")];
const STATUS: [(&str, &str); 6] = [("new", "New"), ("updated", "Updated"), ("unchanged", "Unchanged"), ("skipped", "Skipped"), ("conflict", "Conflict"), ("error", "Error")];
const COLUMNS: [(&str, &str); 13] = [
    ("Client", "client"), ("Name", "name"), ("Node type", "type"), ("Serial", "serial"), ("Hostname", "hostname"), ("Manufacturer", "manufacturer"),
    ("Model", "model"), ("Location", "location"), ("Warranty end", "warranty_end"), ("Source", "source"), ("Outside id", "outside_id"), ("Active", "active"), ("Notes", "notes"),
];

fn at(s: &mut State) -> &mut Import {
    s.assets.import.get_or_insert_default()
}

fn options(i: &Import) -> Value {
    json!({
        "mapping": i.mapping, "client_id": i.client, "mode": i.mode, "create_types": i.create_types, "create_clients": i.create_clients,
        "date_format": i.dates, "refuse_on_error": i.refuse, "move_conflicts": i.move_all, "move_rows": i.move_rows,
    })
}

fn history(s: &mut State) {
    s.ask("asset_import_batches", json!({}), |s, b: Vec<Batch>| {
        if s.assets.import.is_some() {
            at(s).batches = Some(b);
        }
    });
}

/// Asks what the chosen file would do with the choices as they are now.
fn preview(s: &mut State) {
    s.error = None;
    let i = at(s);
    i.asked += 1;
    let asked = i.asked;
    let Some(f) = &i.file else { return };
    let args = json!({ "fileName": f.name, "data": f.data, "options": options(i) });
    s.ask("asset_import_preview", args, move |s, p: Preview| {
        if s.assets.import.as_ref().is_some_and(|i| i.asked == asked) {
            at(s).preview = Some(p);
        }
    });
}

pub fn open(s: &mut State) {
    if crate::leave::unsaved(s) {
        return crate::leave::ask(s, |s, _| open(s));
    }
    s.assets.import = Some(Import::default());
    s.assets.wanted = None;
    s.assets.open = None;
    s.assets.form = None;
    s.error = None;
    s.note = None;
    history(s);
}

/// History is read again when the screen is.
pub fn load(s: &mut State) {
    if s.assets.import.is_some() {
        history(s);
    }
}

fn choose_file(s: &mut State) {
    let options = FileDialogOptions { title: "Choose a file of assets".to_string(), ..Default::default() }.filter("CSV or Excel", &["csv", "txt", "xlsx", "xlsm", "xls"]);
    files::choose(s, Dialog::Open, options, |s, path| {
        s.ask("asset_import_file", json!({ "path": path }), |s, file: File| {
            if s.assets.import.is_none() {
                return;
            }
            let i = at(s);
            i.file = Some(file);
            // Choices about another file's columns and rows do not carry over.
            (i.mapping, i.preview, i.move_all, i.show) = (None, None, false, "");
            i.move_rows.clear();
            s.note = None;
            preview(s);
        });
    });
}

fn confirm(s: &mut State) {
    let Some(i) = &s.assets.import else { return };
    let (Some(f), Some(p)) = (&i.file, &i.preview) else { return };
    let mut options = options(i);
    options["mapping"] = json!(p.mapping);
    let args = json!({ "fileName": f.name, "data": f.data, "options": options, "expect": p.counts.json() });
    s.change("asset_import_confirm", args, |s, done: Done| {
        let i = at(s);
        (i.file, i.preview, i.mapping) = (None, None, None);
        s.note = Some(done.said);
        history(s);
        list(s);
    });
}

fn undo(s: &mut State, id: i64) {
    s.change("undo_asset_import", json!({ "batchId": id }), |s, said: String| {
        s.note = Some(said);
        history(s);
        list(s);
        preview(s);
    });
}

fn toggle(key: &'static str, label: &str, on: bool, p: &Pal, flip: fn(&mut Import)) -> El {
    checkbox(key, label, label, on, p, move |s| {
        flip(at(s));
        preview(s);
    })
}

fn choices(s: &State, i: &Import, picks: &Picks, p: &Pal, layer: &mut Vec<El>) -> El {
    let client = picks.clients.iter().find(|c| Some(c.id) == i.client).map(|c| format!("All rows: {}", c.name)).unwrap_or_else(|| "From the file's Client column".into());
    let mut clients = vec![("From the file's Client column".to_string(), None)];
    clients.extend(picks.clients.iter().map(|c| (format!("All rows: {}", c.name), Some(c.id))));
    let named = |list: &[(&str, &'static str)], now: &str| list.iter().find(|x| x.1 == now).map(|x| x.0.to_string()).unwrap_or_default();
    let listed = |list: &[(&str, &'static str)]| list.iter().map(|x| (x.0.to_string(), x.1)).collect::<Vec<_>>();
    let may_add_clients = s.me.as_ref().is_some_and(|m| m.can("clients.create"));
    card("The file", p)
        .child(t("A CSV or Excel file with a header row: the columns of this app's own export, and one column per field, named \"Node type: Field\". A row matches an asset already here by its outside id, then its serial, then its client and name.", BODY, p.muted).key("about").wrap())
        .child(row().key("file").w_full().gap(8.0).items_center()
            .child(button("import-file", "Choose a file", true, p).h(28.0).on_press(choose_file))
            .child(t(i.file.as_ref().map(|f| f.name.clone()).unwrap_or_else(|| "No file chosen".into()), BODY, p.ink).key("file-name")))
        .child(row().key("picks").w_full().gap(8.0).items_center().flex_wrap()
            .child(pick(s, layer, "imp-client", "Import client", client, clients, p, |s, v| {
                at(s).client = v;
                preview(s);
            }).w(270.0))
            .child(t("Assets already here:", BODY, p.muted))
            .child(pick(s, layer, "imp-mode", "Import matches", named(&MODES, i.mode), listed(&MODES), p, |s, v| {
                at(s).mode = v;
                preview(s);
            }).w(200.0))
            .child(t("Dates:", BODY, p.muted))
            .child(pick(s, layer, "imp-date", "Date format", named(&DATES, i.dates), listed(&DATES), p, |s, v| {
                at(s).dates = v;
                preview(s);
            }).w(220.0)))
        .child(row().key("ticks").w_full().gap(16.0).items_center().flex_wrap()
            .child(toggle("imp-types", "Create missing node types", i.create_types, p, |i| i.create_types ^= true))
            .children(may_add_clients.then(|| toggle("imp-clients", "Create missing clients", i.create_clients, p, |i| i.create_clients ^= true)))
            .child(toggle("imp-refuse", "Refuse the whole file if any row has an error", i.refuse, p, |i| i.refuse ^= true)))
}

fn text_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

/// Where one column of the file goes, in words.
fn target(m: &Value) -> String {
    if let Some(c) = m["column"].as_str() {
        COLUMNS.iter().find(|x| x.1 == c).map(|x| x.0.to_string()).unwrap_or_else(|| c.to_string())
    } else if text_of(m, "field").trim().is_empty() {
        "Not imported".into()
    } else {
        format!("{}: {}", text_of(m, "type_name"), text_of(m, "field"))
    }
}

fn mapping(s: &State, i: &Import, v: &Preview, picks: &Picks, p: &Pal, layer: &mut Vec<El>) -> El {
    let from = match v.mapping_from.as_str() {
        "remembered" => "remembered for this file layout",
        "chosen" => "chosen here",
        _ => "from the headers",
    };
    let used = v.mapping.iter().filter(|m| target(m) != "Not imported").count();
    let open = i.show_mapping || v.problem.is_some();
    let head = row().key("map-head").w_full().gap(8.0).items_center()
        .child(t(format!("{used} of {} columns imported, {from}", v.mapping.len()), BODY, p.ink))
        .children(v.problem.is_none().then(|| button("imp-map", if open { "Hide the columns" } else { "Change the columns" }, false, p).h(24.0).on_press(|s: &mut State| at(s).show_mapping ^= true)));
    let fields: Vec<(String, String)> = picks.types.iter().flat_map(|t| t.fields.iter().filter(|f| !f.retired).map(|f| (t.name.clone(), f.name.clone()))).collect();
    let rows = open.then(|| {
        v.mapping.iter().enumerate().map(|(n, m)| {
            let header = text_of(m, "header").to_string();
            let goes = |column: Option<&str>, type_name: &str, field: &str| json!({ "header": header, "column": column, "type_name": type_name, "field": field });
            let mut options = vec![("Not imported".to_string(), goes(None, "", ""))];
            options.extend(COLUMNS.iter().map(|c| (c.0.to_string(), goes(Some(c.1), "", ""))));
            options.extend(fields.iter().map(|(a, b)| (format!("{a}: {b}"), goes(None, a, b))));
            row().key(format!("map-row-{n}")).w_full().gap(8.0).items_center()
                .child(row().w(220.0).min_w(220.0).child(cut(header.clone(), BODY, p.ink)))
                .child(pick(s, layer, format!("map-{n}"), &format!("Map {header}"), target(m), options, p, move |s, value| {
                    let i = at(s);
                    let mut all = i.preview.as_ref().map(|p| p.mapping.clone()).unwrap_or_default();
                    if let Some(x) = all.get_mut(n) {
                        *x = value;
                    }
                    i.mapping = Some(all);
                    preview(s);
                }).w(240.0))
        }).collect::<Vec<_>>()
    });
    card("Columns", p)
        .child(head)
        .children(v.problem.as_ref().map(|x| banner(x, true, p)))
        .children(rows.into_iter().flatten())
}

fn count_of(c: &Counts, status: &str) -> i64 {
    match status {
        "new" => c.new,
        "updated" => c.updated,
        "unchanged" => c.unchanged,
        "skipped" => c.skipped,
        "conflict" => c.conflicts,
        _ => c.errors,
    }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What the button says, and whether it may be pressed.
fn confirm_words(c: &Counts, refuse: bool) -> (String, bool) {
    let save = c.new + c.updated;
    if refuse && c.errors > 0 {
        return (format!("Refused: {}", plural(c.errors, "row has an error", "rows have errors")), false);
    }
    if save == 0 {
        return ("Nothing to import".into(), false);
    }
    let mut words = format!("Import {}", plural(save, "asset", "assets"));
    if c.errors > 0 {
        words.push_str(&format!(", skip {} with errors", plural(c.errors, "row", "rows")));
    }
    if c.conflicts > 0 {
        words.push_str(&format!(", leave out {}", plural(c.conflicts, "conflict", "conflicts")));
    }
    (words, true)
}

fn rows(i: &Import, v: &Preview, p: &Pal) -> El {
    let chip = |key: &'static str, label: String| {
        button(format!("imp-show-{}", if key.is_empty() { "all" } else { key }), &label, i.show == key, p).h(24.0).on_press(move |s: &mut State| at(s).show = key)
    };
    let chips = row().key("kinds").w_full().gap(6.0).items_center().flex_wrap()
        .child(chip("", format!("All {}", v.rows.len())))
        .children(STATUS.iter().map(|(key, label)| chip(key, format!("{label} {}", count_of(&v.counts, key)))));
    let (words, may) = confirm_words(&v.counts, i.refuse);
    let go = button("imp-confirm", &words, may, p).h(28.0);
    let go = if may { go.on_press(confirm) } else { go };
    let conflicts = (v.counts.conflicts > 0 || i.move_all || !i.move_rows.is_empty()).then(|| {
        col().key("conflicts").w_full().gap(4.0)
            .child(t("A serial that belongs to another client's asset is never moved without asking: such rows are left out unless you move them.", BODY, p.muted).wrap())
            .child(toggle("imp-move-all", "Move every conflict to the row's client", i.move_all, p, |i| i.move_all ^= true))
    });
    let matching: Vec<&RowView> = v.rows.iter().filter(|r| i.show.is_empty() || r.status == i.show).collect();
    let table = matching.iter().take(SHOWN).map(|r| {
        let n = r.row;
        let label = STATUS.iter().find(|x| x.0 == r.status).map_or(r.status.as_str(), |x| x.1);
        let colour = match r.status.as_str() {
            "error" => p.bad,
            "unchanged" | "skipped" => p.muted,
            _ => p.ink,
        };
        let moved = i.move_rows.contains(&n);
        let ask = (!i.move_all && (r.status == "conflict" || moved)).then(|| {
            checkbox(format!("move-row-{n}"), &format!("Move row {n}"), "Move it", moved, p, move |s| {
                let i = at(s);
                match i.move_rows.iter().position(|x| *x == n) {
                    Some(k) => {
                        i.move_rows.remove(k);
                    }
                    None => i.move_rows.push(n),
                }
                preview(s);
            })
        });
        let why = col().w_full().gap(2.0).child(t(r.reason.clone(), BODY, p.ink).wrap()).children(ask);
        let cells = vec![t(n.to_string(), BODY, p.muted), t(label, BODY, colour), t(r.client.clone(), BODY, p.ink).wrap(), t(r.name.clone(), BODY, p.ink).wrap(), why];
        (format!("import-row-{n}"), cells)
    }).collect();
    card("What it would do", p)
        .child(chips)
        .children((!v.types_to_add.is_empty()).then(|| t(format!("New node types: {}", v.types_to_add.join(", ")), BODY, p.ink).key("new-types").wrap()))
        .children((!v.clients_to_add.is_empty()).then(|| t(format!("New clients: {}", v.clients_to_add.join(", ")), BODY, p.ink).key("new-clients").wrap()))
        .child(row().key("go").w_full().gap(8.0).items_center().child(go).child(t("Nothing is saved until you press Import.", BODY, p.muted)))
        .children(conflicts)
        .child(grid(&[("Row", 50.0), ("What happens", 100.0), ("Client", 180.0), ("Name", 160.0), ("Why", 0.0)], table, p))
        .children((matching.len() > SHOWN).then(|| empty(&format!("{} more rows not shown; choose a kind above to see fewer.", matching.len() - SHOWN), p).key("more")))
}

fn batches(i: &Import, p: &Pal) -> El {
    let list = i.batches.as_deref().unwrap_or_default();
    let rows = list.iter().map(|b| {
        let id = b.id;
        let undo = if !b.undone.is_empty() {
            t(b.undone.clone(), BODY, p.muted).wrap()
        } else if b.can_undo {
            row().child(button(format!("undo-{id}"), "Undo this import", false, p).h(22.0).on_press(move |s: &mut State| undo(s, id)))
        } else {
            t(b.undo_blocked.clone().unwrap_or_else(|| "Only the last import can be undone".into()), BODY, p.muted).wrap()
        };
        let c = &b.counts;
        let cells = vec![
            t(b.who_when.clone(), BODY, p.ink).wrap(),
            t(b.file_name.clone(), BODY, p.ink).wrap(),
            t(format!("{} added, {} updated, {} unchanged, {} errors", c.new, c.updated, c.unchanged, c.errors), BODY, p.ink).wrap(),
            undo,
        ];
        (format!("batch-{id}"), cells)
    }).collect();
    card("Imports", p)
        .children((i.batches.is_some() && list.is_empty()).then(|| empty("No import yet.", p)))
        .children((!list.is_empty()).then(|| grid(&[("When", 180.0), ("File", 200.0), ("Result", 0.0), ("Undo", 260.0)], rows, p)))
}

pub fn view(s: &State, i: &Import, p: &Pal, layer: &mut Vec<El>) -> El {
    let picks = &s.assets.picks;
    let head = row().key("import-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(10.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(button("import-back", "← Assets", false, p).h(28.0).on_press(|s: &mut State| {
            s.assets.import = None;
            s.error = None;
            s.note = None;
        }))
        .child(t("Import assets", TITLE, p.ink))
        .child(row().grow(1.0))
        .child(button("import-template", "Import template", false, p).h(28.0).help("A CSV to fill in and import").on_press(|s: &mut State| files::save(s, "asset_import_template", json!({}), "assets", After::Nothing)));
    let mut body = col().w_full().padding(12.0).gap(12.0)
        .children(files::saved(s, "assets", p))
        .child(choices(s, i, picks, p, layer));
    if let Some(v) = &i.preview {
        body = body.child(mapping(s, i, v, picks, p, layer));
        if v.problem.is_none() {
            body = body.child(rows(i, v, p));
        }
    }
    col().key("asset-import").w_full().h_full()
        .child(head)
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(s.note.as_deref().map(|n| banner(n, false, p)))
        .child(col().key("import-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body.child(batches(i, p))))
}

/// The screen with a small made-up file looked at.
pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    let client = s.assets.picks.clients.first().map(|c| c.name.clone()).ok_or("there are no clients")?;
    let csv = format!("Client,Name,Node type,Serial,Warranty end\n{client},Spare laptop,PC,SP-100,06/30/2028\n{client},Lab switch,Network device,SP-101,\n{client},Old tablet,Tablet,SP-102,13/40/2028\n");
    let file = File { name: "new-assets.csv".into(), data: psa_server::base64_of(csv.as_bytes()) };
    let mut i = Import::default();
    i.preview = Some(ask.get("asset_import_preview", json!({ "fileName": file.name, "data": file.data, "options": options(&i) }))?);
    i.file = Some(file);
    i.batches = Some(ask.get("asset_import_batches", json!({}))?);
    i.show_mapping = true;
    s.assets.import = Some(i);
    Ok(())
}
