//! A first run, on a copy as a person gets it: no password yet, so it makes the administrator.

use super::{PASSWORD, Ui};
use rune::Key;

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
    ui.finish();
}
