//! The chosen project: its details, its phases and tasks, and the task being typed, which is
//! docked at the foot so it is in reach whichever phase it is for.

use super::{Head, Phase, Project, TaskRow, act, can};
use crate::State;
use crate::theme::*;
use crate::widgets::{field, grid, pick};
use rune::{Cursor, El, ScrollSpec, TextEdit, Tx, col, row};
use serde_json::json;

/// The project's details being typed.
#[derive(Default)]
pub struct HeadForm {
    /// 0 is a new one.
    pub id: i64,
    pub client: i64,
    pub name: TextEdit,
    pub status: String,
    pub billing: String,
    pub manager: Option<i64>,
    pub start: TextEdit,
    pub due: TextEdit,
    pub description: TextEdit,
    quote: Option<i64>,
    template: Option<i64>,
}

impl HeadForm {
    /// Whether nothing differs that a person could have typed or chosen.
    pub fn same(&self, o: &HeadForm) -> bool {
        (self.id, self.client, &self.status, &self.billing, self.manager) == (o.id, o.client, &o.status, &o.billing, o.manager)
            && [&self.name, &self.start, &self.due, &self.description].iter().zip([&o.name, &o.start, &o.due, &o.description]).all(|(a, b)| a.text == b.text)
    }

    /// See `widgets::carry`.
    pub fn carry(&mut self, old: &HeadForm) {
        for (old, new) in [(&old.name, &mut self.name), (&old.start, &mut self.start), (&old.due, &mut self.due), (&old.description, &mut self.description)] {
            crate::widgets::carry(old, new);
        }
    }

    pub fn of(h: &Head) -> HeadForm {
        let text = |s: &str| TextEdit::new(s.to_string());
        HeadForm {
            id: h.id,
            client: h.client_id,
            name: text(&h.name),
            status: h.status.clone(),
            billing: h.billing.clone(),
            manager: h.manager_id,
            start: text(&h.start_on),
            due: text(&h.due_on),
            description: text(&h.description),
            quote: h.quote_id,
            template: h.template_id,
        }
    }
}

#[derive(Default)]
pub struct TaskForm {
    pub id: Option<i64>,
    pub phase: i64,
    pub title: TextEdit,
    pub assignee: Option<i64>,
    pub estimate: TextEdit,
    status: String,
    pub due: TextEdit,
}

impl TaskForm {
    pub fn of(r: &TaskRow) -> TaskForm {
        let t = &r.task;
        TaskForm {
            id: Some(t.id),
            phase: t.phase_id,
            title: TextEdit::new(t.title.clone()),
            assignee: t.assignee_id,
            estimate: TextEdit::new(r.estimate.trim_end_matches(" h").to_string()),
            status: t.status.clone(),
            due: TextEdit::new(t.due_on.clone()),
        }
    }
}

pub fn new(s: &mut State, tx: &mut Tx) {
    blank(s);
    tx.focus_when_shown("ph-name", false);
}

/// An empty project for the filtered client, else the first one.
pub fn blank(s: &mut State) {
    let p = &mut s.projects;
    let client = p.client.or(p.clients.first().map(|c| c.id)).unwrap_or(0);
    (p.selected, p.view, p.task) = (None, None, None);
    p.head = Some(HeadForm { client, status: "planned".into(), billing: "time_and_materials".into(), ..Default::default() });
    s.error = None;
    s.note = None;
}

fn save(s: &mut State) {
    let Some(h) = &s.projects.head else { return };
    let new = h.id == 0;
    let project = json!({
        "id": h.id,
        "client_id": h.client,
        "name": h.name.text.clone(),
        "status": h.status.clone(),
        "billing": h.billing.clone(),
        "manager_id": h.manager,
        "start_on": h.start.text.clone(),
        "due_on": h.due.text.clone(),
        "description": h.description.text.clone(),
        "quote_id": h.quote,
        "template_id": h.template,
        "phases": [],
    });
    act(s, "save_project", json!({ "project": project }), if new { "Project added." } else { "Project saved." }, |s, id| {
        if let Some(id) = id.as_i64() {
            s.projects.selected = Some(id);
        }
    });
}

fn add_phase(s: &mut State) {
    let Some(v) = &s.projects.view else { return };
    let form = json!({ "project_id": v.head.id, "id": null, "name": s.projects.phase_name.text.clone(), "milestone": s.projects.phase_milestone.text.clone(), "completed": false });
    act(s, "save_phase", json!({ "form": form }), "Phase added.", |s, _| (s.projects.phase_name, s.projects.phase_milestone) = Default::default());
}

fn complete(s: &mut State, phase: i64) {
    let Some(v) = &s.projects.view else { return };
    let Some(ph) = v.phases.iter().find(|p| p.id == phase) else { return };
    let form = json!({ "project_id": v.head.id, "id": ph.id, "name": ph.name.clone(), "milestone": ph.milestone_input.clone(), "completed": true });
    let said = format!("{} marked complete.", ph.name);
    act(s, "save_phase", json!({ "form": form }), said, |_, _| {});
}

fn save_task(s: &mut State) {
    let Some(f) = &s.projects.task else { return };
    let said = if f.id.is_some() { "Task saved." } else { "Task added." };
    let form = json!({
        "id": f.id,
        "phase_id": f.phase,
        "title": f.title.text.clone(),
        "assignee_id": f.assignee,
        "estimate": f.estimate.text.clone(),
        "status": if f.status.is_empty() { "todo" } else { &f.status },
        "due_on": f.due.text.clone(),
    });
    act(s, "save_task", json!({ "form": form }), said, |s, _| s.projects.task = None);
}

fn remove_task(s: &mut State) {
    let Some(id) = s.projects.task.as_ref().and_then(|f| f.id) else { return };
    act(s, "delete_task", json!({ "id": id }), "Task removed.", |s, _| s.projects.task = None);
}

fn save_template(s: &mut State) {
    let Some(v) = &s.projects.view else { return };
    let name = s.projects.template_name.text.clone();
    let args = json!({ "id": v.head.id, "name": name });
    act(s, "save_project_as_template", args, format!("Saved as the template {name}."), |s, _| s.projects.template_name = TextEdit::default());
}

/// A pair of a short label and a control.
fn labelled(label: &str, value: El, p: &Pal) -> Vec<El> {
    vec![t(label, BODY, p.muted).key(format!("label-{label}")), value]
}

fn details_form(s: &State, f: &HeadForm, p: &Pal, layer: &mut Vec<El>) -> El {
    let v = &s.projects;
    let new = f.id == 0;
    let client = v.clients.iter().find(|c| c.id == f.client).map(|c| c.name.clone()).or_else(|| v.view.as_ref().map(|x| x.client.clone())).unwrap_or_default();
    // A project never moves to another client.
    let client = if new {
        let options = v.clients.iter().map(|c| (c.name.clone(), c.id)).collect();
        pick(s, layer, "ph-client", "Project client", client, options, p, |s, id| {
            if let Some(h) = &mut s.projects.head {
                h.client = id;
            }
        })
    } else {
        row().h(28.0).items_center().child(cut(client, BODY, p.muted))
    };
    let choices = |list: Option<&Vec<super::Choice>>, fallback: &[(&str, &str)]| -> Vec<(String, String)> {
        match list {
            Some(l) => l.iter().map(|c| (c.label.clone(), c.key.clone())).collect(),
            None => fallback.iter().map(|c| (c.1.to_string(), c.0.to_string())).collect(),
        }
    };
    let statuses = choices(v.view.as_ref().map(|x| &x.statuses), &[("planned", "Planned"), ("active", "Active")]);
    let billings = choices(v.view.as_ref().map(|x| &x.billings), &[("fixed_fee", "Fixed fee (milestones)"), ("time_and_materials", "Time and materials"), ("not_billed", "Not billed")]);
    let named = |list: &[(String, String)], key: &str| list.iter().find(|c| c.1 == key).map(|c| c.0.clone()).unwrap_or_default();
    let status = pick(s, layer, "ph-status", "Project status", named(&statuses, &f.status), statuses, p, |s, v| {
        if let Some(h) = &mut s.projects.head {
            h.status = v;
        }
    });
    let billing = pick(s, layer, "ph-billing", "Project billing", named(&billings, &f.billing), billings, p, |s, v| {
        if let Some(h) = &mut s.projects.head {
            h.billing = v;
        }
    });
    let manager = s.lists.techs.iter().find(|x| Some(x.id) == f.manager).map(|x| x.name.clone()).unwrap_or_else(|| "No manager".into());
    let mut people = vec![("No manager".to_string(), None)];
    people.extend(s.lists.techs.iter().map(|x| (x.name.clone(), Some(x.id))));
    let manager = pick(s, layer, "ph-manager", "Project manager", manager, people, p, |s, v| {
        if let Some(h) = &mut s.projects.head {
            h.manager = v;
        }
    });
    let line = || row().w_full().gap(8.0).items_center();
    col().key("details-form").w_full().gap(6.0)
        .child(line().key("l1")
            .child(field(&f.name, "ph-name", "Project title", "Project name", p, |s: &mut State| &mut s.projects.head.get_or_insert_default().name, save).w(0.0).grow(1.0).shrink())
            .child(client.w(240.0).min_w(240.0)))
        .child(line().key("l2").child(status.w(140.0)).child(billing.w(220.0)).child(manager.w(220.0)))
        .child(line().key("l3")
            .children(labelled("Start", crate::picker::beside(field(&f.start, "ph-start", "Project start", "2027-01-15", p, |s: &mut State| &mut s.projects.head.get_or_insert_default().start, save).w(110.0), "ph-start", &f.start.text, p, |s: &mut State| &mut s.projects.head.get_or_insert_default().start), p))
            .children(labelled("Due", crate::picker::beside(field(&f.due, "ph-due", "Project due", "2027-02-15", p, |s: &mut State| &mut s.projects.head.get_or_insert_default().due, save).w(110.0), "ph-due", &f.due.text, p, |s: &mut State| &mut s.projects.head.get_or_insert_default().due), p))
            .child(field(&f.description, "ph-description", "Project description", "What the project is for", p, |s: &mut State| &mut s.projects.head.get_or_insert_default().description, save).w(0.0).grow(1.0).shrink()))
        .child(row().key("save").w_full().child(button("ph-save", if new { "Add project" } else { "Save project" }, true, p).h(28.0).on_press(save)))
}

/// The details of a project this person may not change.
fn details_read(v: &Project, p: &Pal) -> El {
    let said = |label: &str, value: &str| row().key(format!("said-{label}")).gap(4.0).child(t(label, BODY, p.muted)).child(t(if value.is_empty() { "—" } else { value }, BODY, p.ink));
    col().key("details-read").w_full().gap(4.0)
        .child(row().gap(16.0).child(said("Manager", &v.manager)).child(said("Start", &v.head.start_on)).child(said("Due", &v.head.due_on)))
        .child(col().w_full().child(t(v.head.description.clone(), BODY, p.ink).wrap()))
}

fn totals(v: &Project, p: &Pal) -> El {
    let mut out = row().key("totals").w_full().px(10.0).py(6.0).gap(20.0).flex_wrap().radius(6.0).fill(p.panel).border(1.0, p.line)
        .child(t(v.effort_text.clone(), BODY, p.ink).key("effort"));
    if let Some(pct) = v.effort.done_pct {
        out = out.child(t(format!("{pct}% done by estimate"), BODY, p.ink).key("pct"));
    }
    if v.effort.remaining_min > 0 {
        out = out.child(t(format!("{:.1} h estimated left", v.effort.remaining_min as f64 / 60.0), BODY, p.muted).key("left"));
    }
    if v.head.billing == "fixed_fee" {
        out = out.child(t(format!("Fee {}, invoiced {}", v.fee, v.invoiced), BODY, p.ink).key("fee"));
    }
    if v.closed {
        out = out.child(t("Done or cancelled: tasks no longer change.", BODY, p.muted).key("closed"));
    }
    out
}

fn task_cells(s: &State, v: &Project, r: &TaskRow, may_work: bool, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let id = r.task.id;
    let title = if may_work {
        row().key("title").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Change {}", r.task.title))
            .child(cut(r.task.title.clone(), STRONG, p.ink))
            .on_press(move |s: &mut State| {
                let v = s.projects.view.as_ref();
                s.projects.task = v.and_then(|v| v.phases.iter().flat_map(|p| &p.tasks).find(|r| r.task.id == id)).map(TaskForm::of);
                s.error = None;
                s.note = None;
            })
    } else {
        cut(r.task.title.clone(), BODY, p.ink)
    };
    let who = if r.assignee.is_empty() { cut("Nobody", BODY, p.muted) } else { cut(r.assignee.clone(), BODY, p.ink) };
    let status = if may_work {
        let options = v.task_statuses.iter().map(|c| (c.label.clone(), (c.key.clone(), c.label.clone()))).collect();
        let name = r.task.title.clone();
        pick(s, layer, format!("task-status-{id}"), &format!("Status of {name}"), r.status_label.clone(), options, p, move |s, (key, label): (String, String)| {
            act(s, "set_task_status", json!({ "id": id, "status": key }), format!("{name}: {label}."), |_, _| {});
        }).h(24.0)
    } else {
        cut(r.status_label.clone(), BODY, p.ink)
    };
    let logged = cut(r.actual.clone(), if r.over { STRONG } else { BODY }, if r.over { p.bad } else { p.ink });
    let ticket = match r.task.ticket_id {
        Some(ticket) => button(format!("ticket-{id}"), &r.ticket_ref, false, p).h(22.0).label(format!("Open {}", r.ticket_ref)).on_press(move |s: &mut State| crate::ticket::open(s, ticket)),
        None if may_work && can(s, "tickets.create") => button(format!("work-{id}"), "Work as ticket", false, p).h(22.0).on_press(move |s: &mut State| {
            act(s, "task_ticket", json!({ "id": id }), "The task is now a ticket: log time on it there.", |_, _| {});
        }),
        None => row(),
    };
    vec![title, who, status, cut(r.estimate.clone(), BODY, p.ink), logged, cut(r.task.due_on.clone(), BODY, p.ink), ticket]
}

fn phase(s: &State, v: &Project, ph: &Phase, p: &Pal, layer: &mut Vec<El>) -> El {
    let may_work = can(s, "projects.edit") && !v.closed;
    let id = ph.id;
    let mut head = row().key("phase-head").w_full().gap(8.0).items_center()
        .child(t(ph.name.clone(), STRONG, p.ink).key("name"))
        .child(t(ph.effort_text.clone(), BODY, p.muted).key("effort"));
    if ph.complete {
        head = head.child(t("Complete", STRONG, p.good).key("complete"));
    }
    if v.head.billing == "fixed_fee" && !ph.milestone.is_empty() {
        head = head.child(t(format!("Milestone {} before tax", ph.milestone), BODY, p.ink).key("milestone"));
    }
    if let Some(invoice) = ph.invoice_id {
        head = head.child(t(format!("Invoiced: {}", ph.invoice_ref), BODY, p.ink).key("invoiced"));
        if can(s, "invoices.view") {
            head = head.child(button("open-invoice", "Open invoice", false, p).h(22.0).label(format!("Open the invoice of {}", ph.name)).on_press(move |s: &mut State| crate::invoices::open_on(s, None, "", Some(invoice))));
        }
    }
    head = head.child(row().key("gap").grow(1.0));
    if may_work && !ph.complete {
        head = head.child(button("complete", "Mark complete", false, p).h(22.0).label(format!("Mark {} complete", ph.name)).on_press(move |s: &mut State| complete(s, id)));
    }
    if may_work && ph.may_invoice && can(s, "invoices.create") {
        let name = ph.name.clone();
        head = head.child(button("invoice", "Invoice milestone", true, p).h(22.0).on_press(move |s: &mut State| {
            act(s, "invoice_milestone", json!({ "phaseId": id }), format!("The {name} milestone is now a one-off draft invoice."), |_, _| {});
        }));
    }
    if may_work {
        head = head.child(button("add-task", "Add task", false, p).h(22.0).label(format!("Add task to {}", ph.name)).on_press(move |s: &mut State, tx: &mut Tx| {
            s.projects.task = Some(TaskForm { phase: id, status: "todo".into(), ..Default::default() });
            s.error = None;
            s.note = None;
            tx.focus_when_shown("tk-title", false);
        }));
    }
    if can(s, "projects.delete") && !v.closed && ph.tasks.is_empty() && ph.invoice_id.is_none() {
        head = head.child(button("remove-phase", "Remove phase", false, p).h(22.0).on_press(move |s: &mut State| {
            act(s, "delete_phase", json!({ "id": id }), "Phase removed.", |_, _| {});
        }));
    }
    let rows: Vec<(String, Vec<El>)> = ph.tasks.iter().map(|r| (format!("task-{}", r.task.id), task_cells(s, v, r, may_work, p, layer))).collect();
    let none = ph.tasks.is_empty().then(|| t("No tasks yet.", BODY, p.muted).key("none"));
    let columns = [("Task", 0.0), ("Assignee", 100.0), ("Status", 110.0), ("Estimate", 52.0), ("Logged", 52.0), ("Due", 76.0), ("Ticket", 100.0)];
    col().key(format!("phase-{id}")).w_full().padding(10.0).gap(6.0).radius(6.0).fill(p.panel).border(1.0, p.line)
        .child(head)
        .child(grid(&columns, rows, p))
        .children(none)
}

fn task_editor(s: &State, v: &Project, f: &TaskForm, p: &Pal, layer: &mut Vec<El>) -> El {
    let current = v.phases.iter().find(|x| x.id == f.phase).map(|x| x.name.clone()).unwrap_or_default();
    let options = v.phases.iter().map(|x| (x.name.clone(), x.id)).collect();
    let phase = pick(s, layer, "tk-phase", "Task phase", current, options, p, |s, v| {
        if let Some(f) = &mut s.projects.task {
            f.phase = v;
        }
    });
    let current = s.lists.techs.iter().find(|x| Some(x.id) == f.assignee).map(|x| x.name.clone()).unwrap_or_else(|| "Nobody".into());
    let mut options = vec![("Nobody".to_string(), None)];
    options.extend(s.lists.techs.iter().map(|x| (x.name.clone(), Some(x.id))));
    let who = pick(s, layer, "tk-assignee", "Task assignee", current, options, p, |s, v| {
        if let Some(f) = &mut s.projects.task {
            f.assignee = v;
        }
    });
    let new = f.id.is_none();
    let line = || row().w_full().gap(8.0).items_center();
    col().key("task-form").w_full().px(12.0).py(10.0).gap(8.0).fill(p.panel).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(t(if new { "NEW TASK" } else { "CHANGE TASK" }, SMALL, p.muted).key("title"))
        .child(line().key("l1")
            .child(field(&f.title, "tk-title", "Task title", "What needs doing", p, |s: &mut State| &mut s.projects.task.get_or_insert_default().title, save_task).w(0.0).grow(1.0).shrink())
            .child(phase.w(200.0).min_w(200.0)))
        .child(line().key("l2")
            .child(who.w(200.0))
            .children(labelled("Hours", field(&f.estimate, "tk-estimate", "Task estimate", "1.5", p, |s: &mut State| &mut s.projects.task.get_or_insert_default().estimate, save_task).w(80.0), p))
            .children(labelled("Due", crate::picker::beside(field(&f.due, "tk-due", "Task due", "2027-01-15", p, |s: &mut State| &mut s.projects.task.get_or_insert_default().due, save_task).w(110.0), "tk-due", &f.due.text, p, |s: &mut State| &mut s.projects.task.get_or_insert_default().due), p)))
        .child(line().key("l3")
            .child(button("tk-save", if new { "Add task" } else { "Save task" }, true, p).h(28.0).on_press(save_task))
            .child(button("tk-close", "Close", false, p).h(28.0).on_press(|s: &mut State| s.projects.task = None))
            .children((!new && can(s, "projects.delete")).then(|| button("tk-remove", "Remove task", false, p).h(28.0).on_press(remove_task))))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.projects;
    let out = col().key("project-page").w(0.0).grow(1.0).shrink().h_full();
    let messages = [s.error.as_deref().map(|e| banner(e, true, p)), s.note.as_deref().map(|n| banner(n, false, p))];
    let Some(f) = &page.head else {
        let said = if page.selected.is_some() || !page.loaded { "Loading…" } else { "Choose a project, or start a new one." };
        return out.padding(16.0).child(t(said, BODY, p.muted)).children(messages.into_iter().flatten());
    };
    let view = page.view.as_ref().filter(|_| f.id != 0);
    let name = view.map_or("New project".to_string(), |v| v.head.name.clone());
    let about = view.map(|v| {
        let quote = if v.quote_ref.is_empty() { String::new() } else { format!(" · from quote {}", v.quote_ref) };
        format!("{} · {} · {}{quote}", v.client, v.status_label, v.billing_label)
    });
    let head = row().key("project-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(12.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(row().key("name").shrink().child(cut(name, TITLE, p.ink)))
        .children(about.map(|a| row().key("about").w(0.0).grow(1.0).shrink().child(cut(a, BODY, p.muted))));
    let mut body = col().w_full().padding(12.0).gap(12.0);
    if f.id == 0 || can(s, "projects.edit") {
        body = body.child(details_form(s, f, p, layer));
    } else if let Some(v) = view {
        body = body.child(details_read(v, p));
    }
    if let Some(v) = view {
        body = body.child(totals(v, p));
        for ph in &v.phases {
            body = body.child(phase(s, v, ph, p, layer));
        }
        if can(s, "projects.edit") && !v.closed {
            let fixed = v.head.billing == "fixed_fee";
            body = body.child(row().key("add-phase").w_full().gap(8.0).items_center()
                .child(field(&page.phase_name, "np-name", "New phase name", "New phase, such as Planning", p, |s: &mut State| &mut s.projects.phase_name, add_phase).w(260.0))
                .children(fixed.then(|| field(&page.phase_milestone, "np-milestone", "New phase milestone", "Milestone before tax", p, |s: &mut State| &mut s.projects.phase_milestone, add_phase).w(170.0)))
                .child(button("add-phase-button", "Add phase", false, p).h(28.0).on_press(add_phase)));
        }
        if can(s, "projects.create") {
            body = body.child(row().key("as-template").w_full().gap(8.0).items_center()
                .child(field(&page.template_name, "tp-name", "Template name", "Template name", p, |s: &mut State| &mut s.projects.template_name, save_template).w(260.0))
                .child(button("tp-save", "Save as template", false, p).h(28.0).on_press(save_template)));
        }
    }
    let editor = view.filter(|v| can(s, "projects.edit") && !v.closed).zip(page.task.as_ref()).map(|(v, f)| task_editor(s, v, f, p, layer));
    out.child(head)
        .child(col().key(format!("project-scroll-{}", f.id)).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
        // Below the page, so a message never moves what was just pressed.
        .children(messages.into_iter().flatten())
        .children(editor)
}
