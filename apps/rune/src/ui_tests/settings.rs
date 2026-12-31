//! Settings: company, account, dashboard, asset types, email, users, roles, teams, boards,
//! statuses, priorities and ticket numbers.

use super::{PASSWORD, Ui};
use rune::Key;

fn page(name: &str) -> Ui {
    let mut ui = Ui::start("avery");
    ui.settings(name);
    ui
}

#[test]
fn company() {
    let mut ui = page("our company");
    let sql = "SELECT name, phone FROM company";
    ui.retype("company-name", "check works");
    ui.click("save-company");
    let got = ui.rows(sql);
    ui.check("Save company stores what was typed", got[0][0] == "check works", &got);
    ui.retype("company-phone", "555-0199");
    ui.command('s');
    ui.expect("Ctrl+S saves the company too", sql, &[&["check works", "555-0199"]]);
    ui.finish();
}

#[test]
fn account() {
    let mut ui = page("my account");
    let one = |column: &str| format!("SELECT {column} FROM techs t WHERE t.username = 'avery'");
    let theme = "SELECT p.theme FROM tech_prefs p JOIN techs t ON t.id = p.tech_id WHERE t.username = 'avery'";
    ui.choose("theme", 2);
    ui.expect("choosing Uan Light keeps it with the person", theme, &[&["uan-light"]]);
    ui.choose("theme", 1);
    ui.expect("and Uan Dark back", theme, &[&["uan-dark"]]);
    ui.retype("my-email", "avery@example.com");
    ui.click("save-email");
    let email = ui.one(&one("t.email"));
    ui.check("Save email stores the address", email.as_deref() == Some("avery@example.com"), &email);

    let hashed = one("t.password_hash");
    let had = ui.one(&hashed);
    ui.retype("old-password", PASSWORD);
    ui.retype("new-password", "another-sample-pw");
    ui.retype("again-password", "not-the-same-pw");
    ui.click("change-password");
    let (same, refused) = (ui.one(&hashed) == had, ui.refused());
    ui.check("two different new passwords change nothing", same && refused, refused);
    ui.retype("again-password", "another-sample-pw");
    ui.click("change-password");
    let (changed, refused) = (ui.one(&hashed) != had, ui.refused());
    ui.check("Change password stores a new one", changed && !refused, refused);
    ui.finish();
}

#[test]
fn dashboard() {
    let mut ui = page("dashboard");
    let (stale, hours, waits) = ("SELECT stale_days FROM ops_settings", "SELECT long_hours FROM timer_settings", "SELECT parent_waits FROM link_settings");
    ui.retype("stale-days", "9");
    ui.click("save-stale");
    let got = ui.number(stale);
    ui.check("Stale after is stored", got == 9, got);
    let was = ui.number(waits);
    ui.click("parent-waits");
    let now = ui.number(waits);
    ui.check("the parent-waits tick saves at once", now == 1 - was, (was, now));
    ui.retype("long-hours", "12");
    ui.click("save-hours");
    let got = ui.number(hours);
    ui.check("the long-timer hours are stored", got == 12, got);
    ui.finish();
}

#[test]
fn asset_types() {
    let mut ui = page("asset types");
    let fields = |name: &str| format!("SELECT f.name FROM asset_type_fields f JOIN asset_types t ON t.id = f.type_id WHERE t.name = '{name}' AND f.retired = 0 ORDER BY f.position");
    ui.click_button("Open type Mobile");
    let had = ui.rows(&fields("Mobile"));
    ui.check("the sample Mobile type has one field", had.len() == 1, &had);
    ui.click("new-type");
    ui.retype("type-name", "scanner");
    ui.retype("type-field-0", "resolution");
    ui.press(Key::Enter);
    let made = ui.number("SELECT count(*) FROM asset_types WHERE name = 'scanner'");
    let got = ui.rows(&fields("scanner"));
    ui.check("a new asset type is stored with its field", made == 1 && got == [["resolution"]], (made, &got));
    ui.finish();
}

#[test]
fn email() {
    let mut ui = page("email");
    let mail = "SELECT host, port, security, password FROM mail_settings";
    let sent = "SELECT count(*) FROM mail_log WHERE to_address = 'someone@example.com'";
    ui.retype("mail-host", "127.0.0.1");
    ui.retype("mail-port", "1");
    ui.choose("security", 2);
    ui.retype("mail-password", "made-up-mail-pw");
    ui.click("save-mail");
    ui.expect("Save stores the mail server and its new password", mail, &[&["127.0.0.1", "1", "plain", "made-up-mail-pw"]]);
    ui.retype("test-to", "someone@example.com");
    ui.click("send-test");
    ui.wait_for(sent, "1");
    let got = ui.number(sent);
    ui.check("a test email goes into the send log", got == 1, got);
    ui.finish();
}

#[test]
fn users() {
    let mut ui = page("users");
    let person = |name: &str| format!("SELECT name, active, password_hash FROM techs WHERE username = '{name}'");
    let roles = |name: &str| format!("SELECT r.name FROM user_roles ur JOIN roles r ON r.id = ur.role_id JOIN techs t ON t.id = ur.user_id WHERE t.username = '{name}' ORDER BY r.id");
    ui.retype("new-name", "casey check");
    ui.retype("new-username", "casey");
    ui.retype("new-user-password", "casey-sample-pw");
    ui.click_named("checkbox", "New user role Technician");
    ui.click("add-user");
    let (made, got) = (ui.rows(&person("casey")).len(), ui.rows(&roles("casey")));
    ui.check("Add user makes a person with the ticked role", made == 1 && got == [["Technician"]], (made, &got));

    ui.settings("users");
    ui.click_button("Person robin");
    let robin = person("robin");
    let had = ui.rows(&robin)[0].clone();
    ui.retype("set-password", "robin-new-sample-pw");
    ui.click("set-password-button");
    let changed = ui.rows(&robin)[0][2] != had[2];
    ui.check("Set password stores a new one for that person", changed, changed);
    ui.click("set-active");
    let active = ui.rows(&robin)[0][1].clone();
    ui.check("Deactivate turns the person off", active == "0", &active);
    ui.click("set-active");
    let active = ui.rows(&robin)[0][1].clone();
    ui.check("and Reactivate turns them on again", active == "1", &active);
    ui.click("edit-user");
    ui.retype("user-name", "robin renamed");
    ui.click("save-user");
    let name = ui.rows(&robin)[0][0].clone();
    ui.check("Save user stores the changed name", name == "robin renamed", &name);
    ui.finish();
}

#[test]
fn roles() {
    let mut ui = page("roles");
    let role = "SELECT id FROM roles WHERE name = 'checkers' AND deleted = 0";
    let perms = "SELECT count(*) FROM role_grants g JOIN roles r ON r.id = g.role_id WHERE r.name = 'checkers' AND g.granted = 1";
    ui.click("new-role");
    ui.retype("role-name", "checkers");
    let first = ui.keys("perm-")[0].clone();
    ui.click(&first);
    ui.click("save-role");
    let (made, granted) = (ui.rows(role), ui.number(perms));
    ui.check("a new role is saved with the ticked permission", made.len() == 1 && granted == 1, (&made, granted));
    ui.click("delete-role");
    let left = ui.rows(role);
    ui.check("Delete role removes it", left.is_empty(), &left);
    ui.finish();
}

#[test]
fn teams() {
    let mut ui = page("teams");
    let team = |name: &str| format!("SELECT id FROM teams WHERE name = '{name}'");
    let members = "SELECT t.username FROM team_members m JOIN techs t ON t.id = m.tech_id JOIN teams k ON k.id = m.team_id WHERE k.name = 'Projects' ORDER BY 1";
    let projects = ui.number(&team("Projects"));
    let had: Vec<String> = ui.rows(members).into_iter().flatten().collect();
    let avery = ui.number("SELECT id FROM techs WHERE username = 'avery'");
    ui.click(&format!("member-{projects}-{avery}"));
    ui.click(&format!("save-team-{projects}"));
    let now: Vec<String> = ui.rows(members).into_iter().flatten().collect();
    let mut want = had.clone();
    want.push("avery".into());
    want.sort();
    ui.check("Save team stores who is in it", now == want, (&had, &now));
    ui.retype("new-team", "zulu");
    ui.click("add-team");
    let made = ui.rows(&team("zulu"));
    ui.check("Add team makes one", made.len() == 1, &made);
    ui.retype(&format!("team-name-{projects}"), "builds");
    ui.click(&format!("save-team-{projects}"));
    let made = ui.rows(&team("builds"));
    ui.check("and renames one", made.len() == 1, &made);
    ui.finish();
}

#[test]
fn boards() {
    let mut ui = page("boards");
    ui.retype("new-board", "zulu");
    ui.click("add-board");
    let made = ui.rows("SELECT id FROM boards WHERE name = 'zulu'");
    ui.check("Add board makes one", made.len() == 1, &made);
    // The new board is the one shown.
    let board = made.first().map_or(0, |r| r[0].parse().unwrap_or(0));
    ui.retype("new-category", "printers");
    let category = format!("SELECT name, retired FROM categories WHERE board_id = {board}");
    ui.click("add-category");
    ui.expect("Add category puts it on that board", &category, &[&["printers", "0"]]);
    let id = ui.number(&format!("SELECT id FROM categories WHERE board_id = {board}"));
    ui.retype(&format!("category-{id}"), "copiers");
    ui.click(&format!("rename-{id}"));
    ui.expect("Rename stores the category's new name", &category, &[&["copiers", "0"]]);
    ui.click(&format!("retire-category-{id}"));
    ui.expect("Retire retires the category", &category, &[&["copiers", "1"]]);
    let name = format!("SELECT name, retired FROM boards WHERE id = {board}");
    ui.retype("board-name", "yankee");
    ui.click("save-board");
    ui.expect("Save board stores the changed name", &name, &[&["yankee", "0"]]);
    let manager = format!("SELECT manager_id FROM board_managers WHERE board_id = {board}");
    ui.choose("manager", 1);
    ui.click("save-manager");
    let got = ui.rows(&manager);
    ui.check("Save manager stores the board's manager", got.len() == 1 && got[0][0] != "null", &got);
    let policy = format!("SELECT sla_policy_id FROM boards WHERE id = {board}");
    let was = ui.one(&policy);
    ui.choose("policy", 1);
    let now = ui.one(&policy);
    ui.check("choosing an SLA policy saves at once", was.as_deref() == Some("null") && now.as_deref() != Some("null"), (&was, &now));
    ui.click("retire-board");
    ui.expect("Retire board retires it", &name, &[&["yankee", "1"]]);
    ui.finish();
}

#[test]
fn statuses() {
    let mut ui = page("statuses");
    let named = |name: &str| format!("SELECT position, retired FROM ticket_statuses WHERE name = '{name}'");
    let id = |ui: &Ui, name: &str| ui.number(&format!("SELECT id FROM ticket_statuses WHERE name = '{name}'"));
    let open = id(&ui, "Open");
    let had = ui.number(&named("Open"));
    ui.click(&format!("down-{open}"));
    let now = ui.number(&named("Open"));
    ui.check("the arrow moves a status down the order", now > had, (had, now));
    ui.retype(&format!("status-name-{open}"), "parked");
    ui.click(&format!("save-status-{open}"));
    let got = ui.number("SELECT count(*) FROM ticket_statuses WHERE name = 'parked'");
    ui.check("Save stores a status's new name", got == 1, got);

    ui.settings("statuses");
    let open_tickets = "SELECT count(*) FROM tickets t JOIN ticket_statuses s ON s.id = t.status_id WHERE s.name = 'Waiting on vendor'";
    let had = ui.number(open_tickets);
    let vendor = id(&ui, "Waiting on vendor");
    ui.click(&format!("retire-status-{vendor}"));
    ui.click("confirm-retire");
    let retired = ui.rows(&named("Waiting on vendor"))[0][1].clone();
    let left = ui.number(open_tickets);
    ui.check("retiring a status moves its tickets and retires it", retired == "1" && had > 0 && left == 0, (had, left));
    ui.settings("statuses");
    ui.retype("new-status", "triage");
    ui.click("add-status");
    let made = ui.rows(&named("triage"));
    ui.check("Add status makes one", made.len() == 1, &made);
    ui.finish();
}

#[test]
fn priorities() {
    let mut ui = page("priorities");
    let named = |name: &str| format!("SELECT position, retired FROM ticket_priorities WHERE name = '{name}'");
    let id = |ui: &Ui, name: &str| ui.number(&format!("SELECT id FROM ticket_priorities WHERE name = '{name}'"));
    let level = "SELECT value FROM settings WHERE key = 'level_priority_map'";
    let was = ui.rows(level);
    let information = ui.key_named("button", "information alerts open with");
    ui.click(&information);
    ui.click("opt-2");
    ui.click("save-alerts");
    let normal = id(&ui, "Normal").to_string();
    let now = ui.rows(level);
    let first = now.len() == 1 && now[0][0].split(',').next() == Some(&normal);
    ui.check("Save alert priorities stores the map", first, (&was, &now, &normal));
    let high = id(&ui, "High");
    ui.retype(&format!("priority-name-{high}"), "soon");
    ui.click(&format!("save-priority-{high}"));
    let soon = ui.rows(&named("soon"));
    ui.check("Save stores a priority's new name", soon.len() == 1, &soon);
    let had = ui.number(&named("soon"));
    ui.click(&format!("down-{high}"));
    let now = ui.number(&named("soon"));
    ui.check("the arrow makes it less urgent", now > had, (had, now));

    ui.settings("priorities");
    let low = id(&ui, "Low");
    ui.click(&format!("retire-priority-{low}"));
    ui.click("confirm-retire");
    let got = ui.rows(&named("Low"));
    ui.check("retiring a priority asks where its tickets go, then retires it", got[0][1] == "1", &got);
    ui.settings("priorities");
    ui.retype("new-priority", "whenever");
    ui.click("add-priority");
    let made = ui.rows(&named("whenever"));
    ui.check("Add priority makes one", made.len() == 1, &made);
    ui.finish();
}

#[test]
fn numbers() {
    let mut ui = page("ticket numbers");
    let numbering = "SELECT key, value FROM settings WHERE key IN ('ticket_prefix', 'ticket_digits') ORDER BY key";
    let was = ui.rows(numbering);
    ui.retype("digits", "many");
    ui.click("save-numbering");
    let (now, refused) = (ui.rows(numbering), ui.refused());
    ui.check("a number of digits that is not one is refused", now == was && refused, &now);
    ui.retype("prefix", "tic-");
    ui.retype("digits", "4");
    ui.click("save-numbering");
    ui.expect("Save numbering stores the prefix and digits", numbering, &[&["ticket_digits", "4"], &["ticket_prefix", "tic-"]]);
    ui.finish();
}
