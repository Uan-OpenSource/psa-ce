//! A client's recurring tickets (#49): what the server opens on a schedule. Adding, changing and
//! removing one. What the form does not show (nothing today) is carried back unchanged.

use super::work::{RecurringTicket, Work};
use super::{can, reload};
use crate::State;
use crate::new_ticket::Boards;
use crate::theme::*;
use crate::ticket::{Boot, Named};
use crate::widgets::{card, checkbox, empty, field, pick};
use rune::{El, TextEdit, Tx, auto_grow, col, row, text_input};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Form {
    /// The recurring ticket as the server gave it, or a new one.
    pub item: Value,
    pub title: TextEdit,
    pub description: TextEdit,
    pub start: TextEdit,
    pub boards: Boards,
    pub checklists: Vec<Named>,
    /// Remove has been pressed once.
    pub removing: bool,
}

fn form(s: &mut State) -> &mut Form {
    s.clients.page.ticket_form.get_or_insert_default()
}

fn id_of(v: &Value) -> Option<i64> {
    v.as_i64()
}

fn fill(s: &mut State, item: Value) {
    s.error = None;
    s.note = None;
    let text = |k: &str| TextEdit::new(item[k].as_str().unwrap_or_default().to_string());
    s.clients.page.ticket_form = Some(Form { title: text("title"), description: text("description"), start: text("start_on"), item, ..Default::default() });
    s.ask("boot", json!({}), |s, boot: Boot| (s.lists.techs, s.lists.priorities) = (boot.techs, boot.priorities));
    s.ask("boards", json!({}), |s, boards: Boards| {
        if s.clients.page.ticket_form.is_some() {
            form(s).boards = boards;
        }
    });
    s.ask("checklist_templates", json!({}), |s, c: Vec<Named>| {
        if s.clients.page.ticket_form.is_some() {
            form(s).checklists = c;
        }
    });
}

fn blank(client: i64, today: &str) -> Value {
    // A day past the 28th does not happen in every month.
    let day = today.get(8..10).and_then(|d| d.parse::<u32>().ok()).unwrap_or(1).min(28);
    json!({ "id": 0, "client_id": client, "title": "", "description": "", "board_id": null, "category_id": null, "priority_id": null, "assignee_id": null,
            "repeat": "monthly", "day": day, "start_on": today, "enabled": true, "checklist_id": null })
}

fn save(s: &mut State) {
    let Some(f) = &s.clients.page.ticket_form else { return };
    let mut item = f.item.clone();
    item["title"] = json!(f.title.text);
    item["description"] = json!(f.description.text);
    item["start_on"] = json!(f.start.text.trim());
    let new = id_of(&item["id"]) == Some(0);
    s.change("save_recurring_ticket", json!({ "item": item }), move |s, _: i64| {
        s.clients.page.ticket_form = None;
        s.note = Some(if new { "Recurring ticket added." } else { "Recurring ticket saved." }.into());
        reload(s);
    });
}

fn remove(s: &mut State) {
    let Some(f) = &mut s.clients.page.ticket_form else { return };
    if !f.removing {
        f.removing = true;
        return;
    }
    let Some(id) = id_of(&f.item["id"]) else { return };
    s.change("delete_recurring_ticket", json!({ "id": id }), |s, _: Value| {
        s.clients.page.ticket_form = None;
        s.note = Some("Recurring ticket removed. Tickets it has opened stay.".into());
        reload(s);
    });
}

/// A drop-down that writes one field of the item.
#[allow(clippy::too_many_arguments)]
fn choice(s: &State, f: &Form, layer: &mut Vec<El>, key: &'static str, label: &str, options: Vec<(String, Value)>, p: &Pal) -> El {
    let current = options.iter().find(|o| o.1 == f.item[key]).map(|o| o.0.clone()).unwrap_or_default();
    pick(s, layer, format!("rt-{key}"), label, current, options, p, move |s, v| {
        let f = form(s);
        f.item[key] = v;
        // A weekday is 1 to 7, a day of the month 1 to 28.
        if key == "repeat" && f.item[key] == "weekly" && f.item["day"].as_u64().is_none_or(|d| d > 7) {
            f.item["day"] = json!(1);
        }
        if key == "board_id" {
            f.item["category_id"] = Value::Null;
        }
    })
}

fn form_view(s: &State, f: &Form, v: &super::work::RecurringTickets, p: &Pal, layer: &mut Vec<El>) -> El {
    let repeats = v.repeats.iter().map(|r| (r.label.clone(), json!(r.key))).collect();
    let days = if f.item["repeat"] == "weekly" {
        v.weekdays.iter().enumerate().map(|(i, d)| (d.clone(), json!(i + 1))).collect()
    } else {
        (1..=28).map(|d| (format!("day {d}"), json!(d))).collect()
    };
    let with = |first: &str, rest: Vec<(String, Value)>| [vec![(first.to_string(), Value::Null)], rest].concat();
    let boards = with("Default board", f.boards.boards.iter().filter(|b| !b.retired).map(|b| (b.name.clone(), json!(b.id))).collect());
    let categories = with("No category", f.boards.categories.iter().filter(|c| !c.retired && f.item["board_id"].as_i64() == Some(c.board_id)).map(|c| (c.name.clone(), json!(c.id))).collect());
    let priorities = with("Board default", s.lists.priorities.iter().map(|x| (x.name.clone(), json!(x.id))).collect());
    let techs = with("Board default tech", s.lists.techs.iter().map(|x| (x.name.clone(), json!(x.id))).collect());
    let checklists = with("No checklist", f.checklists.iter().map(|x| (x.name.clone(), json!(x.id))).collect());
    let enabled = f.item["enabled"].as_bool().unwrap_or(true);
    let new = id_of(&f.item["id"]) == Some(0);
    let description = col().key("box-rt-description").w_full().px(8.0).py(6.0).radius(5.0).fill(p.bg).border(1.0, p.line).child(auto_grow(
        text_input(&f.description, BODY).key("rt-description").label("What to do".to_string()).color(p.ink).placeholder("What to do (the ticket's first note)".to_string(), p.muted)
            .w_full().min_h(56.0).return_inserts_newline(true)
            .on_edit(|s: &mut State| &mut form(s).description)
            .on_submit(|s: &mut State, _: &mut Tx| save(s)),
        3,
        8,
    ));
    let line = |a: El, b: El| row().w_full().gap(8.0).items_center().child(a).child(b);
    col().key("recurring-form").w_full().gap(6.0).padding(8.0).radius(5.0).border(1.0, p.accent)
        .child(t(if new { "NEW RECURRING TICKET" } else { "CHANGE THE RECURRING TICKET" }, SMALL, p.muted))
        .child(field(&f.title, "rt-title", "Recurring ticket title", "Title", p, |s| &mut form(s).title, save).w_full())
        .child(description)
        .child(line(choice(s, f, layer, "repeat", "Repeats", repeats, p).w(180.0), choice(s, f, layer, "day", "Opens on", days, p).w(160.0)).key("when"))
        .child(line(t("Starts", BODY, p.muted), crate::picker::beside(field(&f.start, "rt-start", "Starts on", "2027-01-01", p, |s| &mut form(s).start, save).w(120.0), "rt-start", &f.start.text, p, |s: &mut State| &mut form(s).start)).key("start"))
        .child(line(choice(s, f, layer, "board_id", "Board", boards, p).w(220.0), choice(s, f, layer, "category_id", "Category", categories, p).w(220.0)).key("where"))
        .child(line(choice(s, f, layer, "priority_id", "Priority", priorities, p).w(220.0), choice(s, f, layer, "assignee_id", "Assigned to", techs, p).w(220.0)).key("who"))
        .child(line(choice(s, f, layer, "checklist_id", "Checklist", checklists, p).w(220.0), checkbox("rt-enabled", "Recurring ticket on", "On", enabled, p, move |s| form(s).item["enabled"] = json!(!enabled))).key("more"))
        .child(row().key("buttons").w_full().gap(8.0)
            .child(button("rt-save", if new { "Add it" } else { "Save it" }, true, p).h(28.0).on_press(save))
            .child(button("rt-cancel", "Cancel", false, p).h(28.0).on_press(|s: &mut State| {
                s.error = None;
                s.clients.page.ticket_form = None;
            }))
            .child(row().grow(1.0))
            .children((!new && can(s, "ticket_setup.delete")).then(|| button("rt-remove", if f.removing { "Press again to remove" } else { "Remove" }, false, p).h(28.0).on_press(remove))))
}

fn line(s: &State, r: &RecurringTicket, p: &Pal) -> El {
    let last = r.last.clone().unwrap_or_else(|| "Not opened yet".into());
    let open = r.last_ticket_id.map(|id| button("open", &format!("Open {last}"), false, p).h(22.0).on_press(move |s: &mut State| crate::ticket::open(s, id)));
    let item = r.item.clone();
    let id = id_of(&item["id"]).unwrap_or(0);
    let title = item["title"].as_str().unwrap_or_default().to_string();
    let change = can(s, "ticket_setup.edit").then(|| {
        button(format!("edit-recurring-{id}"), "Change", false, p).h(22.0).label(format!("Change {title}")).on_press(move |s: &mut State| fill(s, item.clone()))
    });
    row().key(format!("recurring-{id}")).w_full().min_h(26.0).gap(10.0).items_center()
        .child(row().w(0.0).grow(1.0).shrink().child(cut(title.clone(), STRONG, p.ink)))
        .child(t(r.schedule.clone(), BODY, p.ink))
        .child(t(format!("Next {}", r.next), BODY, p.muted))
        .children(open.is_none().then(|| t(last.clone(), BODY, p.muted)))
        .children(open)
        .children(change)
}

pub(super) fn view(s: &State, w: &Work, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let v = w.recurring.as_ref()?;
    let open = s.clients.page.ticket_form.as_ref();
    let add = (open.is_none() && can(s, "ticket_setup.create")).then(|| {
        let (client, today) = (s.clients.page.id, v.today.clone());
        row().key("add").child(button("new-recurring", "Add a recurring ticket", false, p).h(28.0).on_press(move |s: &mut State| fill(s, blank(client, &today))))
    });
    Some(card("Recurring tickets", p)
        .children(v.items.is_empty().then(|| empty("None yet.", p)))
        .children(v.items.iter().map(|r| line(s, r, p)))
        .children(add)
        .children(open.map(|f| form_view(s, f, v, p, layer))))
}
