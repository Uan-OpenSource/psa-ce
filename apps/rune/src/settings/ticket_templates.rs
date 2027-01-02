//! Checklists and ticket templates. A checklist is steps a ticket can take, one per line; a ticket
//! template fills in New ticket.

use super::{Settings, area, head, labelled, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, grid, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone)]
pub struct Checklist {
    id: i64,
    name: String,
    items: Vec<String>,
    retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct Template {
    id: i64,
    name: String,
    title: String,
    description: String,
    board_id: Option<i64>,
    category_id: Option<i64>,
    priority_id: Option<i64>,
    checklist_ids: Vec<i64>,
    retired: bool,
}

#[derive(Deserialize)]
pub struct Board {
    id: i64,
    name: String,
    retired: bool,
}

#[derive(Deserialize)]
pub struct Boards {
    boards: Vec<Board>,
}

#[derive(Deserialize)]
pub struct Priority {
    id: i64,
    name: String,
    retired: bool,
}

#[derive(Deserialize)]
pub struct Boot {
    priorities: Vec<Priority>,
}

struct ListForm {
    id: i64,
    name: TextEdit,
    items: TextEdit,
    retired: bool,
}

struct TemplateForm {
    from: Template,
    name: TextEdit,
    title: TextEdit,
    note: TextEdit,
}

#[derive(Default)]
pub struct TicketTemplates {
    lists: Vec<Checklist>,
    templates: Vec<Template>,
    boards: Vec<Board>,
    priorities: Vec<Priority>,
    list: Option<ListForm>,
    template: Option<TemplateForm>,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("checklist_templates", json!({}), |s: &mut Settings, v: Vec<Checklist>| s.ticket_templates.lists = v),
        part("ticket_templates", json!({}), |s: &mut Settings, v: Vec<Template>| s.ticket_templates.templates = v),
        part("boards", json!({}), |s: &mut Settings, v: Boards| s.ticket_templates.boards = v.boards.into_iter().filter(|b| !b.retired).collect()),
        part("boot", json!({}), |s: &mut Settings, v: Boot| s.ticket_templates.priorities = v.priorities),
    ]
}

fn may_add(s: &State) -> bool {
    super::can(s, "ticket_setup.create")
}

fn save_list(s: &mut State) {
    let Some(f) = &s.settings.ticket_templates.list else { return };
    let items: Vec<&str> = f.items.text.split('\n').collect();
    let args = json!({ "item": { "id": f.id, "name": f.name.text, "items": items, "retired": f.retired } });
    s.change("save_checklist_template", args, |s, _: i64| {
        s.settings.ticket_templates.list = None;
        s.note = Some("Checklist saved.".to_string());
        reload(s);
    });
}

fn save_template(s: &mut State) {
    let Some(f) = &s.settings.ticket_templates.template else { return };
    let x = &f.from;
    let args = json!({ "item": { "id": x.id, "name": f.name.text, "title": f.title.text, "description": f.note.text, "board_id": x.board_id,
        "category_id": x.category_id, "priority_id": x.priority_id, "checklist_ids": x.checklist_ids, "retired": x.retired } });
    s.change("save_ticket_template", args, |s, _: i64| {
        s.settings.ticket_templates.template = None;
        s.note = Some("Template saved.".to_string());
        reload(s);
    });
}

fn new_template(s: &mut State, x: Template) {
    s.error = None;
    s.note = None;
    s.settings.ticket_templates.template =
        Some(TemplateForm { name: TextEdit::new(x.name.clone()), title: TextEdit::new(x.title.clone()), note: TextEdit::new(x.description.clone()), from: x });
}

fn list_form(f: &ListForm, p: &Pal) -> El {
    let name = field(&f.name, "checklist-name", "Checklist name", "Name", p, |s: &mut State| {
        let page = &mut s.settings.ticket_templates;
        match page.list.as_mut() {
            Some(f) => &mut f.name,
            None => &mut page.lost,
        }
    }, save_list).w(320.0);
    let items = area(&f.items, "checklist-items", "Checklist items", 5, p, |s: &mut State| {
        let page = &mut s.settings.ticket_templates;
        match page.list.as_mut() {
            Some(f) => &mut f.items,
            None => &mut page.lost,
        }
    }).w(480.0);
    let retired = checkbox("checklist-retired", "Checklist retired", "Retired (not offered any more)", f.retired, p, |s: &mut State| {
        if let Some(f) = &mut s.settings.ticket_templates.list {
            f.retired = !f.retired;
        }
    });
    col().key("list-form").w_full().gap(6.0)
        .child(name)
        .child(t("One step per line.", BODY, p.muted))
        .child(items)
        .child(row().key("retired-row").child(retired))
        .child(row().key("buttons").gap(8.0)
            .child(button("save-checklist", "Save checklist", true, p).h(28.0).on_press(save_list))
            .child(button("cancel-checklist", "Cancel", false, p).h(28.0).on_press(|s: &mut State| s.settings.ticket_templates.list = None)))
}

fn template_form(s: &State, f: &TemplateForm, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.ticket_templates;
    let text = |edit: &TextEdit, key: &'static str, label: &str, at: fn(&mut TemplateForm) -> &mut TextEdit| {
        field(edit, key, label, "", p, move |s: &mut State| {
            let page = &mut s.settings.ticket_templates;
            match page.template.as_mut() {
                Some(f) => at(f),
                None => &mut page.lost,
            }
        }, save_template)
    };
    let note = area(&f.note, "template-note", "Ticket template note", 2, p, |s: &mut State| {
        let page = &mut s.settings.ticket_templates;
        match page.template.as_mut() {
            Some(f) => &mut f.note,
            None => &mut page.lost,
        }
    }).w(480.0);
    let current = page.boards.iter().find(|b| Some(b.id) == f.from.board_id).map_or_else(String::new, |b| b.name.clone());
    let options = page.boards.iter().map(|b| (b.name.clone(), b.id)).collect();
    let board = pick(s, layer, "template-board", "Ticket template board", current, options, p, |s, id: i64| {
        if let Some(f) = &mut s.settings.ticket_templates.template {
            f.from.board_id = Some(id);
            f.from.category_id = None;
        }
    }).w(200.0);
    let none = "Board's priority";
    let current = page.priorities.iter().find(|x| Some(x.id) == f.from.priority_id).map_or(none, |x| x.name.as_str()).to_string();
    let options = std::iter::once((none.to_string(), None))
        .chain(page.priorities.iter().filter(|x| !x.retired || Some(x.id) == f.from.priority_id).map(|x| (x.name.clone(), Some(x.id))))
        .collect();
    let priority = pick(s, layer, "template-priority", "Ticket template priority", current, options, p, |s, id: Option<i64>| {
        if let Some(f) = &mut s.settings.ticket_templates.template {
            f.from.priority_id = id;
        }
    }).w(160.0);
    let lists: Vec<El> = page.lists.iter().filter(|c| !c.retired || f.from.checklist_ids.contains(&c.id)).map(|c| {
        let id = c.id;
        checkbox(format!("template-list-{id}"), &format!("Template checklist {}", c.name), &c.name, f.from.checklist_ids.contains(&id), p, move |s: &mut State| {
            if let Some(f) = &mut s.settings.ticket_templates.template {
                match f.from.checklist_ids.iter().position(|x| *x == id) {
                    Some(i) => {
                        f.from.checklist_ids.remove(i);
                    }
                    None => f.from.checklist_ids.push(id),
                }
            }
        })
    }).collect();
    let retired = checkbox("template-retired", "Template retired", "Retired (not offered any more)", f.from.retired, p, |s: &mut State| {
        if let Some(f) = &mut s.settings.ticket_templates.template {
            f.from.retired = !f.from.retired;
        }
    });
    col().key("template-form").w_full().gap(6.0)
        .child(labelled("Name", text(&f.name, "template-name", "Ticket template name", |f| &mut f.name).w(320.0), p))
        .child(labelled("Title", text(&f.title, "template-title", "Ticket template title", |f| &mut f.title).w(480.0), p))
        .child(labelled("First note", note, p))
        .child(labelled("Board", row().gap(8.0).child(board).child(priority), p))
        .child(labelled("Checklists", row().gap(14.0).flex_wrap().children(lists), p))
        .child(labelled("", retired, p).key("row-retired"))
        .child(labelled("", row().gap(8.0)
            .child(button("save-template", "Save template", true, p).h(28.0).on_press(save_template))
            .child(button("cancel-template", "Cancel", false, p).h(28.0).on_press(|s: &mut State| s.settings.ticket_templates.template = None)), p).key("row-template-buttons"))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.ticket_templates;
    let change = may_change(s);
    let add = may_add(s);
    let out = col().key("ticket-templates").w_full().max_w(860.0).gap(10.0).child(head("Checklists and ticket templates",
        "A checklist is a list of steps a ticket can take; each tick is kept with who and when. A ticket template fills in New ticket (title, first note, board, priority) and adds its checklists. Changing a checklist does not change tickets that already have it.", p));
    let edit = |key: String, label: String| button(key, "Edit", false, p).label(label);
    let rows = page.lists.iter().map(|c| {
        let id = c.id;
        let open = edit(format!("edit-list-{id}"), format!("Edit checklist {}", c.name)).on_press(move |s: &mut State| {
            let lost = list_changed(s);
            crate::leave::swap(s, lost, move |s| {
                s.error = None;
                s.note = None;
                let page = &mut s.settings.ticket_templates;
                if let Some(c) = page.lists.iter().find(|c| c.id == id) {
                    page.list = Some(ListForm { id, name: TextEdit::new(c.name.clone()), items: TextEdit::new(c.items.join("\n")), retired: c.retired });
                }
            });
        });
        let cells = vec![cut(c.name.clone(), STRONG, p.ink), cut(format!("{} items", c.items.len()), BODY, p.muted), t(if c.retired { "Retired" } else { "" }, BODY, p.muted), locked(open, change)];
        (format!("list-{id}"), cells)
    }).collect();
    let new_list = (add && page.list.is_none()).then(|| row().key("add-list-row").child(locked(button("add-checklist", "Add checklist", false, p).on_press(|s: &mut State| {
        s.error = None;
        s.note = None;
        s.settings.ticket_templates.list = Some(ListForm { id: 0, name: TextEdit::default(), items: TextEdit::default(), retired: false });
    }), change)));
    let lists = card("Checklists", p)
        .children(new_list)
        .child(grid(&[("", 220.0), ("", 0.0), ("", 70.0), ("", 50.0)], rows, p))
        .children(page.list.as_ref().map(|f| locked(list_form(f, p), change)));
    let rows = page.templates.iter().map(|x| {
        let id = x.id;
        let open = edit(format!("edit-template-{id}"), format!("Edit template {}", x.name)).on_press(move |s: &mut State| {
            if let Some(x) = s.settings.ticket_templates.templates.iter().find(|x| x.id == id).cloned() {
                let lost = template_changed(s);
                crate::leave::swap(s, lost, move |s| new_template(s, x));
            }
        });
        let names: Vec<&str> = x.checklist_ids.iter().filter_map(|c| page.lists.iter().find(|l| l.id == *c)).map(|l| l.name.as_str()).collect();
        let cells = vec![cut(x.name.clone(), STRONG, p.ink), cut(x.title.clone(), BODY, p.ink), cut(names.join(", "), BODY, p.muted), t(if x.retired { "Retired" } else { "" }, BODY, p.muted), locked(open, change)];
        (format!("template-{id}"), cells)
    }).collect();
    let new = (add && page.template.is_none()).then(|| row().key("add-template-row").child(locked(button("add-template", "Add template", false, p).on_press(|s: &mut State| {
        let board = s.settings.ticket_templates.boards.first().map(|b| b.id);
        new_template(s, Template { id: 0, name: String::new(), title: String::new(), description: String::new(), board_id: board, category_id: None, priority_id: None, checklist_ids: Vec::new(), retired: false });
    }), change)));
    let templates = card("Ticket templates", p)
        .children(new)
        .child(grid(&[("", 180.0), ("", 0.0), ("", 180.0), ("", 60.0), ("", 50.0)], rows, p))
        .children(page.template.as_ref().map(|f| locked(template_form(s, f, p, layer), change)));
    out.child(lists).child(templates)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    list_changed(s) || template_changed(s)
}

fn list_changed(s: &State) -> bool {
    let page = &s.settings.ticket_templates;
    page.list.as_ref().is_some_and(|f| match page.lists.iter().find(|c| c.id == f.id) {
        Some(c) => f.name.text != c.name || f.items.text != c.items.join("\n") || f.retired != c.retired,
        None => !f.name.text.is_empty() || !f.items.text.is_empty(),
    })
}

fn template_changed(s: &State) -> bool {
    let page = &s.settings.ticket_templates;
    // The drop-downs and ticks write into `from`, so it is compared with the stored one.
    page.template.as_ref().is_some_and(|f| {
        let x = &f.from;
        match page.templates.iter().find(|t| t.id == x.id) {
            Some(t) => f.name.text != t.name || f.title.text != t.title || f.note.text != t.description || x.board_id != t.board_id
                || x.priority_id != t.priority_id || x.checklist_ids != t.checklist_ids || x.retired != t.retired,
            None => !f.name.text.is_empty() || !f.title.text.is_empty() || !f.note.text.is_empty() || !x.checklist_ids.is_empty(),
        }
    })
}
