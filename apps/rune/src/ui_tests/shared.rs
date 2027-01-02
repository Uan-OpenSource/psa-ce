//! Helpers the screen modules share: finding things by key, drop-down choices, and the data file's
//! answers as text.

use super::Ui;

/// The keys of everything on screen, top to bottom, that match.
pub fn keys_where(ui: &Ui, matches: impl Fn(&str) -> bool) -> Vec<String> {
    ui.elements().into_iter().filter_map(|e| e.key).filter(|k| matches(k)).collect()
}

/// The key of the first thing on screen, top to bottom, whose key starts with `prefix`.
pub fn first_key(ui: &Ui, prefix: &str) -> String {
    keys_where(ui, |k| k.starts_with(prefix)).into_iter().next().unwrap_or_else(|| panic!("nothing on screen starts with {prefix}\n{}", ui.listing()))
}

/// Signs out and signs in as someone else, on the same data: the app's own sign-in screen.
pub fn sign_in_again(ui: &mut Ui, who: &str) {
    ui.rt.state.me = None;
    ui.rt.state.signin = Default::default();
    ui.rt.state.signin.known = true;
    ui.settle();
    ui.retype("username", who);
    ui.retype("password", super::PASSWORD);
    ui.press(rune::Key::Enter);
    assert!(ui.rt.state.me.is_some(), "{who} could not sign in: {:?}", ui.rt.state.error);
}

/// Opens the drop-down with this key and picks its nth row (the first is 0).
pub fn choose(ui: &mut Ui, trigger: &str, n: usize) {
    ui.click(trigger);
    ui.click(&format!("opt-{n}"));
}

/// The first column of a query, one value per row.
pub fn column(ui: &Ui, sql: &str) -> Vec<String> {
    ui.rows(sql).into_iter().filter_map(|r| r.into_iter().next()).collect()
}

/// Names of the clients, as the drop-downs list them (by name, ignoring case).
pub fn client_names(ui: &Ui) -> Vec<String> {
    column(ui, "SELECT name FROM clients ORDER BY name COLLATE NOCASE")
}

/// Whether the rows are exactly these, cell by cell.
pub fn same(got: &[Vec<String>], want: &[&[&str]]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(g, w)| cells_eq(g, w))
}

/// Whether one of the rows is these cells.
pub fn has(got: &[Vec<String>], want: &[&str]) -> bool {
    got.iter().any(|g| cells_eq(g, want))
}

fn cells_eq(row: &[String], want: &[&str]) -> bool {
    row.len() == want.len() && row.iter().zip(want).all(|(a, b)| a.as_str() == *b)
}

/// Types minutes into the Log time box on a ticket's page and logs them.
pub fn log_time(ui: &mut Ui, minutes: &str) {
    ui.click("log-minutes");
    ui.type_text(minutes);
    ui.click("log-save");
}

/// (ticket, seconds, end, note) of the newest time entry.
pub fn last_entry(ui: &Ui) -> Vec<String> {
    ui.rows("SELECT ticket_id, ended_at - started_at, ended_at, note FROM time_entries ORDER BY id DESC LIMIT 1").into_iter().next().unwrap_or_default()
}

/// The key of the first thing on screen whose key is `prefix` and then only digits, such as a row
/// named for its record.
pub fn first_numbered(ui: &Ui, prefix: &str) -> String {
    let numbered = |k: &str| k.strip_prefix(prefix).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    keys_where(ui, numbered).into_iter().next().unwrap_or_else(|| panic!("no numbered {prefix} on screen\n{}", ui.listing()))
}

/// Whether something on screen has this key.
pub fn shows_key(ui: &Ui, key: &str) -> bool {
    !keys_where(ui, |k| k == key).is_empty()
}

/// The keys starting with `prefix` of the buttons drawn filled: the chosen one of a set. Filled in
/// either palette, so it does not matter which the app is showing.
pub fn filled_keys(ui: &mut Ui, prefix: &str) -> Vec<String> {
    animate(ui);
    let (light, dark) = (crate::theme::pal(true).fill, crate::theme::pal(false).fill);
    ui.elements().into_iter().filter(|e| e.fill == light || e.fill == dark).filter_map(|e| e.key).filter(|k| k.starts_with(prefix)).collect()
}

/// Lets the app work until `done` holds, or gives up after a while.
pub fn settle_until(ui: &mut Ui, done: impl Fn(&Ui) -> bool) {
    for _ in 0..50 {
        ui.settle();
        if done(ui) {
            return;
        }
    }
}

/// Lets the drawing finish its motion: fills and positions ease toward where they are going.
pub fn animate(ui: &mut Ui) {
    for _ in 0..180 {
        ui.rt.frame(1.0 / 60.0);
    }
    ui.settle();
}
