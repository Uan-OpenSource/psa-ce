//! A first run, on a copy as a person gets it: no password yet, so it makes the administrator.

use super::{PASSWORD, Ui};
use rune::Key;

#[test]
fn no_sign_in_box_is_shown_before_it_is_known_which_is_needed() {
    let _folder = Ui::first_run();
    let mut rt = crate::app().headless_runtime(super::SIZE, rune::Env::new(true, 1.0));
    rt.frame(super::DT);
    let shown: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).collect();
    assert!(shown.iter().any(|k| k == "opening") && !shown.iter().any(|k| k == "signin"), "{shown:?}");
}

// PSA Live starts with no sample people; its own first run is checked in `live.rs`.
#[cfg(not(feature = "live"))]
#[test]
fn the_first_run_makes_an_administrator() {
    let mut ui = Ui::first_run();
    assert!(ui.rt.state.signin.first_run, "the app did not ask for the first administrator");
    ui.click("password");
    ui.type_text(PASSWORD);
    ui.press(Key::Tab);
    ui.type_text(PASSWORD);
    ui.press(Key::Enter);
    let signed = ui.one("SELECT count(*) FROM techs WHERE password_hash IS NOT NULL AND password_hash != ''");
    ui.check("the first run makes an administrator", signed.as_deref() == Some("1"), &signed);
    ui.check("the next page says so, and the app waits behind it", ui.has("welcome-card") && !ui.has("nav-Queue"), "");
    ui.press(Key::Text("n".into()));
    ui.check("N starts no ticket from there", ui.has("welcome-card"), "");
    ui.click("welcome-users");
    ui.check("which leads to Settings, Users", ui.has("users") && ui.has("add-user"), "");
    ui.finish();
}

#[cfg(not(feature = "live"))]
#[test]
fn someone_new_can_be_the_first_administrator() {
    let mut ui = Ui::first_run();
    ui.check("the sample people are offered, and someone new", ui.has("who") && ui.has("person-new") && !ui.has("name"), ui.keys("person-"));
    ui.click("person-new");
    ui.retype("name", "New Boss");
    ui.retype("username", "boss");
    ui.retype("password", PASSWORD);
    ui.retype("confirm", PASSWORD);
    ui.press(Key::Enter);
    let got = ui.rows("SELECT t.name, t.username FROM techs t JOIN user_roles r ON r.user_id = t.id WHERE t.password_hash IS NOT NULL");
    ui.check("someone new is made the administrator", got == vec![vec!["New Boss".to_string(), "boss".to_string()]], &got);
    ui.click("welcome-dashboard");
    ui.check("and goes to the dashboard", ui.has("nav-Queue") && !ui.has("welcome-card"), "");
    ui.finish();
}
