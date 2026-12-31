//! Projects and tasks (#39). Layout 49: `projects` (never deleted; a closed project's tasks no
//! longer change), `project_phases` (a milestone, once invoiced, keeps its amount and invoice),
//! `project_tasks` (a task may be worked as a ticket, whose time is its actual), and templates
//! (`project_templates`, `project_template_phases`, `project_template_tasks`). Rules:
//! `psa_core::projects`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout49(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE projects (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  status TEXT NOT NULL DEFAULT 'planned' CHECK (status IN ('planned','active','on_hold','done','cancelled')),
  billing TEXT NOT NULL DEFAULT 'time_and_materials' CHECK (billing IN ('fixed_fee','time_and_materials','not_billed')),
  manager_id INTEGER REFERENCES techs(id),
  start_on TEXT NOT NULL DEFAULT '',
  due_on TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '',
  quote_id INTEGER UNIQUE REFERENCES quotes(id),
  template_id INTEGER,
  created_at INTEGER NOT NULL,
  created_by INTEGER REFERENCES techs(id)
);
CREATE INDEX projects_client ON projects(client_id);
CREATE TRIGGER projects_no_delete BEFORE DELETE ON projects BEGIN SELECT RAISE(ABORT, 'projects are kept: cancel one instead'); END;
CREATE TRIGGER projects_client_fixed BEFORE UPDATE OF client_id ON projects WHEN NEW.client_id IS NOT OLD.client_id
BEGIN SELECT RAISE(ABORT, 'a project stays with its client'); END;
CREATE TABLE project_phases (
  id INTEGER PRIMARY KEY,
  project_id INTEGER NOT NULL REFERENCES projects(id),
  position INTEGER NOT NULL,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  milestone INTEGER NOT NULL DEFAULT 0 CHECK (milestone >= 0),
  completed INTEGER NOT NULL DEFAULT 0,
  invoice_id INTEGER UNIQUE REFERENCES invoices(id)
);
CREATE INDEX project_phases_project ON project_phases(project_id, position);
CREATE TRIGGER project_phases_invoiced BEFORE UPDATE ON project_phases WHEN OLD.invoice_id IS NOT NULL
  AND (NEW.milestone IS NOT OLD.milestone OR NEW.invoice_id IS NOT OLD.invoice_id OR NEW.project_id IS NOT OLD.project_id)
BEGIN SELECT RAISE(ABORT, 'an invoiced milestone keeps its amount and invoice'); END;
CREATE TRIGGER project_phases_no_delete_invoiced BEFORE DELETE ON project_phases WHEN OLD.invoice_id IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'an invoiced phase is kept'); END;
CREATE TABLE project_tasks (
  id INTEGER PRIMARY KEY,
  phase_id INTEGER NOT NULL REFERENCES project_phases(id),
  position INTEGER NOT NULL,
  title TEXT NOT NULL CHECK (length(trim(title)) > 0),
  assignee_id INTEGER REFERENCES techs(id),
  estimate_min INTEGER NOT NULL DEFAULT 0 CHECK (estimate_min >= 0),
  status TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo','doing','done')),
  due_on TEXT NOT NULL DEFAULT '',
  ticket_id INTEGER UNIQUE REFERENCES tickets(id)
);
CREATE INDEX project_tasks_phase ON project_tasks(phase_id, position);
CREATE TRIGGER project_tasks_closed_insert BEFORE INSERT ON project_tasks
  WHEN (SELECT p.status FROM projects p JOIN project_phases f ON f.project_id = p.id WHERE f.id = NEW.phase_id) IN ('done','cancelled')
BEGIN SELECT RAISE(ABORT, 'the project is closed'); END;
CREATE TRIGGER project_tasks_closed_update BEFORE UPDATE ON project_tasks
  WHEN (SELECT p.status FROM projects p JOIN project_phases f ON f.project_id = p.id WHERE f.id = OLD.phase_id) IN ('done','cancelled')
BEGIN SELECT RAISE(ABORT, 'the project is closed'); END;
CREATE TRIGGER project_tasks_ticket_kept BEFORE UPDATE OF ticket_id ON project_tasks WHEN OLD.ticket_id IS NOT NULL AND NEW.ticket_id IS NOT OLD.ticket_id
BEGIN SELECT RAISE(ABORT, 'a task keeps its ticket'); END;
CREATE TRIGGER project_tasks_no_delete_ticket BEFORE DELETE ON project_tasks WHEN OLD.ticket_id IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'a task worked as a ticket is kept'); END;
CREATE TABLE project_templates (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(name)) > 0),
  billing TEXT NOT NULL DEFAULT 'time_and_materials' CHECK (billing IN ('fixed_fee','time_and_materials','not_billed')),
  created_at INTEGER NOT NULL
);
CREATE TABLE project_template_phases (
  id INTEGER PRIMARY KEY,
  template_id INTEGER NOT NULL REFERENCES project_templates(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  name TEXT NOT NULL,
  milestone INTEGER NOT NULL DEFAULT 0 CHECK (milestone >= 0)
);
CREATE TABLE project_template_tasks (
  id INTEGER PRIMARY KEY,
  phase_id INTEGER NOT NULL REFERENCES project_template_phases(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  title TEXT NOT NULL,
  estimate_min INTEGER NOT NULL DEFAULT 0
);
"#,
    )?;
    // Projects (#39): managers all of it; technicians see them and work tasks; finance sees them.
    crate::charges::grant_new(tx, &[(2, Area::Projects, Area::Projects.verbs()), (3, Area::Projects, &[Verb::View, Verb::Edit]), (4, Area::Projects, &[Verb::View])])
}

/// A template in the list: id, name, billing, phases and tasks.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectTemplateRow {
    pub id: Id,
    pub name: String,
    pub billing: ProjectBilling,
    pub phases: i64,
    pub tasks: i64,
}

fn closed_err(s: &str) -> String {
    if s.contains("the project is closed") {
        "The project is done or cancelled, so its tasks no longer change. Reopen it first.".into()
    } else {
        s.to_string()
    }
}

impl Desk {
    fn project_head(&self, id: Id) -> R<Project> {
        self.conn
            .query_row(
                "SELECT id, client_id, name, status, billing, manager_id, start_on, due_on, description, quote_id, template_id FROM projects WHERE id=?1",
                [id],
                |r| {
                    Ok(Project {
                        id: r.get(0)?,
                        client_id: r.get(1)?,
                        name: r.get(2)?,
                        status: ProjectStatus::from_key(&r.get::<_, String>(3)?),
                        billing: ProjectBilling::from_key(&r.get::<_, String>(4)?),
                        manager_id: r.get(5)?,
                        start_on: r.get(6)?,
                        due_on: r.get(7)?,
                        description: r.get(8)?,
                        quote_id: r.get(9)?,
                        template_id: r.get(10)?,
                        phases: vec![],
                    })
                },
            )
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That project does not exist.".into())
    }

    /// A project with its phases and tasks; a task whose ticket is resolved or closed is done.
    pub fn project(&self, id: Id) -> R<Project> {
        let mut p = self.project_head(id)?;
        let mut st = self.conn.prepare("SELECT id, name, milestone, completed, invoice_id, milestone_exempt FROM project_phases WHERE project_id=?1 ORDER BY position, id").map_err(e)?;
        p.phases = st
            .query_map([id], |r| Ok(ProjectPhase { id: r.get(0)?, name: r.get(1)?, milestone: r.get(2)?, completed: r.get::<_, i64>(3)? != 0, invoice_id: r.get(4)?, milestone_exempt: r.get(5)?, tasks: vec![] }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut ts = self
            .conn
            .prepare(
                "SELECT k.id, k.phase_id, k.title, k.assignee_id, k.estimate_min, k.status, k.due_on, k.ticket_id,
                        (SELECT COALESCE(SUM(MAX((x.ended_at - x.started_at + 59) / 60, 0)), 0) FROM time_entries x WHERE x.ticket_id = k.ticket_id AND x.ended_at IS NOT NULL),
                        (SELECT t.status FROM tickets t WHERE t.id = k.ticket_id)
                 FROM project_tasks k WHERE k.phase_id=?1 ORDER BY k.position, k.id",
            )
            .map_err(e)?;
        for ph in &mut p.phases {
            ph.tasks = ts
                .query_map([ph.id], |r| {
                    let ticket_status: Option<String> = r.get(9)?;
                    let mut status = TaskStatus::from_key(&r.get::<_, String>(5)?);
                    if ticket_status.as_deref().is_some_and(|s| s == "resolved" || s == "closed") {
                        status = TaskStatus::Done;
                    }
                    Ok(ProjectTask {
                        id: r.get(0)?,
                        phase_id: r.get(1)?,
                        title: r.get(2)?,
                        assignee_id: r.get(3)?,
                        estimate_min: r.get(4)?,
                        status,
                        due_on: r.get(6)?,
                        ticket_id: r.get(7)?,
                        actual_min: r.get(8)?,
                    })
                })
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
        }
        Ok(p)
    }

    /// Projects, newest first: of one client or all; closed ones only when asked.
    pub fn projects(&self, client_id: Option<Id>, closed: bool) -> R<Vec<Project>> {
        let mut st = self.conn.prepare("SELECT id, status FROM projects WHERE (?1 IS NULL OR client_id=?1) ORDER BY id DESC").map_err(e)?;
        let ids = st
            .query_map(params![client_id], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        ids.into_iter().filter(|(_, s)| closed || !ProjectStatus::from_key(s).closed()).map(|(id, _)| self.project(id)).collect()
    }

    /// A new project (`id` 0: returns the new id) or a change to one's head. The billing kind
    /// stays once a milestone is invoiced.
    pub fn save_project(&mut self, p: &Project, by: Option<Id>, now: Ts) -> R<Id> {
        validate_project_head(p)?;
        self.client(p.client_id)?;
        if p.id == 0 {
            self.conn
                .execute(
                    "INSERT INTO projects(client_id, name, status, billing, manager_id, start_on, due_on, description, created_at, created_by) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                    params![p.client_id, p.name.trim(), p.status.key(), p.billing.key(), p.manager_id, p.start_on.trim(), p.due_on.trim(), p.description.trim(), now, by],
                )
                .map_err(e)?;
            return Ok(self.conn.last_insert_rowid());
        }
        let old = self.project(p.id)?;
        if old.client_id != p.client_id {
            return Err("A project stays with its client.".into());
        }
        if old.billing != p.billing && old.phases.iter().any(|f| f.invoice_id.is_some()) {
            return Err("A milestone is already invoiced, so the billing stays fixed fee.".into());
        }
        self.conn
            .execute(
                "UPDATE projects SET name=?2, status=?3, billing=?4, manager_id=?5, start_on=?6, due_on=?7, description=?8 WHERE id=?1",
                params![p.id, p.name.trim(), p.status.key(), p.billing.key(), p.manager_id, p.start_on.trim(), p.due_on.trim(), p.description.trim()],
            )
            .map_err(e)?;
        Ok(p.id)
    }

    fn open_project_of_phase(&self, phase_id: Id) -> R<Project> {
        let pid: Id = self.conn.query_row("SELECT project_id FROM project_phases WHERE id=?1", [phase_id], |r| r.get(0)).optional().map_err(e)?.ok_or("That phase does not exist.")?;
        let p = self.project(pid)?;
        if p.status.closed() {
            return Err(closed_err("the project is closed"));
        }
        Ok(p)
    }

    /// A new phase at the end (`phase.id` 0) or a change to its name, milestone and completion.
    pub fn save_phase(&mut self, project_id: Id, phase: &ProjectPhase) -> R<Id> {
        let name = phase.name.trim();
        if name.is_empty() {
            return Err("Give the phase a name, such as \"Planning\".".into());
        }
        if !(0..=MONEY_MAX).contains(&phase.milestone) {
            return Err("The milestone is $0.00 to $10,000,000.00.".into());
        }
        let p = self.project(project_id)?;
        if p.status.closed() {
            return Err(closed_err("the project is closed"));
        }
        if phase.id == 0 {
            self.conn
                .execute(
                    "INSERT INTO project_phases(project_id, position, name, milestone, completed) VALUES (?1, (SELECT COALESCE(MAX(position), 0) + 1 FROM project_phases WHERE project_id=?1), ?2, ?3, ?4)",
                    params![project_id, name, phase.milestone, phase.completed],
                )
                .map_err(e)?;
            return Ok(self.conn.last_insert_rowid());
        }
        let old = p.phases.iter().find(|f| f.id == phase.id).ok_or("That phase is not in this project.")?;
        if old.invoice_id.is_some() && old.milestone != phase.milestone {
            return Err("This milestone is invoiced, so its amount stays.".into());
        }
        self.conn
            .execute(
                "UPDATE project_phases SET name=?2, milestone=?3, completed=?4, milestone_exempt=MIN(milestone_exempt, ?3) WHERE id=?1",
                params![phase.id, name, phase.milestone, phase.completed],
            )
            .map_err(e)?;
        Ok(phase.id)
    }

    /// Removes a phase with no tasks that was never invoiced.
    pub fn delete_phase(&mut self, phase_id: Id) -> R<()> {
        let p = self.open_project_of_phase(phase_id)?;
        let ph = p.phases.iter().find(|f| f.id == phase_id).ok_or("That phase does not exist.")?;
        if ph.invoice_id.is_some() {
            return Err("This phase's milestone is invoiced, so the phase is kept.".into());
        }
        if !ph.tasks.is_empty() {
            return Err("Move or remove the phase's tasks first.".into());
        }
        self.conn.execute("DELETE FROM project_phases WHERE id=?1", [phase_id]).map_err(e)?;
        Ok(())
    }

    /// A new task at the end of its phase (`id` 0) or a change to one (it may move phase within
    /// the project). Returns its id.
    pub fn save_task(&mut self, t: &ProjectTask) -> R<Id> {
        validate_task(t)?;
        let p = self.open_project_of_phase(t.phase_id)?;
        if let Some(a) = t.assignee_id {
            if !self.techs()?.iter().any(|x| x.id == a) {
                return Err("Choose someone active to do the task.".into());
            }
        }
        if t.id == 0 {
            self.conn
                .execute(
                    "INSERT INTO project_tasks(phase_id, position, title, assignee_id, estimate_min, status, due_on) VALUES (?1, (SELECT COALESCE(MAX(position), 0) + 1 FROM project_tasks WHERE phase_id=?1), ?2,?3,?4,?5,?6)",
                    params![t.phase_id, t.title.trim(), t.assignee_id, t.estimate_min, t.status.key(), t.due_on.trim()],
                )
                .map_err(|x| closed_err(&x.to_string()))?;
            return Ok(self.conn.last_insert_rowid());
        }
        let old_phase: Id = self.conn.query_row("SELECT phase_id FROM project_tasks WHERE id=?1", [t.id], |r| r.get(0)).optional().map_err(e)?.ok_or("That task does not exist.")?;
        if !p.phases.iter().any(|f| f.id == old_phase) {
            return Err("A task moves only between phases of its own project.".into());
        }
        self.conn
            .execute(
                "UPDATE project_tasks SET phase_id=?2, title=?3, assignee_id=?4, estimate_min=?5, status=?6, due_on=?7 WHERE id=?1",
                params![t.id, t.phase_id, t.title.trim(), t.assignee_id, t.estimate_min, t.status.key(), t.due_on.trim()],
            )
            .map_err(|x| closed_err(&x.to_string()))?;
        Ok(t.id)
    }

    pub fn set_task_status(&mut self, task_id: Id, status: TaskStatus) -> R<()> {
        self.conn.execute("UPDATE project_tasks SET status=?2 WHERE id=?1", params![task_id, status.key()]).map_err(|x| closed_err(&x.to_string()))?;
        Ok(())
    }

    pub fn delete_task(&mut self, task_id: Id) -> R<()> {
        let (phase, ticket): (Id, Option<Id>) = self.conn.query_row("SELECT phase_id, ticket_id FROM project_tasks WHERE id=?1", [task_id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(e)?.ok_or("That task does not exist.")?;
        self.open_project_of_phase(phase)?;
        if ticket.is_some() {
            return Err("The task is worked as a ticket, so it is kept with its time. Mark it done instead.".into());
        }
        self.conn.execute("DELETE FROM project_tasks WHERE id=?1", [task_id]).map_err(e)?;
        Ok(())
    }

    /// Opens a ticket for the task (once): for the project's client, assigned to the task's
    /// assignee, titled "Project: task". Its time becomes the task's actual.
    pub fn task_ticket(&mut self, task_id: Id, by: Option<Id>, now: Ts) -> R<Id> {
        let (phase, title, assignee, ticket): (Id, String, Option<Id>, Option<Id>) = self
            .conn
            .query_row("SELECT phase_id, title, assignee_id, ticket_id FROM project_tasks WHERE id=?1", [task_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()
            .map_err(e)?
            .ok_or("That task does not exist.")?;
        if let Some(t) = ticket {
            return Ok(t);
        }
        let p = self.open_project_of_phase(phase)?;
        let full = format!("{}: {}", p.name, title);
        let t = NewTicket {
            client_id: p.client_id,
            title: full.chars().take(TITLE_MAX).collect(),
            assign: assignee.map(Assign::Tech).unwrap_or(Assign::Unassigned),
            description: format!("Task of project {} (phase {}).", p.name, p.phases.iter().find(|f| f.id == phase).map(|f| f.name.as_str()).unwrap_or("")),
            ..Default::default()
        };
        let id = self.create_ticket(&t, by, now)?;
        self.conn.execute("UPDATE project_tasks SET ticket_id=?2, status=CASE status WHEN 'todo' THEN 'doing' ELSE status END WHERE id=?1", params![task_id, id]).map_err(e)?;
        Ok(id)
    }

    /// The project task a ticket is worked for: (project id, project name, task title).
    pub fn ticket_project(&self, ticket_id: Id) -> R<Option<(Id, String, String)>> {
        self.conn
            .query_row(
                "SELECT p.id, p.name, k.title FROM project_tasks k JOIN project_phases f ON f.id = k.phase_id JOIN projects p ON p.id = f.project_id WHERE k.ticket_id=?1",
                [ticket_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(e)
    }

    /// Invoices a fixed-fee project's complete phase milestone, once, as a one-off draft invoice.
    pub fn invoice_milestone(&mut self, phase_id: Id, now: Ts) -> R<Id> {
        let pid: Id = self.conn.query_row("SELECT project_id FROM project_phases WHERE id=?1", [phase_id], |r| r.get(0)).optional().map_err(e)?.ok_or("That phase does not exist.")?;
        let p = self.project(pid)?;
        let ph = p.phases.iter().find(|f| f.id == phase_id).ok_or("That phase does not exist.")?;
        if p.billing != ProjectBilling::FixedFee {
            return Err("Only a fixed-fee project invoices milestones; this one is billed another way.".into());
        }
        if ph.invoice_id.is_some() {
            return Err("This milestone is already invoiced.".into());
        }
        if ph.milestone <= 0 {
            return Err("The phase has no milestone amount to invoice.".into());
        }
        if !ph.is_complete() {
            return Err("The phase is not complete yet: finish its tasks or mark it complete.".into());
        }
        let today = date_text(self.today(now)?);
        let region = self.client_tax_region(p.client_id)?;
        // The milestone is before tax; the invoice's own tax rules add it, once (#75).
        let rate = region.as_ref().map(|r| r.rate_ppm);
        // A milestone from a quote that mixed taxable and non-taxable lines keeps the parts apart (#90):
        // two lines, tax only on the taxable one. All of one kind is a single line.
        let exempt = ph.milestone_exempt.clamp(0, ph.milestone);
        let text = milestone_line_text(&p.name, &ph.name);
        let part = |description: String, amount: Cents, taxable: bool| InvoiceLine {
            id: 0,
            kind: InvoiceLineKind::Manual,
            description,
            contract_line_id: None,
            quantity: 1,
            unit_price: amount,
            amount,
            taxable,
            tax: line_tax(amount, taxable, rate),
        };
        let lines = if exempt == 0 {
            vec![part(text, ph.milestone, true)]
        } else if exempt == ph.milestone {
            vec![part(text, ph.milestone, false)]
        } else {
            vec![part(format!("{text} (taxable)"), ph.milestone - exempt, true), part(format!("{text} (non-taxable)"), exempt, false)]
        };
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO invoices(client_id, period_start, period_end, currency, tax_region, tax_rate_ppm, created_at, one_off) VALUES (?1,?2,?2,?3,?4,?5,?6,1)",
            params![p.client_id, today, CURRENCY, region.as_ref().map(|r| r.name.clone()).unwrap_or_default(), region.map(|r| r.rate_ppm).unwrap_or(0), now],
        )
        .map_err(e)?;
        let inv = tx.last_insert_rowid();
        for line in &lines {
            crate::invoice::insert_line(&tx, inv, line)?;
        }
        tx.execute("UPDATE project_phases SET invoice_id=?2 WHERE id=?1", params![phase_id, inv]).map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(inv)
    }

    /// The project and phase a one-off invoice billed: (project id, "Project: phase").
    pub fn invoice_project(&self, invoice_id: Id) -> R<Option<(Id, String)>> {
        self.conn
            .query_row("SELECT p.id, p.name || ': ' || f.name FROM project_phases f JOIN projects p ON p.id = f.project_id WHERE f.invoice_id=?1", [invoice_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(e)
    }

    pub fn project_templates(&self) -> R<Vec<ProjectTemplateRow>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT t.id, t.name, t.billing, (SELECT COUNT(*) FROM project_template_phases f WHERE f.template_id = t.id),
                        (SELECT COUNT(*) FROM project_template_tasks k JOIN project_template_phases f ON f.id = k.phase_id WHERE f.template_id = t.id)
                 FROM project_templates t ORDER BY t.name",
            )
            .map_err(e)?;
        let v = st
            .query_map([], |r| Ok(ProjectTemplateRow { id: r.get(0)?, name: r.get(1)?, billing: ProjectBilling::from_key(&r.get::<_, String>(2)?), phases: r.get(3)?, tasks: r.get(4)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// Saves a project's phases and tasks (titles, estimates, milestones) as a template.
    pub fn save_project_as_template(&mut self, project_id: Id, name: &str, now: Ts) -> R<Id> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the template a name.".into());
        }
        let p = self.project(project_id)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("INSERT INTO project_templates(name, billing, created_at) VALUES (?1,?2,?3)", params![name, p.billing.key(), now])
            .map_err(|x| if x.to_string().contains("UNIQUE") { format!("There is already a template called {name}.") } else { x.to_string() })?;
        let tid = tx.last_insert_rowid();
        for (i, ph) in p.phases.iter().enumerate() {
            tx.execute("INSERT INTO project_template_phases(template_id, position, name, milestone) VALUES (?1,?2,?3,?4)", params![tid, i as i64, ph.name, ph.milestone]).map_err(e)?;
            let fid = tx.last_insert_rowid();
            for (j, t) in ph.tasks.iter().enumerate() {
                tx.execute("INSERT INTO project_template_tasks(phase_id, position, title, estimate_min) VALUES (?1,?2,?3,?4)", params![fid, j as i64, t.title, t.estimate_min]).map_err(e)?;
            }
        }
        tx.commit().map_err(e)?;
        Ok(tid)
    }

    pub fn delete_project_template(&mut self, id: Id) -> R<()> {
        self.conn.execute("DELETE FROM project_templates WHERE id=?1", [id]).map_err(e)?;
        Ok(())
    }

    /// A new project for a client from a template: its phases and tasks, every task to do and
    /// nobody's.
    pub fn project_from_template(&mut self, template_id: Id, client_id: Id, name: &str, start_on: &str, by: Option<Id>, now: Ts) -> R<Id> {
        let billing: String = self.conn.query_row("SELECT billing FROM project_templates WHERE id=?1", [template_id], |r| r.get(0)).optional().map_err(e)?.ok_or("That template does not exist.")?;
        let head = Project { client_id, name: name.into(), billing: ProjectBilling::from_key(&billing), start_on: start_on.into(), ..Default::default() };
        let pid = self.save_project(&head, by, now)?;
        self.conn.execute("UPDATE projects SET template_id=?2 WHERE id=?1", params![pid, template_id]).map_err(e)?;
        let phases: Vec<(Id, String, i64)> = {
            let mut st = self.conn.prepare("SELECT id, name, milestone FROM project_template_phases WHERE template_id=?1 ORDER BY position").map_err(e)?;
            let v = st.query_map([template_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        for (fid, fname, milestone) in phases {
            let ph = self.save_phase(pid, &ProjectPhase { name: fname, milestone, ..Default::default() })?;
            let tasks: Vec<(String, i64)> = {
                let mut st = self.conn.prepare("SELECT title, estimate_min FROM project_template_tasks WHERE phase_id=?1 ORDER BY position").map_err(e)?;
                let v = st.query_map([fid], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                v
            };
            for (title, est) in tasks {
                self.save_task(&ProjectTask { phase_id: ph, title, estimate_min: est, ..Default::default() })?;
            }
        }
        Ok(pid)
    }

    /// An accepted quote as a project, once (#41 rule 8, #39 rule 6, #73, #75): the chosen unused
    /// one-off lines (`chosen` empty: all of them) become tasks in a phase "Delivery". The project
    /// is billed through itself, never through the quote: `FixedFee` takes the lines' total BEFORE
    /// tax as the phase's milestone (invoiced when the phase is complete, with the invoice's own
    /// tax added then, like every milestone); `TimeAndMaterials` keeps the estimates as the budget
    /// and bills the time through the client's contracts.
    pub fn quote_to_project(&mut self, quote_id: Id, chosen: &[Id], billing: ProjectBilling, by: Option<Id>, now: Ts) -> R<Id> {
        let q = self.quote(quote_id)?;
        let v = q.newest().clone();
        quote_may(v.state, QuoteAct::Convert)?;
        if q.project_id.is_some() {
            return Err("This quote already made a project.".into());
        }
        if billing == ProjectBilling::NotBilled {
            return Err("A project made from a quote is billed by a fixed fee or by time and materials.".into());
        }
        let picked = self.quote_lines_for(&q, &v, QuoteTarget::Project, chosen)?;
        let tasks = quote_project_tasks(&picked);
        let value = quote_lines_value(&picked);
        let how = match billing {
            ProjectBilling::FixedFee => format!("Fixed fee {} before tax; tax is added when each milestone is invoiced. Invoiced as the phase is complete; not billed through the quote.", fmt_money(value)),
            _ => "Time and materials: the time on its tickets bills through the client's contracts; not billed through the quote.".to_string(),
        };
        let head = Project { client_id: q.client_id, name: q.title.clone(), billing, status: ProjectStatus::Planned, description: format!("From quote {}. {how}", q.reference()), ..Default::default() };
        let pid = self.save_project(&head, by, now)?;
        let milestone = if billing == ProjectBilling::FixedFee { value } else { 0 };
        let ph = self.save_phase(pid, &ProjectPhase { name: "Delivery".into(), milestone, ..Default::default() })?;
        if milestone > 0 {
            // #90: the non-taxable part of the quote's lines stays apart when the milestone is invoiced.
            self.conn.execute("UPDATE project_phases SET milestone_exempt=?2 WHERE id=?1", params![ph, quote_lines_exempt_value(&picked)]).map_err(e)?;
        }
        for (title, est) in tasks {
            self.save_task(&ProjectTask { phase_id: ph, title: title.chars().take(TASK_TITLE_MAX).collect(), estimate_min: est, ..Default::default() })?;
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE projects SET quote_id=?2 WHERE id=?1", params![pid, quote_id]).map_err(e)?;
        tx.execute("UPDATE quotes SET project_id=?2 WHERE id=?1", params![quote_id, pid]).map_err(e)?;
        Desk::use_quote_lines(&tx, &picked, QuoteTarget::Project, pid, now)?;
        tx.commit().map_err(e)?;
        Ok(pid)
    }
}
