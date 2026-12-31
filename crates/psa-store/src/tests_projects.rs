//! Projects and tasks (#39): phases, tasks worked as tickets, estimates against time, milestones,
//! templates and a quote made into a project.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
const H: Ts = 3600;

struct F {
    d: Desk,
    acme: Id,
    robin: Id,
}

fn setup() -> F {
    let d = Desk::open_in_memory().unwrap();
    let acme = d.add_client("Acme", "555-0100").unwrap();
    let robin = d.add_tech("Robin Tech").unwrap();
    F { d, acme, robin }
}

fn head(f: &F, billing: ProjectBilling) -> Project {
    Project { client_id: f.acme, name: "Office move".into(), billing, status: ProjectStatus::Active, start_on: "2026-12-14".into(), due_on: "2027-01-29".into(), ..Default::default() }
}

fn task(phase: Id, title: &str, est_h: i64) -> ProjectTask {
    ProjectTask { phase_id: phase, title: title.into(), estimate_min: est_h * 60, ..Default::default() }
}

fn log(d: &mut Desk, ticket: Id, tech: Id, start: Ts, mins: i64) {
    d.conn.execute("INSERT INTO time_entries(ticket_id, tech_id, started_at, ended_at, billable) VALUES (?1,?2,?3,?4,1)", params![ticket, tech, start, start + mins * 60]).unwrap();
}

#[test]
fn tasks_worked_as_tickets_count_their_time_against_the_estimate() {
    let mut f = setup();
    let p = f.d.save_project(&head(&f, ProjectBilling::TimeAndMaterials), Some(f.robin), NOW).unwrap();
    let plan = f.d.save_phase(p, &ProjectPhase { name: "Plan".into(), ..Default::default() }).unwrap();
    let a = f.d.save_task(&ProjectTask { assignee_id: Some(f.robin), ..task(plan, "Survey the new floor", 3) }).unwrap();
    let b = f.d.save_task(&task(plan, "Order cabling", 1)).unwrap();
    let t = f.d.task_ticket(a, Some(f.robin), NOW).unwrap();
    assert_eq!(f.d.task_ticket(a, Some(f.robin), NOW).unwrap(), t, "once");
    let tk = f.d.ticket(t).unwrap();
    assert_eq!((tk.title.as_str(), tk.assignee_id, tk.client_id), ("Office move: Survey the new floor", Some(f.robin), f.acme));
    assert_eq!(f.d.ticket_project(t).unwrap().map(|x| x.2), Some("Survey the new floor".to_string()));
    let robin = f.robin;
    log(&mut f.d, t, robin, NOW, 90);
    log(&mut f.d, t, robin, NOW + 2 * H, 45);
    let pr = f.d.project(p).unwrap();
    let ta = &pr.phases[0].tasks[0];
    assert_eq!((ta.actual_min, ta.status), (135, TaskStatus::Doing), "working it as a ticket starts it");
    let e = pr.effort();
    assert_eq!((e.estimate_min, e.actual_min, e.remaining_min), (240, 135, 105));
    // Resolving the ticket marks the task done.
    f.d.move_status(t, Status::Resolved, Some(robin), NOW + 3 * H).unwrap();
    assert_eq!(f.d.project(p).unwrap().phases[0].tasks[0].status, TaskStatus::Done);
    // A task with a ticket is kept; one without can go.
    assert!(f.d.delete_task(a).unwrap_err().contains("kept"));
    f.d.delete_task(b).unwrap();
    assert!(f.d.conn.execute("DELETE FROM project_tasks WHERE id=?1", [a]).is_err());
    // Projects are never deleted and never change client.
    assert!(f.d.conn.execute("DELETE FROM projects WHERE id=?1", [p]).is_err());
    let other = f.d.add_client("Other", "").unwrap();
    assert!(f.d.save_project(&Project { id: p, client_id: other, ..head(&f, ProjectBilling::TimeAndMaterials) }, None, NOW).unwrap_err().contains("stays with its client"));
}

#[test]
fn a_closed_project_keeps_its_tasks() {
    let mut f = setup();
    let p = f.d.save_project(&head(&f, ProjectBilling::TimeAndMaterials), None, NOW).unwrap();
    let ph = f.d.save_phase(p, &ProjectPhase { name: "Do".into(), ..Default::default() }).unwrap();
    let t = f.d.save_task(&task(ph, "One", 1)).unwrap();
    f.d.save_project(&Project { id: p, status: ProjectStatus::Done, ..head(&f, ProjectBilling::TimeAndMaterials) }, None, NOW).unwrap();
    assert!(f.d.set_task_status(t, TaskStatus::Doing).unwrap_err().contains("Reopen"));
    assert!(f.d.save_task(&task(ph, "Two", 1)).unwrap_err().contains("Reopen"));
    assert!(f.d.save_phase(p, &ProjectPhase { name: "More".into(), ..Default::default() }).unwrap_err().contains("Reopen"));
    // Closed projects leave the list unless asked for.
    assert!(f.d.projects(Some(f.acme), false).unwrap().is_empty());
    assert_eq!(f.d.projects(None, true).unwrap().len(), 1);
    f.d.save_project(&Project { id: p, status: ProjectStatus::Active, ..head(&f, ProjectBilling::TimeAndMaterials) }, None, NOW).unwrap();
    f.d.set_task_status(t, TaskStatus::Doing).unwrap();
}

#[test]
fn fixed_fee_milestones_are_invoiced_once_when_the_phase_is_complete() {
    let mut f = setup();
    let p = f.d.save_project(&head(&f, ProjectBilling::FixedFee), None, NOW).unwrap();
    let a = f.d.save_phase(p, &ProjectPhase { name: "Cabling".into(), milestone: 150_000, ..Default::default() }).unwrap();
    let b = f.d.save_phase(p, &ProjectPhase { name: "Cut-over".into(), milestone: 250_000, ..Default::default() }).unwrap();
    let t = f.d.save_task(&task(a, "Pull cable", 8)).unwrap();
    assert_eq!(f.d.project(p).unwrap().fee(), 400_000);
    assert!(f.d.invoice_milestone(a, NOW).unwrap_err().contains("not complete"));
    f.d.set_task_status(t, TaskStatus::Done).unwrap();
    let inv = f.d.invoice_milestone(a, NOW).unwrap();
    let i = f.d.invoice(inv).unwrap();
    assert_eq!((i.lines.len(), i.lines[0].description.as_str(), i.totals.subtotal), (1, "Office move: Cabling milestone", 150_000));
    assert_eq!(f.d.invoice_project(inv).unwrap().map(|x| x.1), Some("Office move: Cabling".to_string()));
    assert!(f.d.invoice_milestone(a, NOW).unwrap_err().contains("already"));
    assert!(f.d.save_phase(p, &ProjectPhase { id: a, name: "Cabling".into(), milestone: 1, ..Default::default() }).unwrap_err().contains("stays"));
    assert!(f.d.conn.execute("UPDATE project_phases SET milestone=1 WHERE id=?1", [a]).is_err());
    assert!(f.d.delete_phase(a).unwrap_err().contains("kept"));
    assert!(f.d.save_project(&Project { id: p, ..head(&f, ProjectBilling::TimeAndMaterials) }, None, NOW).unwrap_err().contains("fixed fee"));
    // Marked complete by hand with no tasks.
    f.d.save_phase(p, &ProjectPhase { id: b, name: "Cut-over".into(), milestone: 250_000, completed: true, ..Default::default() }).unwrap();
    let inv2 = f.d.invoice_milestone(b, NOW).unwrap();
    assert_ne!(inv, inv2);
    assert_eq!(f.d.project(p).unwrap().invoiced(), 400_000);
    // The milestones never take the month's place (with no contract, nothing to bill).
    let month = f.d.generate_invoice(f.acme, f.d.today(NOW).unwrap(), NOW).unwrap_err();
    assert!(month.contains("Nothing to bill"), "{month}");
    // A time-and-materials project has no milestones to invoice.
    let tm = f.d.save_project(&head(&f, ProjectBilling::TimeAndMaterials), None, NOW).unwrap();
    let ph = f.d.save_phase(tm, &ProjectPhase { name: "X".into(), milestone: 100, completed: true, ..Default::default() }).unwrap();
    assert!(f.d.invoice_milestone(ph, NOW).unwrap_err().contains("fixed-fee"));
}

#[test]
fn templates_copy_phases_and_tasks() {
    let mut f = setup();
    let p = f.d.save_project(&head(&f, ProjectBilling::FixedFee), None, NOW).unwrap();
    let a = f.d.save_phase(p, &ProjectPhase { name: "Plan".into(), milestone: 50_000, ..Default::default() }).unwrap();
    f.d.save_task(&ProjectTask { assignee_id: Some(f.robin), status: TaskStatus::Done, ..task(a, "Walk the site", 2) }).unwrap();
    f.d.save_task(&task(a, "Write the plan", 4)).unwrap();
    let tid = f.d.save_project_as_template(p, "Office move", NOW).unwrap();
    assert!(f.d.save_project_as_template(p, "office move", NOW).unwrap_err().contains("already"));
    let rows = f.d.project_templates().unwrap();
    assert_eq!((rows[0].id, rows[0].phases, rows[0].tasks, rows[0].billing), (tid, 1, 2, ProjectBilling::FixedFee));
    let other = f.d.add_client("Other", "").unwrap();
    let np = f.d.project_from_template(tid, other, "Other's move", "2027-02-01", None, NOW).unwrap();
    let n = f.d.project(np).unwrap();
    assert_eq!((n.client_id, n.template_id, n.billing, n.fee(), n.phases[0].tasks.len()), (other, Some(tid), ProjectBilling::FixedFee, 50_000, 2));
    assert!(n.phases[0].tasks.iter().all(|t| t.status == TaskStatus::Todo && t.assignee_id.is_none()));
    assert_eq!(n.effort().estimate_min, 6 * 60);
}

fn quote_for_project(f: &mut F) -> Id {
    let labor = f.d.add_charge_item(&ChargeItem { id: 0, name: "Labour".into(), category: ChargeCategory::Labor, unit: ChargeUnit::Hour, cost: 0, price: 12_500, taxable: false, contract_covers: false, draws_prepaid: false, retired: false }).unwrap();
    let form = QuoteForm {
        id: None,
        client_id: f.acme,
        contact_id: None,
        title: "Server migration".into(),
        valid_until: String::new(),
        notes: String::new(),
        lines: vec![
            QuoteLineForm { kind: QuoteLineKind::Labour, item_id: Some(labor), description: "Migrate the file server".into(), quantity: "6".into(), unit_price: String::new(), taxable: false },
            QuoteLineForm { kind: QuoteLineKind::Custom, item_id: None, description: "NAS".into(), quantity: "1".into(), unit_price: "900".into(), taxable: true },
        ],
    };
    f.d.save_quote(&form, None, NOW).unwrap()
}

#[test]
fn an_accepted_quote_becomes_a_project_billed_through_the_project_only() {
    let mut f = setup();
    let q = quote_for_project(&mut f);
    assert!(f.d.quote_to_project(q, &[], ProjectBilling::FixedFee, None, NOW).is_err(), "a draft cannot");
    f.d.mark_quote_sent(q, None, NOW).unwrap();
    f.d.record_quote_answer(q, true, "Pat", "", None, NOW).unwrap();
    assert!(f.d.projects(Some(f.acme), false).unwrap().is_empty(), "accepting made no project");
    assert!(f.d.quote_to_project(q, &[], ProjectBilling::NotBilled, None, NOW).is_err());
    let p = f.d.quote_to_project(q, &[], ProjectBilling::FixedFee, None, NOW).unwrap();
    let pr = f.d.project(p).unwrap();
    assert_eq!((pr.name.as_str(), pr.billing, pr.quote_id, pr.phases[0].name.as_str()), ("Server migration", ProjectBilling::FixedFee, Some(q), "Delivery"));
    // 6 h at $125 = $750 plus the NAS $900 (no tax region here) = $1,650.00 as the fee.
    assert_eq!(pr.phases[0].milestone, 75_000 + 90_000);
    assert_eq!(pr.phases[0].tasks.iter().map(|t| (t.title.as_str(), t.estimate_min)).collect::<Vec<_>>(), vec![("Migrate the file server", 360), ("Deliver 1 \u{d7} NAS", 0)]);
    assert_eq!(f.d.quote(q).unwrap().project_id, Some(p));
    assert!(f.d.quote_to_project(q, &[], ProjectBilling::FixedFee, None, NOW).unwrap_err().contains("already"));
    // Its lines went into the project: no invoice for them (no double billing).
    assert!(f.d.quote_to_invoice(q, &[], NOW).unwrap_err().contains("already used"));
    assert!(f.d.quote(q).unwrap().uses.iter().all(|u| u.target == QuoteTarget::Project && u.target_id == p));
    // The milestone is invoiced through the project when the phase is complete; that is what was billed.
    let ph = pr.phases[0].id;
    f.d.save_phase(p, &ProjectPhase { id: ph, name: "Delivery".into(), milestone: pr.phases[0].milestone, completed: true, ..Default::default() }).unwrap();
    f.d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
    let inv = f.d.invoice_milestone(ph, NOW).unwrap();
    assert_eq!(f.d.quote_quoted_billed(q).unwrap(), (165_000, 0), "a draft is not billed yet");
    f.d.finalize_invoice(inv, NOW).unwrap();
    assert_eq!(f.d.quote_quoted_billed(q).unwrap(), (165_000, 165_000));
}

#[test]
fn a_project_can_take_chosen_lines_on_time_and_materials_and_the_rest_is_invoiced() {
    let mut f = setup();
    let q = quote_for_project(&mut f);
    f.d.mark_quote_sent(q, None, NOW).unwrap();
    f.d.record_quote_answer(q, true, "Pat", "", None, NOW).unwrap();
    let lines = f.d.quote(q).unwrap().newest().lines.clone();
    let labour = lines[0].id;
    let nas = lines[1].id;
    let p = f.d.quote_to_project(q, &[labour], ProjectBilling::TimeAndMaterials, None, NOW).unwrap();
    let pr = f.d.project(p).unwrap();
    assert_eq!((pr.billing, pr.phases[0].milestone, pr.phases[0].tasks.len(), pr.phases[0].tasks[0].estimate_min), (ProjectBilling::TimeAndMaterials, 0, 1, 360));
    assert!(f.d.quote_to_invoice(q, &[labour], NOW).unwrap_err().contains("already used by the quote's project"));
    let inv = f.d.quote_to_invoice(q, &[nas], NOW).unwrap();
    assert_eq!(f.d.invoice(inv).unwrap().lines.len(), 1);
    // Undone while untouched (planned, nothing started); then the labour is free for an invoice.
    assert!(f.d.conversion_untouched(QuoteTarget::Project, p));
    f.d.undo_quote_conversion(q, QuoteTarget::Project, p).unwrap();
    assert!(f.d.project(p).is_err());
    assert_eq!(f.d.quote(q).unwrap().project_id, None);
    f.d.quote_to_invoice(q, &[labour], NOW).unwrap();
}

#[test]
fn a_started_project_from_a_quote_stays() {
    let mut f = setup();
    let q = quote_for_project(&mut f);
    f.d.mark_quote_sent(q, None, NOW).unwrap();
    f.d.record_quote_answer(q, true, "Pat", "", None, NOW).unwrap();
    let p = f.d.quote_to_project(q, &[], ProjectBilling::TimeAndMaterials, None, NOW).unwrap();
    let t = f.d.project(p).unwrap().phases[0].tasks[0].id;
    f.d.set_task_status(t, TaskStatus::Doing).unwrap();
    assert!(!f.d.conversion_untouched(QuoteTarget::Project, p));
    assert!(f.d.undo_quote_conversion(q, QuoteTarget::Project, p).unwrap_err().contains("stays"));
    assert!(f.d.conn.execute("DELETE FROM projects WHERE id=?1", [p]).is_err(), "the table refuses too");
    assert_eq!(f.d.quote(q).unwrap().project_id, Some(p));
}

#[test]
fn layout48_file_gets_projects_and_the_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..47] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=48;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout48-backup").exists());
    let role = |id: Id| d.roles().unwrap().into_iter().find(|r| r.id == id).unwrap().permissions;
    assert!(role(2).contains(&"projects.delete".to_string()));
    assert!(role(3).contains(&"projects.edit".to_string()) && !role(3).contains(&"projects.create".to_string()));
    assert!(role(4).contains(&"projects.view".to_string()) && !role(4).contains(&"projects.edit".to_string()));
    assert!(d.projects(None, true).unwrap().is_empty());
}
