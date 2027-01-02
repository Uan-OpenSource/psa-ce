//! Asset types: each kind of asset and its own fields. Types and fields are retired, never
//! deleted, so an asset keeps its values.

use super::{Settings, head, labelled, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, grid, pick};
use crate::State;
use rune::{Cursor, El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Field {
    id: i64,
    name: String,
    kind: String,
    retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct Type {
    id: i64,
    name: String,
    fields: Vec<Field>,
    retired: bool,
    billable: bool,
}

struct Row {
    id: i64,
    name: TextEdit,
    kind: String,
    retired: bool,
}

struct Edit {
    id: i64,
    name: TextEdit,
    fields: Vec<Row>,
    retired: bool,
    billable: bool,
}

#[derive(Default)]
pub struct AssetTypes {
    list: Option<Vec<Type>>,
    edit: Option<Edit>,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

const KINDS: [(&str, &str); 4] = [("text", "Text"), ("number", "Number"), ("date", "Date"), ("yes_no", "Yes/no")];

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("asset_types", json!({}), |s: &mut Settings, list: Vec<Type>| s.asset_types.list = Some(list))]
}

fn blank() -> Row {
    Row { id: 0, name: TextEdit::default(), kind: "text".to_string(), retired: false }
}

fn open(s: &mut State, t: Option<&Type>) {
    s.error = None;
    s.note = None;
    s.settings.asset_types.edit = Some(match t {
        Some(t) => Edit {
            id: t.id,
            name: TextEdit::new(t.name.clone()),
            fields: t.fields.iter().map(|f| Row { id: f.id, name: TextEdit::new(f.name.clone()), kind: f.kind.clone(), retired: f.retired }).collect(),
            retired: t.retired,
            billable: t.billable,
        },
        None => Edit { id: 0, name: TextEdit::default(), fields: vec![blank()], retired: false, billable: false },
    });
}

/// A type's row, or New: what was typed on the one open is asked about.
fn press(s: &mut State, t: Option<Type>) {
    let lost = unsaved(s);
    crate::leave::swap(s, lost, move |s| open(s, t.as_ref()));
}

/// The first type, open: for pictures.
pub fn choose_first(s: &mut State) {
    let first = s.settings.asset_types.list.as_ref().and_then(|l| l.first().cloned());
    open(s, first.as_ref());
}

fn submit(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let Some(e) = &s.settings.asset_types.edit else { return };
    // A new field left empty is not a field.
    let fields: Vec<Value> = e.fields.iter().filter(|f| f.id != 0 || !f.name.text.trim().is_empty())
        .map(|f| json!({ "id": f.id, "name": f.name.text, "kind": f.kind, "retired": f.retired })).collect();
    let said = format!("Saved {}.", e.name.text.trim());
    let item = json!({ "id": e.id, "name": e.name.text, "fields": fields, "retired": e.retired, "billable": e.billable });
    s.change("save_asset_type", json!({ "item": item }), move |s, _: Value| {
        s.settings.asset_types.edit = None;
        s.note = Some(said);
        reload(s);
    });
}

fn edit(s: &mut State) -> Option<&mut Edit> {
    s.settings.asset_types.edit.as_mut()
}

fn editor(s: &State, e: &Edit, p: &Pal, layer: &mut Vec<El>) -> El {
    let change = may_change(s);
    let rows: Vec<El> = e.fields.iter().enumerate().map(|(i, f)| {
        let name = field(&f.name, format!("type-field-{i}"), &format!("Field name {}", i + 1), "Field name", p, move |s: &mut State| {
            let page = &mut s.settings.asset_types;
            match page.edit.as_mut().and_then(|e| e.fields.get_mut(i)) {
                Some(row) => &mut row.name,
                None => &mut page.lost,
            }
        }, submit);
        let kind = KINDS.iter().find(|k| k.0 == f.kind).map_or("Text", |k| k.1);
        let options = KINDS.iter().map(|(key, label)| (label.to_string(), *key)).collect();
        let kind = pick(s, layer, format!("kind-{i}"), &format!("Field kind {}", i + 1), kind.to_string(), options, p, move |s, key: &'static str| {
            if let Some(f) = edit(s).and_then(|e| e.fields.get_mut(i)) {
                f.kind = key.to_string();
            }
        });
        let retired = checkbox(format!("field-retired-{i}"), &format!("Field {} retired", i + 1), "Retired", f.retired, p, move |s: &mut State| {
            if let Some(f) = edit(s).and_then(|e| e.fields.get_mut(i)) {
                f.retired = !f.retired;
            }
        });
        row().key(format!("field-row-{i}")).w_full().gap(8.0).items_center()
            .child(locked(name.w(200.0), change)).child(locked(kind.w(100.0), change)).child(locked(retired, change))
    }).collect();
    card("Asset type", p)
        .child(labelled("Name", locked(field(&e.name, "type-name", "Asset type name", "", p, |s: &mut State| {
            let page = &mut s.settings.asset_types;
            match page.edit.as_mut() {
                Some(e) => &mut e.name,
                None => &mut page.lost,
            }
        }, submit).w(240.0), change), p))
        .child(t("FIELDS", SMALL, p.muted))
        .children(rows)
        .child(row().key("type-actions").w_full().gap(8.0).items_center()
            .child(locked(button("add-field", "Add field", false, p).on_press(|s: &mut State| {
                if let Some(e) = edit(s) {
                    e.fields.push(blank());
                }
            }), change))
            .child(locked(checkbox("type-retired", "Type retired", "Type retired", e.retired, p, |s: &mut State| {
                if let Some(e) = edit(s) {
                    e.retired = !e.retired;
                }
            }), change))
            .child(row().grow(1.0))
            .child(button("cancel-type", "Cancel", false, p).on_press(|s: &mut State| s.settings.asset_types.edit = None))
            .child(locked(button("save-type", "Save type", true, p).on_press(submit), change)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.asset_types;
    let change = may_change(s);
    let out = col().key("asset-types").w_full().gap(10.0).child(head("Asset types",
        "Each kind of asset has its own fields, filled in on the asset (or by an import). Retire a field or a type you no longer use: assets keep what was recorded. Asset types and node types are the same records: a type added, renamed or retired here or in Node types changes in both.", p));
    let Some(list) = &page.list else { return out.child(t("Loading…", BODY, p.muted)) };
    let rows = list.iter().map(|ty| {
        let chosen = page.edit.as_ref().is_some_and(|e| e.id == ty.id);
        let shown = if ty.retired { format!("{} (retired)", ty.name) } else { ty.name.clone() };
        let item = ty.clone();
        let name = row().key("open").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open type {}", ty.name))
            .child(cut(shown, if chosen { STRONG } else { BODY }, if ty.retired { p.muted } else { p.accent }))
            .on_press(move |s: &mut State| press(s, Some(item.clone())));
        let fields: Vec<&str> = ty.fields.iter().filter(|f| !f.retired).map(|f| f.name.as_str()).collect();
        let fields = if fields.is_empty() { "—".to_string() } else { fields.join(", ") };
        (format!("type-{}", ty.id), vec![name, t(fields, BODY, p.muted).wrap()])
    }).collect();
    let types = card("Types", p).child(grid(&[("Type", 130.0), ("Fields", 0.0)], rows, p))
        .children(change.then(|| row().key("new-row").child(button("new-type", "New asset type", false, p).on_press(|s: &mut State| press(s, None)))));
    out.child(row().key("cards").w_full().gap(12.0).items_start()
        .child(col().key("types").w(420.0).min_w(420.0).child(types))
        .children(page.edit.as_ref().map(|e| col().key("editor").w(480.0).child(editor(s, e, p, layer)))))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.asset_types;
    let Some(e) = &page.edit else { return false };
    let fields: Vec<(&str, &str, bool)> = e.fields.iter().filter(|f| f.id != 0 || !f.name.text.trim().is_empty()).map(|f| (f.name.text.as_str(), f.kind.as_str(), f.retired)).collect();
    match page.list.iter().flatten().find(|t| t.id == e.id) {
        Some(t) => {
            let stored: Vec<(&str, &str, bool)> = t.fields.iter().map(|f| (f.name.as_str(), f.kind.as_str(), f.retired)).collect();
            e.name.text != t.name || e.retired != t.retired || e.billable != t.billable || fields != stored
        }
        None => !e.name.text.trim().is_empty() || !fields.is_empty() || e.retired || e.billable,
    }
}
