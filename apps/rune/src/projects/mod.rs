//! Projects and tasks: the list on the left (all clients or one, finished ones on request), and on
//! the right the chosen project with its phases and tasks, or a new one.

mod detail;
pub(crate) use detail::blank;

use crate::backend::Ask;
use crate::data::ClientRow;
use crate::theme::*;
use crate::ticket::Boot;
use crate::widgets::{field, pick};
use crate::{Screen, State};
use rune::{Cursor, El, ScrollSpec, TextEdit, Tx, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Row {
    pub id: i64,
    pub client: String,
    pub name: String,
    pub status_label: String,
    pub due_on: String,
    pub effort_text: String,
    pub tasks_text: String,
}

#[derive(Deserialize, Clone)]
pub struct Head {
    pub id: i64,
    pub client_id: i64,
    pub name: String,
    pub status: String,
    pub billing: String,
    pub manager_id: Option<i64>,
    pub start_on: String,
    pub due_on: String,
    pub description: String,
    pub quote_id: Option<i64>,
    pub template_id: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct Task {
    pub id: i64,
    pub phase_id: i64,
    pub title: String,
    pub assignee_id: Option<i64>,
    pub status: String,
    pub due_on: String,
    pub ticket_id: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct TaskRow {
    pub task: Task,
    pub assignee: String,
    pub status_label: String,
    pub estimate: String,
    pub actual: String,
    pub over: bool,
    pub ticket_ref: String,
}

#[derive(Deserialize, Clone)]
pub struct Phase {
    pub id: i64,
    pub name: String,
    pub milestone: String,
    pub milestone_input: String,
    pub complete: bool,
    pub invoice_id: Option<i64>,
    pub invoice_ref: String,
    pub may_invoice: bool,
    pub effort_text: String,
    pub tasks: Vec<TaskRow>,
}

#[derive(Deserialize, Clone)]
pub struct Effort {
    pub remaining_min: i64,
    pub done_pct: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

/// One project as `project` answers it.
#[derive(Deserialize, Clone)]
pub struct Project {
    pub head: Head,
    pub client: String,
    pub status_label: String,
    pub billing_label: String,
    pub manager: String,
    pub closed: bool,
    pub phases: Vec<Phase>,
    pub effort: Effort,
    pub effort_text: String,
    pub fee: String,
    pub invoiced: String,
    pub quote_ref: String,
    pub statuses: Vec<Choice>,
    pub billings: Vec<Choice>,
    pub task_statuses: Vec<Choice>,
}

#[derive(Deserialize, Clone)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub billing_label: String,
    pub phases: i64,
    pub tasks: i64,
}

/// The new project being made from a template.
#[derive(Default)]
pub struct FromTemplate {
    pub template: i64,
    pub client: i64,
    pub name: TextEdit,
    pub start: TextEdit,
}

#[derive(Default)]
pub struct Projects {
    /// Only this client's.
    pub client: Option<i64>,
    /// Done and cancelled ones too.
    pub closed: bool,
    pub rows: Vec<Row>,
    pub loaded: bool,
    pub clients: Vec<ClientRow>,
    pub selected: Option<i64>,
    pub view: Option<Project>,
    pub head: Option<detail::HeadForm>,
    pub templates: Vec<Template>,
    pub from_template: Option<FromTemplate>,
    pub task: Option<detail::TaskForm>,
    pub phase_name: TextEdit,
    pub phase_milestone: TextEdit,
    pub template_name: TextEdit,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

fn request(p: &Projects) -> Value {
    json!({ "clientId": p.client, "closed": p.closed })
}

/// Reads the list; with nothing chosen (and no new project being typed), the first one is.
fn list(s: &mut State) {
    let asked = request(&s.projects);
    let now = asked.clone();
    s.ask("projects", asked, move |s, rows: Vec<Row>| {
        if request(&s.projects) != now {
            return;
        }
        s.projects.rows = rows;
        s.projects.loaded = true;
        if s.projects.selected.is_none() && s.projects.head.is_none() {
            s.projects.selected = s.projects.rows.first().map(|r| r.id);
            read(s);
        }
    });
}

fn shown(p: &mut Projects, v: Project) {
    let mut head = detail::HeadForm::of(&v.head);
    if let Some(old) = p.head.as_ref().filter(|old| old.id == head.id) {
        head.carry(old);
    }
    p.head = Some(head);
    p.view = Some(v);
}

/// The project's own fields hold something that is not saved.
fn head_typed(p: &Projects) -> bool {
    p.head.as_ref().is_some_and(|h| p.view.as_ref().is_none_or(|v| !h.same(&detail::HeadForm::of(&v.head))))
}

/// Reads the chosen project.
fn read(s: &mut State) {
    let Some(id) = s.projects.selected else { return };
    let asked_typed = head_typed(&s.projects);
    s.ask("project", json!({ "id": id }), move |s, v: Project| {
        if s.projects.selected == Some(id) {
            // Typing begun while this was on its way is left as it is.
            if !asked_typed && head_typed(&s.projects) {
                s.projects.view = Some(v);
                return;
            }
            shown(&mut s.projects, v);
        }
    });
}

fn templates(s: &mut State) {
    s.ask("project_templates", json!({}), |s, t: Vec<Template>| s.projects.templates = t);
}

pub fn load(s: &mut State) {
    s.ask("list_clients", json!({ "text": "" }), |s, c: Vec<ClientRow>| s.projects.clients = c);
    s.ask("boot", json!({}), |s, boot: Boot| (s.lists.techs, s.lists.priorities) = (boot.techs, boot.priorities));
    templates(s);
    list(s);
    read(s);
}

fn choose(s: &mut State, id: i64) {
    let p = &mut s.projects;
    if p.selected != Some(id) {
        (p.view, p.head, p.task) = (None, None, None);
        (p.phase_name, p.phase_milestone, p.template_name) = Default::default();
    }
    p.selected = Some(id);
    s.error = None;
    s.note = None;
    read(s);
}

/// The screen with this project open, from the client page.
pub fn show(s: &mut State, id: i64) {
    let p = &mut s.projects;
    (p.client, p.from_template) = (None, None);
    choose(s, id);
    crate::shell::open(s, Screen::Projects);
}

/// Someone else changed something. An open project is read again unless something is being typed
/// into it, which reading would drop; the list always is.
pub fn refresh(s: &mut State) {
    let p = &s.projects;
    let typed = p.task.is_some() || head_typed(p);
    if typed {
        list(s);
    } else {
        load(s);
    }
}

/// Sends a change and, once it is accepted, says so and reads the list and the project again.
fn act(s: &mut State, cmd: &'static str, args: Value, said: impl Into<String>, done: impl FnOnce(&mut State, Value) + Send + 'static) {
    let said = said.into();
    s.change(cmd, args, move |s, answer: Value| {
        s.note = Some(said);
        done(s, answer);
        templates(s);
        list(s);
        read(s);
    });
}

/// Escape: shuts the task, else the template form. False when neither is open.
pub fn escape(s: &mut State) -> bool {
    let was = s.projects.task.take().is_some() || s.projects.from_template.take().is_some();
    if was {
        s.error = None;
    }
    was
}

fn start_from_template(s: &mut State, tx: &mut Tx) {
    let p = &mut s.projects;
    let Some(t) = p.templates.first() else { return };
    let client = p.client.or(p.clients.first().map(|c| c.id)).unwrap_or(0);
    p.from_template = Some(FromTemplate { template: t.id, client, ..Default::default() });
    s.error = None;
    s.note = None;
    tx.focus_when_shown("pt-name", false);
}

fn make_from_template(s: &mut State) {
    let Some(f) = &s.projects.from_template else { return };
    let args = json!({ "templateId": f.template, "clientId": f.client, "name": f.name.text.clone(), "startOn": f.start.text.clone() });
    act(s, "project_from_template", args, "Project made from the template.", |s, id| {
        s.projects.from_template = None;
        if let Some(id) = id.as_i64() {
            (s.projects.view, s.projects.head, s.projects.task) = (None, None, None);
            s.projects.selected = Some(id);
        }
    });
}

fn template_form(s: &State, f: &FromTemplate, p: &Pal, layer: &mut Vec<El>) -> El {
    let described = |t: &Template| format!("{} ({} phases, {} tasks, {})", t.name, t.phases, t.tasks, t.billing_label);
    let current = s.projects.templates.iter().find(|t| t.id == f.template).map(described).unwrap_or_default();
    let options = s.projects.templates.iter().map(|t| (described(t), t.id)).collect();
    let template = pick(s, layer, "pt-template", "Template", current, options, p, |s, v| {
        if let Some(f) = &mut s.projects.from_template {
            f.template = v;
        }
    });
    let current = s.projects.clients.iter().find(|c| c.id == f.client).map(|c| c.name.clone()).unwrap_or_default();
    let options = s.projects.clients.iter().map(|c| (c.name.clone(), c.id)).collect();
    let client = pick(s, layer, "pt-client", "Template client", current, options, p, |s, v| {
        if let Some(f) = &mut s.projects.from_template {
            f.client = v;
        }
    });
    col().key("from-template").w_full().px(10.0).py(8.0).gap(6.0).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(template.w_full())
        .child(client.w_full())
        .child(row().w_full().gap(6.0)
            .child(field(&f.name, "pt-name", "Template project name", "Project name", p, |s: &mut State| &mut s.projects.from_template.get_or_insert_default().name, make_from_template).w(0.0).grow(1.0).shrink())
            .child(field(&f.start, "pt-start", "Template project start", "Start 2027-01-15", p, |s: &mut State| &mut s.projects.from_template.get_or_insert_default().start, make_from_template).w(130.0)))
        .child(row().w_full().gap(8.0)
            .child(button("pt-make", "Make project", true, p).h(28.0).on_press(make_from_template))
            .child(button("pt-cancel", "Cancel", false, p).h(28.0).on_press(|s: &mut State| s.projects.from_template = None)))
}

fn line(r: &Row, on: bool, p: &Pal) -> El {
    let id = r.id;
    let two = |a: String, b: String, f: rune::TextStyle| col().w_full().child(cut(a, f, p.ink)).child(cut(b, BODY, p.muted));
    let due = if r.due_on.is_empty() { String::new() } else { format!("Due {}", r.due_on) };
    row().key(format!("project-{id}")).w_full().py(4.0).px(10.0).gap(8.0).items_center().fill(if on { p.sel } else { p.panel })
        .border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true).role("button").label(r.name.clone())
        .child(col().w(0.0).grow(1.0).shrink().child(two(r.name.clone(), r.client.clone(), if on { STRONG } else { BODY })))
        .child(col().w(110.0).min_w(110.0).child(two(r.status_label.clone(), due, BODY)))
        .child(col().w(170.0).min_w(170.0).child(two(r.tasks_text.clone(), r.effort_text.clone(), BODY)))
        .on_press(move |s: &mut State| choose(s, id))
}

fn list_view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let v = &s.projects;
    let current = v.clients.iter().find(|c| Some(c.id) == v.client).map(|c| c.name.clone()).unwrap_or_else(|| "All clients".into());
    let mut options = vec![("All clients".to_string(), None)];
    options.extend(v.clients.iter().map(|c| (c.name.clone(), Some(c.id))));
    let whose = pick(s, layer, "projects-client", "Projects of client", current, options, p, |s, v| {
        s.projects.client = v;
        list(s);
    });
    let closed = v.closed;
    let top = row().w_full().h(48.0).min_h(48.0).px(10.0).gap(8.0).items_center()
        .child(t("Projects", TITLE, p.ink))
        .child(row().grow(1.0))
        .children((can(s, "projects.create") && !v.templates.is_empty()).then(|| button("from-template", "From template", false, p).h(28.0).on_press(start_from_template)))
        .children(can(s, "projects.create").then(|| button("new-project", "New project", true, p).h(28.0).on_press(detail::new)));
    let tools = row().w_full().px(10.0).pb(6.0).gap(8.0).items_center()
        .child(whose.w(0.0).grow(1.0).shrink())
        .child(button("done-too", "Done too", closed, p).h(28.0).label("Show done and cancelled".to_string()).on_press(move |s: &mut State| {
            s.projects.closed = !closed;
            list(s);
        }));
    let head = row().w_full().h(26.0).min_h(26.0).px(10.0).gap(8.0).items_center().border_sides([1.0, 0.0, 1.0, 0.0], p.line)
        .child(row().w(0.0).grow(1.0).shrink().child(t("Project and client", SMALL, p.muted)))
        .child(row().w(110.0).min_w(110.0).child(t("Status", SMALL, p.muted)))
        .child(row().w(170.0).min_w(170.0).child(t("Progress", SMALL, p.muted)));
    let none = (v.loaded && v.rows.is_empty()).then(|| row().key("none").padding(10.0).child(t("No projects.", BODY, p.muted)));
    col().key("project-list").w(460.0).min_w(460.0).h_full().fill(p.panel).border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(top)
        .child(tools)
        .children(v.from_template.as_ref().map(|f| template_form(s, f, p, layer)))
        .child(head)
        .child(col().key("project-rows").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default())
            .child(col().w_full().children(v.rows.iter().map(|r| line(r, Some(r.id) == v.selected, p))).children(none)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let list = list_view(s, p, layer);
    row().key("projects").w_full().h_full().child(list).child(detail::view(s, p, layer))
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.projects.clients = ask.get("list_clients", json!({ "text": "" }))?;
    let boot: Boot = ask.get("boot", json!({}))?;
    (s.lists.techs, s.lists.priorities) = (boot.techs, boot.priorities);
    s.projects.templates = ask.get("project_templates", json!({}))?;
    s.projects.rows = ask.get("projects", request(&s.projects))?;
    s.projects.loaded = true;
    // The fixed-fee one has the most to show.
    let id = s.projects.rows.iter().find(|r| r.name == "Office move").or(s.projects.rows.first()).map(|r| r.id).ok_or("there are no projects")?;
    s.projects.selected = Some(id);
    let v = ask.get("project", json!({ "id": id }))?;
    shown(&mut s.projects, v);
    Ok(())
}

/// With a task open to change.
pub fn scene_task(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene(s, ask)?;
    let row = s.projects.view.as_ref().and_then(|v| v.phases.iter().flat_map(|p| &p.tasks).nth(2)).ok_or("there is no task")?;
    s.projects.task = Some(detail::TaskForm::of(row));
    Ok(())
}
