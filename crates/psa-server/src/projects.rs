//! Projects and tasks (#39): the list (all or one client's), a project with phases and tasks,
//! estimates against time logged on the tasks' tickets, milestones invoiced for fixed-fee
//! projects, templates, and working a task as a ticket.

use crate::*;

#[derive(Serialize)]
pub(crate) struct ProjectRowView {
    id: Id,
    client_id: Id,
    client: String,
    name: String,
    status: ProjectStatus,
    status_label: &'static str,
    billing_label: &'static str,
    manager: String,
    due_on: String,
    effort: Effort,
    effort_text: String,
    /// "3 of 8 tasks done".
    tasks_text: String,
}

#[derive(Serialize)]
pub(crate) struct TaskView {
    task: ProjectTask,
    assignee: String,
    status_label: &'static str,
    estimate: String,
    actual: String,
    /// Logged more than estimated.
    over: bool,
    ticket_ref: String,
}

#[derive(Serialize)]
pub(crate) struct PhaseView {
    id: Id,
    name: String,
    milestone: String,
    milestone_input: String,
    completed: bool,
    complete: bool,
    invoice_id: Option<Id>,
    /// "INV-0042" or "Draft invoice".
    invoice_ref: String,
    may_invoice: bool,
    effort: Effort,
    effort_text: String,
    tasks: Vec<TaskView>,
}

#[derive(Serialize)]
pub(crate) struct ProjectView {
    head: Project,
    client: String,
    status_label: &'static str,
    billing_label: &'static str,
    manager: String,
    closed: bool,
    phases: Vec<PhaseView>,
    effort: Effort,
    effort_text: String,
    fee: String,
    invoiced: String,
    quote_ref: String,
    statuses: Vec<Choice<ProjectStatus>>,
    billings: Vec<Choice<ProjectBilling>>,
    task_statuses: Vec<Choice<TaskStatus>>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub(crate) struct PhaseForm {
    project_id: Id,
    id: Option<Id>,
    name: String,
    /// "1500" or "1,500.00"; blank: none.
    milestone: String,
    completed: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub(crate) struct TaskForm {
    id: Option<Id>,
    phase_id: Id,
    title: String,
    assignee_id: Option<Id>,
    /// Hours: "1.5" or "1:30"; blank: no estimate.
    estimate: String,
    status: TaskStatus,
    due_on: String,
}

#[derive(Serialize)]
pub(crate) struct ProjectTemplateView {
    id: Id,
    name: String,
    billing_label: &'static str,
    phases: i64,
    tasks: i64,
}

fn hours(m: i64) -> String {
    if m == 0 {
        String::new()
    } else {
        format!("{} h", quote_hours_text(m))
    }
}

fn tasks_text(e: &Effort) -> String {
    format!("{} of {} tasks done", e.tasks_done, e.tasks)
}

fn names(d: &Desk) -> R<HashMap<Id, String>> {
    Ok(d.techs()?.into_iter().map(|t| (t.id, t.name)).collect())
}

pub(crate) fn projects(s: &Ctx, client_id: Option<Id>, closed: bool) -> R<Vec<ProjectRowView>> {
    let d = s.desk()?;
    let n = names(&d)?;
    d.projects(client_id, closed)?
        .into_iter()
        .map(|p| {
            let e = p.effort();
            Ok(ProjectRowView {
                id: p.id,
                client_id: p.client_id,
                client: d.client(p.client_id)?.name,
                status_label: p.status.label(),
                billing_label: p.billing.label(),
                manager: p.manager_id.and_then(|m| n.get(&m).cloned()).unwrap_or_default(),
                due_on: p.due_on.clone(),
                effort_text: effort_text(&e),
                tasks_text: tasks_text(&e),
                effort: e,
                status: p.status,
                name: p.name,
            })
        })
        .collect()
}

pub(crate) fn project(s: &Ctx, id: Id) -> R<ProjectView> {
    let d = s.desk()?;
    project_view(&d, id)
}

fn project_view(d: &Desk, id: Id) -> R<ProjectView> {
    let p = d.project(id)?;
    let n = names(d)?;
    let mut phases = vec![];
    for ph in &p.phases {
        let e = effort(ph.tasks.iter());
        let invoice_ref = match ph.invoice_id {
            Some(i) => d.invoice(i).map(|x| x.number.unwrap_or_else(|| "Draft invoice".into())).unwrap_or_default(),
            None => String::new(),
        };
        let tasks = ph
            .tasks
            .iter()
            .map(|t| {
                Ok(TaskView {
                    assignee: t.assignee_id.and_then(|a| n.get(&a).cloned()).unwrap_or_default(),
                    status_label: t.status.label(),
                    estimate: hours(t.estimate_min),
                    actual: hours(t.actual_min),
                    over: t.estimate_min > 0 && t.actual_min > t.estimate_min,
                    ticket_ref: match t.ticket_id {
                        Some(k) => d.reference(d.ticket(k)?.number),
                        None => String::new(),
                    },
                    task: t.clone(),
                })
            })
            .collect::<R<Vec<_>>>()?;
        phases.push(PhaseView {
            id: ph.id,
            name: ph.name.clone(),
            milestone: if ph.milestone > 0 { fmt_money(ph.milestone) } else { String::new() },
            milestone_input: if ph.milestone > 0 { money_input(ph.milestone) } else { String::new() },
            completed: ph.completed,
            complete: ph.is_complete(),
            invoice_id: ph.invoice_id,
            invoice_ref,
            may_invoice: p.billing == ProjectBilling::FixedFee && ph.invoice_id.is_none() && ph.milestone > 0 && ph.is_complete(),
            effort_text: effort_text(&e),
            effort: e,
            tasks,
        });
    }
    let e = p.effort();
    Ok(ProjectView {
        client: d.client(p.client_id)?.name,
        status_label: p.status.label(),
        billing_label: p.billing.label(),
        manager: p.manager_id.and_then(|m| n.get(&m).cloned()).unwrap_or_default(),
        closed: p.status.closed(),
        phases,
        effort_text: format!("{}, {}", effort_text(&e), tasks_text(&e)),
        effort: e,
        fee: fmt_money(p.fee()),
        invoiced: fmt_money(p.invoiced()),
        quote_ref: match p.quote_id {
            Some(q) => d.quote(q)?.reference(),
            None => String::new(),
        },
        statuses: ProjectStatus::ALL.iter().map(|k| Choice { key: *k, label: k.label() }).collect(),
        billings: ProjectBilling::ALL.iter().map(|k| Choice { key: *k, label: k.label() }).collect(),
        task_statuses: TaskStatus::ALL.iter().map(|k| Choice { key: *k, label: k.label() }).collect(),
        head: Project { phases: vec![], ..p },
    })
}

/// A new project needs Projects: create; a change, Projects: edit.
pub(crate) fn save_project(s: &Ctx, project: Project) -> R<Id> {
    s.access()?.require(Permission::Can(Area::Projects, if project.id == 0 { Verb::Create } else { Verb::Edit }))?;
    let by = s.me()?;
    s.desk()?.save_project(&project, by, now())
}

pub(crate) fn save_phase(s: &Ctx, form: PhaseForm) -> R<Id> {
    let milestone = if form.milestone.trim().is_empty() { 0 } else { parse_money(&form.milestone)? };
    s.desk()?.save_phase(form.project_id, &ProjectPhase { id: form.id.unwrap_or(0), name: form.name, milestone, completed: form.completed, ..Default::default() })
}

pub(crate) fn delete_phase(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.delete_phase(id)
}

pub(crate) fn save_task(s: &Ctx, form: TaskForm) -> R<Id> {
    let estimate_min = if form.estimate.trim().is_empty() { 0 } else { parse_quote_hours(&form.estimate)? };
    s.desk()?.save_task(&ProjectTask { id: form.id.unwrap_or(0), phase_id: form.phase_id, title: form.title, assignee_id: form.assignee_id, estimate_min, status: form.status, due_on: form.due_on, ..Default::default() })
}

pub(crate) fn set_task_status(s: &Ctx, id: Id, status: TaskStatus) -> R<()> {
    s.desk()?.set_task_status(id, status)
}

pub(crate) fn delete_task(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.delete_task(id)
}

/// Opens (once) the task's ticket; also needs Tickets: create.
pub(crate) fn task_ticket(s: &Ctx, id: Id) -> R<Id> {
    s.access()?.require(Permission::Can(Area::Tickets, Verb::Create))?;
    let by = s.me()?;
    s.desk()?.task_ticket(id, by, now())
}

/// Also needs Invoices: create.
pub(crate) fn invoice_milestone(s: &Ctx, phase_id: Id) -> R<Id> {
    s.access()?.require(Permission::Can(Area::Invoices, Verb::Create))?;
    s.desk()?.invoice_milestone(phase_id, now())
}

pub(crate) fn project_templates(s: &Ctx) -> R<Vec<ProjectTemplateView>> {
    Ok(s.desk()?.project_templates()?.into_iter().map(|t| ProjectTemplateView { id: t.id, name: t.name, billing_label: t.billing.label(), phases: t.phases, tasks: t.tasks }).collect())
}

pub(crate) fn save_project_as_template(s: &Ctx, id: Id, name: String) -> R<Id> {
    s.desk()?.save_project_as_template(id, &name, now())
}

pub(crate) fn delete_project_template(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.delete_project_template(id)
}

pub(crate) fn project_from_template(s: &Ctx, template_id: Id, client_id: Id, name: String, start_on: String) -> R<Id> {
    let by = s.me()?;
    s.desk()?.project_from_template(template_id, client_id, &name, &start_on, by, now())
}
