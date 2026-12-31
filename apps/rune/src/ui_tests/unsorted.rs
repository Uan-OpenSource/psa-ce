//! Unsorted mail: the menu names it while something waits; a message is given to a client, which
//! opens a ticket, or discarded.

use super::Ui;
use super::shared::{choose, client_names, shows_key};

/// Two emails from strangers, as intake would have left them.
fn mail(ui: &Ui) {
    for (key, subject) in [("a", "printer check"), ("b", "parcel check")] {
        ui.write_data(&format!(
            "INSERT INTO intake_messages (message_key, received_at, from_addr, from_name, subject, body, outcome, why) VALUES ('{key}', 1798000000, 'dana@stranger.example', 'Dana', '{subject}', 'Please help.', 'unsorted', 'Not a contact.')"
        ));
    }
}

#[test]
fn unsorted_mail_is_given_to_a_client_or_discarded() {
    let mut ui = Ui::start("avery");
    ui.check("with nothing waiting the menu does not name it", !shows_key(&ui, "nav-Unsorted mail"), "menu");
    mail(&ui);
    ui.click("nav-Queue");
    ui.check("waiting mail is counted in the menu", ui.shows("Unsorted mail (2)"), "menu");
    ui.click("nav-Unsorted mail");
    ui.check("both emails are listed", ui.shows("printer check") && ui.shows("parcel check"), "list");

    let id = |ui: &Ui, subject: &str| ui.one(&format!("SELECT id FROM intake_messages WHERE subject = '{subject}'")).expect("the message");
    let state = |ui: &Ui, id: &str| ui.rows(&format!("SELECT outcome FROM intake_messages WHERE id = {id}"));
    let (printer, parcel) = (id(&ui, "printer check"), id(&ui, "parcel check"));

    ui.click(&format!("assign-{printer}"));
    let now = state(&ui, &printer);
    ui.check("with no client chosen nothing is opened", now == [["unsorted"]] && ui.refused(), &now);

    ui.click(&format!("discard-{parcel}"));
    let now = state(&ui, &parcel);
    ui.check("Discard takes it off the list", now == [["discarded"]] && !ui.shows("parcel check") && ui.shows("Unsorted mail (1)"), &now);

    let first = client_names(&ui)[0].clone();
    choose(&mut ui, &format!("pick-mail-client-{printer}"), 0);
    ui.click(&format!("assign-{printer}"));
    let got = ui.rows(&format!("SELECT m.outcome, c.name, t.title FROM intake_messages m JOIN tickets t ON t.id = m.ticket_id JOIN clients c ON c.id = t.client_id WHERE m.id = {printer}"));
    ui.check("Open a ticket opens it for the chosen client", got == [["assigned".to_string(), first, "printer check".to_string()]] && ui.has("reference"), &got);
    ui.click("back");
    ui.check("back returns to the list, now empty", ui.shows("Every email has been sorted."), "list");
    ui.finish();
}

#[test]
fn a_role_that_may_not_sort_mail_is_not_offered_it() {
    let mut ui = Ui::start("skyler");
    mail(&ui);
    ui.click("nav-Queue");
    let may = ui.rt.state.me.as_ref().is_some_and(|m| m.can("tickets.create"));
    ui.check("the menu follows Tickets: create", shows_key(&ui, "nav-Unsorted mail") == may, may);
    ui.finish();
}
