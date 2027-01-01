//! Work types: the kinds of time entries, and whether each bills by default.

use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, grid};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone, PartialEq)]
pub struct WorkType {
    id: i64,
    name: String,
    billable: bool,
    retired: bool,
}

struct Row {
    from: WorkType,
    name: TextEdit,
    billable: bool,
}

#[derive(Default)]
pub struct WorkTypes {
    loaded: bool,
    rows: Vec<Row>,
    new: TextEdit,
    /// The new one's tick, the other way round: it starts ticked.
    new_unbilled: bool,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("work_types", json!({}), |s: &mut Settings, v: Vec<WorkType>| {
        let page = &mut s.work_types;
        page.loaded = true;
        // What was typed on a row that has not changed stays.
        let mut old = std::mem::take(&mut page.rows);
        page.rows = v.into_iter().map(|x| match old.iter().position(|r| r.from == x) {
            Some(i) => old.swap_remove(i),
            None => Row { name: TextEdit::new(x.name.clone()), billable: x.billable, from: x },
        }).collect();
    })]
}

fn add(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let f = &s.settings.work_types;
    let args = json!({ "name": f.new.text, "billable": !f.new_unbilled });
    s.change("add_work_type", args, |s, _: i64| {
        s.settings.work_types.new = TextEdit::default();
        s.note = Some("Work type added.".to_string());
        reload(s);
    });
}

fn line(s: &State, r: &Row, p: &Pal) -> (String, Vec<El>) {
    let change = may_change(s);
    let (id, was, retired) = (r.from.id, r.from.name.as_str(), r.from.retired);
    let name = field(&r.name, format!("work-type-{id}"), &format!("Name of {was}"), "", p, move |s: &mut State| {
        let page = &mut s.settings.work_types;
        match page.rows.iter_mut().find(|r| r.from.id == id) {
            Some(r) => &mut r.name,
            None => &mut page.lost,
        }
    }, |_| {}).w_full();
    let billable = checkbox(format!("billable-{id}"), &format!("{was} billable"), "", r.billable, p, move |s: &mut State| {
        if let Some(r) = s.settings.work_types.rows.iter_mut().find(|r| r.from.id == id) {
            r.billable = !r.billable;
        }
    });
    let save = button(format!("save-work-type-{id}"), "Save", false, p).on_press(move |s: &mut State| {
        let Some(r) = s.settings.work_types.rows.iter().find(|r| r.from.id == id) else { return };
        let args = json!({ "id": id, "name": r.name.text, "billable": r.billable });
        super::save(s, "update_work_type", args, "Work type saved.");
    });
    let retire = button(format!("retire-work-type-{id}"), if retired { "Restore" } else { "Retire" }, false, p).on_press(move |s: &mut State| {
        super::save(s, "set_work_type_retired", json!({ "id": id, "retired": !retired }), if retired { "Work type restored." } else { "Work type retired." });
    });
    let changed = r.name.text != r.from.name || r.billable != r.from.billable;
    let cells = vec![
        locked(name, change),
        locked(billable, change),
        t(if retired { "Retired" } else { "Active" }, BODY, p.muted),
        locked(save, change && changed),
        locked(retire, change),
    ];
    (format!("work-type-row-{id}"), cells)
}

pub fn view(s: &State, p: &Pal) -> El {
    let page = &s.settings.work_types;
    let change = may_change(s);
    let out = col().key("work-types").w_full().max_w(720.0).gap(10.0).child(head("Work types",
        "Every timer and logged time has a work type. Its \"Billable\" tick is the default for new time; a person can change it on the entry. Time already logged keeps its own tick. Retired types stay on old time but are not offered.", p));
    if !page.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let rows = page.rows.iter().map(|r| line(s, r, p)).collect();
    let table = card("Work types", p).child(t("Each row saves on its own.", BODY, p.muted))
        .child(grid(&[("Work type", 0.0), ("Billable by default", 110.0), ("State", 60.0), ("", 60.0), ("", 70.0)], rows, p));
    let billable = checkbox("new-billable", "New work type billable", "Billable by default", !page.new_unbilled, p, |s: &mut State| {
        s.settings.work_types.new_unbilled = !s.settings.work_types.new_unbilled;
    });
    let adding = card("Add work type", p).child(row().gap(10.0).items_center()
        .child(field(&page.new, "new-work-type", "New work type name", "Name", p, |s: &mut State| &mut s.settings.work_types.new, add).w(240.0))
        .child(billable)
        .child(button("add-work-type", "Add work type", false, p).h(28.0).on_press(add)));
    out.child(table).child(locked(adding, change))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.work_types;
    page.rows.iter().any(|r| r.name.text != r.from.name || r.billable != r.from.billable) || !page.new.text.trim().is_empty() || page.new_unbilled
}
