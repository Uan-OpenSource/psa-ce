//! Unsaved changes are asked about before they are dropped: the asset form, a contract being
//! written and the forms of the Settings pages.

use super::Ui;
use super::shared::first_key;
use rune::Key;

#[test]
fn a_changed_asset_form_asks_before_it_is_dropped() {
    let mut ui = Ui::start("avery");
    ui.nav("Assets");
    let first = first_key(&ui, "open-asset-");
    ui.click(&first);
    ui.click("edit-asset");
    ui.nav("Queue");
    ui.check("an unchanged form is left without a question", !ui.has("leave") && !ui.has("asset-form"), "");

    ui.nav("Assets");
    ui.click("add-asset");
    ui.retype("af-name", "half typed");
    ui.nav("Queue");
    ui.check("a changed one asks first", ui.has("leave") && ui.has("asset-form"), "");
    ui.press(Key::Text("n".into()));
    ui.check("N does nothing under the question", ui.has("leave") && !ui.has("nt-title"), "");
    ui.click("leave-stay");
    let typed = ui.element("af-name").and_then(|e| e.text);
    ui.check("Keep editing keeps what was typed", !ui.has("leave") && typed.as_deref() == Some("half typed"), &typed);
    ui.click(&first);
    ui.check("another asset asks too", ui.has("leave"), "");
    ui.press(Key::Escape);
    ui.check("Escape keeps editing", !ui.has("leave") && ui.has("asset-form"), "");
    ui.click("new-menu");
    ui.click("create-client");
    ui.check("so does + New", ui.has("leave"), "");
    ui.click("leave-stay");
    ui.nav("Queue");
    ui.click("leave-drop");
    ui.check("Leave without saving leaves", !ui.has("leave") && !ui.has("asset-form"), "");
    ui.nav("Assets");
    ui.check("and the changes are gone", !ui.has("asset-form"), "");
    ui.finish();
}

#[test]
fn a_changed_contract_asks_before_it_is_dropped() {
    let mut ui = Ui::start("avery");
    ui.nav("Contracts");
    ui.click("ct-edit");
    ui.nav("Queue");
    ui.check("editing with nothing changed is left without a question", !ui.has("leave") && !ui.has("ct-save"), "");

    ui.nav("Contracts");
    ui.click("new-contract");
    ui.nav("Queue");
    ui.check("an untouched new contract too", !ui.has("leave"), "");

    ui.nav("Contracts");
    let rows: Vec<String> = ui.keys("contract-").into_iter().filter(|k| k.trim_start_matches("contract-").parse::<i64>().is_ok()).collect();
    let was = ui.rows("SELECT name FROM contracts ORDER BY id");
    // The untouched new one is still there; back to one that is stored.
    ui.click(&rows[0]);
    ui.click("ct-edit");
    ui.retype("ct-name", "not saved");
    ui.click(&rows[1]);
    ui.check("another contract asks first", ui.has("leave"), "");
    ui.click("leave-stay");
    let typed = ui.element("ct-name").and_then(|e| e.text);
    ui.check("Keep editing keeps it", typed.as_deref() == Some("not saved"), &typed);
    ui.click(&rows[1]);
    ui.click("leave-drop");
    ui.check("Leave without saving opens the other", !ui.has("leave") && !ui.has("ct-name") && ui.rt.state.contracts.selected.map(|id| format!("contract-{id}")).as_ref() == Some(&rows[1]), "");
    ui.click("new-contract");
    ui.retype("ct-name", "not saved either");
    ui.nav("Queue");
    ui.click("leave-drop");
    ui.nav("Contracts");
    let now = ui.rows("SELECT name FROM contracts ORDER BY id");
    ui.check("nothing was stored", now == was && !ui.has("ct-name"), &now);
    ui.finish();
}

/// The settings pages in the menu, in its order.
fn pages(ui: &Ui) -> Vec<String> {
    ui.keys("set-").into_iter().filter(|k| !matches!(k.as_str(), "set-list" | "set-scroll")).collect()
}

/// The first box on the settings page itself.
fn first_box(ui: &Ui) -> Option<String> {
    ui.elements().into_iter().find(|e| e.role == "textbox" && e.rect[0] > 340.0 && e.key.is_some()).and_then(|e| e.key)
}

#[test]
fn every_settings_page_asks_only_when_something_was_typed() {
    let mut ui = Ui::start("avery");
    ui.nav("Settings");
    let pages = pages(&ui);
    assert!(pages.len() > 30, "the menu lists {pages:?}");
    let (mut untouched, mut kept, mut typed_on) = (Vec::new(), Vec::new(), 0);
    for page in &pages {
        let other = if page == "set-account" { "set-company" } else { "set-account" };
        ui.click(page);
        ui.click(other);
        if ui.has("leave") {
            untouched.push(page.clone());
            ui.click("leave-drop");
        }
        ui.click(page);
        // The catalogue's box only searches.
        let Some(key) = first_box(&ui).filter(|_| page != "set-integrations") else { continue };
        let text = |ui: &Ui| ui.element(&key).and_then(|e| e.text);
        let was = text(&ui);
        ui.click(&key);
        ui.type_text("9");
        // A locked box (the Admin role's name) takes nothing.
        if text(&ui) == was {
            continue;
        }
        typed_on += 1;
        ui.click(other);
        if ui.has("leave") {
            ui.click("leave-drop");
            if ui.has("leave") {
                kept.push(format!("{page}: still asking"));
            }
        } else {
            kept.push(format!("{page}: {key}"));
        }
    }
    ui.check("an untouched page is left without a question", untouched.is_empty(), &untouched);
    ui.check("a page typed on asks", kept.is_empty() && typed_on > 20, (&kept, typed_on));
    ui.finish();
}

/// What closing the window is answered with.
fn close(ui: &mut Ui) -> rune::CloseResponse {
    let answer = std::rc::Rc::new(std::cell::Cell::new(rune::CloseResponse::Close));
    let put = answer.clone();
    ui.rt.update(move |s, tx| put.set(crate::close_requested(s, tx)));
    ui.rt.frame(super::DT);
    answer.get()
}

#[test]
fn closing_the_window_asks_about_unsaved_changes() {
    let mut ui = Ui::start("avery");
    ui.nav("Assets");
    let got = close(&mut ui);
    ui.check("with nothing typed the window closes", got == rune::CloseResponse::Close && !ui.has("leave"), "");
    ui.click("add-asset");
    ui.retype("af-name", "half typed");
    let got = close(&mut ui);
    ui.check("with something typed it stays and asks", got == rune::CloseResponse::Defer && ui.has("leave"), "");
    ui.click("leave-stay");
    ui.check("Keep editing keeps it", !ui.has("leave") && ui.has("asset-form"), "");
    ui.finish();
}

#[test]
fn another_row_of_a_settings_page_asks_before_typing_is_dropped() {
    let mut ui = Ui::start("avery");
    ui.nav("Settings");
    ui.click("set-users");
    ui.click_button("Person avery");
    ui.click_button("Person jamie");
    ui.check("an untouched person is left without a question", !ui.has("leave"), "");
    ui.click("edit-user");
    ui.retype("user-name", "not saved");
    ui.click_button("Person avery");
    ui.check("a changed one asks", ui.has("leave"), "");
    ui.click("leave-stay");
    let typed = ui.element("user-name").and_then(|e| e.text);
    ui.check("Keep editing keeps it", typed.as_deref() == Some("not saved"), &typed);
    ui.click_button("Person avery");
    ui.click("leave-drop");
    ui.check("Leave without saving opens the other, on the same page", !ui.has("leave") && !ui.has("user-name") && ui.has("edit-user") && ui.has("add-user"), "");

    ui.click("set-roles");
    ui.click("new-role");
    let role = ui.boxes().into_iter().find(|k| k.contains("role-name")).expect("the role's name");
    ui.retype(&role, "half a role");
    let other = ui.keys("role-").into_iter().find(|k| k.trim_start_matches("role-").parse::<i64>().is_ok()).expect("a role");
    ui.click(&other);
    ui.check("another role asks too", ui.has("leave"), "");
    ui.finish();
}
