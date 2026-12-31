//! The ticket page, opened from the schedule and the queue, and a new ticket.

use super::Ui;
use super::drive::centre;
use super::schedule::{hour, schedule};
use rune::Key;

/// (ticket id, seconds, ended, note) of the newest time entry.
pub(super) fn last_entry(ui: &Ui) -> Vec<String> {
    ui.rows("SELECT ticket_id, ended_at - started_at, ended_at, note FROM time_entries ORDER BY id DESC LIMIT 1").remove(0)
}

pub(super) fn log_time(ui: &mut Ui, minutes: &str) {
    ui.click("log-minutes");
    ui.type_text(minutes);
    ui.click("log-save");
    ui.still();
}

#[test]
fn a_ticket_is_worked_on_and_a_new_one_made() {
    let mut ui = schedule("robin");
    let (from, to) = (centre(&ui.find("/side-list/cards/", "u*")), hour(&ui, 10));
    ui.drag(from, to);
    let newest = ui.rows("SELECT id, ticket_id FROM schedule_entries ORDER BY id DESC LIMIT 1").remove(0);
    let booked = newest[1].clone();

    ui.click_at(centre(&ui.find("", &format!("e{}-0", newest[0])))); // the block at 10:00
    ui.click("open-ticket");
    ui.still();
    log_time(&mut ui, "7");
    let entry = last_entry(&ui);
    ui.check("a schedule block opens its ticket, and time is logged on it", entry[0] == booked && entry[1] == "420", (&entry, &booked));
    ui.click("back");
    ui.still();
    ui.press(Key::Escape); // the entry form, if it is still open
    ui.still();
    let second = centre(&ui.all("/side-list/cards/", "u*")[1]);
    ui.click_at(second);
    log_time(&mut ui, "8");
    let entry = last_entry(&ui);
    ui.check("an unscheduled card opens its ticket", entry[0] != booked && entry[1] == "480", &entry);

    ui.click("nav-Queue");
    ui.still();
    ui.click_at(centre(&ui.find("/page/", "t*"))); // the first row
    let ticket = ui.one("SELECT id FROM tickets WHERE number = 4779").unwrap();
    let field = |ui: &Ui, name: &str| ui.one(&format!("SELECT {name} FROM tickets WHERE id = {ticket}")).unwrap();

    ui.click("note");
    ui.type_text("window check note");
    ui.command_enter();
    let note = ui.rows("SELECT ticket_id, internal FROM notes WHERE body = 'window check note'");
    ui.check("a queue row opens its ticket, and a note is added", note == [[ticket.clone(), "1".into()]], &note);

    log_time(&mut ui, "25");
    let entry = last_entry(&ui);
    ui.check("Log time stores the minutes", entry[0] == ticket && entry[1] == "1500", &entry);

    ui.click("timer-start");
    ui.still();
    let entry = last_entry(&ui);
    ui.check("Start timer starts one", entry[0] == ticket && entry[2] == "null", &entry);
    ui.click("timer-stop");
    ui.still();
    let entry = last_entry(&ui);
    ui.check("Stop timer stops it", entry[0] == ticket && entry[2] != "null", &entry);

    let was = field(&ui, "status_id");
    let status = ui.find("/standing/", "status-*").key.unwrap();
    ui.click(&status);
    ui.still();
    let now = field(&ui, "status_id");
    ui.check("a status button moves the ticket", now != was, (&was, &now));
    let was = field(&ui, "priority_id");
    ui.click("pick-priority");
    ui.still();
    ui.click("opt-2");
    ui.still();
    let now = field(&ui, "priority_id");
    ui.check("the priority is changed", now != was, (&was, &now));
    let was = field(&ui, "assignee_id");
    ui.click("pick-assignee");
    ui.still();
    ui.click("opt-0");
    ui.still();
    let now = field(&ui, "assignee_id");
    ui.check("the assignee is changed", was != "null" && now == "null", (&was, &now));
    ui.press(Key::Escape);
    ui.still();

    ui.click("new-ticket");
    ui.still();
    ui.type_text("acme");
    ui.still();
    ui.press(Key::Enter); // takes the highlighted client and goes to the title
    ui.still();
    ui.type_text("window check ticket");
    ui.click("nt-description");
    ui.type_text("made by the check");
    ui.command_enter();
    ui.still();
    let made = ui.rows("SELECT c.name, n.body FROM tickets t JOIN clients c ON c.id = t.client_id JOIN notes n ON n.ticket_id = t.id WHERE t.title = 'window check ticket'");
    ui.check("New ticket creates it with its client and description", made == [["Acme Dental", "made by the check"]], &made);
    ui.finish();
}
