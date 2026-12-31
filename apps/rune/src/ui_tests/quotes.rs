//! Quotes: a quote added, changed, sent, versioned, answered and turned into other things.

use super::Ui;

/// Avery, an administrator, on the Quotes screen.
fn quotes() -> Ui {
    let mut ui = Ui::start("avery");
    ui.click("nav-Quotes");
    assert!(ui.shows("New quote") && ui.rt.state.quotes.loaded, "the Quotes screen did not open");
    ui
}

fn quote(ui: &Ui, title: &str) -> Option<String> {
    ui.one(&format!("SELECT id FROM quotes WHERE title = '{title}'"))
}

/// (version, state) of each version.
fn versions(ui: &Ui, id: &str) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT version, state FROM quote_versions WHERE quote_id = {id} ORDER BY version"))
}

/// (kind, unit price in cents, quantity) of each line of the newest version.
fn lines(ui: &Ui, id: &str) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT l.kind, l.unit_price, l.quantity FROM quote_lines l JOIN quote_versions v ON v.id = l.version_id WHERE v.quote_id = {id} AND v.version = (SELECT max(version) FROM quote_versions WHERE quote_id = {id}) ORDER BY l.position"))
}

/// Types a new quote with the first catalog item on its one line, and adds it.
fn add(ui: &mut Ui, title: &str) {
    ui.click("new-quote");
    ui.type_text(title);
    ui.click("pick-qt-item-0");
    ui.click("opt-0");
    ui.click("qt-save");
}

fn answer(ui: &mut Ui, person: &str, button: &str) {
    ui.click("qt-mark-sent");
    ui.retype("qt-person", person);
    ui.click(button);
}

#[test]
fn a_quote_is_added_sent_accepted_and_made_into_an_invoice_and_a_project() {
    let mut ui = quotes();
    add(&mut ui, "check quote");
    let made = quote(&ui, "check quote");
    let added = made.as_deref().map(|id| lines(&ui, id)).unwrap_or_default();
    ui.check("Add quote adds it with its line at the catalog price", added.len() == 1 && added[0][1].parse::<i64>().is_ok_and(|p| p > 0), &added);
    let id = made.expect("the quote");

    ui.retype("qt-price-0", "88.00");
    ui.command('s');
    let now = lines(&ui, &id);
    ui.check("Ctrl+S saves the new price", now[0][1] == "8800", &now);

    ui.click("qt-mark-sent");
    let sent = versions(&ui, &id);
    let number = ui.one(&format!("SELECT number FROM quotes WHERE id = {id}")).unwrap_or_default();
    ui.check("Mark sent freezes and numbers it", sent == [["1", "sent"]] && !["", "null", "0"].contains(&number.as_str()), (&sent, &number));

    ui.click("qt-new-version");
    let now = versions(&ui, &id);
    ui.check("New version is a draft of the same lines", now == [["1", "sent"], ["2", "draft"]] && lines(&ui, &id)[0][1] == "8800", &now);

    ui.click("qt-discard");
    let now = versions(&ui, &id);
    ui.check("Throw away takes the draft version back", now == [["1", "sent"]], &now);

    ui.retype("qt-person", "pat buyer");
    ui.click("qt-accepted");
    let now = versions(&ui, &id);
    let person = ui.one(&format!("SELECT client_person FROM quote_versions WHERE quote_id = {id}")).unwrap_or_default();
    ui.check("Accepted records the answer and who gave it", now == [["1", "accepted"]] && person == "pat buyer", (&now, &person));

    let invoices = format!("SELECT id, state FROM invoices WHERE quote_id = {id}");
    let uses = format!("SELECT u.kind FROM quote_line_uses u JOIN quote_lines l ON l.id = u.quote_line_id JOIN quote_versions v ON v.id = l.version_id WHERE v.quote_id = {id}");
    ui.click("qt-invoice");
    let now = ui.rows(&invoices);
    ui.check("Make one-off invoice makes a draft of it", now.len() == 1 && now[0][1] == "draft", &now);

    let invoice = now.first().map(|r| r[0].clone()).unwrap_or_default();
    ui.click(&format!("undo-invoice-{invoice}"));
    let (made_of, used) = (ui.rows(&invoices), ui.rows(&uses));
    ui.check("Undo takes the invoice back and frees the line", made_of.is_empty() && used.is_empty(), (&made_of, &used));

    ui.click("qt-project");
    let used = ui.rows(&uses);
    let projects = ui.rows(&format!("SELECT project_id FROM quote_line_uses WHERE project_id IS NOT NULL AND quote_line_id IN (SELECT l.id FROM quote_lines l JOIN quote_versions v ON v.id = l.version_id WHERE v.quote_id = {id})"));
    ui.check("Make project makes a project of the lines", used == [["project"]] && projects.len() == 1, (&used, &projects));
    ui.finish();
}

#[test]
fn a_monthly_service_is_made_into_a_contract() {
    let mut ui = quotes();
    ui.click("new-quote");
    ui.type_text("check service");
    ui.click("pick-qt-kind-0");
    ui.click_button("Service (monthly)");
    ui.click("pick-qt-item-0");
    ui.click("opt-0");
    ui.click("qt-save");
    let id = quote(&ui, "check service").expect("the quote");
    answer(&mut ui, "sam owner", "qt-accepted");
    let contracts = format!("SELECT name, start_on FROM contracts WHERE from_quote_id = {id}");
    ui.retype("qt-start", "2027-02-01");
    ui.click("qt-contract");
    let made = ui.rows(&contracts);
    ui.check("Make contract makes one from the service", made.len() == 1 && made[0][1] == "2027-02-01", &made);
    ui.finish();
}

#[test]
fn a_declined_quote_records_the_answer() {
    let mut ui = quotes();
    add(&mut ui, "check declined");
    let id = quote(&ui, "check declined").expect("the quote");
    answer(&mut ui, "sam owner", "qt-declined");
    let now = versions(&ui, &id);
    ui.check("Declined records the answer", now == [["1", "declined"]], &now);
    ui.finish();
}

#[test]
fn a_draft_never_sent_can_be_thrown_away() {
    let mut ui = quotes();
    add(&mut ui, "check thrown");
    assert!(quote(&ui, "check thrown").is_some(), "the quote was not added");
    ui.click("qt-discard");
    let left = quote(&ui, "check thrown");
    ui.check("Throw away draft removes a quote never sent", left.is_none(), &left);
    ui.finish();
}
