//! The connectors (Level, Action1, Stripe, email intake) against stand-in services on this
//! computer only, the catalogue of them, and what a manager may not do to one.

use super::Ui;
use psa_standin::action1::FakeAction1;
use psa_standin::imap::FakeImap;
use psa_standin::level::FakeLevel;
use psa_standin::stripe::FakeStripe;
use rune::Key;
use std::time::{Duration, Instant};

struct Services {
    level: FakeLevel,
    action1: FakeAction1,
    imap: FakeImap,
    stripe: FakeStripe,
}

#[test]
fn integrations() {
    let services = Services {
        level: FakeLevel::start("standin-level-key"),
        action1: FakeAction1::start("standin-action1-id", "standin-action1-secret"),
        imap: FakeImap::start("help@standin.example", "standin-imap-password"),
        stripe: FakeStripe::start("sk_test_standin"),
    };
    services.level.with(|s| {
        s.add_group("g1", "northwind check", None);
        s.add_group("g2", "annex", Some("g1"));
        s.add_group("g3", "zephyr check", None);
        s.add_group("g4", "quartz check", None);
    });
    let mut ui = Ui::start("avery");
    level(&mut ui, &services);
    action1(&mut ui, &services);
    stripe(&mut ui, &services);
    intake(&mut ui, &services);
    catalogue(&mut ui);
    // A manager, on the same data.
    ui.sign_in_as("jamie");
    permission(&mut ui);
    ui.finish();
}

fn runs(ui: &Ui, connector: &str) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT kind, ok FROM integration_runs WHERE connector = '{connector}' ORDER BY id"))
}

/// Presses Test, Check now or Dry run and gives the run it added to the log. A button that is
/// off takes no click, so the press goes to where it is.
fn press_run(ui: &mut Ui, key: &str, connector: &str) -> Option<(String, String)> {
    let was = runs(ui, connector).len();
    ui.poke(key);
    let limit = Instant::now() + Duration::from_secs(10);
    while runs(ui, connector).len() == was && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(50));
        ui.settle();
    }
    let now = runs(ui, connector);
    (now.len() > was).then(|| now.last().map(|r| (r[0].clone(), r[1].clone()))).flatten()
}

fn ran(run: &Option<(String, String)>, kind: &str, ok: &str) -> bool {
    run.as_ref().is_some_and(|(k, o)| k == kind && o == ok)
}

fn level(ui: &mut Ui, services: &Services) {
    let stored = "SELECT base_url, api_key, poll_minutes, resolve_tickets FROM level_settings";
    let address = services.level.base_url();
    ui.settings("level");
    ui.retype("int-api_key", "a-wrong-key");
    ui.retype("int-base_url", &address);
    ui.click("save-integration");
    let got = ui.rows(stored);
    ui.check("Save stores Level's address and key", got[0][0] == address && got[0][1] == "a-wrong-key", &got[0][..1]);
    let run = press_run(ui, "integration-test", "level");
    ui.check("a Test with a wrong key fails and is in the run log", ran(&run, "test", "0"), &run);
    // A scheduled or asked-for check that fails is what the dashboard tells of.
    let run = press_run(ui, "integration-check", "level");
    ui.check("Check now with a wrong key fails", run.as_ref().is_some_and(|r| r.1 == "0"), &run);
    ui.nav("Dashboard");
    let found = ui.has("failing-level") && ui.element("open-level").is_some_and(|e| e.role == "button");
    ui.check("the dashboard has a button beside the failing connector", found, found);
    if found {
        ui.click("open-level");
    }
    ui.retype("int-api_key", "standin-level-key");
    ui.click("save-integration");
    let key = ui.rows(stored)[0][1].clone();
    ui.check("the dashboard's button opens Level's page, where the key is replaced", key == "standin-level-key", &key);
    let groups = "SELECT level_id, client_id FROM level_groups ORDER BY level_id";
    let had = ui.rows(groups); // the server's own schedule may have checked since the key was saved
    let run = press_run(ui, "integration-dry", "level");
    let now = ui.rows(groups);
    ui.check("Dry run is logged and brings nothing in", ran(&run, "dry_run", "1") && now == had, (&run, &had, &now));
    let run = press_run(ui, "integration-check", "level");
    let now = ui.rows(groups);
    ui.check("Check now brings in Level's groups", ran(&run, "check", "1") && now.len() == 4, (&run, &now));
    mapping(ui);
    let enabled = "SELECT enabled FROM integration_state WHERE connector = 'level'";
    let was = ui.rows(enabled);
    ui.click("switched-on");
    let (now, key) = (ui.rows(enabled), ui.rows(stored)[0][1].clone());
    ui.check("Switched on off is stored, and the settings are kept", now == [["0"]] && key == "standin-level-key", (&was, &now));
    let run = press_run(ui, "integration-check", "level");
    ui.check("switched off, Check now does nothing", run.is_none(), &run);
}

fn client_of(ui: &Ui, group: &str) -> Vec<String> {
    ui.rows(&format!("SELECT c.name FROM level_groups g JOIN clients c ON c.id = g.client_id WHERE g.level_id = '{group}'")).into_iter().flatten().collect()
}

fn clients(ui: &Ui) -> i64 {
    ui.number("SELECT count(*) FROM clients")
}

fn mapping(ui: &mut Ui) {
    // The first row after "No client" is the first client.
    ui.choose("map-g3", 1);
    let got = client_of(ui, "g3");
    ui.check("choosing a client for a group saves at once", got.len() == 1, &got);

    let had = clients(ui);
    let existing = ui.one("SELECT name FROM clients ORDER BY id LIMIT 1").expect("a client");
    ui.click("create-for-g4");
    ui.retype("new-client-name", &existing.to_lowercase());
    ui.press(Key::Enter);
    let (now, got) = (clients(ui), client_of(ui, "g4"));
    ui.check("a name a client already has makes no second one on Enter", now == had && got.is_empty(), (had, now));
    ui.retype("new-client-name", "quartz check");
    ui.retype("new-client-phone", "555-0142");
    ui.click("create-client");
    let made = ui.rows("SELECT phone FROM clients WHERE name = 'quartz check'");
    let got = client_of(ui, "g4");
    ui.check("Create client makes it with its phone and maps the group", made == [["555-0142"]] && got == ["quartz check"], (&made, &got));

    let had = clients(ui);
    ui.click("create-all");
    let (now, got) = (clients(ui), client_of(ui, "g1"));
    ui.check("the preview makes nothing", now == had && got.is_empty(), (had, now));
    if ui.has("create-them") {
        ui.click("create-them");
    }
    let (now, g1, g2) = (clients(ui), client_of(ui, "g1"), client_of(ui, "g2"));
    ui.check("Create them makes one client; the sub-group follows the group above", now == had + 1 && g1 == ["northwind check"] && g2.is_empty(), (had, now, &g1, &g2));
}

fn action1(ui: &mut Ui, services: &Services) {
    let stored = "SELECT client_id, region, custom_url FROM action1_settings";
    let address = services.action1.base_url();
    ui.settings("action1");
    ui.retype("int-client_id", "standin-action1-id");
    ui.retype("int-client_secret", "standin-action1-secret");
    ui.choose("int-region", 3);
    ui.retype("int-custom_url", &address);
    ui.click("save-integration");
    let got = ui.rows(stored);
    ui.check("Save stores Action1's id, region and address", got == [["standin-action1-id", "custom", address.as_str()]], &got);
    let run = press_run(ui, "integration-test", "action1");
    ui.check("Action1 answers a Test", ran(&run, "test", "1"), &run);
}

fn stripe(ui: &mut Ui, services: &Services) {
    let address = services.stripe.base_url();
    ui.settings("stripe");
    ui.retype("int-base_url", &address);
    ui.retype("int-secret_key", "sk_test_standin");
    ui.click("save-integration");
    let got = ui.rows("SELECT key, value FROM integration_settings WHERE connector = 'stripe'");
    let holds = |key: &str, value: &str| got.iter().any(|r| r[0] == key && r[1] == value);
    let ok = holds("base_url", &address) && holds("secret_key", "sk_test_standin");
    let keys: Vec<&String> = got.iter().map(|r| &r[0]).collect();
    ui.check("Save stores Stripe's address and key", ok, keys);
    let run = press_run(ui, "integration-test", "stripe");
    ui.check("Stripe answers a Test", ran(&run, "test", "1"), &run);
}

fn intake(ui: &mut Ui, services: &Services) {
    let stored = "SELECT host, port, security, username, password, enabled FROM intake_settings";
    let port = services.imap.port().to_string();
    ui.settings("email intake");
    ui.retype("int-host", "127.0.0.1");
    ui.retype("int-port", &port);
    ui.choose("int-security", 1);
    ui.retype("int-username", "help@standin.example");
    ui.retype("int-password", "standin-imap-password");
    ui.click("save-integration");
    let got = ui.rows(stored);
    ui.check("Save stores the support mailbox", got[0][..5] == ["127.0.0.1", port.as_str(), "plain", "help@standin.example", "standin-imap-password"], &got[0][..4]);
    ui.click("switched-on");
    let on = ui.rows(stored)[0][5].clone();
    ui.check("Email intake is switched on", on == "1", &on);
    let run = press_run(ui, "integration-check", "intake");
    ui.check("the mailbox is read by Check now", ran(&run, "check", "1"), &run);
}

fn catalogue(ui: &mut Ui) {
    ui.settings("all integrations");
    let all = ui.filled(350.0);
    ui.check("the catalogue shows the four connectors", all.len() == 5, &all);
    // The first card in order is one that is connected: its Test is beside its Settings.
    let card = all.iter().find_map(|k| k.strip_prefix("open-")).map(str::to_string);
    let total = "SELECT count(*) FROM integration_runs WHERE kind = 'test'";
    let was = ui.number(total);
    if let Some(id) = card {
        ui.click(&format!("test-{id}"));
        ui.wait_for(total, &(was + 1).to_string());
    }
    let now = ui.number(total);
    ui.check("Test on a card is logged", now == was + 1, (was, now));
    ui.click("integration-search");
    ui.type_text("strip");
    let found = ui.filled(350.0);
    ui.check("searching leaves Stripe's card", found.len() == 2, &found);
}

/// A manager may look at a connector and not change it.
fn permission(ui: &mut Ui) {
    ui.settings("stripe");
    let settings = "SELECT key, value FROM integration_settings WHERE connector = 'stripe' ORDER BY key";
    let had = (ui.rows(settings), runs(ui, "stripe"));
    let buttons = ui.filled(560.0);
    ui.check("jamie has no Save on a connector", buttons.is_empty() && !ui.has("save-integration") && ui.has("connector"), &buttons);
    ui.poke("int-secret_key");
    ui.type_text("zzz");
    ui.press(Key::Enter);
    let same = (ui.rows(settings), runs(ui, "stripe")) == had;
    ui.check("jamie cannot change a connector", same, same);
}
