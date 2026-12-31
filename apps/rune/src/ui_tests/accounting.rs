//! Accounting, as skyler: every account code typed and saved, then an export batch made from a
//! typed range, and nothing new left to make a batch of.

use super::Ui;
use super::shared::{keys_where, same, shows_key};

#[test]
fn every_account_code_is_saved_and_a_batch_is_made_from_the_range() {
    let mut ui = Ui::start("skyler");
    ui.click("nav-Accounting");
    ui.click("part-Account codes");
    let codes = |ui: &Ui| ui.rows("SELECT code_for, code FROM account_codes ORDER BY id");
    let batches = |ui: &Ui| ui.rows("SELECT from_day, to_day, only_new FROM export_batches ORDER BY id");
    let rows = ui.one("SELECT (SELECT count(*) FROM services) + (SELECT count(*) FROM charge_items)").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0) + 5;
    let fields = keys_where(&ui, |k| k.starts_with("code-"));
    for i in 0..rows {
        let field = fields.get(i).cloned().unwrap_or_else(|| panic!("no code field for row {}", i + 1));
        ui.click(&field);
        ui.type_text(&format!("c{}", i + 100));
    }
    ui.click("save-codes");
    let saved = codes(&ui);
    let wanted: Vec<String> = (0..rows).map(|i| format!("c{}", i + 100)).collect();
    let got: Vec<String> = saved.iter().filter_map(|r| r.get(1).cloned()).collect();
    ui.check("Save codes stores every code typed", got == wanted, format!("{} of {rows}", saved.len()));

    ui.click("part-Export batches");
    ui.retype("batch-from", "2025-01-01");
    ui.retype("batch-to", "2027-12-31");
    ui.press(rune::Key::Enter);
    ui.click("make-batch");
    let made = batches(&ui);
    ui.check("Make the batch takes the typed range, new records only", same(&made, &[&["2025-01-01", "2027-12-31", "1"]]), &made);

    let docs = ui.one("SELECT count(*) FROM export_batch_docs").and_then(|n| n.parse::<i64>().ok()).unwrap_or(0);
    let finalized = ui.one("SELECT count(*) FROM invoices WHERE state = 'finalized'").and_then(|n| n.parse::<i64>().ok()).unwrap_or(0);
    ui.check("the batch holds the finalized invoices and more", docs > finalized && finalized > 0, format!("{docs} records, {finalized} invoices"));

    ui.check("nothing new is left to make a batch of", !shows_key(&ui, "make-batch"), keys_where(&ui, |k| k.starts_with("make")));
    ui.finish();
}
