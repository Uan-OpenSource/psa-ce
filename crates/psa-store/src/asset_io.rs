//! The Assets page, its CSV export and imports (#68). Layout 45: hostname, manufacturer, model,
//! where each asset came from (`source`: manual, level, action1, import), the import batch that
//! last added or changed it, and which of the fields the RMM writes a person set
//! (`hand_fields`); import batches with a before and after picture of every asset they touched
//! (for undo), and the column mapping remembered per file layout. Rules: `psa_core::asset_io`.
//!
//! Import rules, each tested in `tests_asset_io.rs`:
//! - Nothing is written by a preview; a confirmed import is one transaction, planned again on
//!   the data as it is then, and refused when that plan's counts differ from the preview's.
//! - Client by name (ignoring case) or one client for the whole file; node type by name;
//!   unknown ones are errors (Create missing types adds the types, with the file's
//!   `Type: Field` columns as text fields). A type the file names is a type chosen by hand.
//! - Matching an asset already there: the outside id (source and id), then the serial, then
//!   the client and name; more than one asset with that serial (or client and name) is an
//!   error. Two rows of the file with the same outside id, serial, or asset are errors.
//! - Imported assets get source `import` and the batch; RMM sync keeps what a person or an
//!   import set (client, name, serial, type) until Follow the RMM.
//! - Undo: only the newest import not undone, and only while none of its assets changed since
//!   (and none it added is linked to a ticket, an Action1 endpoint or a node count). Added
//!   assets are deleted (the only way an asset is ever deleted), changed ones put back.

use crate::{e, like_escape, Desk, R};
use psa_core::*;
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub(crate) fn layout45(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE asset_import_batches (
  id INTEGER PRIMARY KEY,
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL,
  file_name TEXT NOT NULL,
  mode TEXT NOT NULL CHECK (mode IN ('update','skip','add')),
  added INTEGER NOT NULL,
  updated INTEGER NOT NULL,
  unchanged INTEGER NOT NULL,
  skipped INTEGER NOT NULL,
  errors INTEGER NOT NULL,
  types_added TEXT NOT NULL DEFAULT '',
  undone_at INTEGER,
  undone_by INTEGER REFERENCES techs(id)
);
CREATE TRIGGER asset_import_batches_no_delete BEFORE DELETE ON asset_import_batches BEGIN SELECT RAISE(ABORT, 'import batches are history'); END;
CREATE TABLE asset_import_changes (
  batch_id INTEGER NOT NULL REFERENCES asset_import_batches(id),
  asset_id INTEGER NOT NULL,
  added INTEGER NOT NULL,
  before TEXT,
  after TEXT NOT NULL,
  PRIMARY KEY (batch_id, asset_id)
);
CREATE TABLE asset_import_layouts (
  layout TEXT PRIMARY KEY,
  mapping TEXT NOT NULL,
  saved_at INTEGER NOT NULL
);
ALTER TABLE assets ADD COLUMN hostname TEXT NOT NULL DEFAULT '';
ALTER TABLE assets ADD COLUMN manufacturer TEXT NOT NULL DEFAULT '';
ALTER TABLE assets ADD COLUMN model TEXT NOT NULL DEFAULT '';
ALTER TABLE assets ADD COLUMN source TEXT NOT NULL DEFAULT 'manual' CHECK (source IN ('manual','level','action1','import'));
ALTER TABLE assets ADD COLUMN import_batch_id INTEGER REFERENCES asset_import_batches(id);
ALTER TABLE assets ADD COLUMN hand_fields TEXT NOT NULL DEFAULT '';
UPDATE assets SET source = CASE WHEN external_source IN ('level','action1') THEN external_source ELSE 'manual' END;
CREATE INDEX assets_serial ON assets(serial COLLATE NOCASE) WHERE serial <> '';
DROP TRIGGER assets_no_delete;
CREATE TRIGGER assets_no_delete BEFORE DELETE ON assets
WHEN NOT (OLD.source = 'import' AND EXISTS (SELECT 1 FROM asset_import_batches b WHERE b.id = OLD.import_batch_id AND b.undone_at IS NOT NULL))
BEGIN SELECT RAISE(ABORT, 'assets are retired, not deleted'); END;
"#,
    )?;
    // Assets: import (#68) for managers (new files: every permission but two, as before).
    crate::charges::grant_perms(tx, &[(2, Permission::Do(Action::ImportAssets))])
}

/// "client,name" as stored, as a list.
pub(crate) fn hand_list(s: &str) -> Vec<String> {
    s.split(',').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect()
}

/// One row of the Assets page.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetListRow {
    pub asset: Asset,
    pub client: String,
    pub type_name: String,
    pub billable: bool,
    pub location: String,
}

/// An import batch for the history.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetImportBatch {
    pub id: Id,
    pub by: Option<String>,
    pub at: Ts,
    pub file_name: String,
    pub mode: AssetImportMode,
    pub counts: AssetImportCounts,
    pub types_added: Vec<String>,
    pub undone_at: Option<Ts>,
    pub undone_by: Option<String>,
}

/// What the confirmed import did.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetImportDone {
    pub batch_id: Id,
    pub counts: AssetImportCounts,
    pub types_added: Vec<String>,
}

const LIST_FROM: &str = "FROM assets a JOIN clients c ON c.id = a.client_id JOIN asset_types t ON t.id = a.type_id LEFT JOIN client_locations l ON l.id = a.location_id";

fn list_where(q: &AssetListQuery, today: NaiveDate) -> (String, Vec<Sql>) {
    let mut w: Vec<String> = vec![];
    let mut p: Vec<Sql> = vec![];
    match q.state {
        AssetState::Active => w.push("a.retired = 0".into()),
        AssetState::Retired => w.push("a.retired = 1".into()),
        AssetState::All => {}
    }
    let text = q.text.trim();
    if !text.is_empty() {
        p.push(Sql::Text(like_escape(text)));
        let n = p.len();
        w.push(format!(
            "(a.name LIKE ?{n} ESCAPE '\\' OR a.serial LIKE ?{n} ESCAPE '\\' OR a.hostname LIKE ?{n} ESCAPE '\\' OR a.notes LIKE ?{n} ESCAPE '\\'
              OR EXISTS (SELECT 1 FROM asset_values v WHERE v.asset_id = a.id AND v.value LIKE ?{n} ESCAPE '\\'))"
        ));
    }
    if let Some(c) = q.client_id {
        p.push(Sql::Integer(c));
        w.push(format!("a.client_id = ?{}", p.len()));
    }
    if let Some(t) = q.type_id {
        p.push(Sql::Integer(t));
        w.push(format!("a.type_id = ?{}", p.len()));
    }
    if let Some(b) = q.billable {
        p.push(Sql::Integer(b as i64));
        w.push(format!("t.billable = ?{}", p.len()));
    }
    if let Some(s) = q.source.as_deref().filter(|s| !s.is_empty()) {
        p.push(Sql::Text(s.to_string()));
        w.push(format!("a.source = ?{}", p.len()));
    }
    if let Some(days) = q.warranty_days {
        p.push(Sql::Text(date_text(today)));
        p.push(Sql::Text(date_text(today + DateSpan::days(days.clamp(0, 36_500)))));
        w.push(format!("a.warranty_end >= ?{} AND a.warranty_end <= ?{}", p.len() - 1, p.len()));
    }
    (if w.is_empty() { String::new() } else { format!(" WHERE {}", w.join(" AND ")) }, p)
}

fn order_by(s: AssetSort) -> String {
    let d = if s.descending { "DESC" } else { "ASC" };
    let main = match s.column {
        AssetSortColumn::Default => String::new(),
        AssetSortColumn::Name => format!("a.name COLLATE NOCASE {d}, "),
        AssetSortColumn::Client => format!("c.name COLLATE NOCASE {d}, "),
        AssetSortColumn::Type => format!("t.name COLLATE NOCASE {d}, "),
        AssetSortColumn::Serial => format!("a.serial COLLATE NOCASE {d}, "),
        AssetSortColumn::Hostname => format!("a.hostname COLLATE NOCASE {d}, "),
        AssetSortColumn::Model => format!("a.manufacturer COLLATE NOCASE {d}, a.model COLLATE NOCASE {d}, "),
        AssetSortColumn::Location => format!("COALESCE(l.name, '') COLLATE NOCASE {d}, "),
        AssetSortColumn::Warranty => format!("a.warranty_end IS NULL, a.warranty_end {d}, "),
        AssetSortColumn::Source => format!("a.source {d}, "),
        AssetSortColumn::LastSeen => format!("a.last_seen_at IS NULL, a.last_seen_at {d}, "),
        AssetSortColumn::Active => format!("a.retired {d}, "),
    };
    format!(" ORDER BY {main}c.name COLLATE NOCASE, a.name COLLATE NOCASE, a.id")
}

/// An asset's whole editable state, kept before and after an import (for undo and for "changed
/// since"). The RMM's own facts (device kind, last check-in) are not part of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Img {
    client_id: Id,
    type_id: Id,
    name: String,
    location_id: Option<Id>,
    serial: String,
    warranty_end: Option<String>,
    notes: String,
    hostname: String,
    manufacturer: String,
    model: String,
    retired: bool,
    external_source: Option<String>,
    external_id: Option<String>,
    type_by_hand: bool,
    hand_fields: String,
    source: String,
    import_batch_id: Option<Id>,
    /// (field id, value), values not blank, by field id.
    values: Vec<(Id, String)>,
}

fn read_img(c: &Connection, id: Id) -> R<Img> {
    let mut i = c
        .query_row(
            "SELECT client_id, type_id, name, location_id, serial, warranty_end, notes, hostname, manufacturer, model, retired, external_source, external_id, type_by_hand, hand_fields, source, import_batch_id FROM assets WHERE id=?1",
            [id],
            |r| {
                Ok(Img {
                    client_id: r.get(0)?,
                    type_id: r.get(1)?,
                    name: r.get(2)?,
                    location_id: r.get(3)?,
                    serial: r.get(4)?,
                    warranty_end: r.get(5)?,
                    notes: r.get(6)?,
                    hostname: r.get(7)?,
                    manufacturer: r.get(8)?,
                    model: r.get(9)?,
                    retired: r.get(10)?,
                    external_source: r.get(11)?,
                    external_id: r.get(12)?,
                    type_by_hand: r.get(13)?,
                    hand_fields: r.get(14)?,
                    source: r.get(15)?,
                    import_batch_id: r.get(16)?,
                    values: vec![],
                })
            },
        )
        .map_err(e)?;
    let mut st = c.prepare_cached("SELECT field_id, value FROM asset_values WHERE asset_id=?1 AND value <> '' ORDER BY field_id").map_err(e)?;
    i.values = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
    Ok(i)
}

fn write_img(tx: &Transaction, id: Id, i: &Img, now: Ts) -> R<()> {
    tx.execute(
        "UPDATE assets SET client_id=?2, type_id=?3, name=?4, location_id=?5, serial=?6, warranty_end=?7, notes=?8, hostname=?9, manufacturer=?10, model=?11, retired=?12,
           external_source=?13, external_id=?14, type_by_hand=?15, hand_fields=?16, source=?17, import_batch_id=?18, updated_at=?19 WHERE id=?1",
        params![
            id,
            i.client_id,
            i.type_id,
            i.name,
            i.location_id,
            i.serial,
            i.warranty_end,
            i.notes,
            i.hostname,
            i.manufacturer,
            i.model,
            i.retired,
            i.external_source,
            i.external_id,
            i.type_by_hand,
            i.hand_fields,
            i.source,
            i.import_batch_id,
            now
        ],
    )
    .map_err(e)?;
    tx.execute("DELETE FROM asset_values WHERE asset_id=?1", [id]).map_err(e)?;
    for (f, v) in &i.values {
        tx.execute("INSERT INTO asset_values(asset_id, field_id, value) VALUES (?1,?2,?3)", params![id, f, v]).map_err(e)?;
    }
    Ok(())
}

fn json<T: Serialize>(v: &T) -> R<String> {
    serde_json::to_string(v).map_err(|x| x.to_string())
}

// ---------------------------------------------------------------- planning

/// A type a row names: one there already, or one the import adds (by its name).
#[derive(Debug, Clone, PartialEq)]
enum TypeRef {
    Have(Id),
    New(String),
}

/// What a valid row becomes.
#[derive(Debug, Clone)]
struct Target {
    client_id: Id,
    ty: TypeRef,
    name: String,
    /// The fixed columns the file has (None: keep what the asset has).
    serial: Option<String>,
    hostname: Option<String>,
    manufacturer: Option<String>,
    model: Option<String>,
    location: Option<Option<Id>>,
    warranty: Option<Option<String>>,
    notes: Option<String>,
    active: Option<bool>,
    pair: Option<(String, String)>,
    /// (field name, value) for the row's type; blank clears.
    values: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
enum Act {
    Add(Target),
    Update(Id, Target),
}

struct Plan {
    preview: AssetImportPreview,
    acts: Vec<Act>,
    /// Types to add: name and its text fields.
    new_types: Vec<(String, Vec<String>)>,
    /// Clients to add (#88): a temporary negative id the rows carry, and the name.
    new_clients: Vec<(Id, String)>,
}

struct Known {
    clients: HashMap<String, (Id, String)>,
    types: Vec<AssetType>,
    locations: HashMap<Id, Vec<(Id, String)>>,
    by_pair: HashMap<(String, String), Id>,
    by_serial: HashMap<String, Vec<Id>>,
    by_name: HashMap<(Id, String), Vec<Id>>,
    names: HashMap<Id, String>,
    /// Each asset's client (serials match within the row's client only, #71).
    client_of: HashMap<Id, Id>,
    client_names: HashMap<Id, String>,
}

fn low(s: &str) -> String {
    s.trim().to_lowercase()
}

fn known(c: &Connection) -> R<Known> {
    let mut k = Known { clients: HashMap::new(), types: vec![], locations: HashMap::new(), by_pair: HashMap::new(), by_serial: HashMap::new(), by_name: HashMap::new(), names: HashMap::new(), client_of: HashMap::new(), client_names: HashMap::new() };
    let mut st = c.prepare("SELECT id, name FROM clients ORDER BY id").map_err(e)?;
    for r in st.query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?))).map_err(e)? {
        let (id, name) = r.map_err(e)?;
        k.client_names.insert(id, name.clone());
        k.clients.entry(low(&name)).or_insert((id, name));
    }
    let mut st = c.prepare("SELECT id, client_id, name FROM client_locations ORDER BY id").map_err(e)?;
    for r in st.query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Id>(1)?, r.get::<_, String>(2)?))).map_err(e)? {
        let (id, client, name) = r.map_err(e)?;
        k.locations.entry(client).or_default().push((id, name));
    }
    let mut st = c.prepare("SELECT id, client_id, name, serial, external_source, external_id FROM assets").map_err(e)?;
    for r in st.query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, Id>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?))).map_err(e)? {
        let (id, client, name, serial, src, xid) = r.map_err(e)?;
        if let (Some(s), Some(x)) = (src, xid) {
            k.by_pair.insert((low(&s), x.trim().to_string()), id);
        }
        if !serial.trim().is_empty() {
            k.by_serial.entry(low(&serial)).or_default().push(id);
        }
        k.by_name.entry((client, low(&name))).or_default().push(id);
        k.names.insert(id, name);
        k.client_of.insert(id, client);
    }
    Ok(k)
}

/// The asset types as `Desk::asset_types` gives them, from any connection (a transaction too).
fn types_of(c: &Connection) -> R<Vec<AssetType>> {
    let mut st = c.prepare("SELECT id, name, retired, billable FROM asset_types ORDER BY name COLLATE NOCASE").map_err(e)?;
    let types = st.query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?, r.get::<_, bool>(3)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
    let mut fs = c.prepare("SELECT id, name, kind, retired FROM asset_type_fields WHERE type_id=?1 ORDER BY position, id").map_err(e)?;
    let mut out = vec![];
    for (id, name, retired, billable) in types {
        let fields = fs
            .query_map([id], |r| Ok(AssetField { id: r.get(0)?, name: r.get(1)?, kind: AssetFieldKind::from_key(&r.get::<_, String>(2)?).unwrap_or(AssetFieldKind::Text), retired: r.get(3)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        out.push(AssetType { id, name, fields, retired, billable });
    }
    Ok(out)
}

fn text_cell(label: &str, v: &str, max: usize) -> Result<String, String> {
    let v = v.trim();
    if v.chars().count() > max {
        Err(format!("{label}: keep it under {max} characters."))
    } else {
        Ok(v.to_string())
    }
}

/// A row checked: the target, or why not.
fn check_row(rec: &AssetImportRecord, k: &Known, opt: &AssetImportOptions, new_types: &mut Vec<(String, Vec<String>)>, new_clients: &mut Vec<(Id, String)>, fixed_client: Option<(Id, String)>) -> Result<(Target, String), String> {
    let (client_id, client_name) = match &fixed_client {
        Some(c) => c.clone(),
        None => {
            let c = rec.get(AssetColumn::Client).unwrap_or("").trim();
            if c.is_empty() {
                return Err("No client: fill in the Client column, or choose one client for the whole file.".into());
            }
            match k.clients.get(&low(c)).cloned() {
                Some(found) => found,
                None if opt.create_clients => {
                    // A client that is the same under another spelling is not made twice (#88).
                    let existing: Vec<(Id, String)> = k.client_names.iter().map(|(id, n)| (*id, n.clone())).collect();
                    if let Some((_, same)) = matching_client(c, &existing) {
                        return Err(format!("There is no client called {c}, but {same} looks like the same one. Use that name in the file, or choose one client for the whole file."));
                    }
                    let name = validate_new_client_name(c)?;
                    let key = client_match_key(&name);
                    match new_clients.iter().find(|(_, n)| client_match_key(n) == key) {
                        Some((id, n)) => (*id, format!("{n} (a new client)")),
                        None => {
                            let id = -(new_clients.len() as Id) - 1;
                            new_clients.push((id, name.clone()));
                            (id, format!("{name} (a new client)"))
                        }
                    }
                }
                None => return Err(format!("There is no client called {c}. Add the client first, tick Create missing clients, or choose one client for the whole file.")),
            }
        }
    };
    let tname = rec.get(AssetColumn::Type).unwrap_or("").trim();
    if tname.is_empty() {
        return Err("No node type: fill in the Node type column.".into());
    }
    let have = k.types.iter().find(|t| t.name.eq_ignore_ascii_case(tname));
    let ty = match have {
        Some(t) => TypeRef::Have(t.id),
        None if opt.create_types => {
            let canon = new_types.iter().find(|(n, _)| n.eq_ignore_ascii_case(tname)).map(|(n, _)| n.clone());
            let canon = match canon {
                Some(n) => n,
                None => {
                    if tname.chars().count() > 80 {
                        return Err("Node type: keep the name under 80 characters.".into());
                    }
                    let fields: Vec<String> = {
                        let mut f: Vec<String> = vec![];
                        for (t, n, _) in &rec.values {
                            if t.eq_ignore_ascii_case(tname) && !f.iter().any(|x| x.eq_ignore_ascii_case(n)) {
                                f.push(n.clone());
                            }
                        }
                        f
                    };
                    new_types.push((tname.to_string(), fields));
                    tname.to_string()
                }
            };
            TypeRef::New(canon)
        }
        None => return Err(format!("There is no node type called {tname}. Add it in Settings > Node types, or tick Create missing node types.")),
    };
    let name = text_cell("Name", rec.get(AssetColumn::Name).unwrap_or(""), 120)?;
    if name.is_empty() {
        return Err("No name: every asset needs one (the computer's name, say).".into());
    }
    let opt_text = |c: AssetColumn, max: usize| -> Result<Option<String>, String> { rec.get(c).map(|v| text_cell(c.label(), v, max)).transpose() };
    let serial = opt_text(AssetColumn::Serial, 120)?;
    let hostname = opt_text(AssetColumn::Hostname, 120)?;
    let manufacturer = opt_text(AssetColumn::Manufacturer, 120)?;
    let model = opt_text(AssetColumn::Model, 120)?;
    let notes = opt_text(AssetColumn::Notes, 2000)?;
    let location = match rec.get(AssetColumn::Location).map(str::trim) {
        None => None,
        Some("") => Some(None),
        Some(l) => Some(Some(
            k.locations.get(&client_id).and_then(|v| v.iter().find(|(_, n)| n.eq_ignore_ascii_case(l))).map(|(id, _)| *id).ok_or_else(|| format!("{client_name} has no location called {l}."))?,
        )),
    };
    let warranty = rec.get(AssetColumn::WarrantyEnd).map(|t| asset_import_date(t, opt.date_format)).transpose()?;
    let active = rec.get(AssetColumn::Active).map(asset_import_active).transpose()?;
    let xid = rec.get(AssetColumn::OutsideId).unwrap_or("").trim().to_string();
    let src = rec.get(AssetColumn::Source).and_then(asset_import_source);
    let pair = match (src, xid.is_empty()) {
        (_, true) => None,
        (None, false) => return Err(format!("The outside id {xid} needs the system it comes from (such as level) in the Source column.")),
        (Some(s), false) => Some(asset_external(&s, &xid)?.ok_or("An outside id needs its source.")?),
    };
    // Field values: the row's type's columns; another type's column must be blank.
    let mut values = vec![];
    for (t, f, v) in &rec.values {
        let mine = match &ty {
            TypeRef::Have(id) => k.types.iter().any(|x| x.id == *id && x.name.eq_ignore_ascii_case(t)),
            TypeRef::New(n) => n.eq_ignore_ascii_case(t),
        };
        if !mine {
            if !v.trim().is_empty() {
                return Err(format!("{t}: {f} has a value, but this asset is a {tname}."));
            }
            continue;
        }
        match &ty {
            TypeRef::Have(id) => {
                let tt = k.types.iter().find(|x| x.id == *id).expect("found above");
                match tt.fields.iter().find(|x| x.name.eq_ignore_ascii_case(f)) {
                    Some(fd) => values.push((fd.name.clone(), asset_value(&fd.name, fd.kind, v)?)),
                    None if v.trim().is_empty() => {}
                    None => return Err(format!("The node type {} has no field called {f}. Add it in Settings > Asset types first.", tt.name)),
                }
            }
            TypeRef::New(_) => values.push((f.clone(), asset_value(f, AssetFieldKind::Text, v)?)),
        }
    }
    Ok((Target { client_id, ty, name, serial, hostname, manufacturer, model, location, warranty, notes, active, pair, values }, client_name))
}

/// The labels of what an update changes on this asset (empty: unchanged), and the new picture.
fn apply(before: &Img, t: &Target, types: &[AssetType]) -> (Img, Vec<&'static str>) {
    let mut i = before.clone();
    let mut ch: Vec<&'static str> = vec![];
    let set_s = |field: &mut String, v: &Option<String>, label: &'static str, ch: &mut Vec<&'static str>| {
        if let Some(v) = v {
            if field != v {
                *field = v.clone();
                ch.push(label);
            }
        }
    };
    if i.client_id != t.client_id {
        i.client_id = t.client_id;
        ch.push("client");
    }
    if let TypeRef::Have(id) = t.ty {
        if i.type_id != id {
            i.type_id = id;
            ch.push("node type");
        }
    }
    if i.name != t.name {
        i.name = t.name.clone();
        ch.push("name");
    }
    set_s(&mut i.serial, &t.serial, "serial", &mut ch);
    set_s(&mut i.hostname, &t.hostname, "hostname", &mut ch);
    set_s(&mut i.manufacturer, &t.manufacturer, "manufacturer", &mut ch);
    set_s(&mut i.model, &t.model, "model", &mut ch);
    set_s(&mut i.notes, &t.notes, "notes", &mut ch);
    if let Some(l) = t.location {
        if i.location_id != l {
            i.location_id = l;
            ch.push("location");
        }
    }
    if let Some(w) = &t.warranty {
        if &i.warranty_end != w {
            i.warranty_end = w.clone();
            ch.push("warranty end");
        }
    }
    if let Some(a) = t.active {
        if i.retired == a {
            i.retired = !a;
            ch.push("active");
        }
    }
    if let Some((s, x)) = &t.pair {
        if i.external_source.is_none() {
            i.external_source = Some(s.clone());
            i.external_id = Some(x.clone());
            ch.push("outside id");
        }
    }
    let ty = types.iter().find(|x| x.id == i.type_id);
    let mut fields_changed = false;
    for (fname, v) in &t.values {
        let Some(fd) = ty.and_then(|x| x.fields.iter().find(|f| f.name.eq_ignore_ascii_case(fname))) else { continue };
        let cur = i.values.iter().find(|(id, _)| *id == fd.id).map(|(_, v)| v.clone()).unwrap_or_default();
        if &cur != v {
            fields_changed = true;
            i.values.retain(|(id, _)| *id != fd.id);
            if !v.is_empty() {
                i.values.push((fd.id, v.clone()));
            }
        }
    }
    i.values.sort();
    if fields_changed {
        ch.push("fields");
    }
    (i, ch)
}

fn plan(c: &Connection, file_name: &str, grid: &[Vec<String>], opt: &AssetImportOptions, remembered: Option<Vec<AssetColumnMap>>) -> R<Plan> {
    let headers: Vec<String> = grid.first().cloned().unwrap_or_default();
    if headers.iter().all(|h| h.trim().is_empty()) {
        return Err("The file is empty: the first row should name the columns.".into());
    }
    let (mapping, from) = match (&opt.mapping, remembered) {
        (Some(m), _) => (m.clone(), "chosen"),
        (None, Some(m)) if m.len() == headers.len() => (m, "remembered"),
        _ => (asset_auto_map(&headers), "automatic"),
    };
    let mut preview = AssetImportPreview { file_name: file_name.to_string(), headers: headers.clone(), mapping: mapping.clone(), mapping_from: from.into(), ..Default::default() };
    let fixed_client: Option<(Id, String)> = match opt.client_id {
        Some(id) => Some(c.query_row("SELECT id, name FROM clients WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(e)?.ok_or("That client does not exist.")?),
        None => None,
    };
    if let Err(p) = asset_check_mapping(&headers, &mapping, fixed_client.is_some()) {
        preview.problem = Some(p);
        return Ok(Plan { preview, acts: vec![], new_types: vec![], new_clients: vec![] });
    }
    let records = asset_records(grid, &mapping)?;
    let mut k = known(c)?;
    k.types = types_of(c)?;
    let mut new_types: Vec<(String, Vec<String>)> = vec![];
    let mut new_clients: Vec<(Id, String)> = vec![];
    let mut acts = vec![];
    let mut seen_pair: HashMap<(String, String), usize> = HashMap::new();
    let mut seen_serial: HashMap<String, usize> = HashMap::new();
    let mut seen_asset: HashMap<Id, usize> = HashMap::new();
    let mut seen_new_name: HashMap<(Id, String), usize> = HashMap::new();
    for rec in &records {
        let mut view = AssetImportRowView {
            row: rec.row as i64,
            status: AssetImportStatus::Error,
            client: fixed_client.as_ref().map(|c| c.1.clone()).unwrap_or_else(|| rec.get(AssetColumn::Client).unwrap_or("").to_string()),
            name: rec.get(AssetColumn::Name).unwrap_or("").to_string(),
            matched_by: String::new(),
            reason: String::new(),
        };
        let res: Result<(), String> = (|| {
            let (t, client_name) = check_row(rec, &k, opt, &mut new_types, &mut new_clients, fixed_client.clone())?;
            view.client = client_name.clone();
            // Rows of the same file that are the same asset.
            if let Some(p) = &t.pair {
                let key = (low(&p.0), p.1.clone());
                if let Some(r) = seen_pair.get(&key) {
                    return Err(format!("The outside id {} {} is also on row {r}.", p.0, p.1));
                }
                seen_pair.insert(key, rec.row);
            }
            if let Some(s) = t.serial.as_ref().filter(|s| !s.is_empty()) {
                if let Some(r) = seen_serial.get(&low(s)) {
                    return Err(format!("The serial {s} is also on row {r}."));
                }
                seen_serial.insert(low(s), rec.row);
            }
            let type_label = match &t.ty {
                TypeRef::Have(id) => k.types.iter().find(|x| x.id == *id).map(|x| x.name.clone()).unwrap_or_default(),
                TypeRef::New(n) => format!("{n} (a new node type)"),
            };
            let found: Option<(Id, &'static str)> = if opt.mode == AssetImportMode::Add {
                None
            } else {
                let by_pair = t.pair.as_ref().and_then(|p| k.by_pair.get(&(low(&p.0), p.1.clone()))).map(|id| (*id, "outside id"));
                // A serial matches within the row's client only (#71): one of another client is a
                // conflict, moved only when the person chose to for this row or the whole file.
                let by_serial = || -> Result<Option<(Id, &'static str)>, String> {
                    let Some(all) = t.serial.as_ref().filter(|s| !s.is_empty()).and_then(|s| k.by_serial.get(&low(s))) else { return Ok(None) };
                    let serial = t.serial.as_deref().unwrap_or("");
                    let (mine, others): (Vec<Id>, Vec<Id>) = all.iter().partition(|id| k.client_of.get(id) == Some(&t.client_id));
                    match (mine.len(), others.len()) {
                        (n, _) if n > 1 => Err(format!("{n} assets of {client_name} already have the serial {serial}; give the outside id, or fix the serials first.")),
                        (1, _) => Ok(Some((mine[0], "serial"))),
                        (_, 0) => Ok(None),
                        (_, n) if n > 1 => Err(format!("{n} assets of other clients already have the serial {serial}; give the outside id, or fix the serials first.")),
                        _ => {
                            let id = others[0];
                            let owner = k.client_of.get(&id).and_then(|c| k.client_names.get(c)).cloned().unwrap_or_default();
                            if opt.move_conflicts || opt.move_rows.contains(&(rec.row as i64)) {
                                Ok(Some((id, "serial, moved from another client")))
                            } else {
                                Err(format!("\u{1}The serial {serial} belongs to {owner} ({}). Move it to {client_name} to import this row.", k.names.get(&id).cloned().unwrap_or_default()))
                            }
                        }
                    }
                };
                let by_name = || -> Result<Option<(Id, &'static str)>, String> {
                    match k.by_name.get(&(t.client_id, low(&t.name))) {
                        Some(v) if v.len() > 1 => Err(format!("{client_name} has {} assets called {}; give a serial or the outside id.", v.len(), t.name)),
                        Some(v) => Ok(Some((v[0], "client and name"))),
                        None => Ok(None),
                    }
                };
                match by_pair {
                    Some(x) => Some(x),
                    None => match by_serial()? {
                        Some(x) => Some(x),
                        None => by_name()?,
                    },
                }
            };
            match found {
                Some((id, how)) => {
                    if let Some(r) = seen_asset.get(&id) {
                        return Err(format!("Row {r} already matches {} by the same asset.", k.names.get(&id).cloned().unwrap_or_default()));
                    }
                    seen_asset.insert(id, rec.row);
                    view.matched_by = how.into();
                    let before = read_img(c, id)?;
                    if let (Some((s, x)), Some(hs), Some(hx)) = (&t.pair, &before.external_source, &before.external_id) {
                        if !(low(s) == low(hs) && x == hx) {
                            return Err(format!("This row matches {} by {how}, but that asset has the outside id {hs} {hx}, not {s} {x}.", before.name));
                        }
                    }
                    if let Some((s, x)) = t.pair.as_ref().filter(|_| before.external_source.is_none()) {
                        if k.by_pair.contains_key(&(low(s), x.clone())) {
                            return Err(format!("Another asset already has the outside id {s} {x}."));
                        }
                    }
                    let (_, mut ch) = apply(&before, &t, &k.types);
                    if let TypeRef::New(_) = t.ty {
                        ch.push("node type");
                    }
                    if ch.is_empty() {
                        view.status = AssetImportStatus::Unchanged;
                        view.reason = format!("Matches {} by {how}; nothing changes.", before.name);
                    } else if opt.mode == AssetImportMode::Skip {
                        view.status = AssetImportStatus::Skipped;
                        view.reason = format!("Matches {} by {how}; left as it is (Skip matches).", before.name);
                    } else {
                        view.status = AssetImportStatus::Updated;
                        view.reason = format!("Matches {} by {how}; changes {}.", before.name, ch.join(", "));
                        acts.push(Act::Update(id, t));
                    }
                }
                None => {
                    if let Some(p) = &t.pair {
                        if k.by_pair.contains_key(&(low(&p.0), p.1.clone())) {
                            return Err(format!("Another asset already has the outside id {} {}.", p.0, p.1));
                        }
                    }
                    if opt.mode != AssetImportMode::Add && t.serial.as_deref().unwrap_or("").is_empty() && t.pair.is_none() {
                        let key = (t.client_id, low(&t.name));
                        if let Some(r) = seen_new_name.get(&key) {
                            return Err(format!("Row {r} is also {} for {client_name}; give each a serial.", t.name));
                        }
                        seen_new_name.insert(key, rec.row);
                    }
                    view.status = AssetImportStatus::New;
                    view.reason = format!("New {type_label} for {client_name}.");
                    acts.push(Act::Add(t));
                }
            }
            Ok(())
        })();
        if let Err(why) = res {
            // A serial conflict (#71) is marked with \u{1}: not an error, left out unless moved.
            match why.strip_prefix('\u{1}') {
                Some(w) => {
                    view.status = AssetImportStatus::Conflict;
                    view.matched_by = "serial".into();
                    view.reason = w.to_string();
                }
                None => {
                    view.status = AssetImportStatus::Error;
                    view.reason = why;
                }
            }
        }
        preview.counts.add(view.status);
        preview.rows.push(view);
    }
    // A type only rows with errors named is not added.
    new_types.retain(|(n, _)| acts.iter().any(|a| matches!(a, Act::Add(t) | Act::Update(_, t) if t.ty == TypeRef::New(n.clone()))));
    preview.types_to_add = new_types.iter().map(|(n, _)| n.clone()).collect();
    // A client only rows with errors named is not added either.
    new_clients.retain(|(id, _)| acts.iter().any(|a| matches!(a, Act::Add(t) | Act::Update(_, t) if t.client_id == *id)));
    preview.clients_to_add = new_clients.iter().map(|(_, n)| n.clone()).collect();
    Ok(Plan { preview, acts, new_types, new_clients })
}

fn mark_hand(hand: &str, keys: &[&str]) -> String {
    let mut h = hand_list(hand);
    for k in keys {
        if !h.iter().any(|x| x == k) {
            h.push(k.to_string());
        }
    }
    h.join(",")
}

impl Desk {
    /// One page of the Assets page's list, and how many match.
    pub fn asset_list(&self, q: &AssetListQuery, sort: AssetSort, offset: i64, limit: i64, now: Ts) -> R<(Vec<AssetListRow>, i64)> {
        let today = self.today(now)?;
        let (w, mut p) = list_where(q, today);
        let total: i64 = self.conn.query_row(&format!("SELECT COUNT(*) {LIST_FROM}{w}"), params_from_iter(p.iter()), |r| r.get(0)).map_err(e)?;
        p.push(Sql::Integer(limit.clamp(1, 1000)));
        p.push(Sql::Integer(offset.max(0)));
        let sql = format!("SELECT a.*, c.name AS client_name, t.name AS type_name, t.billable AS billable, COALESCE(l.name, '') AS location_name {LIST_FROM}{w}{} LIMIT ?{} OFFSET ?{}", order_by(sort), p.len() - 1, p.len());
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let rows = st
            .query_map(params_from_iter(p.iter()), |r| {
                Ok(AssetListRow { asset: crate::assets::asset_row(r)?, client: r.get("client_name")?, type_name: r.get("type_name")?, billable: r.get("billable")?, location: r.get("location_name")? })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok((rows, total))
    }

    /// The filtered list as a table (header first): the fixed columns, then one `Type: Field`
    /// column per field of the types in the list (active fields, and retired ones holding a value).
    pub fn asset_export_table(&self, q: &AssetListQuery, sort: AssetSort, now: Ts) -> R<Vec<Vec<String>>> {
        let today = self.today(now)?;
        let (w, p) = list_where(q, today);
        let sql = format!("SELECT a.*, c.name AS client_name, t.name AS type_name, t.billable AS billable, COALESCE(l.name, '') AS location_name {LIST_FROM}{w}{}", order_by(sort));
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let mut list = st
            .query_map(params_from_iter(p.iter()), |r| {
                Ok(AssetListRow { asset: crate::assets::asset_row(r)?, client: r.get("client_name")?, type_name: r.get("type_name")?, billable: r.get("billable")?, location: r.get("location_name")? })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut vs = self.conn.prepare("SELECT field_id, value FROM asset_values WHERE asset_id=?1 AND value <> ''").map_err(e)?;
        for r in &mut list {
            r.asset.values = vs.query_map([r.asset.id], |x| Ok((x.get(0)?, x.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        }
        let types = self.asset_types()?;
        let mut cols: Vec<(Id, AssetField, String)> = vec![];
        for t in &types {
            if !list.iter().any(|r| r.asset.type_id == t.id) {
                continue;
            }
            for f in &t.fields {
                if !f.retired || list.iter().any(|r| r.asset.values.iter().any(|(id, _)| *id == f.id)) {
                    cols.push((t.id, f.clone(), format!("{}: {}", t.name, f.name)));
                }
            }
        }
        let mut out = vec![AssetColumn::ALL.iter().map(|c| c.label().to_string()).chain(cols.iter().map(|c| c.2.clone())).collect::<Vec<_>>()];
        for r in &list {
            let a = &r.asset;
            let (src, xid) = match (&a.external_source, &a.external_id) {
                (Some(s), Some(x)) => (s.clone(), x.clone()),
                _ => (a.source.clone(), String::new()),
            };
            let mut row = vec![
                r.client.clone(),
                a.name.clone(),
                r.type_name.clone(),
                a.serial.clone(),
                a.hostname.clone(),
                a.manufacturer.clone(),
                a.model.clone(),
                r.location.clone(),
                a.warranty_end.clone().unwrap_or_default(),
                src,
                xid,
                if a.retired { "no".into() } else { "yes".into() },
                a.notes.clone(),
            ];
            for (tid, f, _) in &cols {
                row.push(if *tid == a.type_id { a.values.iter().find(|(id, _)| *id == f.id).map(|(_, v)| v.clone()).unwrap_or_default() } else { String::new() });
            }
            out.push(row);
        }
        Ok(out)
    }

    /// The template: the fixed columns and every active field of the active types.
    pub fn asset_import_template(&self) -> R<Vec<Vec<String>>> {
        let mut h: Vec<String> = AssetColumn::ALL.iter().map(|c| c.label().to_string()).collect();
        for t in self.asset_types()?.into_iter().filter(|t| !t.retired) {
            for f in t.fields.iter().filter(|f| !f.retired) {
                h.push(format!("{}: {}", t.name, f.name));
            }
        }
        Ok(vec![h])
    }

    fn remembered_mapping(c: &Connection, headers: &[String]) -> R<Option<Vec<AssetColumnMap>>> {
        let m: Option<String> = c.query_row("SELECT mapping FROM asset_import_layouts WHERE layout=?1", [asset_layout_key(headers)], |r| r.get(0)).optional().map_err(e)?;
        Ok(m.and_then(|m| serde_json::from_str(&m).ok()))
    }

    /// What importing this file (its cells, header first) would do. Writes nothing.
    pub fn asset_import_preview(&self, file_name: &str, grid: &[Vec<String>], opt: &AssetImportOptions) -> R<AssetImportPreview> {
        let remembered = Desk::remembered_mapping(&self.conn, grid.first().map(|v| v.as_slice()).unwrap_or(&[]))?;
        Ok(plan(&self.conn, file_name, grid, opt, remembered)?.preview)
    }

    /// Imports the file in one transaction, planned again now; refused when the counts differ
    /// from `expect` (what the preview said). Remembers the mapping for this file layout.
    pub fn asset_import_confirm(&mut self, file_name: &str, grid: &[Vec<String>], opt: &AssetImportOptions, expect: AssetImportCounts, by: Option<Id>, now: Ts) -> R<AssetImportDone> {
        let tx = self.conn.transaction().map_err(e)?;
        let remembered = Desk::remembered_mapping(&tx, grid.first().map(|v| v.as_slice()).unwrap_or(&[]))?;
        let p = plan(&tx, file_name, grid, opt, remembered)?;
        if let Some(why) = p.preview.problem {
            return Err(why);
        }
        if opt.refuse_on_error && p.preview.counts.errors > 0 {
            let n = p.preview.counts.errors;
            return Err(format!("{n} row{} of the file {} errors and Refuse the whole file is on, so nothing was imported.", if n == 1 { "" } else { "s" }, if n == 1 { "has" } else { "have" }));
        }
        if p.preview.counts != expect {
            return Err("The assets changed since the preview, so nothing was imported. Preview again and check the counts.".into());
        }
        if p.acts.is_empty() {
            return Err("Nothing to import: no row adds or changes an asset.".into());
        }
        let c = p.preview.counts;
        tx.execute(
            "INSERT INTO asset_import_batches(by_id, at, file_name, mode, added, updated, unchanged, skipped, errors, types_added) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![by, now, file_name.trim(), opt.mode.key(), c.new, c.updated, c.unchanged, c.skipped, c.errors, p.new_types.iter().map(|t| t.0.clone()).collect::<Vec<_>>().join("\n")],
        )
        .map_err(e)?;
        let batch = tx.last_insert_rowid();
        // New clients first (#88), each with its history line; the rows carry a temporary id.
        let mut client_ids: HashMap<Id, Id> = HashMap::new();
        for (temp, name) in &p.new_clients {
            let id = crate::integrations::create_client_in(&tx, name, &crate::psa_core::created_from_sentence("asset import file", file_name.trim()), by, now)?;
            client_ids.insert(*temp, id);
        }
        // New node types (with the file's columns for them as text fields).
        let mut type_ids: HashMap<String, Id> = HashMap::new();
        for (name, fields) in &p.new_types {
            tx.execute("INSERT INTO asset_types(name) VALUES (?1)", [name]).map_err(|x| if x.to_string().contains("UNIQUE") { format!("There is already a node type called {name}.") } else { e(x) })?;
            let id = tx.last_insert_rowid();
            for (k, f) in fields.iter().enumerate() {
                tx.execute("INSERT INTO asset_type_fields(type_id, name, kind, position) VALUES (?1,?2,'text',?3)", params![id, f, k as i64]).map_err(e)?;
            }
            type_ids.insert(low(name), id);
        }
        let types = types_of(&tx)?;
        let resolve = |t: &Target| -> Target {
            let mut t = t.clone();
            if let Some(real) = client_ids.get(&t.client_id) {
                t.client_id = *real;
            }
            if let TypeRef::New(n) = &t.ty {
                t.ty = TypeRef::Have(type_ids[&low(n)]);
            }
            t
        };
        for a in &p.acts {
            match a {
                Act::Add(t) => {
                    let t = resolve(t);
                    let TypeRef::Have(type_id) = t.ty else { unreachable!() };
                    let (s, x) = t.pair.clone().map(|(s, x)| (Some(s), Some(x))).unwrap_or((None, None));
                    tx.execute(
                        "INSERT INTO assets(client_id, type_id, name, location_id, serial, warranty_end, notes, external_source, external_id, created_at, updated_at, type_by_hand, hostname, manufacturer, model, source, import_batch_id, hand_fields, retired)
                         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10,1,?11,?12,?13,'import',?14,'client,name,serial',?15)",
                        params![
                            t.client_id,
                            type_id,
                            t.name,
                            t.location.flatten(),
                            t.serial.clone().unwrap_or_default(),
                            t.warranty.clone().flatten(),
                            t.notes.clone().unwrap_or_default(),
                            s,
                            x,
                            now,
                            t.hostname.clone().unwrap_or_default(),
                            t.manufacturer.clone().unwrap_or_default(),
                            t.model.clone().unwrap_or_default(),
                            batch,
                            t.active == Some(false)
                        ],
                    )
                    .map_err(e)?;
                    let id = tx.last_insert_rowid();
                    let ty = types.iter().find(|x| x.id == type_id);
                    for (fname, v) in t.values.iter().filter(|(_, v)| !v.is_empty()) {
                        if let Some(fd) = ty.and_then(|x| x.fields.iter().find(|f| f.name.eq_ignore_ascii_case(fname))) {
                            tx.execute("INSERT INTO asset_values(asset_id, field_id, value) VALUES (?1,?2,?3)", params![id, fd.id, v]).map_err(e)?;
                        }
                    }
                    let after = read_img(&tx, id)?;
                    tx.execute("INSERT INTO asset_import_changes(batch_id, asset_id, added, before, after) VALUES (?1,?2,1,NULL,?3)", params![batch, id, json(&after)?]).map_err(e)?;
                }
                Act::Update(id, t) => {
                    let t = resolve(t);
                    let before = read_img(&tx, *id)?;
                    let (mut img, ch) = apply(&before, &t, &types);
                    let mut keys: Vec<&str> = vec![];
                    for (label, key) in [("client", "client"), ("name", "name"), ("serial", "serial")] {
                        if ch.contains(&label) {
                            keys.push(key);
                        }
                    }
                    img.hand_fields = mark_hand(&img.hand_fields, &keys);
                    // The file names the node type: chosen by hand, kept by the RMM sync.
                    img.type_by_hand = true;
                    img.import_batch_id = Some(batch);
                    write_img(&tx, *id, &img, now)?;
                    let after = read_img(&tx, *id)?;
                    tx.execute("INSERT INTO asset_import_changes(batch_id, asset_id, added, before, after) VALUES (?1,?2,0,?3,?4)", params![batch, id, json(&before)?, json(&after)?]).map_err(e)?;
                }
            }
        }
        let headers = grid.first().cloned().unwrap_or_default();
        tx.execute(
            "INSERT INTO asset_import_layouts(layout, mapping, saved_at) VALUES (?1,?2,?3) ON CONFLICT(layout) DO UPDATE SET mapping=excluded.mapping, saved_at=excluded.saved_at",
            params![asset_layout_key(&headers), json(&p.preview.mapping)?, now],
        )
        .map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(AssetImportDone { batch_id: batch, counts: c, types_added: p.new_types.into_iter().map(|t| t.0).collect() })
    }

    /// The import history, newest first.
    pub fn asset_import_batches(&self) -> R<Vec<AssetImportBatch>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT b.id, p.name, b.at, b.file_name, b.mode, b.added, b.updated, b.unchanged, b.skipped, b.errors, b.types_added, b.undone_at, u.name
                 FROM asset_import_batches b LEFT JOIN techs p ON p.id = b.by_id LEFT JOIN techs u ON u.id = b.undone_by ORDER BY b.id DESC",
            )
            .map_err(e)?;
        let rows = st
            .query_map([], |r| {
                Ok(AssetImportBatch {
                    id: r.get(0)?,
                    by: r.get(1)?,
                    at: r.get(2)?,
                    file_name: r.get(3)?,
                    mode: AssetImportMode::from_key(&r.get::<_, String>(4)?),
                    counts: AssetImportCounts { new: r.get(5)?, updated: r.get(6)?, unchanged: r.get(7)?, skipped: r.get(8)?, errors: r.get(9)?, ..Default::default() },
                    types_added: r.get::<_, String>(10)?.lines().map(String::from).filter(|x| !x.is_empty()).collect(),
                    undone_at: r.get(11)?,
                    undone_by: r.get(12)?,
                })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    /// Why this batch cannot be undone now, or None.
    pub fn asset_import_undo_blocked(&self, batch: Id) -> R<Option<String>> {
        undo_blocked(&self.conn, batch)
    }

    /// Undoes the newest import (none of its assets changed since): the assets it added are
    /// deleted, the ones it changed put back as they were. One transaction.
    pub fn undo_asset_import(&mut self, batch: Id, by: Option<Id>, now: Ts) -> R<AssetImportCounts> {
        let tx = self.conn.transaction().map_err(e)?;
        if let Some(why) = undo_blocked(&tx, batch)? {
            return Err(why);
        }
        tx.execute("UPDATE asset_import_batches SET undone_at=?2, undone_by=?3 WHERE id=?1", params![batch, now, by]).map_err(e)?;
        let changes: Vec<(Id, bool, Option<String>)> = {
            let mut st = tx.prepare("SELECT asset_id, added, before FROM asset_import_changes WHERE batch_id=?1 ORDER BY asset_id").map_err(e)?;
            let v = st.query_map([batch], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        let mut done = AssetImportCounts::default();
        for (id, added, before) in changes {
            if added {
                tx.execute("DELETE FROM asset_values WHERE asset_id=?1", [id]).map_err(e)?;
                tx.execute("DELETE FROM assets WHERE id=?1", [id]).map_err(e)?;
                done.new += 1;
            } else {
                let img: Img = serde_json::from_str(before.as_deref().unwrap_or("")).map_err(|x| format!("The picture kept before the import cannot be read ({x}), so it was not undone."))?;
                write_img(&tx, id, &img, now)?;
                done.updated += 1;
            }
        }
        tx.commit().map_err(e)?;
        Ok(done)
    }
}

fn undo_blocked(c: &Connection, batch: Id) -> R<Option<String>> {
    let row: Option<(Option<Ts>, String)> = c.query_row("SELECT undone_at, file_name FROM asset_import_batches WHERE id=?1", [batch], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(e)?;
    let Some((undone, _)) = row else { return Ok(Some("That import does not exist.".into())) };
    if undone.is_some() {
        return Ok(Some("That import was undone already.".into()));
    }
    let last: Option<Id> = c.query_row("SELECT MAX(id) FROM asset_import_batches WHERE undone_at IS NULL", [], |r| r.get(0)).map_err(e)?;
    if last != Some(batch) {
        return Ok(Some("Only the last import can be undone.".into()));
    }
    let mut st = c.prepare("SELECT asset_id, added, after FROM asset_import_changes WHERE batch_id=?1 ORDER BY asset_id").map_err(e)?;
    let changes: Vec<(Id, bool, String)> = st.query_map([batch], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
    for (id, added, after) in changes {
        let now = read_img(c, id)?;
        let then: Img = serde_json::from_str(&after).map_err(|x| x.to_string())?;
        if now != then {
            return Ok(Some(format!("{} has changed since the import, so the import cannot be undone.", now.name)));
        }
        if added {
            let used: bool = c
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM ticket_assets WHERE asset_id=?1) OR EXISTS (SELECT 1 FROM action1_endpoints WHERE asset_id=?1)
                       OR EXISTS (SELECT 1 FROM node_snapshot_assets WHERE asset_id=?1) OR EXISTS (SELECT 1 FROM node_snapshot_skips WHERE asset_id=?1)",
                    [id],
                    |r| r.get(0),
                )
                .map_err(e)?;
            if used {
                return Ok(Some(format!("{} has been used since the import (on a ticket, by Action1 or in a node count), so the import cannot be undone.", now.name)));
            }
        }
    }
    Ok(None)
}
