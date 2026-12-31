//! The client page, as avery: change the billing schedule, tax, terms and billing email, save the
//! recurring invoice plan, record a usage count, add, change and remove a recurring ticket, and go
//! to the client's assets.

use super::Ui;
use rune::Key;

/// Opens a drop-down and picks the row with these words.
fn option(ui: &mut Ui, pick: &str, words: &str) {
    ui.click(pick);
    let row = ui.keys("opt-").into_iter().find(|k| ui.element(k).is_some_and(|e| e.accessible_name.as_deref() == Some(words)));
    match row {
        Some(k) => ui.click(&k),
        None => panic!("{pick} has no {words}"),
    }
}

/// Searches for the client and opens it.
fn client(ui: &mut Ui, id: &str) {
    let name = ui.one(&format!("SELECT name FROM clients WHERE id = {id}")).expect("a client");
    ui.retype("client-search", &name);
    ui.click(&format!("client-{id}"));
}

#[test]
fn billing_terms_and_the_recurring_plan() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Clients");
    let id = ui.one("SELECT id FROM clients ORDER BY name LIMIT 1").expect("a client");
    client(&mut ui, &id);

    ui.click("edit-billing");
    option(&mut ui, "pick-cb-frequency", "Quarterly");
    ui.retype("cb-day", "15");
    ui.click("cb-preview");
    let shown = ui.element("preview").and_then(|e| e.text).unwrap_or_default();
    ui.check("the preview follows the form", shown.contains("15"), shown);
    option(&mut ui, "pick-cb-region", "No tax");
    option(&mut ui, "pick-cb-terms", "Net 15");
    ui.retype("cb-email", "not an address");
    ui.click("cb-save");
    ui.check("a bad billing email is refused", ui.refused() && ui.has("billing-form"), "");
    ui.retype("cb-email", "books@example.com");
    ui.click("cb-save");
    ui.expect(
        "the billing is saved",
        &format!("SELECT billing_frequency, billing_day, COALESCE(c.tax_region_id, 'none'), t.terms_days, t.billing_email FROM clients c JOIN client_terms t ON t.client_id = c.id WHERE c.id = {id}"),
        &[&["quarterly", "15", "none", "15", "books@example.com"]],
    );
    ui.check("the form closes", !ui.has("billing-form"), "");

    ui.click("edit-plan");
    ui.click("rp-on");
    ui.retype("rp-start", "2027-03-01");
    ui.retype("rp-email", "books@example.com");
    ui.retype("rp-top-up", "lots");
    ui.click("rp-save");
    ui.check("hours that are not a number are refused", ui.refused() && ui.has("plan-form"), "");
    ui.retype("rp-top-up", "1.5");
    ui.click("rp-save");
    ui.expect(
        "the plan is saved",
        &format!("SELECT enabled, start_on, email_to, prepaid_top_up_minutes FROM recurring_plans WHERE client_id = {id}"),
        &[&["1", "2027-03-01", "books@example.com", "90"]],
    );
    ui.finish();
}

#[test]
fn counts_recurring_tickets_and_assets() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Clients");
    let line = ui
        .rows("SELECT u.contract_line_id, c.client_id FROM usage_counts u JOIN contract_lines l ON l.id = u.contract_line_id JOIN contracts c ON c.id = l.contract_id ORDER BY 1 LIMIT 1")
        .into_iter()
        .next();
    if let Some(line) = line {
        let (line, id) = (line[0].clone(), line[1].clone());
        client(&mut ui, &id);
        ui.click(&format!("count-{line}"));
        ui.retype("uc-units", "many");
        ui.click("uc-save");
        ui.check("a count that is not a number is refused", ui.refused() && ui.has("count-form"), "");
        ui.retype("uc-units", "37");
        ui.retype("uc-note", "Counted in the portal");
        ui.click("uc-save");
        ui.expect("the count is recorded", &format!("SELECT units, note FROM usage_counts WHERE contract_line_id = {line} ORDER BY id DESC LIMIT 1"), &[&["37", "Counted in the portal"]]);
    } else {
        ui.check("the sample data has a line billed by usage", false, "");
    }

    let id = ui.one("SELECT client_id FROM assets ORDER BY client_id LIMIT 1").expect("an asset");
    client(&mut ui, &id);
    ui.click("new-recurring");
    ui.click("rt-save");
    ui.check("a title is asked for", ui.refused() && ui.has("recurring-form"), "");
    ui.retype("rt-title", "Check the backups");
    option(&mut ui, "pick-rt-repeat", "Every week");
    option(&mut ui, "pick-rt-day", "Friday");
    ui.click("rt-save");
    let made = format!("SELECT title, repeat, day, enabled, deleted FROM recurring_tickets WHERE client_id = {id} AND title LIKE 'Check the%'");
    ui.expect("the recurring ticket is added", &made, &[&["Check the backups", "weekly", "5", "1", "0"]]);

    let row = ui.one("SELECT id FROM recurring_tickets WHERE title = 'Check the backups'").expect("the new one");
    ui.click(&format!("edit-recurring-{row}"));
    ui.retype("rt-title", "Check the backup logs");
    ui.click("rt-enabled");
    ui.click("rt-save");
    ui.expect("it is changed", &made, &[&["Check the backup logs", "weekly", "5", "0", "0"]]);
    ui.click(&format!("edit-recurring-{row}"));
    ui.click("rt-remove");
    ui.expect("one press does not remove it", &made, &[&["Check the backup logs", "weekly", "5", "0", "0"]]);
    ui.click("rt-remove");
    ui.expect("the second does", &made, &[&["Check the backup logs", "weekly", "5", "0", "1"]]);

    let asset = ui.one(&format!("SELECT id FROM assets WHERE client_id = {id} AND retired = 0 ORDER BY name LIMIT 1")).expect("an asset");
    ui.click(&format!("client-asset-{asset}"));
    ui.check("the asset opens on the Assets screen", ui.has("asset-shown"), "");

    ui.click("nav-Clients");
    client(&mut ui, &id);
    ui.click("client-add-asset");
    ui.check("the new asset form is open", ui.has("af-name"), "");
    ui.retype("af-name", "Spare laptop");
    ui.press(Key::Enter);
    ui.expect("the asset is this client's", "SELECT client_id FROM assets WHERE name = 'Spare laptop'", &[&[&id]]);
    ui.finish();
}
