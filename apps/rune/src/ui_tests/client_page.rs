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

/// A day this many from today, as the server counts days.
fn day(ui: &Ui, offset: &str) -> String {
    ui.one(&format!("SELECT date('now', 'localtime', '{offset}')")).expect("a day")
}

#[test]
fn selling_prepaid_hours() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Clients");
    let id = ui.one("SELECT id FROM clients ORDER BY name LIMIT 1").expect("a client");
    client(&mut ui, &id);
    let had = ui.number(&format!("SELECT COALESCE(SUM(minutes), 0) FROM prepaid_ledger WHERE client_id = {id}"));
    let charges = format!("SELECT c.quantity FROM charges c JOIN charge_items i ON i.id = c.item_id WHERE c.client_id = {id} AND i.category = 'prepay_hours' AND c.id > {}", ui.number("SELECT COALESCE(MAX(id), 0) FROM charges"));

    ui.click("sell-hours");
    ui.retype("ph-hours", "lots");
    ui.click("ph-save");
    ui.check("words are not hours", ui.refused() && ui.has("sell-form"), "");
    ui.retype("ph-hours", "0");
    ui.click("ph-save");
    ui.check("no hours are refused", ui.refused() && ui.has("sell-form"), "");
    ui.expect("nothing is sold yet", &charges, &[]);
    ui.retype("ph-hours", "2.5");
    ui.click("ph-save");
    ui.expect("the block is a charge for the next invoice", &charges, &[&["150"]]);
    ui.expect("and the hours are the client's", &format!("SELECT SUM(minutes) FROM prepaid_ledger WHERE client_id = {id}"), &[&[&(had + 150).to_string()]]);
    ui.check("the form closes", !ui.has("sell-form") && !ui.refused(), "");
    ui.finish();
}

#[test]
fn a_credits_expiry() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Clients");
    let credit = ui.rows("SELECT c.id, c.client_id FROM client_credits c JOIN credit_expiries x ON x.credit_id = c.id WHERE c.kind = 'credit_note' ORDER BY c.id LIMIT 1").remove(0);
    let (credit, id) = (credit[0].clone(), credit[1].clone());
    client(&mut ui, &id);
    let stored = format!("SELECT COALESCE(expires_on, 'none') FROM credit_expiries WHERE credit_id = {credit} ORDER BY id DESC LIMIT 1");
    ui.check("the sample credit says how long it has", ui.shows("Expires in 30 days"), "");

    ui.click(&format!("expiry-{credit}"));
    let had = ui.rows(&stored);
    ui.retype("ce-date", &day(&ui, "-1 day"));
    ui.click("ce-save");
    ui.check("a day in the past is refused", ui.refused() && ui.has("expiry-form") && ui.rows(&stored) == had, "");
    ui.retype("ce-date", "soon");
    ui.click("ce-save");
    ui.check("a word is not a date", ui.refused() && ui.has("expiry-form") && ui.rows(&stored) == had, "");
    let later = day(&ui, "+45 days");
    ui.retype("ce-date", &later);
    ui.click("ce-save");
    ui.expect("the date is changed", &stored, &[&[&later]]);
    ui.check("the note follows", !ui.has("expiry-form") && ui.shows("Expires in 45 days"), "");

    ui.click(&format!("clear-expiry-{credit}"));
    ui.expect("the date is cleared", &stored, &[&["none"]]);
    ui.check("with its note and its Clear button", !ui.shows("Expires in 45 days") && !ui.has(&format!("clear-expiry-{credit}")), "");

    ui.click(&format!("expiry-{credit}"));
    let today = day(&ui, "+0 days");
    ui.retype("ce-date", &today);
    ui.click("ce-save");
    ui.expect("a date is set again", &stored, &[&[&today]]);
    ui.check("today is its last day", ui.shows("Expires today (last day)"), "");
    ui.finish();
}

#[test]
fn recording_a_node_count() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Clients");
    let row = ui.rows("SELECT l.id, c.client_id FROM contract_lines l JOIN contracts c ON c.id = l.contract_id WHERE c.name = 'Managed nodes'").remove(0);
    let (line, id) = (row[0].clone(), row[1].clone());
    client(&mut ui, &id);
    let typed = format!("SELECT t.name, n.units, n.note FROM node_counts n JOIN asset_types t ON t.id = n.type_id WHERE n.contract_line_id = {line} ORDER BY n.id");

    ui.click(&format!("nodes-count-{line}"));
    ui.retype("nc-units", "5");
    ui.click("nc-save");
    ui.check("a note is asked for", ui.refused() && ui.has("node-form"), "");
    ui.retype("nc-units", "many");
    ui.retype("nc-note", "Two hosts not in Level yet");
    ui.click("nc-save");
    ui.check("a count that is not a number is refused", ui.refused() && ui.has("node-form"), "");
    ui.expect("nothing is recorded yet", &typed, &[]);
    option(&mut ui, "pick-nc-type", "Server");
    ui.retype("nc-units", "5");
    ui.click("nc-save");
    ui.expect("the count is recorded", &typed, &[&["Server", "5", "Two hosts not in Level yet"]]);
    ui.check("and listed", !ui.has("node-form") && ui.shows("Typed counts") && ui.shows("Two hosts not in Level yet"), "");
    ui.finish();
}

#[test]
fn logging_an_interaction() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Clients");
    let id = ui.one("SELECT t.client_id FROM tickets t JOIN contacts c ON c.client_id = t.client_id ORDER BY t.id DESC LIMIT 1").expect("a client with a ticket and a contact");
    client(&mut ui, &id);
    let after = ui.number("SELECT COALESCE(MAX(id), 0) FROM interactions");
    let logged = format!(
        "SELECT kind, COALESCE(direction, 'none'), subject, details, COALESCE(minutes, 'none'), contact_id IS NOT NULL, ticket_id IS NOT NULL, datetime(at, 'unixepoch', 'localtime') FROM interactions WHERE client_id = {id} AND id > {after} ORDER BY id"
    );

    ui.click("log-interaction");
    ui.click("li-save");
    ui.check("a subject is asked for", ui.refused() && ui.has("interaction-form"), "");
    ui.retype("li-subject", "Asked about a new laptop");
    ui.retype("li-minutes", "a while");
    ui.click("li-save");
    ui.check("minutes are a number", ui.refused() && ui.has("interaction-form"), "");
    ui.retype("li-minutes", "12");
    ui.retype("li-when", "yesterday");
    ui.click("li-save");
    ui.check("the time is a date and time", ui.refused() && ui.has("interaction-form"), "");
    ui.expect("nothing is logged yet", &logged, &[]);
    let yesterday = day(&ui, "-1 day");
    ui.retype("li-when", &format!("{yesterday} 14:00"));
    ui.retype("li-details", "Wants it this month.");
    option(&mut ui, "pick-li-direction", "Inbound (they contacted us)");
    ui.choose("li-contact", 1);
    ui.choose("li-ticket", 1);
    ui.click("li-save");
    let call: &[&str] = &["call", "inbound", "Asked about a new laptop", "Wants it this month.", "12", "1", "1", &format!("{yesterday} 14:00:00")];
    ui.expect("the call is logged", &logged, &[call]);
    ui.check("the form closes and the timeline has it", !ui.has("interaction-form") && !ui.keys("interaction-").is_empty(), ui.keys("interaction-"));

    ui.click("log-interaction");
    option(&mut ui, "pick-li-kind", "Note");
    ui.check("a note has no direction or minutes", !ui.has("pick-li-direction") && !ui.has("li-minutes"), "");
    ui.retype("li-subject", "Prefers mornings");
    ui.click("li-save");
    ui.expect(
        "the note is logged as it is",
        &format!("SELECT kind, COALESCE(direction, 'none'), COALESCE(minutes, 'none'), contact_id IS NOT NULL FROM interactions WHERE id > {after} AND subject = 'Prefers mornings'"),
        &[&["note", "none", "none", "0"]],
    );
    ui.finish();
}

/// Each of the four is offered only to a role the server would let through.
#[test]
fn what_each_role_is_offered() {
    let mut ui = Ui::start("avery");
    let credit = ui.rows("SELECT c.id, c.client_id FROM client_credits c JOIN credit_expiries x ON x.credit_id = c.id WHERE c.kind = 'credit_note' ORDER BY c.id LIMIT 1").remove(0);
    let (credit, credited) = (credit[0].clone(), credit[1].clone());
    let node = ui.rows("SELECT l.id, c.client_id FROM contract_lines l JOIN contracts c ON c.id = l.contract_id WHERE c.name = 'Managed nodes'").remove(0);
    let (line, noded) = (node[0].clone(), node[1].clone());
    // Sell, expiry, node count, log.
    for (who, want) in [("jamie", [true, true, true, true]), ("skyler", [true, true, true, false]), ("robin", [false, false, false, true])] {
        ui.sign_in_as(who);
        ui.click("nav-Clients");
        client(&mut ui, &credited);
        let (sell, expiry, log) = (ui.has("sell-hours"), ui.has(&format!("expiry-{credit}")), ui.has("log-interaction"));
        client(&mut ui, &noded);
        let got = [sell, expiry, ui.has(&format!("nodes-count-{line}")), log];
        ui.check(&format!("{who} is offered what their role allows"), got == want, got);
    }
    ui.finish();
}
