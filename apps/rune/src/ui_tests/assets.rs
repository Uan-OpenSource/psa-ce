//! The Assets screen, as robin: search, change an asset and its own fields, refuse a bad
//! warranty, retire and restore, filter by client, sort by name, and add one.

use super::Ui;
use super::shared::{choose, client_names, column, first_key};
use rune::Key;

/// (id, client, name, serial, warranty end, retired) of the first asset the filter finds.
fn asset(ui: &Ui, filter: &str) -> Option<Vec<String>> {
    ui.rows(&format!("SELECT a.id, c.name, a.name, a.serial, a.warranty_end, a.retired FROM assets a JOIN clients c ON c.id = a.client_id WHERE {filter}")).into_iter().next()
}

fn ad_ws_01(ui: &Ui) -> Option<Vec<String>> {
    asset(ui, "a.name = 'AD-WS-01'")
}

fn retired_ids(ui: &Ui) -> Vec<String> {
    column(ui, "SELECT id FROM assets WHERE retired = 1 ORDER BY id")
}

/// Opens the first row and retires it. The asset that was retired, when exactly one was.
fn retire_first(ui: &mut Ui) -> Option<Vec<String>> {
    let row = first_key(ui, "open-asset-");
    ui.click(&row);
    let was = retired_ids(ui);
    ui.click("retire-asset");
    let now: Vec<String> = retired_ids(ui).into_iter().filter(|r| !was.contains(r)).collect();
    if now.len() == 1 { asset(ui, &format!("a.id = {}", now[0])) } else { None }
}

#[test]
fn the_assets_screen_changes_retires_filters_sorts_and_adds() {
    let mut ui = Ui::start("robin");
    ui.click("nav-Assets");

    ui.retype("asset-search", "ad-ws-01");
    let first = first_key(&ui, "open-asset-");
    ui.click(&first);
    ui.click("edit-asset");
    ui.retype("af-serial", "sample-1");
    ui.retype("af-own-Memory GB", "32");
    ui.press(Key::Enter);
    let got = ad_ws_01(&ui);
    let memory = column(&ui, "SELECT v.value FROM asset_values v JOIN asset_type_fields f ON f.id = v.field_id WHERE v.asset_id = (SELECT id FROM assets WHERE name = 'AD-WS-01') AND f.name = 'Memory GB'");
    ui.check("an asset is changed, its own fields too", got.as_ref().is_some_and(|g| g[3] == "sample-1") && memory == ["32"], (&got, &memory));

    ui.click("edit-asset");
    ui.retype("af-warranty", "soon");
    ui.click("af-save");
    let warranty = ad_ws_01(&ui).map(|a| a[4].clone());
    ui.check("a warranty that is no date is refused", warranty.is_some() && warranty == got.as_ref().map(|g| g[4].clone()), (&warranty, &got));
    ui.press(Key::Escape);
    ui.check("Escape on a changed form asks first", ui.has("leave") && ui.has("asset-form"), "");
    ui.click("leave-drop");
    ui.check("and then closes the form, not the asset", !ui.has("asset-form") && ui.has("retire-asset"), "");

    ui.click("retire-asset");
    let now = ad_ws_01(&ui);
    ui.check("Retire retires it", now.as_ref().is_some_and(|a| a[5] == "1"), &now);
    ui.click("close-asset");
    ui.click("state-retired");
    let first = first_key(&ui, "open-asset-");
    ui.click(&first);
    ui.click("retire-asset");
    let now = ad_ws_01(&ui);
    ui.check("it is listed under Retired, and Restore brings it back", now.as_ref().is_some_and(|a| a[5] == "0"), &now);
    ui.click("close-asset");
    ui.click("state-active");

    ui.retype("asset-search", "");
    ui.click("asset-search");
    ui.press(Key::Escape);
    choose(&mut ui, "pick-asset-client", 2);
    let got = retire_first(&mut ui);
    let second = client_names(&ui).get(1).cloned().unwrap_or_default();
    ui.check("the client filter narrows the list", got.as_ref().is_some_and(|g| g[1] == second), format!("{got:?}, wanted {second}"));
    ui.click("retire-asset");
    ui.click("close-asset");
    choose(&mut ui, "pick-asset-client", 0);
    ui.click("sort-name");
    ui.click("sort-name");
    let got = retire_first(&mut ui);
    let got_id = got.as_ref().map(|g| g[0].clone()).unwrap_or_else(|| "0".into());
    let last = column(&ui, &format!("SELECT name FROM assets WHERE retired = 0 OR id = {got_id} ORDER BY name COLLATE NOCASE DESC LIMIT 1")).pop().unwrap_or_default();
    ui.check("the Name column sorts both ways", got.as_ref().is_some_and(|g| g[2] == last), format!("{got:?}, wanted {last}"));
    ui.click("retire-asset");
    ui.click("close-asset");

    let before = column(&ui, "SELECT count(*) FROM assets")[0].clone();
    ui.click("add-asset");
    choose(&mut ui, "pick-af-client", 0);
    ui.retype("af-name", "window asset");
    ui.retype("af-serial", "sample-2");
    ui.press(Key::Enter);
    let made = asset(&ui, "a.name = 'window asset'");
    let first_client = client_names(&ui).into_iter().next().unwrap_or_default();
    let count = column(&ui, "SELECT count(*) FROM assets")[0].clone();
    ui.check(
        "Add asset adds it for the chosen client",
        made.as_ref().is_some_and(|m| m[1..4] == [first_client.as_str(), "window asset", "sample-2"]) && count == (before.parse::<i64>().unwrap_or(-2) + 1).to_string(),
        (&made, &count),
    );
    ui.finish();
}
