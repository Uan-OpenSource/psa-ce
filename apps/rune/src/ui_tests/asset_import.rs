//! Importing assets, as avery: choose a file, see what it would do, change how it is read, import
//! it, and undo the import from the history.

use super::Ui;

const ASSETS: &str = "SELECT name, serial, warranty_end, retired FROM assets WHERE serial IN ('IMP-1','IMP-2') ORDER BY serial";

#[test]
fn a_file_is_looked_at_imported_and_undone() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Assets");
    ui.click("import-assets");
    let client = ui.one("SELECT name FROM clients ORDER BY name LIMIT 1").expect("a client");
    let file = ui.home().join("new.csv");
    std::fs::write(&file, format!("Client,Name,Node type,Serial,Warranty end\n{client},Imported one,PC,IMP-1,31/01/2028\n{client},Imported two,Tablet,IMP-2,\n")).expect("a file");

    ui.pick_next(file.to_str().expect("a path"));
    ui.click("import-file");
    ui.check("both rows are errors: the date is day first, and there is no such type", ui.shows("Nothing to import"), "");
    ui.choose("imp-date", 1);
    ui.check("day first reads the date", ui.shows("Import 1 asset, skip 1 row with errors"), "");
    ui.click("imp-refuse");
    ui.check("the whole file can be refused", ui.shows("Refused: 1 row has an error"), "");
    ui.click("imp-refuse");
    ui.click("imp-types");
    ui.check("the missing type is made", ui.has("new-types") && ui.shows("Import 2 assets"), "");
    ui.check("nothing is saved yet", ui.rows(ASSETS).is_empty(), ui.rows(ASSETS));

    ui.click("imp-confirm");
    ui.expect("the file is imported", ASSETS, &[&["Imported one", "IMP-1", "2028-01-31", "0"], &["Imported two", "IMP-2", "null", "0"]]);
    let batch = ui.one("SELECT id FROM asset_import_batches ORDER BY id DESC LIMIT 1").expect("a batch");
    ui.check("it is in the history", ui.has(&format!("undo-{batch}")) && ui.shows("2 added, 0 updated, 0 unchanged, 0 errors"), "");

    ui.click(&format!("undo-{batch}"));
    ui.check("undone", ui.one(&format!("SELECT undone_at IS NOT NULL FROM asset_import_batches WHERE id = {batch}")).as_deref() == Some("1"), "");
    let left = ui.one("SELECT COUNT(*) FROM assets WHERE serial IN ('IMP-1','IMP-2') AND retired = 0");
    ui.check("the added assets are taken out", left.as_deref() == Some("0"), left);
    ui.click("import-back");
    ui.check("back on the list", ui.has("asset-search"), "");
    ui.finish();
}
