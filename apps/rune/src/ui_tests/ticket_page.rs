//! The ticket page's changes beyond status, priority and assignee: what it is filed under, its
//! team and watchers, checklists, linked tickets and assets.

use super::Ui;
use super::shared::{choose, first_numbered, shows_key};
use rune::Key;

/// The first ticket of the queue, opened; its id.
fn open(ui: &mut Ui) -> String {
    ui.click("nav-Queue");
    let row = first_numbered(ui, "t");
    ui.click(&row);
    row[1..].to_string()
}

fn field(ui: &Ui, id: &str, name: &str) -> String {
    ui.one(&format!("SELECT {name} FROM tickets WHERE id = {id}")).unwrap_or_default()
}

fn enter(ui: &mut Ui, key: &str, text: &str) {
    ui.retype(key, text);
    ui.press(Key::Enter);
}

/// Picks the row of the open drop-down with these words.
fn option(ui: &mut Ui, words: &str) {
    let row = ui.elements().into_iter().filter(|e| e.accessible_name.as_deref() == Some(words)).filter_map(|e| e.key).find(|k| k.starts_with("opt-"));
    let row = row.unwrap_or_else(|| panic!("no {words} in the list"));
    ui.click(&row);
}

#[test]
fn a_ticket_is_refiled_and_followed() {
    let mut ui = Ui::start("avery");
    let id = open(&mut ui);

    let was = field(&ui, &id, "board_id");
    let other = ui.one(&format!("SELECT name FROM boards WHERE id <> {was} AND retired = 0 ORDER BY id LIMIT 1")).expect("a second board");
    ui.click("pick-board");
    option(&mut ui, &other);
    let now = field(&ui, &id, "board_id");
    ui.check("the board is changed", now != was, (&was, &now));
    ui.write_data(&format!("INSERT INTO categories (board_id, name) VALUES ({now}, 'zz check')"));
    ui.click("nav-Queue");
    ui.click(&format!("t{id}"));
    ui.click("pick-category");
    option(&mut ui, "zz check");
    let got = ui.rows(&format!("SELECT c.name FROM tickets t JOIN categories c ON c.id = t.category_id WHERE t.id = {id}"));
    ui.check("the category is chosen", got == [["zz check"]], &got);

    enter(&mut ui, "due", "2027-02-03 16:30");
    let due = field(&ui, &id, "datetime(due_at, 'unixepoch', 'localtime')");
    ui.check("the due date is set", due == "2027-02-03 16:30:00", &due);
    enter(&mut ui, "due", "next week");
    ui.check("a date that cannot be read is refused", ui.refused() && field(&ui, &id, "due_at") != "null", "due");
    ui.click("clear-due");
    let due = field(&ui, &id, "due_at");
    ui.check("Clear takes the due date away", due == "null", &due);

    let tagged = format!("SELECT count(*) FROM ticket_tags WHERE ticket_id = {id}");
    let had = ui.number(&tagged);
    enter(&mut ui, "new-tag", "zz-check");
    ui.check("a tag is added", ui.number(&tagged) == had + 1 && ui.shows("zz-check ✕"), ui.number(&tagged));
    ui.click_button("Remove tag zz-check");
    ui.check("and removed", ui.number(&tagged) == had, ui.number(&tagged));

    ui.click("waiting-client");
    let reply = field(&ui, &id, "reply");
    ui.check("it waits on the client", reply == "waiting_on_client", &reply);
    ui.click("waiting-us");
    let reply = field(&ui, &id, "reply");
    ui.check("and on us again", reply == "waiting_on_us", &reply);

    choose(&mut ui, "pick-team", 1);
    let team = field(&ui, &id, "team_id");
    ui.check("the ticket is put in a team", team != "null", &team);
    choose(&mut ui, "pick-team", 0);
    let team = field(&ui, &id, "team_id");
    ui.check("and taken out", team == "null", &team);

    let watchers = format!("SELECT tech_id FROM ticket_watchers WHERE ticket_id = {id} ORDER BY tech_id");
    let had = ui.rows(&watchers).len();
    ui.click("watch");
    ui.check("Watch adds me", ui.rows(&watchers).len() == had + 1, ui.rows(&watchers));
    choose(&mut ui, "pick-add-watcher", 0);
    ui.check("a watcher is added", ui.rows(&watchers).len() == had + 2, ui.rows(&watchers));
    let other = ui.keys("unwatch-")[0].clone();
    ui.click(&other);
    ui.check("and removed", ui.rows(&watchers).len() == had + 1, ui.rows(&watchers));
    ui.finish();
}

#[test]
fn a_ticket_gets_a_checklist_links_and_an_asset() {
    let mut ui = Ui::start("avery");
    ui.write_data("INSERT INTO checklist_templates (name) VALUES ('zz steps')");
    ui.write_data("INSERT INTO checklist_template_items (template_id, position, text) SELECT id, 1, 'zz first step' FROM checklist_templates WHERE name = 'zz steps'");
    let id = open(&mut ui);

    ui.click("pick-add-checklist");
    option(&mut ui, "zz steps");
    let item = ui.one(&format!("SELECT i.id FROM ticket_checklist_items i JOIN ticket_checklists c ON c.id = i.checklist_id WHERE c.ticket_id = {id} AND i.text = 'zz first step'")).expect("the checklist was not added");
    let ticks = format!("SELECT done FROM checklist_ticks WHERE item_id = {item} ORDER BY id");
    ui.click(&format!("item-{item}"));
    ui.check("an item is ticked", ui.rows(&ticks) == [["1"]], ui.rows(&ticks));
    ui.click(&format!("item-{item}"));
    ui.check("and unticked", ui.rows(&ticks) == [["1"], ["0"]], ui.rows(&ticks));

    // Another ticket of the same client, linked as a child, then unlinked.
    let other = ui.one(&format!("SELECT number FROM tickets WHERE client_id = (SELECT client_id FROM tickets WHERE id = {id}) AND id <> {id} AND id NOT IN (SELECT child_id FROM ticket_links) LIMIT 1")).expect("another ticket");
    enter(&mut ui, "link-ref", &other);
    let links = format!("SELECT child_id FROM ticket_links WHERE parent_id = {id}");
    let got = ui.rows(&links);
    ui.check("a ticket is linked as a child", got.len() == 1 && ui.has("children-done"), &got);
    let child = got.first().map(|r| r[0].clone()).unwrap_or_default();
    ui.click(&format!("open-linked-{child}"));
    ui.check("pressing it opens it", ui.rt.state.ticket.id.to_string() == child, ui.rt.state.ticket.id);
    ui.check("which shows its parent", shows_key(&ui, &format!("linked-{id}")), "parent");
    ui.click(&format!("open-linked-{id}"));
    ui.click(&format!("unlink-{child}"));
    ui.check("Unlink takes the link away", ui.rows(&links).is_empty(), ui.rows(&links));

    let linked = format!("SELECT asset_id FROM ticket_assets WHERE ticket_id = {id} AND removed_at IS NULL");
    let had = ui.rows(&linked).len();
    choose(&mut ui, "pick-link-asset", 0);
    let got = ui.rows(&linked);
    ui.check("an asset is linked", got.len() == had + 1, &got);
    let unlink = ui.keys("unlink-asset-")[0].clone();
    ui.click(&unlink);
    ui.check("and unlinked", ui.rows(&linked).len() == had, ui.rows(&linked));
    ui.finish();
}

#[test]
fn a_ticket_is_merged_into_another_of_its_client() {
    let mut ui = Ui::start("avery");
    let id = open(&mut ui);
    // Another open ticket of the client, not already merged.
    let into = ui.one(&format!("SELECT id FROM tickets WHERE client_id = (SELECT client_id FROM tickets WHERE id = {id}) AND id <> {id} AND merged_into IS NULL ORDER BY id DESC LIMIT 1")).expect("another ticket");
    let reference = ui.one(&format!("SELECT number FROM tickets WHERE id = {into}")).expect("its number");
    ui.click("merge");
    ui.click("merge-search");
    ui.type_text(&reference);
    ui.click(&format!("into-{into}"));
    let before = field(&ui, &id, "merged_into");
    ui.check("choosing only previews", before == "null" && ui.has("merge-preview"), &before);
    ui.click("merge-now");
    let now = field(&ui, &id, "merged_into");
    ui.check("Merge merges it", now == into, &now);
    ui.check("and shows the ticket that stays, listing the merged one", ui.rt.state.ticket.id.to_string() == into && ui.has(&format!("merged-from-{id}")), ui.rt.state.ticket.id);
    ui.click(&format!("open-merged-{id}"));
    ui.check("the merged ticket says where it went and takes no changes", ui.has("merged-into") && !ui.has("merge") && !ui.has("composer") && !ui.has("pick-board"), "merged");
    ui.click(&format!("open-merged-{into}"));
    ui.check("and links back", ui.rt.state.ticket.id.to_string() == into, ui.rt.state.ticket.id);
    ui.finish();
}

#[test]
fn charges_are_added_and_removed_and_time_rules_are_previewed() {
    let mut ui = Ui::start("avery");
    let labour = ui.one("SELECT id FROM charge_items WHERE unit = 'hour' AND retired = 0 ORDER BY id LIMIT 1").expect("a labour item");
    let name = ui.one(&format!("SELECT name FROM charge_items WHERE id = {labour}")).unwrap_or_default();
    ui.write_data("DELETE FROM time_rules");
    ui.write_data("INSERT INTO time_rules (work_type_id, min_minutes, round_minutes, require_note) SELECT id, 60, 15, 0 FROM work_types WHERE retired = 0");
    let id = open(&mut ui);
    let charges = format!("SELECT id FROM charges WHERE ticket_id = {id} AND removed_at IS NULL ORDER BY id");

    ui.retype("log-minutes", "10");
    ui.check("the time rules' verdict shows before the time is logged", ui.has("log-preview"), "preview");

    let had = ui.rows(&charges).len();
    ui.click("pick-charge-item");
    let row = ui.elements().into_iter().filter(|e| e.accessible_name.as_deref().is_some_and(|n| n.starts_with(&name))).filter_map(|e| e.key).find(|k| k.starts_with("opt-")).expect("the item in the list");
    ui.click(&row);
    ui.retype("charge-quantity", "30");
    ui.retype("charge-text", "zz visit");
    ui.click("add-charge");
    let now = ui.rows(&charges);
    ui.check("Add charge adds it", now.len() == had + 1, &now);
    let added = now.last().map(|r| r[0].clone()).unwrap_or_default();
    ui.click(&format!("remove-charge-{added}"));
    ui.check("Remove takes it off", ui.rows(&charges).len() == had, ui.rows(&charges));

    // An update's time, charged as it is added.
    ui.retype("note", "zz charged update");
    ui.retype("update-minutes", "20");
    ui.check("the update has its own verdict", ui.has("update-preview"), "preview");
    ui.click("pick-update-charge");
    ui.click("opt-1");
    let had = ui.rows(&charges).len();
    ui.click("add-update");
    let now = ui.rows(&charges);
    ui.check("Charge the time as charges the update's time", now.len() == had + 1, &now);
    ui.finish();
}
