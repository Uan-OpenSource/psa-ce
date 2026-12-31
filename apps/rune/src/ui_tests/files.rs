//! What is saved on this computer, the Documents page and the logo. A dialog is answered by the
//! test's own pick file, and nothing is ever opened: what would have been is kept.

use super::Ui;
use std::fs;
use std::path::PathBuf;

/// The files in a folder of the documents folder that end in `ext` and begin with `starts`.
pub fn made(ui: &Ui, sub: &str, ext: &str, starts: &[u8]) -> Vec<String> {
    let folder = ui.home().join("Documents").join(sub);
    let Ok(entries) = fs::read_dir(&folder) else { return Vec::new() };
    let mut names: Vec<String> = entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(ext) && fs::read(folder.join(n)).is_ok_and(|b| b.starts_with(starts))).collect();
    names.sort();
    names
}

/// The documents folder someone chose, as this computer keeps it.
fn chosen(ui: &Ui) -> Option<String> {
    let kept = fs::read(ui.home().join("desktop.json")).ok()?;
    let kept: serde_json::Value = serde_json::from_slice(&kept).expect("desktop.json");
    kept["documents"].as_str().map(str::to_string)
}

fn text(path: PathBuf) -> String {
    path.to_str().expect("a text path").to_string()
}

#[test]
fn documents() {
    let mut ui = Ui::start("avery");
    let folder = text(ui.home().join("chosen folder"));
    ui.settings("documents");
    ui.pick_next(&folder);
    ui.click("choose-folder");
    let got = chosen(&ui);
    let ok = got.as_deref() == Some(&folder) && PathBuf::from(&folder).is_dir();
    ui.check("Choose folder keeps the chosen folder on this computer", ok, &got);
    let locked = ui.home().join("locked");
    fs::create_dir_all(&locked).expect("a folder");
    set_writable(&locked, false);
    ui.pick_next(&text(locked.clone()));
    ui.click("choose-folder");
    let (got, refused) = (chosen(&ui), ui.refused());
    ui.check("a folder PSA cannot save in is refused", got.as_deref() == Some(&folder) && refused, &got);
    ui.pick_next("");
    ui.click("choose-folder");
    let got = chosen(&ui);
    ui.check("cancelling the chooser changes nothing", got.as_deref() == Some(&folder), &got);
    ui.click("default-folder");
    let got = chosen(&ui);
    ui.check("Use the default folder forgets the choice", got.is_none(), &got);
    set_writable(&locked, true);
    ui.finish();
}

#[cfg(unix)]
fn set_writable(folder: &std::path::Path, yes: bool) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(folder, fs::Permissions::from_mode(if yes { 0o700 } else { 0o500 })).expect("permissions");
}

/// On Windows a file stands where the folder would be made, which refuses it as well.
#[cfg(not(unix))]
fn set_writable(folder: &std::path::Path, yes: bool) {
    if !yes {
        let _ = fs::remove_dir(folder);
        fs::write(folder, "").expect("a file");
    }
}

/// The logo's colour.
const LIME: [u8; 3] = [0xa6, 0xd2, 0x30];

/// A small lime PNG.
fn png() -> Vec<u8> {
    let (w, h) = (120u32, 40u32);
    let rgba: Vec<u8> = (0..w * h).flat_map(|_| [LIME[0], LIME[1], LIME[2], 255]).collect();
    rune::Pixels::from_rgba(w, h, rgba).to_png().expect("a PNG")
}

#[test]
fn logo() {
    let mut ui = Ui::start("avery");
    let logo = "SELECT length(logo), logo_kind FROM company";
    let picture = ui.home().join("logo.png");
    fs::write(&picture, png()).expect("the picture");
    let other = ui.home().join("not-a-logo.png");
    fs::write(&other, "words").expect("the other file");
    ui.settings("our company");
    ui.pick_next(&text(other));
    ui.click("choose-logo");
    let (got, refused) = (ui.rows(logo), ui.refused());
    ui.check("a file that is not a picture is refused as a logo", got[0][0] == "null" && refused, &got);
    ui.pick_next(&text(picture.clone()));
    ui.click("choose-logo");
    let got = ui.rows(logo);
    let size = fs::metadata(&picture).expect("the picture").len().to_string();
    ui.check("choosing a PNG stores it as the logo", got[0][0] == size, &got);
    let drawn = ui.element("logo-picture").filter(|e| e.rect[2] > 8.0 && e.rect[3] >= 20.0);
    let colour = ui.rt.state.settings.logo_picture().and_then(|p| p.to_png().ok()).and_then(|p| rune::raster_rgba_contain(&p, 512, 192, rune::ImageLimits::default()).ok()).map(|(_, _, rgba)| rgba[..3].to_vec());
    ui.check("the logo's picture is drawn", drawn.is_some() && colour.as_deref() == Some(&LIME[..]), (drawn.map(|e| e.rect), &colour));
    ui.click("remove-logo");
    let got = ui.rows(logo);
    ui.check("Remove logo takes it off", got[0][0] == "null", &got);
    ui.finish();
}

/// The first finalized invoice in the list, opened.
fn finalized_invoice(ui: &mut Ui) {
    ui.nav("Invoices");
    let row = ui.first_named("button", "INV-");
    ui.click_named("button", &row);
}

#[test]
fn invoice_file() {
    let mut ui = Ui::start("avery");
    finalized_invoice(&mut ui);
    ui.click("open-pdf");
    let pdfs = made(&ui, "Invoices", ".pdf", b"%PDF");
    let ok = pdfs.len() == 1 && pdfs[0].starts_with("INV-") && ui.was_opened(false, &pdfs[0]);
    ui.check("Open PDF saves the invoice's PDF and opens it", ok, &pdfs);
    ui.click("show-pdf");
    let pdfs = made(&ui, "Invoices", ".pdf", b"%PDF");
    let ok = !pdfs.is_empty() && ui.was_opened(true, &pdfs[0]);
    ui.check("Show in folder shows the saved PDF", ok, &pdfs);
    ui.finish();
}

#[test]
fn report_file() {
    let mut ui = Ui::start("avery");
    ui.nav("Reports");
    ui.click_button("Tickets report");
    let csv = |ui: &Ui| made(ui, "Reports", ".csv", b"");
    let pdf = |ui: &Ui| made(ui, "Reports", ".pdf", b"%PDF");
    ui.click("report-save-csv");
    let got = csv(&ui);
    ui.check("Save CSV saves the report in Reports", got.len() == 1 && got[0].starts_with("tickets-"), &got);
    ui.click("report-save-pdf");
    let got = pdf(&ui);
    let ok = got.len() == 1 && !ui.was_opened(false, &got[0]);
    ui.check("Save PDF saves it without opening it", ok, &got);
    ui.click("report-open-pdf");
    let got = pdf(&ui);
    let ok = !got.is_empty() && ui.was_opened(false, &got[0]);
    ui.check("Open PDF opens it", ok, &got);
    ui.finish();
}

#[test]
fn asset_file() {
    let mut ui = Ui::start("avery");
    ui.nav("Assets");
    let exports = |ui: &Ui| made(ui, "Exports", ".csv", b"");
    ui.click("export-csv");
    let names: Vec<String> = exports(&ui).into_iter().filter(|n| n.starts_with("assets-")).collect();
    let lines = names.first().and_then(|n| fs::read(ui.home().join("Documents").join("Exports").join(n)).ok()).map_or(0, |b| b.split(|c| *c == b'\n').filter(|l| !l.is_empty()).count());
    let all = exports(&ui);
    ui.check("Export CSV saves the list in Exports", names.len() == 1 && lines > 20, &all);
    let mine = text(ui.home().join("my assets"));
    ui.pick_next(&mine);
    ui.click("export-to");
    let saved = PathBuf::from(format!("{mine}.csv")).exists();
    ui.check("Export to... saves where the person chose, as a CSV", saved, &mine);
    ui.click("import-template");
    let got = exports(&ui);
    ui.check("Import template saves the template", got.iter().any(|n| n == "asset-import-template.csv"), &got);
    ui.finish();
}

#[test]
fn schedule_file() {
    let mut ui = Ui::start("avery");
    ui.nav("Schedule");
    ui.click("export-ical");
    let got = made(&ui, "Exports", ".ics", b"BEGIN:VCALENDAR");
    ui.check("Export iCal saves the schedule as a calendar file", got.len() == 1, &got);
    ui.finish();
}

#[test]
fn quote_file() {
    let mut ui = Ui::start("avery");
    ui.nav("Quotes");
    // The first quote in the list that has been sent and awaits an answer.
    let rows: Vec<String> = ui.keys("quote-").into_iter().filter(|k| k["quote-".len()..].parse::<i64>().is_ok()).collect();
    for row in rows {
        ui.click(&row);
        if ui.has("qt-accepted") {
            break;
        }
    }
    let version = ui.keys("qt-pdf-").first().cloned().expect("a sent quote with a version");
    let pdfs = |ui: &Ui| made(ui, "Quotes", ".pdf", b"%PDF");
    ui.click(&version);
    let got = pdfs(&ui);
    ui.check("Save PDF on a quote's version saves it in Quotes", got.len() == 1, &got);
    ui.click("qt-pdf");
    let got = pdfs(&ui);
    let ok = !got.is_empty() && ui.was_opened(false, &got[0]);
    ui.check("Save PDF among a quote's actions saves the newest and opens it", ok, &got);
    ui.finish();
}

#[test]
fn credit_file() {
    let mut ui = Ui::start("avery");
    finalized_invoice(&mut ui);
    let notes = "SELECT count(*) FROM credit_notes";
    let had = ui.number(notes);
    ui.retype("cn-amount", "1.00");
    ui.retype("cn-reason", "window check");
    ui.click("issue-note");
    let button = ui.keys("cn-pdf-").first().cloned().expect("a credit note's PDF button");
    ui.click(&button);
    let got = made(&ui, "Credit notes", ".pdf", b"%PDF");
    let ok = ui.number(notes) == had + 1 && got.len() == 1 && ui.was_opened(false, &got[0]);
    ui.check("a credit note's PDF is saved and opened", ok, &got);
    ui.finish();
}

#[test]
fn attachment() {
    let mut ui = Ui::start("avery");
    ui.write_data(
        "INSERT INTO intake_messages(id, message_key, received_at, from_addr, outcome) VALUES (9001, 'ui-check', strftime('%s','now'), 'sam@example.com', 'ticket');
         INSERT INTO intake_attachments(message_id, ticket_id, filename, size, data) SELECT 9001, id, 'error.log', 7, CAST('ERROR 5' AS BLOB) FROM tickets WHERE status NOT IN ('resolved', 'closed');",
    );
    ui.nav("Queue");
    let first = ui.first_named("button", "Open ");
    ui.click_button(&first);
    let save = ui.keys("save-attachment-").first().cloned().expect("an attachment on the ticket");
    ui.click(&save);
    let got = made(&ui, "Attachments", "", b"ERROR 5");
    ui.check("an attachment is saved from its ticket", got.len() == 1 && got[0].ends_with("error.log"), &got);
    ui.finish();
}

#[test]
fn accounting_file() {
    let mut ui = Ui::start("skyler");
    ui.nav("Accounting");
    ui.click("part-Account codes");
    let rows = 5 + ui.number("SELECT (SELECT count(*) FROM services) + (SELECT count(*) FROM charge_items)");
    let boxes = ui.all_named("textbox", "Code for ");
    assert_eq!(boxes.len() as i64, rows, "one box for each thing that takes a code");
    for (i, name) in boxes.iter().enumerate() {
        ui.click_named("textbox", name);
        ui.type_text(&format!("c{}", i + 100));
    }
    ui.click("save-codes");
    ui.click_button("Export batches");
    ui.click("make-batch");
    let batch = ui.number("SELECT id FROM export_batches");
    for (button, name) in [("file-csv", format!("psa-batch-{batch}.csv")), ("file-nummly_customers", format!("nummly-customers-batch-{batch}.csv")), ("file-nummly_items", format!("nummly-items-batch-{batch}.csv"))] {
        ui.click(button);
        let got = made(&ui, "Exports", "", b"");
        ui.check(&format!("the batch's file {name} is saved in Exports"), got.contains(&name), &got);
    }
    ui.finish();
}
