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
