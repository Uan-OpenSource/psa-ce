//! What another computer changes shows on the screen that is open, without dropping what is being
//! typed. The notice itself comes from the team server (`team`); here the data is changed under
//! the app and it is told so.

use super::Ui;

fn someone_else_changed(ui: &mut Ui) {
    crate::team::refresh(&mut ui.rt.state);
    ui.settle();
}

fn typed(ui: &Ui, key: &str) -> String {
    ui.element(key).and_then(|e| e.text).unwrap_or_default()
}

#[test]
fn open_screens_read_again() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Clients");
    let id = ui.one("SELECT id FROM clients ORDER BY name LIMIT 1").expect("a client");
    ui.click(&format!("client-{id}"));
    ui.click("edit-billing");
    ui.retype("cb-email", "typed@example.com");
    ui.write_data(&format!("UPDATE clients SET name = 'Aaaa Renamed' WHERE id = {id}"));
    someone_else_changed(&mut ui);
    ui.check("the client list shows the new name", ui.shows("Aaaa Renamed"), "");
    ui.check("the billing form keeps what was typed", typed(&ui, "cb-email") == "typed@example.com", typed(&ui, "cb-email"));

    ui.click("nav-Assets");
    let first = super::shared::first_key(&ui, "open-asset-");
    let asset = first.trim_start_matches("open-asset-").to_string();
    ui.write_data(&format!("UPDATE assets SET name = 'AA-CHANGED' WHERE id = {asset}"));
    someone_else_changed(&mut ui);
    ui.check("the asset list shows the new name", ui.shows("AA-CHANGED"), "");
    ui.finish();
}

#[test]
fn a_draft_being_typed_is_kept() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Quotes");
    let quote = ui.one("SELECT id FROM quotes ORDER BY id LIMIT 1");
    ui.check("there is a sample quote", quote.is_some(), "");
    let row = super::shared::first_key(&ui, "quote-");
    ui.click("new-quote");
    ui.retype("qt-title", "Half typed");
    someone_else_changed(&mut ui);
    ui.check("a new quote being typed stays", typed(&ui, "qt-title") == "Half typed", typed(&ui, "qt-title"));

    ui.click(&row);
    if ui.has("qt-title") {
        ui.retype("qt-title", "Changed but not saved");
        someone_else_changed(&mut ui);
        ui.check("a saved draft's unsaved change stays", typed(&ui, "qt-title") == "Changed but not saved", typed(&ui, "qt-title"));
    }

    ui.click("nav-Projects");
    ui.click("new-project");
    ui.retype("ph-name", "Half a project");
    someone_else_changed(&mut ui);
    ui.check("a new project being typed stays", typed(&ui, "ph-name") == "Half a project", typed(&ui, "ph-name"));
    ui.finish();
}

#[test]
fn a_payment_being_typed_is_kept() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Invoices");
    ui.click("figure-open");
    let row = super::shared::first_key(&ui, "invoice-");
    ui.click(&row);
    ui.retype("pay-amount", "1.23");
    ui.retype("pay-on", "2026-01-15");
    someone_else_changed(&mut ui);
    ui.check("the amount typed stays", typed(&ui, "pay-amount") == "1.23", typed(&ui, "pay-amount"));
    ui.check("the date typed stays", typed(&ui, "pay-on") == "2026-01-15", typed(&ui, "pay-on"));
    ui.finish();
}

/// The box that has the cursor keeps it through a refresh, so what is typed next lands there.
#[test]
fn the_cursor_stays_in_the_box_through_a_refresh() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Invoices");
    ui.click("figure-open");
    let row = super::shared::first_key(&ui, "invoice-");
    ui.click(&row);
    ui.click("pay-amount");
    ui.command('a');
    for round in 0..3 {
        someone_else_changed(&mut ui);
        let focus = ui.element("pay-amount").map(|e| e.focused);
        ui.check("the amount box still has the cursor", focus == Some(true), format!("refresh {round}: {focus:?}"));
    }
    ui.type_text("1.23");
    ui.check("what is typed next lands in it", typed(&ui, "pay-amount") == "1.23", typed(&ui, "pay-amount"));
    ui.finish();
}

/// Words that change under the cursor are shown, and the cursor stays.
#[test]
fn a_box_changed_elsewhere_keeps_the_cursor() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Projects");
    let id = ui.keys("project-").iter().find_map(|k| k.strip_prefix("project-")?.parse::<i64>().ok()).expect("a project");
    ui.click(&format!("project-{id}"));
    ui.click("ph-name");
    ui.write_data(&format!("UPDATE projects SET name = 'Renamed elsewhere' WHERE id = {id}"));
    someone_else_changed(&mut ui);
    ui.check("the new name is shown", typed(&ui, "ph-name") == "Renamed elsewhere", typed(&ui, "ph-name"));
    ui.check("the box still has the cursor", ui.element("ph-name").is_some_and(|e| e.focused), "");
    ui.finish();
}

/// The same for every box on every screen that reads again on a refresh, on the screen as it
/// opens and with its first row chosen.
#[test]
fn every_box_keeps_the_cursor_through_a_refresh() {
    let mut ui = Ui::start("avery");
    let mut lost = Vec::new();
    let mut tried = 0;
    let screens = ["Dashboard", "Queue", "Schedule", "Clients", "Assets", "Projects", "Timesheets", "Invoices", "Contracts", "Quotes", "Money owed", "Accounting", "Reports"];
    let rows = ["ticket-", "client-", "open-asset-", "project-", "invoice-", "contract-", "quote-", "owed-"];
    for screen in screens {
        ui.click(&format!("nav-{screen}"));
        for pass in 0..2 {
            if pass == 1 {
                let row = rows.iter().find_map(|prefix| ui.keys("").into_iter().find(|k| k.strip_prefix(prefix).is_some_and(|n| n.parse::<i64>().is_ok())));
                let Some(row) = row else { break };
                ui.click(&row);
            }
            let boxes: Vec<String> = ui.boxes();
            for key in boxes {
                if !ui.has(&key) {
                    continue;
                }
                ui.click(&key);
                if ui.element(&key).is_none_or(|e| !e.focused) {
                    continue;
                }
                tried += 1;
                someone_else_changed(&mut ui);
                if ui.element(&key).is_some_and(|e| !e.focused) {
                    lost.push(format!("{screen}: {key}"));
                }
                ui.press(rune::Key::Escape);
            }
        }
    }
    ui.check("some boxes were tried", tried > 20, tried);
    ui.check("none loses the cursor", lost.is_empty(), format!("{lost:?}"));
    ui.finish();
}

/// And for the forms that a button opens.
#[test]
fn every_box_in_an_opened_form_keeps_the_cursor() {
    let mut ui = Ui::start("avery");
    let mut lost = Vec::new();
    let mut tried = 0;
    let forms: [(&str, &str, &[&str]); 7] = [
        ("Clients", "client-", &["edit-client", "edit-notes", "edit-billing", "edit-plan", "new-contact", "new-recurring", "sell-hours", "set-due", "log-interaction"]),
        ("Clients", "", &["new-client"]),
        ("Assets", "open-asset-", &["edit-asset", "add-asset"]),
        ("Projects", "project-", &["add-task", "new-project"]),
        ("Contracts", "contract-", &["ct-edit", "new-contract"]),
        ("Quotes", "quote-", &["qt-new-version", "new-quote"]),
        ("Queue", "ticket-", &["log-billable", "add-charge", "add-checklist", "add-update", "use-timer", "log-interaction"]),
    ];
    for (screen, prefix, openers) in forms {
        for opener in openers {
            ui.click(&format!("nav-{screen}"));
            // A form left half open asks before it is dropped.
            if ui.has("leave-drop") {
                ui.click("leave-drop");
            }
            if let Some(id) = (!prefix.is_empty()).then(|| ui.keys(prefix).iter().find_map(|k| k.strip_prefix(prefix)?.parse::<i64>().ok())).flatten() {
                ui.click(&format!("{prefix}{id}"));
            }
            if ui.has(opener) {
                ui.click(opener);
            }
            for key in ui.boxes() {
                if !ui.has(&key) {
                    continue;
                }
                if !ui.try_click(&key) {
                    continue;
                }
                if ui.element(&key).is_none_or(|e| !e.focused) {
                    continue;
                }
                tried += 1;
                someone_else_changed(&mut ui);
                if ui.element(&key).is_some_and(|e| !e.focused) {
                    lost.push(format!("{screen} {opener}: {key}"));
                }
            }
        }
    }
    ui.check("some boxes were tried", tried > 40, tried);
    ui.check("none loses the cursor", lost.is_empty(), format!("{lost:?}"));
    ui.finish();
}

/// A refresh asks, then Edit is pressed before the answer is in.
#[test]
fn edit_pressed_while_a_refresh_is_under_way_stays_open() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Contracts");
    crate::team::refresh(&mut ui.rt.state);
    ui.click("ct-edit");
    ui.check("the contract is still being changed", ui.has("ct-cancel"), "");
    ui.finish();
}

#[test]
fn a_reason_or_an_interaction_being_typed_is_kept() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Dashboard");
    let entry = ui.one("SELECT id FROM time_entries WHERE ended_at IS NULL AND tech_id = (SELECT id FROM techs WHERE username = 'skyler')").expect("a timer");
    ui.click(&format!("stop-{entry}"));
    ui.retype("stop-why", "Half a reason");
    someone_else_changed(&mut ui);
    ui.check("the reason for stopping a timer stays", typed(&ui, "stop-why") == "Half a reason", typed(&ui, "stop-why"));

    ui.click("nav-Clients");
    ui.click("log-interaction");
    ui.retype("li-subject", "Half a subject");
    someone_else_changed(&mut ui);
    ui.check("an interaction being logged stays", typed(&ui, "li-subject") == "Half a subject", typed(&ui, "li-subject"));
    ui.finish();
}

#[test]
fn an_emptied_email_box_stays_empty_through_a_refresh() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Invoices");
    ui.click("figure-open");
    ui.check("a contact's address is offered", !typed(&ui, "to-invoice").is_empty(), "");
    ui.retype("to-invoice", "");
    ui.press(rune::Key::Backspace);
    someone_else_changed(&mut ui);
    let now = typed(&ui, "to-invoice");
    ui.check("a refresh does not put it back", now.is_empty() || now == "name@example.com", &now);
    ui.click("email-invoice");
    let said = ui.rt.state.error.clone().unwrap_or_default();
    ui.check("so nothing is sent to an address that was removed", said.starts_with("Type the email address"), &said);
    ui.finish();
}
