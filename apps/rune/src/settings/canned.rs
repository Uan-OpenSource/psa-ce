//! Canned responses: saved texts a tech inserts into a ticket update.

use super::{Settings, area, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, empty, field, grid};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone, PartialEq)]
pub struct Canned {
    id: i64,
    name: String,
    body: String,
    retired: bool,
}

#[derive(Deserialize)]
pub struct View {
    canned: Vec<Canned>,
}

struct Row {
    from: Canned,
    name: TextEdit,
    body: TextEdit,
}

#[derive(Default)]
pub struct Responses {
    loaded: bool,
    rows: Vec<Row>,
    name: TextEdit,
    body: TextEdit,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("canned_responses", json!({}), |s: &mut Settings, v: View| {
        let page = &mut s.canned;
        page.loaded = true;
        // What was typed on a row that has not changed stays.
        let mut old = std::mem::take(&mut page.rows);
        page.rows = v.canned.into_iter().map(|x| match old.iter().position(|r| r.from == x) {
            Some(i) => old.swap_remove(i),
            None => Row { name: TextEdit::new(x.name.clone()), body: TextEdit::new(x.body.clone()), from: x },
        }).collect();
    })]
}

fn add(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let f = &s.settings.canned;
    let args = json!({ "canned": { "id": 0, "name": f.name.text, "body": f.body.text, "retired": false } });
    s.change("save_canned_response", args, |s, _: i64| {
        (s.settings.canned.name, s.settings.canned.body) = Default::default();
        s.note = Some("Canned response added.".to_string());
        reload(s);
    });
}

fn line(s: &State, r: &Row, p: &Pal) -> (String, Vec<El>) {
    let change = may_change(s);
    let (id, was, retired) = (r.from.id, r.from.name.as_str(), r.from.retired);
    let name = field(&r.name, format!("canned-name-{id}"), &format!("Name of {was}"), "", p, move |s: &mut State| {
        let page = &mut s.settings.canned;
        match page.rows.iter_mut().find(|r| r.from.id == id) {
            Some(r) => &mut r.name,
            None => &mut page.lost,
        }
    }, |_| {}).w_full();
    let body = area(&r.body, format!("canned-body-{id}"), &format!("Text of {was}"), 1, p, move |s: &mut State| {
        let page = &mut s.settings.canned;
        match page.rows.iter_mut().find(|r| r.from.id == id) {
            Some(r) => &mut r.body,
            None => &mut page.lost,
        }
    }).w_full();
    let save = button(format!("save-canned-{id}"), "Save", false, p).on_press(move |s: &mut State| {
        let Some(r) = s.settings.canned.rows.iter().find(|r| r.from.id == id) else { return };
        let args = json!({ "canned": { "id": id, "name": r.name.text, "body": r.body.text, "retired": r.from.retired } });
        super::save(s, "save_canned_response", args, "Canned response saved.");
    });
    let retire = button(format!("retire-canned-{id}"), if retired { "Restore" } else { "Retire" }, false, p).on_press(move |s: &mut State| {
        super::save(s, "set_canned_retired", json!({ "id": id, "retired": !retired }), if retired { "Canned response restored." } else { "Canned response retired." });
    });
    let changed = r.name.text != r.from.name || r.body.text != r.from.body;
    let cells = vec![
        locked(name, change),
        locked(body, change),
        t(if retired { "Retired" } else { "Active" }, BODY, p.muted),
        locked(save, change && changed),
        locked(retire, change),
    ];
    (format!("canned-{id}"), cells)
}

pub fn view(s: &State, p: &Pal) -> El {
    let page = &s.settings.canned;
    let change = may_change(s);
    let out = col().key("canned").w_full().gap(10.0).child(head("Canned responses",
        "Texts a tech inserts into a ticket update from the composer, then edits before adding. Retired ones stay out of the picker.", p));
    if !page.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let adding = card("Add a response", p).child(row().w_full().gap(8.0).items_start()
        .child(field(&page.name, "new-canned-name", "New canned name", "Name", p, |s: &mut State| &mut s.settings.canned.name, add).w(200.0))
        .child(col().key("new-body").w(0.0).grow(1.0).shrink().child(area(&page.body, "new-canned-body", "New canned text", 3, p, |s: &mut State| &mut s.settings.canned.body)))
        .child(button("add-canned", "Add", false, p).h(28.0).on_press(add)));
    let rows = page.rows.iter().map(|r| line(s, r, p)).collect();
    let table = card("Responses", p).child(t("Each row saves on its own.", BODY, p.muted))
        .children(page.rows.is_empty().then(|| empty("No canned responses yet. Add the first one above.", p)))
        .children((!page.rows.is_empty()).then(|| grid(&[("Name", 180.0), ("Text", 0.0), ("State", 55.0), ("", 50.0), ("", 70.0)], rows, p)));
    // Adding sits above the list, so it stays where it is however long the list is.
    out.child(locked(adding, change)).child(table)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.canned;
    page.rows.iter().any(|r| r.name.text != r.from.name || r.body.text != r.from.body) || !page.name.text.trim().is_empty() || !page.body.text.trim().is_empty()
}
