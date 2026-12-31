//! A manager may look at the settings and not change them; a technician sees fewer pages. Each
//! first changes their own theme, which shows Settings did open for them.

use super::Ui;
use rune::Key;

fn permission(who: &str) {
    let mut ui = Ui::start(who);
    let company = "SELECT name, phone FROM company";
    let theme = format!("SELECT p.theme FROM tech_prefs p JOIN techs t ON t.id = p.tech_id WHERE t.username = '{who}'");
    ui.nav("Settings");
    ui.choose("theme", 2);
    ui.expect(&format!("{who} opens Settings and keeps a theme of their own"), &theme, &[&["uan-light"]]);
    let had = ui.rows(company);
    ui.retype("settings-search", "our company");
    ui.press(Key::Enter);
    // Where the person may not see the page at all there is no box to type in.
    if ui.has("company-name") {
        ui.poke("company-name");
    }
    ui.type_text("zzz");
    ui.command('s');
    let now = ui.rows(company);
    ui.check(&format!("{who} cannot change the company"), now == had, &now);
    if who == "jamie" {
        let prefix = "SELECT prefix FROM invoice_counter";
        let was = ui.rows(prefix);
        ui.retype("settings-search", "invoice numbers");
        ui.press(Key::Enter);
        ui.poke("number-prefix-0");
        ui.type_text("zzz");
        ui.poke("save-numbers-0");
        let now = ui.rows(prefix);
        ui.check(&format!("{who} cannot change invoice numbering"), now == was, (&was, &now));
    }
    ui.finish();
}

#[test]
fn manager() {
    permission("jamie");
}

#[test]
fn technician() {
    permission("robin");
}
