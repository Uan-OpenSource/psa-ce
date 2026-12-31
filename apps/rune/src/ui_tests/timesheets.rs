//! Timesheets, as robin, then jamie approving and returning, robin again, and avery changing the
//! period. One session each, on the same data, so each sign-in sees what the one before left.

use super::Ui;
use super::shared::{choose, column, first_key, keys_where, log_time, last_entry, same, sign_in_again};

fn tech_id(ui: &Ui, username: &str) -> String {
    ui.one(&format!("SELECT id FROM techs WHERE username = '{username}'")).unwrap_or_default()
}

/// (start of the period, state) of robin's timesheets, oldest first.
fn sheets(ui: &Ui) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT start_on, state FROM timesheets WHERE tech_id = {} ORDER BY start_on", tech_id(ui, "robin")))
}

/// (start of the period, state, note, who) of the newest step taken on a timesheet.
fn last_step(ui: &Ui) -> Vec<String> {
    ui.rows("SELECT s.start_on, p.state, p.note, p.by_id FROM timesheet_steps p JOIN timesheets s ON s.id = p.timesheet_id ORDER BY p.id DESC LIMIT 1").into_iter().next().unwrap_or_default()
}

fn period(ui: &Ui) -> Vec<String> {
    column(ui, "SELECT value FROM settings WHERE key = 'timesheet_period'")
}

fn is_ticket_key(k: &str) -> bool {
    k.strip_prefix('t').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

#[test]
fn timesheets_are_logged_submitted_returned_approved_and_the_period_changed() {
    let mut ui = Ui::start("robin");
    let monday = ui.one("SELECT date('now', 'localtime', '-' || ((CAST(strftime('%w', 'now', 'localtime') AS INTEGER) + 6) % 7) || ' days')").unwrap_or_default();
    let previous = ui.one(&format!("SELECT date('{monday}', '-7 days')")).unwrap_or_default();

    // Something on this week, whatever ran before.
    ui.click("nav-Queue");
    let ticket = keys_where(&ui, is_ticket_key).into_iter().next().unwrap_or_else(|| panic!("no ticket in the queue"));
    ui.click(&ticket);
    log_time(&mut ui, "15");

    ui.click("nav-Timesheets");
    ui.click("period-before");
    let robin = tech_id(&ui, "robin");
    let entry = ui.rows(&format!("SELECT id, ticket_id FROM time_entries WHERE tech_id = {robin} AND strftime('%Y-%m-%d', started_at, 'unixepoch', 'localtime') = '{previous}' ORDER BY started_at LIMIT 1")).into_iter().next().unwrap_or_default();
    let on_monday = entry.get(1).cloned().unwrap_or_default();
    ui.click(&format!("entry-{}", entry.first().cloned().unwrap_or_default()));
    log_time(&mut ui, "16");
    let got = last_entry(&ui);
    ui.check("last week's entry opens its ticket", got.first() == Some(&on_monday) && got.get(1).map(String::as_str) == Some("960"), format!("ticket {:?}, wanted {on_monday}", got.first()));
    ui.click("back");
    ui.click("period-after");
    ui.click("submit");
    let now = sheets(&ui);
    let n = now.len();
    ui.check("Next comes back to this week, and Submit submits it", n >= 2 && same(&now[n - 2..], &[&[previous.as_str(), "submitted"], &[monday.as_str(), "submitted"]]), format!("{now:?}"));

    // Jamie approves, returns and approves.
    sign_in_again(&mut ui, "jamie");
    ui.click("nav-Timesheets");
    ui.click("tab-approve");
    let waiting = keys_where(&ui, |k| k.starts_with("open-sheet-"));
    ui.click(waiting.get(1).map_or("open-sheet-0", String::as_str));
    ui.click("return");
    let now = sheets(&ui);
    ui.check("returning without a note is refused", now.last().is_some_and(|s| same(std::slice::from_ref(s), &[&[monday.as_str(), "submitted"]])), format!("{now:?}"));
    ui.click("return-note");
    ui.type_text("add the travel");
    ui.click("return");
    let jamie = tech_id(&ui, "jamie");
    let step = last_step(&ui);
    ui.check("Return sends it back with the note", step == [monday.as_str(), "returned", "add the travel", jamie.as_str()], format!("{step:?}"));
    let first = first_key(&ui, "open-sheet-");
    ui.click(&first);
    ui.click("approve");
    let step = last_step(&ui);
    ui.check("Approve approves the one waiting", step == [previous.as_str(), "approved", "", jamie.as_str()], format!("{step:?}"));

    // Robin submits the returned week again.
    sign_in_again(&mut ui, "robin");
    ui.click("nav-Timesheets");
    ui.click("submit");
    let now = sheets(&ui);
    ui.check("a returned week is submitted again", now.last().is_some_and(|s| same(std::slice::from_ref(s), &[&[monday.as_str(), "submitted"]])), format!("{now:?}"));

    // Avery approves the one waiting, then changes the period.
    sign_in_again(&mut ui, "avery");
    ui.click("nav-Timesheets");
    ui.click("tab-approve");
    let first = first_key(&ui, "open-sheet-");
    ui.click(&first);
    ui.click("approve");

    let was = period(&ui);
    choose(&mut ui, "pick-periods", 1);
    let now = period(&ui);
    ui.check("the periods are changed", now != was && now.len() == 1, format!("{was:?} -> {now:?}"));
    ui.finish();
}
