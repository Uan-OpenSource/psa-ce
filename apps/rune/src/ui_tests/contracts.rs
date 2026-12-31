//! Contracts, as avery: a contract added with its line and product, a line's rate changed and
//! cancelled or saved, saved as a template, ended, and a new one made from that template.

use super::Ui;
use super::shared::choose;

/// (id, start, end) of the contracts with this name.
fn contract(ui: &Ui, name: &str) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT id, start_on, end_on FROM contracts WHERE name = '{name}'"))
}

/// (service, rate in cents, quantity) of each line of a contract that is not removed.
fn contract_lines(ui: &Ui, id: &str) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT service_id, rate, quantity FROM contract_lines WHERE contract_id = {id} AND removed = 0 ORDER BY id"))
}

#[test]
fn a_contract_is_added_edited_saved_as_a_template_ended_and_made_from_one() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Contracts");

    ui.click("new-contract");
    ui.retype("ct-name", "check plan");
    ui.retype("ct-start", "2026-01-01");
    choose(&mut ui, "pick-ct-service-0", 0);
    ui.click("ct-add-product");
    choose(&mut ui, "pick-ct-product-0", 0);
    ui.click("ct-save");
    let made = contract(&ui, "check plan");
    let id = made.first().and_then(|m| m.first().cloned()).unwrap_or_default();
    let lines = contract_lines(&ui, &id);
    ui.check("Add contract adds it with its line", made.len() == 1 && made[0][1..] == ["2026-01-01", "null"] && lines.len() == 1, &made);
    let products = ui.rows(&format!("SELECT quantity, price FROM contract_products WHERE contract_id = {id}"));
    ui.check("and its product at the offered price", products.len() == 1 && products[0][1].parse::<i64>().is_ok_and(|p| p > 0), &products);

    let was = contract_lines(&ui, &id);
    ui.click("ct-edit");
    ui.retype("ct-rate-0", "77.00");
    ui.click("ct-cancel");
    let now = contract_lines(&ui, &id);
    ui.check("Cancel leaves the contract as it was", now == was, &now);

    ui.click("ct-edit");
    ui.retype("ct-rate-0", "99.00");
    ui.command('s');
    let now = contract_lines(&ui, &id);
    ui.check("Ctrl+S saves the new rate", now.first().map(|l| l[1].as_str()) == Some("9900"), &now);

    ui.retype("ct-template-name", "check template");
    ui.click("ct-save-template");
    let templates = ui.one("SELECT count(*) FROM contract_templates WHERE name = 'check template'").unwrap_or_default();
    ui.check("Save as template keeps the lines", templates == "1", &templates);

    ui.retype("ct-end-on", "2027-03-31");
    ui.click("ct-end-contract");
    let now = contract(&ui, "check plan");
    ui.check("End contract sets its last day", now.first().and_then(|c| c.get(2)).map(String::as_str) == Some("2027-03-31"), &now);

    ui.click("new-contract");
    ui.click("pick-ct-template");
    let names = super::shared::column(&ui, "SELECT name FROM contract_templates WHERE retired = 0 ORDER BY name COLLATE NOCASE");
    let at = names.iter().position(|n| n == "check template").unwrap_or(0);
    ui.click(&format!("opt-{at}"));
    ui.retype("ct-start", "2027-01-01");
    ui.click("ct-save");
    let copy = contract(&ui, "check template");
    let rates: Vec<String> = copy.first().map(|c| contract_lines(&ui, &c[0]).iter().map(|l| l[1].clone()).collect()).unwrap_or_default();
    ui.check("a template fills the name and the lines", copy.len() == 1 && rates == ["9900"], &copy);

    // Its rate card: the node contract's first node type, opened to be read.
    let node = ui.one("SELECT c.id FROM contracts c JOIN contract_lines l ON l.contract_id = c.id WHERE c.name = 'Managed nodes'").unwrap_or_default();
    ui.click("nav-Invoices");
    ui.click("nav-Contracts");
    ui.click(&format!("contract-{node}"));
    ui.click("ct-edit");
    ui.finish();
}
