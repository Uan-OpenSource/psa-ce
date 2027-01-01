//! The top of the side menu and the calendars, as avery: search and open what is found, make
//! things from "+ New", pick a date from a calendar, and sign out.

use super::Ui;
use rune::Key;

#[test]
fn search_finds_things_and_opens_them() {
    let mut ui = Ui::start("avery");
    let ticket = ui.rows("SELECT id, title FROM tickets ORDER BY id LIMIT 1").remove(0);
    ui.command('k');
    ui.type_text(&ticket[1]);
    ui.check("the ticket is found", !ui.keys("hit-ticket-").is_empty(), ui.keys("hit-"));
    ui.press(Key::Enter);
    ui.check("Enter opens the first", ui.has("merge") && !ui.has("search-results"), "");

    let name = ui.one("SELECT name FROM clients ORDER BY name DESC LIMIT 1").expect("a client");
    let id = ui.one("SELECT id FROM clients ORDER BY name DESC LIMIT 1").expect("a client");
    ui.retype("global-search", &name);
    ui.click(&format!("hit-client-{id}"));
    ui.check("the client's page opens", ui.has("client-page") && ui.has("edit-billing"), "");

    ui.retype("global-search", "ad-ws-01");
    let asset = ui.keys("hit-asset-").into_iter().next().expect("an asset is found");
    ui.click(&asset);
    ui.check("the asset opens", ui.has("asset-shown"), "");

    ui.retype("global-search", "zzzz-nothing");
    ui.check("nothing is said to be found", ui.has("no-hits"), "");
    ui.press(Key::Escape);
    ui.check("Escape clears it", !ui.has("search-results"), "");
    ui.finish();
}

#[test]
fn the_new_menu_and_a_calendar() {
    let mut ui = Ui::start("avery");
    for (what, shown) in [("ticket", "nt-title"), ("client", "client-form"), ("asset", "af-name"), ("quote", "qt-title"), ("project", "ph-name")] {
        ui.click("new-menu");
        ui.click(&format!("create-{what}"));
        ui.check(&format!("New {what} opens its form"), ui.has(shown), shown);
    }
    // The project form is open: its dates have calendars.
    ui.retype("ph-start", "2027-03-10");
    ui.click("cal-ph-start");
    ui.check("the calendar opens on the box's month", ui.element("cal-title").and_then(|e| e.text).as_deref() == Some("March 2027"), "");
    ui.click("cal-next");
    ui.click("day-5");
    let text = ui.element("ph-start").and_then(|e| e.text).unwrap_or_default();
    ui.check("the day is written and the calendar closes", text == "2027-04-05" && !ui.has("calendar"), text);
    ui.finish();
}

#[test]
fn a_contact_is_made_for_the_open_client() {
    let mut ui = Ui::start("avery");
    ui.nav("Clients");
    let (id, name) = {
        let r = ui.rows("SELECT id, name FROM clients ORDER BY name DESC LIMIT 1").remove(0);
        (r[0].clone(), r[1].clone())
    };
    ui.click(&format!("client-{id}"));
    ui.click("new-menu");
    ui.click("create-contact");
    ui.check("the form says whose it is", ui.shows(&format!("NEW CONTACT FOR {}", name.to_uppercase())), &name);
    ui.retype("cf-a", "Open Person");
    ui.press(Key::Enter);
    let got = ui.one("SELECT client_id FROM contacts WHERE name = 'Open Person'");
    ui.check("the contact belongs to the open client", got.as_deref() == Some(id.as_str()), (&got, &id));

    // From another screen it is the client last open there.
    ui.nav("Queue");
    ui.click("new-menu");
    ui.click("create-contact");
    ui.retype("cf-a", "Second Person");
    ui.press(Key::Enter);
    let got = ui.one("SELECT client_id FROM contacts WHERE name = 'Second Person'");
    ui.check("and from elsewhere too", got.as_deref() == Some(id.as_str()), (&got, &id));
    ui.finish();
}

#[test]
fn signing_out_goes_back_to_sign_in() {
    let mut ui = Ui::start("avery");
    ui.click("sign-out");
    ui.check("back at sign in", ui.rt.state.me.is_none() && ui.has("username") && !ui.has("sign-out"), "");
    ui.sign_in("robin", super::PASSWORD);
    ui.check("someone else can sign in", ui.rt.state.me.as_ref().is_some_and(|m| m.user.name.starts_with("Robin")), "");
    ui.finish();
}
