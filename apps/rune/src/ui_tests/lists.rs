//! What the lists share (columns, sorting, saved views, the menu on a row), and with it: the client
//! page's place after a ticket, a new client scrolled to, the payment link against a stand-in, and
//! the words shown on pointing.

use super::Ui;
use super::drive::centre;
use super::shared::{column, first_key, sign_in_again};
use super::SIZE;
use psa_standin::stripe::FakeStripe;
use rune::Key;

/// The ids of a list's rows, top to bottom.
fn rows(ui: &mut Ui, within: &str, prefix: &str) -> Vec<String> {
    // Rows slide to their new places.
    ui.still();
    let mut found: Vec<(f32, String)> = ui.all(within, &format!("{prefix}*")).iter().filter_map(|e| Some((e.rect[1], e.key.as_deref()?.strip_prefix(prefix)?.to_string()))).collect();
    // By where each is drawn: after a re-order the listing keeps the old order for a while.
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|f| f.1).collect()
}

fn clients(ui: &mut Ui) -> Vec<String> {
    rows(ui, "/client-rows/", "client-")
}

fn right_click(ui: &mut Ui, key: &str) {
    let at = centre(&ui.find("", key));
    ui.right_click_at(at);
}

/// Saves the list as it is as a view.
fn save_view(ui: &mut Ui, screen: &str, name: &str) {
    ui.click(&format!("views-{screen}"));
    ui.click("save-view");
    ui.type_text(name);
    ui.press(Key::Enter);
}

#[test]
fn the_client_list_sorts_chooses_columns_and_keeps_views() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Clients");
    let by_name = column(&ui, "SELECT id FROM clients ORDER BY name COLLATE NOCASE");
    let got = clients(&mut ui);
    ui.check("the list starts in the server's order", got == by_name, got);

    ui.click("sort-name");
    ui.click("sort-name");
    let mut down = by_name.clone();
    down.reverse();
    let got = clients(&mut ui);
    ui.check("two presses on a name sort it downwards", got == down, got);
    ui.click("sort-name");
    let got = clients(&mut ui);
    ui.check("a third gives the list's own order back", got == by_name, got);

    ui.click("cols-clients");
    ui.click("col-phone");
    ui.press(Key::Escape);
    ui.check("a column can be hidden", !ui.has("sort-phone") && ui.has("sort-open"), ui.keys("sort-"));
    ui.click("cols-clients");
    ui.click("col-phone");
    ui.click("up-phone");
    ui.press(Key::Escape);
    let (phone, open) = (ui.at("sort-phone"), ui.at("sort-open"));
    ui.check("and moved", phone.0 < open.0, (phone, open));
    ui.click("cols-clients");
    ui.click("col-name");
    ui.press(Key::Escape);
    ui.check("the first column stays", ui.has("sort-name"), ui.keys("sort-"));

    // A view keeps the search, the sort and the columns.
    ui.retype("client-search", "a");
    ui.click("sort-open");
    save_view(&mut ui, "clients", "busy");
    let config = ui.one("SELECT config FROM saved_views WHERE screen = 'clients' AND name = 'busy'").unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(&config).unwrap_or_default();
    ui.check(
        "Save view stores the filters, sort and columns",
        v["filters"]["text"] == "a" && v["sort"]["column"] == "open" && v["columns"] == serde_json::json!(["name", "phone", "open"]),
        &config,
    );
    ui.click("view-standard");
    ui.press(Key::Escape);
    let search = |ui: &Ui| ui.rt.state.clients.search.text.clone();
    let got = clients(&mut ui);
    ui.check("Standard clears them", search(&ui).is_empty() && got == by_name, (search(&ui), got));
    ui.click("views-clients");
    let id = ui.one("SELECT id FROM saved_views WHERE name = 'busy'").unwrap_or_default();
    ui.click(&format!("view-{id}"));
    ui.check("choosing the view brings them back", search(&ui) == "a", search(&ui));

    ui.click("pin-view");
    ui.click("share-view");
    ui.expect("the owner pins and shares it", "SELECT pinned, shared FROM saved_views WHERE name = 'busy'", &[&["1", "1"]]);
    ui.press(Key::Escape);
    ui.check("a pinned view has its own button", ui.has(&format!("pinned-{id}")), ui.keys("pinned-"));

    ui.click("cols-clients");
    ui.click("col-phone");
    ui.press(Key::Escape);
    ui.click("views-clients");
    ui.click("update-view");
    let config = ui.one("SELECT config FROM saved_views WHERE name = 'busy'").unwrap_or_default();
    ui.check("Update view replaces it with the list as it is", !config.contains("phone"), &config);
    ui.press(Key::Escape);

    // The column choice stays on this computer, beside what is kept already.
    ui.click("nav-Schedule");
    ui.click("layout-table");
    ui.sign_in_as("jamie");
    ui.click("nav-Clients");
    let kept = ui.kept("rune-ui.json");
    ui.check("the choices are kept together", kept.contains("columns_clients") && kept.contains("schedule_tickets"), &kept);
    ui.check("the columns are as they were left", !ui.has("sort-phone") && ui.has("sort-open"), ui.keys("sort-"));
    ui.click("views-clients");
    ui.click(&format!("view-{id}"));
    ui.check("someone else may use a shared view and not change it", search(&ui) == "a" && ui.has("save-view") && !ui.has("update-view") && !ui.has("delete-view"), search(&ui));
    ui.press(Key::Escape);

    sign_in_again(&mut ui, "avery");
    ui.click("nav-Clients");
    ui.click("views-clients");
    ui.click(&format!("view-{id}"));
    ui.click("delete-view");
    ui.expect("Delete view removes it", "SELECT count(*) FROM saved_views", &[&["0"]]);
    ui.check("and the usual list is back", search(&ui).is_empty(), search(&ui));
    ui.finish();
}

#[test]
fn a_right_click_on_a_row_opens_its_menu() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Clients");
    let second = clients(&mut ui)[1].clone();
    right_click(&mut ui, &format!("client-{second}"));
    ui.check("a client's menu", ui.has("row-open") && ui.has("row-tickets") && ui.has("row-new-ticket"), ui.keys("row-"));
    ui.press(Key::Escape);
    ui.check("Escape closes it", !ui.has("row-menu"), ui.keys("row-"));
    right_click(&mut ui, &format!("client-{second}"));
    ui.click("row-open");
    let chosen = ui.rt.state.clients.selected.map(|i| i.to_string());
    ui.check("Open shows that client", chosen == Some(second.clone()), chosen);
    right_click(&mut ui, &format!("client-{second}"));
    ui.click("row-tickets");
    let narrowed = ui.rt.state.queue.client.as_ref().map(|c| c.0.to_string());
    ui.check("Show tickets opens the Queue on them", narrowed == Some(second.clone()), narrowed);

    ui.click("nav-Assets");
    let first = first_key(&ui, "open-asset-");
    let id = first.trim_start_matches("open-asset-").to_string();
    right_click(&mut ui, &format!("asset-{id}"));
    ui.click("row-retire");
    let retired = ui.one(&format!("SELECT retired FROM assets WHERE id = {id}"));
    ui.check("Retire in an asset's menu retires it", retired.as_deref() == Some("1"), retired);

    ui.click("nav-Invoices");
    ui.click("figure-open");
    let invoice = rows(&mut ui, "/invoice-rows/", "invoice-").into_iter().next().expect("an open invoice");
    right_click(&mut ui, &format!("invoice-{invoice}"));
    ui.check("a finalized invoice's menu has its PDF", ui.has("row-pdf"), ui.keys("row-"));
    ui.click("row-client");
    let theirs = column(&ui, &format!("SELECT DISTINCT client_id FROM invoices WHERE id = {invoice}"));
    let listed = ui.rt.state.invoices.client.map(|c| c.to_string());
    ui.check("and narrows the list to its client", listed.as_ref() == theirs.first(), (listed.clone(), &theirs));
    ui.finish();
}

#[test]
fn assets_invoices_and_users_sort_and_keep_views() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Assets");
    ui.click("state-all");
    ui.click("cols-assets");
    ui.click("col-serial");
    ui.press(Key::Escape);
    ui.check("an asset column is hidden", !ui.has("sort-serial"), ui.keys("sort-"));
    ui.click("sort-client");
    save_view(&mut ui, "assets", "everything");
    ui.press(Key::Escape);
    ui.click("views-assets");
    ui.click("view-standard");
    ui.check("Standard is active assets in their own order", ui.rt.state.assets.state == "active" && ui.rt.state.assets.sort.is_empty() && ui.has("sort-serial"), ui.rt.state.assets.state);
    ui.click(&first_key(&ui, "view-1"));
    let a = &ui.rt.state.assets;
    let got = (a.state, a.sort, ui.has("sort-serial"));
    ui.check("an asset view brings back the filter, sort and columns", got == ("all", "client", false), got);
    ui.press(Key::Escape);

    ui.click("nav-Invoices");
    ui.click("sort-total");
    let shown: Vec<String> = rows(&mut ui, "/invoice-rows/", "invoice-");
    let total = |ui: &Ui, id: &str| ui.number(&format!("SELECT sum(amount + tax) FROM invoice_lines WHERE invoice_id = {id}"));
    let totals: Vec<i64> = shown.iter().map(|id| total(&ui, id)).collect();
    ui.check("invoices sort by total", totals.len() > 2 && totals.is_sorted(), &totals);
    ui.click(&format!("invoice-{}", shown[0]));
    ui.press(Key::Down);
    let at = ui.rt.state.invoices.selected.map(|i| i.to_string());
    ui.check("the arrow keys step in the order shown", at.as_ref() == shown.get(1), (at.clone(), &shown));
    ui.click("figure-open");
    save_view(&mut ui, "invoices", "owing");
    let config = ui.one("SELECT config FROM saved_views WHERE screen = 'invoices'").unwrap_or_default();
    ui.check("an invoice view keeps the set shown", config.contains("\"setOf\":\"open\""), &config);
    ui.press(Key::Escape);

    ui.settings("users");
    ui.click("sort-username");
    ui.click("sort-username");
    let people = rows(&mut ui, "/table/", "user-");
    let want = column(&ui, "SELECT id FROM techs ORDER BY username DESC");
    ui.check("users sort by username", people == want, (&people, &want));
    ui.click("cols-users");
    ui.click("col-email");
    ui.press(Key::Escape);
    ui.check("a user column is hidden", !ui.has("sort-email") && ui.has("sort-last"), ui.keys("sort-"));
    save_view(&mut ui, "users", "short");
    ui.expect("a users view is saved", "SELECT name FROM saved_views WHERE screen = 'users'", &[&["short"]]);
    ui.finish();
}

#[test]
fn the_client_page_keeps_its_place_and_a_new_client_is_scrolled_to() {
    let mut ui = Ui::start("avery");
    // Enough clients that the list has to scroll.
    ui.write_data(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 40) \
         INSERT INTO clients(name, phone, notes) SELECT printf('Filler %02d', i), '', '' FROM n",
    );
    ui.click("nav-Clients");
    ui.still();
    ui.retype("client-search", "cedar");
    ui.still();
    let id = ui.rt.state.clients.selected.expect("a client");
    let scroll = format!("client-scroll-{id}");
    let place = |ui: &Ui| ui.find("/client-page/", "card-Prepaid hours").rect[1];
    let top = place(&ui);
    let page = centre(&ui.find("/client-page/", &scroll));
    ui.wheel(page, -150.0);
    let was = place(&ui);
    ui.check("the page scrolls", was < top - 100.0, (top, was));

    // Into a ticket as a press on one in the page does, and back.
    let ticket = ui.number(&format!("SELECT id FROM tickets WHERE client_id = {id} LIMIT 1"));
    crate::ticket::open(&mut ui.rt.state, ticket);
    ui.still();
    ui.click("back");
    ui.still();
    let now = place(&ui);
    ui.check("back from a ticket the page is where it was", (now - was).abs() < 2.0, (was, now));

    ui.click("client-new-ticket");
    ui.still();
    ui.click("nt-cancel");
    ui.still();
    let now = place(&ui);
    ui.check("and back from New ticket", (now - was).abs() < 2.0, (was, now));

    ui.click("new-client");
    ui.still();
    ui.type_text("zz made now");
    ui.press(Key::Enter);
    ui.still();
    let made = ui.number("SELECT id FROM clients WHERE name = 'zz made now'");
    let row = ui.find("/client-rows/", &format!("client-{made}"));
    ui.check("a new client is scrolled to in the list", row.visible[3] > 0.0 && row.rect[1] + row.rect[3] <= SIZE.1 + 1.0, (row.rect, row.visible));
    ui.finish();
}

#[test]
fn a_payment_link_is_made_against_the_stand_in() {
    let stripe = FakeStripe::start("sk_test_standin");
    let mut ui = Ui::start("avery");
    ui.settings("stripe");
    ui.retype("int-base_url", &stripe.base_url());
    ui.retype("int-secret_key", "sk_test_standin");
    ui.click("save-integration");
    ui.click("switched-on");
    ui.click("nav-Invoices");
    ui.click("figure-open");
    ui.still();
    ui.check("an open invoice with no link offers one", ui.has("make-link") && !ui.has("link"), ui.keys("make"));
    ui.click("make-link");
    ui.still();
    let link = ui.element("link").and_then(|e| e.text).unwrap_or_default();
    ui.check("Make payment link shows the link", link.starts_with("Payment link for $"), &link);
    ui.check("and the button goes", !ui.has("make-link"), ui.keys("make"));
    let made = stripe.state.lock().expect("the stand-in").links.len();
    ui.check("the stand-in made one link", made == 1, made);
    ui.finish();
}

#[test]
fn pointing_says_times_clashes_how_to_book_and_what_a_figure_is() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Dashboard");
    let help = ui.element("figure-at_risk").and_then(|e| e.help).unwrap_or_default();
    ui.check("a dashboard figure says what it counts", help == "SLA at risk (70% of the time used)", &help);

    ui.click("nav-Schedule");
    ui.still();
    let how = ui.element("how").and_then(|e| e.help).unwrap_or_default();
    ui.check("the schedule says how to book", how.starts_with("Drag a ticket onto a time, or press Book."), &how);
    ui.click("view-people");
    ui.still();
    let blocks: Vec<String> = ui.keys("e").into_iter().filter(|k| k[1..].parse::<i64>().is_ok()).collect();
    let helps: Vec<String> = blocks.iter().filter_map(|k| ui.element(k).and_then(|e| e.help)).collect();
    ui.check("a block says its times", !helps.is_empty() && helps.iter().all(|h| h.lines().count() >= 3 && h.contains(':')), &helps);
    ui.finish();
}
