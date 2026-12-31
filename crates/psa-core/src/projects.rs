//! Projects and tasks (#39). Rules (each tested here or in the store):
//!
//! 1. A project belongs to one client (never moved), with a name, a status, an optional manager,
//!    start and due dates and a description. Statuses: planned, active, on hold, done, cancelled.
//!    Done and cancelled projects are closed: their tasks no longer change, and they are kept (a
//!    project is never deleted).
//! 2. A project has phases in order, and tasks in a phase in order. A task has a title, an
//!    assignee, an estimate in hours (kept in minutes), a status (to do, in progress, done) and a
//!    due date. A task may be worked as a ticket: the ticket is opened for the project's client
//!    and the task's assignee, and the time logged on that ticket is the task's actual time; its
//!    checklists are the ticket's (#54). A task with a ticket follows it: resolving or closing
//!    the ticket marks the task done.
//! 3. Billing is chosen per project:
//!    - **fixed fee**: each phase carries a milestone amount (integer cents); the fee is their
//!      sum. When a phase is complete (every task done, or marked complete), its milestone is
//!      invoiced once as a one-off draft invoice (the #41 one-off kind) with one manual line
//!      "Project: phase milestone"; the amount no longer changes after that.
//!    - **time and materials**: the time on the tasks' tickets is billed by the client's
//!      contracts through the usual monthly invoice, like any other ticket time.
//!    - **not billed**: nothing is billed by the project.
//! 4. Estimates against actuals are shown per task, per phase and for the project, with the
//!    remaining estimate (estimate minus actual on tasks not done, never below zero) and the
//!    percentage done by estimate.
//! 5. A project template keeps phases and tasks (titles, estimates, milestone amounts); a new
//!    project from a template copies them with every task to do and no assignees.
//! 6. An accepted quote becomes a project once (#41 rule 8, #73): the chosen one-off lines become
//!    tasks (labour with the quoted hours as the estimate, products and other lines without) in
//!    one phase "Delivery", and the project is billed through itself only: a fixed fee (the
//!    lines' total with their tax as the phase's milestone) or time and materials (the estimates
//!    are the budget). Those lines then cannot go onto an invoice or contract.

use crate::{quote_hours_text, Cents as Money, Id};

fn hours(m: i64) -> String {
    format!("{} h", quote_hours_text(m))
}
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatus {
    #[default]
    Planned,
    Active,
    OnHold,
    Done,
    Cancelled,
}

impl ProjectStatus {
    pub const ALL: [ProjectStatus; 5] = [ProjectStatus::Planned, ProjectStatus::Active, ProjectStatus::OnHold, ProjectStatus::Done, ProjectStatus::Cancelled];
    pub fn key(self) -> &'static str {
        match self {
            ProjectStatus::Planned => "planned",
            ProjectStatus::Active => "active",
            ProjectStatus::OnHold => "on_hold",
            ProjectStatus::Done => "done",
            ProjectStatus::Cancelled => "cancelled",
        }
    }
    pub fn from_key(s: &str) -> ProjectStatus {
        ProjectStatus::ALL.into_iter().find(|k| k.key() == s).unwrap_or_default()
    }
    pub fn label(self) -> &'static str {
        match self {
            ProjectStatus::Planned => "Planned",
            ProjectStatus::Active => "Active",
            ProjectStatus::OnHold => "On hold",
            ProjectStatus::Done => "Done",
            ProjectStatus::Cancelled => "Cancelled",
        }
    }
    /// Done and cancelled projects are closed (rule 1).
    pub fn closed(self) -> bool {
        matches!(self, ProjectStatus::Done | ProjectStatus::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProjectBilling {
    FixedFee,
    #[default]
    TimeAndMaterials,
    NotBilled,
}

impl ProjectBilling {
    pub const ALL: [ProjectBilling; 3] = [ProjectBilling::FixedFee, ProjectBilling::TimeAndMaterials, ProjectBilling::NotBilled];
    pub fn key(self) -> &'static str {
        match self {
            ProjectBilling::FixedFee => "fixed_fee",
            ProjectBilling::TimeAndMaterials => "time_and_materials",
            ProjectBilling::NotBilled => "not_billed",
        }
    }
    pub fn from_key(s: &str) -> ProjectBilling {
        ProjectBilling::ALL.into_iter().find(|k| k.key() == s).unwrap_or_default()
    }
    pub fn label(self) -> &'static str {
        match self {
            ProjectBilling::FixedFee => "Fixed fee (milestones)",
            ProjectBilling::TimeAndMaterials => "Time and materials",
            ProjectBilling::NotBilled => "Not billed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Todo,
    Doing,
    Done,
}

impl TaskStatus {
    pub const ALL: [TaskStatus; 3] = [TaskStatus::Todo, TaskStatus::Doing, TaskStatus::Done];
    pub fn key(self) -> &'static str {
        match self {
            TaskStatus::Todo => "todo",
            TaskStatus::Doing => "doing",
            TaskStatus::Done => "done",
        }
    }
    pub fn from_key(s: &str) -> TaskStatus {
        TaskStatus::ALL.into_iter().find(|k| k.key() == s).unwrap_or_default()
    }
    pub fn label(self) -> &'static str {
        match self {
            TaskStatus::Todo => "To do",
            TaskStatus::Doing => "In progress",
            TaskStatus::Done => "Done",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProjectTask {
    pub id: Id,
    pub phase_id: Id,
    pub title: String,
    pub assignee_id: Option<Id>,
    pub estimate_min: i64,
    pub status: TaskStatus,
    /// "2027-01-15" or empty.
    pub due_on: String,
    pub ticket_id: Option<Id>,
    /// Minutes logged on the task's ticket.
    pub actual_min: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ProjectPhase {
    pub id: Id,
    pub name: String,
    /// A fixed-fee project's milestone for this phase (cents); 0 otherwise.
    pub milestone: Money,
    /// The part of the milestone that is not taxable (#90): a quote's non-taxable lines. 0 to `milestone`.
    pub milestone_exempt: Money,
    /// Marked complete by hand (also complete when every task is done).
    pub completed: bool,
    pub invoice_id: Option<Id>,
    pub tasks: Vec<ProjectTask>,
}

impl ProjectPhase {
    /// Complete when marked so, or when it has tasks and every one is done.
    pub fn is_complete(&self) -> bool {
        self.completed || (!self.tasks.is_empty() && self.tasks.iter().all(|t| t.status == TaskStatus::Done))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Project {
    pub id: Id,
    pub client_id: Id,
    pub name: String,
    pub status: ProjectStatus,
    pub billing: ProjectBilling,
    pub manager_id: Option<Id>,
    pub start_on: String,
    pub due_on: String,
    pub description: String,
    pub quote_id: Option<Id>,
    pub template_id: Option<Id>,
    pub phases: Vec<ProjectPhase>,
}

/// Estimate, actual, remaining and percent done (by estimate) of some tasks (rule 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Effort {
    pub estimate_min: i64,
    pub actual_min: i64,
    pub remaining_min: i64,
    /// Whole percent of the estimate on tasks done; None without estimates.
    pub done_pct: Option<i64>,
    pub tasks: i64,
    pub tasks_done: i64,
}

pub fn effort<'a>(tasks: impl IntoIterator<Item = &'a ProjectTask>) -> Effort {
    let mut e = Effort::default();
    let mut done_est = 0;
    for t in tasks {
        e.tasks += 1;
        e.estimate_min += t.estimate_min;
        e.actual_min += t.actual_min;
        if t.status == TaskStatus::Done {
            e.tasks_done += 1;
            done_est += t.estimate_min;
        } else {
            e.remaining_min += (t.estimate_min - t.actual_min).max(0);
        }
    }
    e.done_pct = (e.estimate_min > 0).then(|| (done_est * 200 + e.estimate_min) / (e.estimate_min * 2));
    e
}

impl Project {
    pub fn effort(&self) -> Effort {
        effort(self.phases.iter().flat_map(|p| p.tasks.iter()))
    }
    /// A fixed-fee project's fee: the sum of its milestones.
    pub fn fee(&self) -> Money {
        self.phases.iter().map(|p| p.milestone).sum()
    }
    pub fn invoiced(&self) -> Money {
        self.phases.iter().filter(|p| p.invoice_id.is_some()).map(|p| p.milestone).sum()
    }
}

/// "6.5 h of 12 h" in words for a row.
pub fn effort_text(e: &Effort) -> String {
    if e.estimate_min == 0 {
        return format!("{} logged", hours(e.actual_min));
    }
    format!("{} of {} estimated", hours(e.actual_min), hours(e.estimate_min))
}

pub const PROJECT_NAME_MAX: usize = 120;
pub const TASK_TITLE_MAX: usize = 200;

pub fn validate_project_head(p: &Project) -> Result<(), String> {
    let n = p.name.trim();
    if n.is_empty() {
        return Err("Give the project a name, such as \"Office move\".".into());
    }
    if n.chars().count() > PROJECT_NAME_MAX {
        return Err(format!("Keep the project name under {PROJECT_NAME_MAX} characters."));
    }
    if p.description.chars().count() > 4000 {
        return Err("Keep the description under 4000 characters.".into());
    }
    let parse = |s: &str| if s.trim().is_empty() { Ok(None) } else { crate::parse_date(s).map(Some) };
    let (a, b) = (parse(&p.start_on)?, parse(&p.due_on)?);
    if let (Some(a), Some(b)) = (a, b) {
        if b < a {
            return Err("The due date is before the start.".into());
        }
    }
    Ok(())
}

pub fn validate_task(t: &ProjectTask) -> Result<(), String> {
    let n = t.title.trim();
    if n.is_empty() {
        return Err("Give the task a title.".into());
    }
    if n.chars().count() > TASK_TITLE_MAX {
        return Err(format!("Keep the task title under {TASK_TITLE_MAX} characters."));
    }
    if !(0..=10_000 * 60).contains(&t.estimate_min) {
        return Err("The estimate is 0 to 10,000 hours.".into());
    }
    if !t.due_on.trim().is_empty() {
        crate::parse_date(&t.due_on)?;
    }
    Ok(())
}

/// The manual line a phase's milestone is invoiced with.
pub fn milestone_line_text(project: &str, phase: &str) -> String {
    let s = format!("{}: {} milestone", project.trim(), phase.trim());
    s.chars().take(crate::DESCRIPTION_MAX).collect()
}

/// Tasks for a project made from an accepted quote (rule 6): (title, estimate minutes).
pub fn quote_project_tasks(lines: &[crate::QuoteLine]) -> Vec<(String, i64)> {
    lines
        .iter()
        .filter(|l| l.kind != crate::QuoteLineKind::Service)
        .map(|l| match l.kind {
            crate::QuoteLineKind::Labour => (l.description.clone(), l.quantity),
            _ => (format!("Deliver {} \u{d7} {}", l.quantity, l.description), 0),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(est: i64, act: i64, st: TaskStatus) -> ProjectTask {
        ProjectTask { id: 1, phase_id: 1, title: "x".into(), estimate_min: est, actual_min: act, status: st, ..Default::default() }
    }

    #[test]
    fn effort_counts_estimates_actuals_and_what_remains() {
        let tasks = [t(120, 150, TaskStatus::Done), t(240, 60, TaskStatus::Doing), t(60, 90, TaskStatus::Todo), t(0, 30, TaskStatus::Todo)];
        let e = effort(tasks.iter());
        assert_eq!((e.estimate_min, e.actual_min, e.remaining_min, e.tasks, e.tasks_done), (420, 330, 180, 4, 1), "over-run tasks remain 0, not negative");
        assert_eq!(e.done_pct, Some(29), "120 of 420 minutes estimated are done");
        assert_eq!(effort([].iter()).done_pct, None);
        assert_eq!(effort_text(&e), "5.5 h of 7 h estimated");
        assert_eq!(effort_text(&effort([t(0, 45, TaskStatus::Todo)].iter())), "0.75 h logged");
    }

    #[test]
    fn a_phase_is_complete_when_marked_or_every_task_is_done() {
        let mut p = ProjectPhase { name: "Plan".into(), ..Default::default() };
        assert!(!p.is_complete(), "an empty phase is not complete until marked");
        p.tasks = vec![t(60, 0, TaskStatus::Done), t(60, 0, TaskStatus::Doing)];
        assert!(!p.is_complete());
        p.tasks[1].status = TaskStatus::Done;
        assert!(p.is_complete());
        p.tasks[1].status = TaskStatus::Todo;
        p.completed = true;
        assert!(p.is_complete());
    }

    #[test]
    fn heads_and_tasks_are_checked() {
        let ok = Project { name: "Office move".into(), start_on: "2027-01-04".into(), due_on: "2027-02-01".into(), ..Default::default() };
        assert!(validate_project_head(&ok).is_ok());
        assert!(validate_project_head(&Project { name: " ".into(), ..ok.clone() }).unwrap_err().contains("name"));
        assert!(validate_project_head(&Project { due_on: "2026-12-01".into(), ..ok.clone() }).unwrap_err().contains("before the start"));
        assert!(validate_project_head(&Project { due_on: "soon".into(), ..ok }).is_err());
        assert!(validate_task(&t(60, 0, TaskStatus::Todo)).is_ok());
        assert!(validate_task(&ProjectTask { title: "".into(), ..t(60, 0, TaskStatus::Todo) }).unwrap_err().contains("title"));
        assert!(validate_task(&t(-5, 0, TaskStatus::Todo)).is_err());
    }

    #[test]
    fn fee_is_the_sum_of_milestones() {
        let p = Project {
            phases: vec![
                ProjectPhase { milestone: 150_000, invoice_id: Some(4), ..Default::default() },
                ProjectPhase { milestone: 250_000, ..Default::default() },
            ],
            ..Default::default()
        };
        assert_eq!((p.fee(), p.invoiced()), (400_000, 150_000));
        assert_eq!(milestone_line_text("Office move", "Cabling"), "Office move: Cabling milestone");
        assert!(ProjectStatus::Done.closed() && ProjectStatus::Cancelled.closed() && !ProjectStatus::OnHold.closed());
    }

    #[test]
    fn a_quote_becomes_tasks() {
        use crate::{QuoteLine, QuoteLineKind};
        let l = |kind, d: &str, q| QuoteLine { id: 0, kind, item_id: None, description: d.into(), quantity: q, unit_price: 100, unit_cost: 0, taxable: false };
        let tasks = quote_project_tasks(&[l(QuoteLineKind::Labour, "Setup", 90), l(QuoteLineKind::Product, "Laptop", 3), l(QuoteLineKind::Service, "Seat", 3)]);
        assert_eq!(tasks, vec![("Setup".to_string(), 90), ("Deliver 3 \u{d7} Laptop".to_string(), 0)]);
    }
}
