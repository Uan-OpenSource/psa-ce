//! The clients screen and one client's page: its tickets, its forms and its sections.

use super::Ui;
use super::drive::centre;
use super::tickets::log_time;
use rune::Key;

/// (ticket number, client, seconds) of the last time entry.
fn timed_on(ui: &Ui) -> Vec<String> {
    ui.rows("SELECT t.number, c.name, e.ended_at - e.started_at FROM time_entries e JOIN tickets t ON t.id = e.ticket_id JOIN clients c ON c.id = t.client_id ORDER BY e.id DESC LIMIT 1").remove(0)
}

fn clients(who: &str) -> Ui {
    let mut ui = Ui::start(who);
    ui.click("nav-Clients");
    ui.still();
    assert!(ui.rt.state.clients.loaded, "the Clients screen did not open");
    ui
}

fn search_cedar(ui: &mut Ui) {
    ui.retype("client-search", "cedar");
    ui.still();
}

/// Scrolls the client's page to its foot with the wheel, and presses the timeline's last "Open",
/// which has to have come into view.
fn open_at_the_foot(ui: &mut Ui) {
    let page = centre(&ui.find("/client-page/", &format!("client-scroll-{}", ui.rt.state.clients.page.id)));
    ui.wheel(page, -100_000.0);
    let last = ui.all("/entries/", "open").pop().expect("an Open button in the timeline");
    ui.click_at(centre(&last));
}

#[test]
fn a_client_page_leads_to_its_tickets() {
    let mut ui = clients("robin");
    search_cedar(&mut ui);
    let late = centre(&ui.find("/client-page/", "LATE-*"));
    ui.click_at(late);
    log_time(&mut ui, "9");
    let got = timed_on(&ui);
    let oldest = ui.rows("SELECT t.number FROM tickets t JOIN clients c ON c.id = t.client_id WHERE c.name = 'Cedar Law Group' AND t.status NOT IN ('resolved','closed')");
    ui.check("a searched client's ticket opens from its page", got[1..] == ["Cedar Law Group", "540"] && oldest.iter().any(|r| r[0] == got[0]), &got);
    ui.click("back");
    ui.still();
    open_at_the_foot(&mut ui);
    log_time(&mut ui, "11");
    let last = timed_on(&ui);
    let number = |r: &[String]| r[0].parse::<i64>().unwrap();
    ui.check("the foot of the client page is reached by scrolling", last[1..] == ["Cedar Law Group", "660"] && number(&last) < number(&got), &last);
    ui.press(Key::Escape);
    ui.still();
    ui.click("show-tickets");
    ui.still();
    ui.click_at(centre(&ui.find("/page/", "t*")));
    log_time(&mut ui, "12");
    let queued = timed_on(&ui);
    ui.check("Show tickets lists that client's tickets in the Queue", queued[1..] == ["Cedar Law Group", "720"], &queued);
    ui.finish();
}

/// Types into the open form, field by field, and saves it.
fn enter(ui: &mut Ui, fields: &[&str], ctrl: bool) {
    ui.still();
    for (i, text) in fields.iter().enumerate() {
        if i > 0 {
            ui.press(Key::Tab);
        }
        ui.type_text(text);
    }
    if ctrl {
        ui.command_enter();
    } else {
        ui.press(Key::Enter);
    }
    ui.still();
}

/// Retypes the first field of the open form and saves it.
fn replace(ui: &mut Ui, text: &str, ctrl: bool) {
    ui.still();
    ui.command('a');
    enter(ui, &[text], ctrl);
}

#[test]
fn a_client_and_what_it_has_are_added_and_changed() {
    let mut ui = clients("robin");
    let client = |ui: &Ui| ui.rows("SELECT id, name, phone, notes FROM clients ORDER BY id DESC LIMIT 1").remove(0);

    ui.click("new-client");
    enter(&mut ui, &["window client", "555-0177"], false);
    let made = client(&ui);
    ui.check("New client adds it", made[1..3] == ["window client", "555-0177"], &made);
    let cid = made[0].clone();
    let contacts = |ui: &Ui| ui.rows(&format!("SELECT name, email, phone FROM contacts WHERE client_id = {cid}"));
    let sites = |ui: &Ui| ui.rows(&format!("SELECT name, address FROM client_locations WHERE client_id = {cid}"));

    ui.click("new-contact");
    enter(&mut ui, &["pat window", "pat@example.com", "555-0101"], false);
    let now = contacts(&ui);
    ui.check("New contact adds one", now == [["pat window", "pat@example.com", "555-0101"]], &now);
    ui.click_button("Edit pat window");
    replace(&mut ui, "pat changed", false);
    let now = contacts(&ui);
    ui.check("a contact is changed, not added again", now == [["pat changed", "pat@example.com", "555-0101"]], &now);
    ui.click("new-site");
    enter(&mut ui, &["annex", "1 example road"], true);
    let now = sites(&ui);
    ui.check("New site adds one", now == [["annex", "1 example road"]], &now);
    ui.click_button("Edit annex");
    replace(&mut ui, "depot", true);
    let now = sites(&ui);
    ui.check("a site is changed", now == [["depot", "1 example road"]], &now);
    ui.click("edit-notes");
    enter(&mut ui, &["ring the side door"], true);
    let now = client(&ui);
    ui.check("the notes are saved", now[3] == "ring the side door", &now);
    ui.click("edit-client");
    replace(&mut ui, "window client two", false);
    let now = client(&ui);
    ui.check("the client is renamed", now[..3] == [cid.as_str(), "window client two", "555-0177"], &now);
    ui.click("edit-client");
    ui.still();
    ui.command('a');
    ui.press(Key::Backspace);
    ui.press(Key::Enter);
    ui.still();
    let now = client(&ui);
    ui.check("a client without a name is refused", now[1] == "window client two", &now);
    ui.press(Key::Escape); // leaves the field
    ui.press(Key::Escape); // closes the form
    ui.still();

    let tickets = |ui: &Ui| ui.rows(&format!("SELECT title FROM tickets WHERE client_id = {cid} ORDER BY id"));
    ui.click("client-new-ticket");
    ui.still();
    ui.type_text("window client ticket");
    ui.press(Key::Enter);
    ui.still();
    let now = tickets(&ui);
    ui.check("New ticket from the client page is for that client", now == [["window client ticket"]], &now);
    ui.click("back");
    ui.still();
    ui.type_text("n");
    ui.still();
    ui.type_text("by the n key");
    ui.press(Key::Enter);
    ui.still();
    let now = tickets(&ui);
    ui.check("so is one started with N", now == [["window client ticket"], ["by the n key"]], &now);
    ui.finish();
}

/// An administrator's page has the money and the rest under the cards, all read only.
#[test]
fn an_administrator_reaches_every_section() {
    let mut ui = clients("avery");
    search_cedar(&mut ui);
    let section = |ui: &Ui| ui.find("/client-page/", "card-Prepaid hours").rect;
    let was = section(&ui);
    ui.click_button("Go to Prepaid hours");
    ui.still();
    let now = section(&ui);
    ui.check("the Prepay hours figure goes to its section", now != was && now[1] >= 0.0 && now[1] < super::SIZE.1, (was, now));
    open_at_the_foot(&mut ui);
    log_time(&mut ui, "13");
    let last = timed_on(&ui);
    ui.check("with every section there, the foot is still reached", last[1..] == ["Cedar Law Group", "780"], &last);
    ui.finish();
}
