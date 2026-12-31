//! Reports, as avery: starring a card keeps it first and un-starring takes it off, a card opens its
//! report on this month, a range pick chooses its range, and a typed range is refused when it ends
//! before it starts, and works the report out when it does not.

use super::Ui;
use super::shared::{filled_keys, same, settle_until, shows_key};

#[test]
fn reports_are_starred_opened_and_ranged() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Reports");

    let stars = |ui: &Ui| ui.rows("SELECT kind FROM report_favourites");
    ui.click_button("Favourite: SLA");
    let now = stars(&ui);
    ui.check("starring a card keeps the report as a favourite", same(&now, &[&["sla"]]), &now);
    ui.click_button("Favourite: SLA");
    let now = stars(&ui);
    ui.check("the favourite is first, and its star takes it off", now.is_empty(), &now);

    // A report's range: the pick in use is the filled button.
    ui.click_button("Tickets report");
    let this_month = filled_keys(&mut ui, "pick-");
    ui.check("a card opens its report on this month", this_month.first().map(String::as_str) == Some("pick-This month"), &this_month);
    ui.click("pick-Last month");
    let picked = filled_keys(&mut ui, "pick-");
    ui.check("a pick chooses that range", picked == ["pick-Last month"], &picked);

    ui.retype("report-from", "2027-12-31");
    ui.retype("report-to", "2025-01-01");
    ui.press(rune::Key::Enter);
    settle_until(&mut ui, |ui| shows_key(ui, "banner-bad"));
    let picked = filled_keys(&mut ui, "pick-");
    ui.check("a range that ends before it starts is refused", shows_key(&ui, "banner-bad") && picked.is_empty(), (&picked, shows_key(&ui, "banner-bad")));

    ui.retype("report-from", "2025-01-01");
    ui.retype("report-to", "2027-12-31");
    ui.press(rune::Key::Enter);
    settle_until(&mut ui, |ui| !shows_key(ui, "banner-bad"));
    let picked = filled_keys(&mut ui, "pick-");
    ui.check("a typed range works the report out", !shows_key(&ui, "banner-bad") && picked.is_empty(), &picked);
    ui.finish();
}
