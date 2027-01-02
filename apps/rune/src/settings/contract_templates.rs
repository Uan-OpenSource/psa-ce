//! Contract templates: the standard plans new contracts start from.

use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::contracts::editor::{LineView, Named, ServiceView};
use crate::contracts::lines::{self, Choices, LineDraft, Owner, blank_line};
use crate::theme::*;
use crate::widgets::{card, field, grid};
use crate::State;
use rune::{Cursor, El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Template {
    id: i64,
    name: String,
    retired: bool,
}

#[derive(Deserialize)]
pub struct View {
    template: Template,
    lines: Vec<LineView>,
    monthly: String,
}

struct Draft {
    /// Nothing for one not yet added.
    id: Option<i64>,
    name: TextEdit,
    lines: Vec<LineDraft>,
}

impl Draft {
    fn of(v: &View) -> Draft {
        Draft { id: Some(v.template.id), name: TextEdit::new(v.template.name.clone()), lines: v.lines.iter().map(LineDraft::of).collect() }
    }
}

#[derive(Default)]
pub struct Templates {
    list: Option<Vec<View>>,
    selected: Option<i64>,
    draft: Option<Draft>,
    services: Vec<ServiceView>,
    work_types: Vec<Named>,
    node_types: Vec<Named>,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("templates", json!({}), |s: &mut Settings, list: Vec<View>| {
            let page = &mut s.contract_templates;
            let chosen = list.iter().find(|v| Some(v.template.id) == page.selected).or_else(|| list.first());
            if let Some(v) = chosen {
                page.selected = Some(v.template.id);
                page.draft = Some(Draft::of(v));
            }
            page.list = Some(list);
        }),
        part("services", json!({}), |s: &mut Settings, v| s.contract_templates.services = v),
        part("work_types", json!({}), |s: &mut Settings, v| s.contract_templates.work_types = v),
        part("node_types", json!({}), |s: &mut Settings, v| s.contract_templates.node_types = v),
    ]
}

fn choose(s: &mut State, id: i64) {
    s.error = None;
    s.note = None;
    let page = &mut s.settings.contract_templates;
    let Some(v) = page.list.iter().flatten().find(|v| v.template.id == id) else { return };
    page.draft = Some(Draft::of(v));
    page.selected = Some(id);
}

fn press(s: &mut State, id: i64) {
    let lost = unsaved(s);
    crate::leave::swap(s, lost, move |s| choose(s, id));
}

fn blank(s: &mut State) {
    s.error = None;
    s.note = None;
    s.settings.contract_templates.draft = Some(Draft { id: None, name: TextEdit::default(), lines: vec![blank_line()] });
}

fn save(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let Some(d) = &s.settings.contract_templates.draft else { return };
    let lines: Vec<Value> = d.lines.iter().map(LineDraft::json).collect();
    let said = if d.id.is_some() { "Template saved." } else { "Template added." };
    let args = json!({ "form": { "id": d.id, "name": d.name.text, "lines": lines } });
    s.change("save_template", args, move |s, id: i64| {
        s.settings.contract_templates.selected = Some(id);
        s.note = Some(said.to_string());
        reload(s);
    });
}

fn lines_of(s: &mut State) -> Option<&mut Vec<LineDraft>> {
    s.settings.contract_templates.draft.as_mut().map(|d| &mut d.lines)
}

const LINES: Owner = Owner { key: "tpl", lines: lines_of, submit: save };

fn list_card(s: &State, list: &[View], p: &Pal) -> El {
    let page = &s.settings.contract_templates;
    let change = may_change(s);
    let rows = list.iter().map(|v| {
        let id = v.template.id;
        let on = page.draft.as_ref().is_some_and(|d| d.id == Some(id));
        let ink = if v.template.retired { p.muted } else { p.ink };
        let word = |w: String| cut(w, if on { STRONG } else { BODY }, ink);
        let name = row().key("open").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Template {}", v.template.name))
            .child(cut(v.template.name.clone(), STRONG, p.accent))
            .on_press(move |s: &mut State| press(s, id));
        (format!("template-{id}"), vec![name, word(v.lines.len().to_string()), word(v.monthly.clone()), word(if v.template.retired { "Retired" } else { "Active" }.to_string())])
    }).collect();
    let new = button("new-template", "New template", false, p).on_press(|s: &mut State| {
        let lost = unsaved(s);
        crate::leave::swap(s, lost, blank);
    });
    card("Templates", p)
        .child(t("Pick one to change it.", BODY, p.muted))
        .child(row().key("new-row").child(locked(new, change)))
        .child(grid(&[("Template", 0.0), ("Lines", 60.0), ("Monthly", 110.0), ("State", 70.0)], rows, p))
}

fn editor(s: &State, d: &Draft, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.contract_templates;
    let change = may_change(s);
    let name = field(&d.name, "template-plan-name", "Template name", "Name", p, |s: &mut State| {
        let page = &mut s.settings.contract_templates;
        match page.draft.as_mut() {
            Some(d) => &mut d.name,
            None => &mut page.lost,
        }
    }, save).w(280.0);
    let choices = Choices { services: &page.services, work_types: &page.work_types, node_types: &page.node_types };
    let lines = lines::edit(s, &LINES, &d.lines, &choices, p, layer);
    let add_line = button("add-template-line", "Add line", false, p).h(28.0).on_press(|s: &mut State| {
        if let Some(lines) = lines_of(s) {
            lines.push(blank_line());
        }
    });
    let stored = page.list.iter().flatten().find(|v| Some(v.template.id) == d.id);
    let retire = stored.map(|v| {
        let (id, retired) = (v.template.id, v.template.retired);
        button("retire-template", if retired { "Restore" } else { "Retire" }, false, p).h(28.0).on_press(move |s: &mut State| {
            super::save(s, "set_template_retired", json!({ "id": id, "retired": !retired }), if retired { "Template restored." } else { "Template retired." });
        })
    });
    card("Template", p)
        .child(t("Its name and the lines a new contract starts with.", BODY, p.muted))
        .child(locked(name, change))
        .child(locked(lines, change))
        .child(row().key("buttons").gap(8.0)
            .child(locked(add_line, change))
            .child(locked(button("save-contract-template", if d.id.is_some() { "Save template" } else { "Add template" }, true, p).h(28.0).on_press(save), change))
            .children(retire.map(|b| locked(b, change))))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.contract_templates;
    let out = col().key("contract-templates").w_full().gap(10.0).child(head("Contract templates",
        "The standard plans. A new contract can start from a template: it gets a copy of the lines, so changing a template later never changes a contract made from it. A contract's lines can also be saved as a new template from the Contracts screen.", p));
    let Some(list) = &page.list else { return out.child(t("Loading…", BODY, p.muted)) };
    let form = page.draft.as_ref().map(|d| editor(s, d, p, layer));
    out.child(list_card(s, list, p)).children(form)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.contract_templates;
    let Some(d) = &page.draft else { return false };
    let typed = |d: &Draft| (d.name.text.clone(), d.lines.iter().map(LineDraft::json).collect::<Vec<_>>());
    match page.list.iter().flatten().find(|v| Some(v.template.id) == d.id) {
        Some(v) => typed(&Draft::of(v)) != typed(d),
        None => typed(d) != (String::new(), vec![blank_line().json()]),
    }
}
