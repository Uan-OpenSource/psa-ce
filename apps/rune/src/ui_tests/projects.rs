//! The Projects screen: a project from its client's page, a task's status and its ticket, phases
//! completed and invoiced, the project saved, and a new project built from scratch, from a template
//! and from a finished one. Each part is its own test, as the sign-in changes between them.

use super::Ui;
use super::shared::{choose, client_names, column, has, log_time, last_entry, same};
use rune::Key;

/// (id, client, status, description) of a project.
fn project(ui: &Ui, name: &str) -> Option<Vec<String>> {
    ui.rows(&format!("SELECT p.id, c.name, p.status, p.description FROM projects p JOIN clients c ON c.id = p.client_id WHERE p.name = '{name}'")).into_iter().next()
}

fn task(ui: &Ui, title: &str, what: &str) -> Option<String> {
    ui.one(&format!("SELECT {what} FROM project_tasks WHERE title = '{title}'"))
}

/// (phase, completed, invoiced) of each phase of a project, in order.
fn phases(ui: &Ui, name: &str) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT f.name, f.completed, f.invoice_id IS NOT NULL FROM project_phases f JOIN projects p ON p.id = f.project_id WHERE p.name = '{name}' ORDER BY f.position"))
}

fn tasks(ui: &Ui, name: &str) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT t.title FROM project_tasks t JOIN project_phases f ON f.id = t.phase_id JOIN projects p ON p.id = f.project_id WHERE p.name = '{name}' ORDER BY t.id"))
}

#[test]
fn a_project_opens_from_its_client_a_task_is_worked_and_a_phase_completed() {
    let mut ui = Ui::start("robin");
    ui.click("nav-Clients");
    ui.retype("client-search", "brightline");
    ui.click_button("Open project Office move");

    let patch = task(&ui, "Patch and label the panel", "id").unwrap_or_default();
    ui.click(&format!("pick-task-status-{patch}"));
    ui.click("opt-1");
    let status = task(&ui, "Patch and label the panel", "status");
    ui.check("a project opens from its client's page, and a task's status is set", status.as_deref() == Some("doing"), &status);

    ui.click(&format!("work-{patch}"));
    let ticket = task(&ui, "Patch and label the panel", "ticket_id");
    ui.check("Work as ticket opens one for the task", ticket.is_some(), &ticket);
    ui.click(&format!("ticket-{patch}"));
    log_time(&mut ui, "14");
    let got = last_entry(&ui);
    ui.check("the task's ticket opens from the project", got.first() == ticket.as_ref() && got.get(1).map(String::as_str) == Some("840"), format!("ticket {:?}, wanted {ticket:?}, {:?} s", got.first(), got.get(1)));
    ui.click("back");

    ui.click_button("Mark Cabling complete");
    let now = phases(&ui, "Office move");
    ui.check("back at the project, Mark complete completes the phase", has(&now, &["Cabling", "1", "0"]), &now);
    ui.retype("ph-description", "changed by the check");
    ui.click("ph-save");
    let now = project(&ui, "Office move");
    ui.check("Save project saves a change", now.as_ref().and_then(|p| p.get(3)).map(String::as_str) == Some("changed by the check"), &now);
    ui.finish();
}

#[test]
fn a_milestone_is_invoiced_a_template_saved_and_a_project_built() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Projects");
    ui.click_button("Office move");
    ui.click("invoice");
    let now = phases(&ui, "Office move");
    ui.check("Invoice milestone makes the invoice", has(&now, &["Planning", "0", "1"]), &now);

    ui.click("tp-name");
    ui.type_text("window template");
    ui.press(Key::Enter);
    let made = column(&ui, "SELECT name FROM project_templates ORDER BY id");
    ui.check("Save as template keeps one", made.iter().any(|m| m == "window template"), &made);

    ui.click("new-project");
    choose(&mut ui, "pick-ph-client", 0);
    ui.click("ph-name");
    ui.type_text("window project");
    ui.press(Key::Enter);
    let first = client_names(&ui).into_iter().next().unwrap_or_default();
    let got = project(&ui, "window project");
    ui.check("New project adds it for the chosen client", got.as_ref().is_some_and(|g| g[1] == first && g[2] == "planned"), format!("{got:?}"));

    ui.click("np-name");
    ui.type_text("window phase");
    ui.press(Key::Enter);
    let now = phases(&ui, "window project");
    ui.check("Add phase adds one", same(&now, &[&["window phase", "0", "0"]]), &now);

    ui.click("add-task");
    ui.type_text("window task");
    ui.press(Key::Enter);
    let now = tasks(&ui, "window project");
    ui.check("Add task adds one", same(&now, &[&["window task"]]), &now);

    ui.click_button("Change window task");
    ui.retype("tk-title", "task changed");
    ui.press(Key::Enter);
    let now = tasks(&ui, "window project");
    ui.check("a task is changed, not added again", same(&now, &[&["task changed"]]), &now);

    ui.click_button("Change task changed");
    ui.click("tk-remove");
    let now = tasks(&ui, "window project");
    ui.check("Remove task removes it", now.is_empty(), &now);

    ui.click("remove-phase");
    let now = phases(&ui, "window project");
    ui.check("Remove phase removes it", now.is_empty(), &now);

    ui.click("from-template");
    ui.click("pt-name");
    ui.type_text("from the template");
    ui.click("pt-make");
    let got = project(&ui, "from the template");
    let made = phases(&ui, "from the template");
    ui.check("From template makes a project with its phases", got.is_some() && made.len() == 3, format!("{got:?} {made:?}"));

    let owner = project(&ui, "Firewall replacement").and_then(|p| p.get(1).cloned()).unwrap_or_default();
    let names = client_names(&ui);
    let index = names.iter().position(|n| *n == owner).map_or(0, |i| i + 1);
    choose(&mut ui, "pick-projects-client", index);
    ui.click("done-too");
    ui.click_button("Firewall replacement");
    ui.retype("ph-description", "a finished one");
    ui.click("ph-save");
    let got = project(&ui, "Firewall replacement");
    ui.check("the client filter and Done too list a finished project", got.as_ref().and_then(|p| p.get(3)).map(String::as_str) == Some("a finished one"), &got);
    ui.finish();
}
