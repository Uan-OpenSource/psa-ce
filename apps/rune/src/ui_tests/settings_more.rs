//! Settings: business hours, SLA policies, work types, canned responses, checklists, time rules,
//! surveys, automations, cost rates, services, charge items, contract templates, document
//! templates, tax, invoice numbers, reminders, credits and node types.

use super::Ui;
use rune::Key;

fn page(name: &str) -> Ui {
    let mut ui = Ui::start("avery");
    ui.settings(name);
    ui
}

#[test]
fn calendar() {
    let mut ui = page("business hours");
    ui.click("copy-calendar");
    ui.retype("calendar-name", "check hours");
    ui.click("save-calendar");
    let got = ui.rows("SELECT week FROM calendars WHERE name = 'check hours'");
    ui.check("Add calendar stores a new calendar", got.len() == 1, &got);
    ui.click("day-0"); // Monday shut
    ui.click("save-calendar");
    let got = ui.rows("SELECT week FROM calendars WHERE name = 'check hours'");
    ui.check("Save calendar stores a day shut", got[0][0].starts_with(';'), &got);
    ui.retype("holiday-date", "2027-03-01");
    ui.click("add-holiday");
    ui.click("save-calendar");
    let got = ui.rows("SELECT holidays FROM calendars WHERE name = 'check hours'");
    ui.check("and a holiday that was added", got[0][0].contains("2027-03-01"), &got);
    ui.change("Retire calendar retires it", "retire-calendar", "SELECT retired FROM calendars WHERE name = 'check hours'", &[&["1"]]);
    ui.finish();
}

#[test]
fn policy() {
    let mut ui = page("sla policies");
    let pause = "SELECT pauses_sla FROM ticket_statuses WHERE builtin = 1 AND name = 'Open'";
    let was = ui.one(pause);
    ui.click_named("checkbox", "Pause in Open");
    let now = ui.one(pause);
    ui.check("a tick to pause the clock saves at once", now != was, (&was, &now));
    let priority = ui.one("SELECT name FROM ticket_priorities WHERE id = 4").expect("priority 4");
    let response = ui.key_named("textbox", &format!("{priority} response"));
    ui.retype(&response, "2h");
    ui.change("Save policy stores a target", "save-policy", "SELECT response_min FROM sla_targets WHERE policy_id = 1 AND priority_id = 4", &[&["120"]]);
    let default = "SELECT value FROM settings WHERE key = 'default_sla_policy'";
    let had = ui.one(default);
    ui.choose("default-policy", 1);
    let now = ui.one(default);
    ui.check("choosing the company default saves at once", now != had, (&had, &now));
    ui.click("copy-policy");
    ui.retype("policy-name", "check policy");
    ui.click("save-policy");
    let got = ui.rows("SELECT id FROM sla_policies WHERE name = 'check policy'");
    ui.check("Add policy stores a new one", got.len() == 1, &got);
    ui.change("Retire policy retires it", "retire-policy", "SELECT retired FROM sla_policies WHERE name = 'check policy'", &[&["1"]]);
    ui.finish();
}

#[test]
fn work_types() {
    let mut ui = page("work types");
    // The fifth row's, leaving the type that is renamed below.
    let retire = ui.keys("retire-work-type-")[4].clone();
    ui.change("Retire retires a work type", &retire, "SELECT count(*) FROM work_types WHERE retired = 1", &[&["1"]]);
    ui.retype("work-type-4", "paperwork");
    ui.change("Save stores a work type's new name", "save-work-type-4", "SELECT name FROM work_types WHERE id = 4", &[&["paperwork"]]);
    ui.retype("new-work-type", "travel check");
    ui.change("Add work type makes one", "add-work-type", "SELECT retired FROM work_types WHERE name = 'travel check'", &[&["0"]]);
    ui.finish();
}

#[test]
fn canned() {
    let mut ui = page("canned responses");
    ui.retype("new-canned-name", "zulu reply");
    ui.retype("new-canned-body", "we are on it");
    ui.change("Add stores a canned response", "add-canned", "SELECT body FROM canned_responses WHERE name = 'zulu reply'", &[&["we are on it"]]);
    let body = ui.keys("canned-body-")[0].clone();
    let id = body.trim_start_matches("canned-body-").to_string();
    ui.retype(&body, "a shorter text");
    ui.change("Save stores its changed text", &format!("save-canned-{id}"), "SELECT count(*) FROM canned_responses WHERE body = 'a shorter text'", &[&["1"]]);
    ui.change("Retire retires it", &format!("retire-canned-{id}"), "SELECT count(*) FROM canned_responses WHERE retired = 1", &[&["1"]]);
    ui.finish();
}

#[test]
fn checklists() {
    let mut ui = page("checklists");
    ui.click("add-checklist");
    ui.retype("checklist-name", "zulu steps");
    ui.click("checklist-items");
    ui.type_text("first step");
    ui.press(Key::Enter);
    ui.type_text("second step");
    let steps = "SELECT i.text FROM checklist_template_items i JOIN checklist_templates t ON t.id = i.template_id WHERE t.name = 'zulu steps' ORDER BY i.position";
    ui.change("Save checklist stores it with a step per line", "save-checklist", steps, &[&["first step"], &["second step"]]);
    ui.settings("checklists");
    ui.click("add-template");
    ui.retype("template-name", "zulu ticket");
    ui.retype("template-title", "a new starter");
    let first = ui.keys("template-list-")[0].clone();
    ui.click(&first);
    let linked = "SELECT t.title, count(c.checklist_id) FROM ticket_templates t LEFT JOIN ticket_template_checklists c ON c.template_id = t.id WHERE t.name = 'zulu ticket' GROUP BY t.id";
    ui.change("Save template stores a ticket template and its checklist", "save-template", linked, &[&["a new starter", "1"]]);
    ui.finish();
}

#[test]
fn time_rules() {
    let mut ui = page("time rules");
    let count = "SELECT count(*) FROM time_rules";
    let had = ui.number(count);
    ui.choose("rule-target", 1);
    ui.retype("min-time", "15");
    ui.change("Save rule stores a minimum time", "save-rule", "SELECT min_minutes FROM time_rules ORDER BY id DESC LIMIT 1", &[&["15"]]);
    let now = ui.number(count);
    ui.check("as a second rule", now == had + 1, now);
    let delete = ui.keys("delete-rule-")[0].clone();
    ui.change("Delete removes a rule", &delete, count, &[&[&had.to_string()]]);
    ui.finish();
}

#[test]
fn surveys() {
    let mut ui = page("surveys");
    ui.click("send-surveys");
    ui.retype("throttle-days", "21");
    ui.change("Save stores the survey settings", "save-surveys", "SELECT enabled, throttle_days FROM survey_settings", &[&["1", "21"]]);
    ui.finish();
}

#[test]
fn automations() {
    let mut ui = page("automations");
    let order = "SELECT id FROM automation_rules ORDER BY position, id LIMIT 1";
    let first = ui.number(order);
    ui.change("a rule's tick turns it on", &format!("rule-on-{first}"), &format!("SELECT enabled FROM automation_rules WHERE id = {first}"), &[&["1"]]);
    ui.click(&format!("down-{first}"));
    let now = ui.number(order);
    ui.check("the arrow moves a rule down", now != first, (first, now));
    ui.retype("keep-days", "120");
    ui.press(Key::Enter);
    let days = ui.number("SELECT keep_days FROM automation_settings");
    ui.check("Enter stores how long the log is kept", days == 120, days);
    let count = "SELECT count(*) FROM automation_rules";
    let had = ui.number(count);
    let delete = ui.keys("delete-rule-")[1].clone();
    ui.change("Delete removes a rule", &delete, count, &[&[&(had - 1).to_string()]]);
    ui.finish();
}

#[test]
fn automation_editor() {
    let mut ui = page("automations");
    ui.click("new-rule");
    ui.retype("rule-name", "zulu rule");
    ui.retype("action-value-0", "checked");
    ui.click("save-rule");
    let got = ui.rows("SELECT enabled, actions FROM automation_rules WHERE name = 'zulu rule'");
    ui.check("Save rule stores a new automation, off", got.len() == 1 && got[0][0] == "0" && got[0][1].contains("checked"), &got);
    ui.finish();
}

#[test]
fn cost_rates() {
    let mut ui = page("cost rates");
    ui.choose("rate-person", 0);
    ui.retype("rate-from", "2027-02-01");
    ui.retype("rate-cost", "61");
    ui.change("Save rate stores a cost rate from that date", "save-rate", "SELECT rate FROM tech_cost_rates WHERE from_date = '2027-02-01'", &[&["6100"]]);
    ui.finish();
}

#[test]
fn services() {
    let mut ui = page("services");
    ui.retype("new-service", "zulu service");
    ui.retype("new-service-rate", "12");
    ui.change("Add service stores it", "add-service", "SELECT rate, taxable FROM services WHERE name = 'zulu service'", &[&["1200", "1"]]);
    let id = ui.number("SELECT id FROM services WHERE name = 'Cloud backup'");
    ui.retype(&format!("rate-{id}"), "61");
    ui.click(&format!("taxable-{id}"));
    ui.change("Save stores a service's rate and tick", &format!("save-service-{id}"), "SELECT rate, taxable FROM services WHERE name = 'Cloud backup'", &[&["6100", "0"]]);
    ui.change("Retire retires a service", &format!("retire-service-{id}"), "SELECT retired FROM services WHERE name = 'Cloud backup'", &[&["1"]]);
    ui.finish();
}

#[test]
fn charge_items() {
    let mut ui = page("charge items");
    ui.retype("new-item", "zulu charge");
    ui.retype("new-item-cost", "5");
    ui.retype("new-item-price", "9");
    ui.change("Add item stores a charge item", "add-item", "SELECT cost, price, unit FROM charge_items WHERE name = 'zulu charge'", &[&["500", "900", "hour"]]);
    let id = ui.number("SELECT id FROM charge_items WHERE name = 'Contract labor'");
    ui.retype(&format!("item-price-{id}"), "130");
    ui.change("Save stores an item's price", &format!("save-item-{id}"), "SELECT price FROM charge_items WHERE name = 'Contract labor'", &[&["13000"]]);
    ui.change("Retire retires an item", &format!("retire-item-{id}"), "SELECT retired FROM charge_items WHERE name = 'Contract labor'", &[&["1"]]);
    ui.finish();
}

#[test]
fn contract_templates() {
    let mut ui = page("contract templates");
    let first = ui.one("SELECT name FROM contract_templates ORDER BY name LIMIT 1").expect("a sample template");
    if !ui.has("template-plan-name") {
        ui.click_button(&format!("Template {first}"));
    }
    ui.retype("template-plan-name", "safety net");
    ui.change("Save template stores its new name", "save-contract-template", "SELECT count(*) FROM contract_templates WHERE name = 'safety net'", &[&["1"]]);
    ui.click("new-template");
    ui.retype("template-plan-name", "zulu plan");
    ui.choose("tpl-service-0", 1);
    ui.change("Add template stores it with its line", "save-contract-template", "SELECT count(*) FROM template_lines l JOIN contract_templates t ON t.id = l.template_id WHERE t.name = 'zulu plan'", &[&["1"]]);
    ui.finish();
}

#[test]
fn doc_templates() {
    let mut ui = page("document templates");
    let kept = "SELECT content FROM doc_templates WHERE key = 'mail.invoice'";
    ui.click("tpl-mail.invoice");
    ui.retype("subject-mail.invoice", "your bill ");
    ui.click_button("Insert {client}");
    ui.click("save-template");
    let got = ui.rows(kept);
    ui.check("Save template stores an email with a placeholder put in", got.len() == 1 && got[0][0].contains("your bill {client}"), &got);
    ui.click("reset-template");
    ui.click("really-reset");
    let got = ui.rows(kept);
    ui.check("Reset to default puts the first text back", !format!("{got:?}").contains("your bill"), &got);
    let made = "SELECT key FROM doc_templates WHERE name = 'zulu notice'";
    ui.retype("new-mail", "zulu notice");
    ui.click("add-mail-button");
    let got = ui.rows(made);
    ui.check("New email template makes one", got.len() == 1, &got);
    let renamed = "SELECT name FROM doc_templates WHERE key LIKE 'mail.custom%'";
    let key = got.first().map_or_else(String::new, |r| r[0].clone());
    ui.retype(&format!("rename-{key}"), "zulu letter");
    ui.change("Rename stores an email template's new name", "rename-mail", renamed, &[&["zulu letter"]]);
    ui.change("Delete template removes it", "delete-mail", renamed, &[]);
    ui.finish();
}

#[test]
fn tax() {
    let mut ui = page("tax rates");
    ui.retype("new-region", "zulu county");
    ui.retype("new-region-rate", "5.5");
    ui.change("Add region stores a tax rate", "add-region", "SELECT rate_ppm FROM tax_regions WHERE name = 'zulu county'", &[&["55000"]]);
    let id = ui.number("SELECT id FROM tax_regions WHERE name = 'New Jersey'");
    ui.retype(&format!("region-rate-{id}"), "7");
    ui.change("Save stores a region's rate", &format!("save-region-{id}"), "SELECT rate_ppm FROM tax_regions WHERE name = 'New Jersey'", &[&["70000"]]);
    ui.change("Retire retires a region", &format!("retire-region-{id}"), "SELECT retired FROM tax_regions WHERE name = 'New Jersey'", &[&["1"]]);
    ui.finish();
}

#[test]
fn invoice_numbers() {
    let mut ui = page("invoice numbers");
    ui.retype("number-prefix-0", "bill-");
    ui.change("Save invoice numbering stores the prefix", "save-numbers-0", "SELECT prefix FROM invoice_counter", &[&["bill-"]]);
    ui.retype("number-prefix-1", "cr-");
    ui.change("Save credit note numbering stores the prefix", "save-numbers-1", "SELECT prefix FROM credit_counter", &[&["cr-"]]);
    ui.retype("days-2", "45");
    ui.change("Save quote numbering stores how long a quote is good", "save-numbers-2", "SELECT valid_days FROM quote_counter", &[&["45"]]);
    ui.finish();
}

#[test]
fn reminders() {
    let mut ui = page("payment reminders");
    ui.click("send-reminders");
    ui.retype("reminder-days", "5, 20");
    ui.change("Save reminders stores the schedule", "save-reminders", "SELECT enabled, steps FROM reminder_settings", &[&["1", "5 20"]]);
    ui.finish();
}

#[test]
fn credits() {
    let mut ui = page("credits");
    ui.retype("expire-days", "90");
    ui.change("Save credit settings stores the days", "save-credits", "SELECT value FROM settings WHERE key = 'credit_expire_days'", &[&["90"]]);
    ui.finish();
}

#[test]
fn node_types() {
    let mut ui = page("node types");
    let billable = "SELECT billable FROM asset_types WHERE name = 'Access point'";
    let was = ui.one(billable);
    let id = ui.number("SELECT id FROM asset_types WHERE name = 'Access point'");
    ui.click(&format!("billable-type-{id}"));
    let now = ui.one(billable);
    ui.check("the billable tick saves at once", now != was, (&was, &now));
    ui.retype("new-node-type", "zulu kiosk");
    ui.change("Add node type makes an asset type", "add-node-type", "SELECT retired FROM asset_types WHERE name = 'zulu kiosk'", &[&["0"]]);
    ui.retype("kind-contains", "kiosk");
    ui.change("Add rule stores a mapping", "add-rule", "SELECT source FROM node_type_rules WHERE pattern = 'kiosk'", &[&["level"]]);
    let count = "SELECT count(*) FROM node_type_rules";
    let had = ui.number(count);
    let remove = ui.keys("remove-rule-")[0].clone();
    ui.change("Remove takes a rule away", &remove, count, &[&[&(had - 1).to_string()]]);
    let default = "SELECT default_type_id FROM node_settings";
    let was = ui.one(default);
    ui.choose("default-type", 0);
    let now = ui.one(default);
    ui.check("choosing no default type saves at once", was.as_deref() != Some("null") && now.as_deref() == Some("null"), (&was, &now));
    ui.finish();
}
