//! What the desktop app does with files on the computer it runs on.
//! The server makes a file and sends its bytes (in team mode, over the network); it is
//! saved here, in this computer's documents folder (`documents`) or where the person chose.

pub mod documents;

use std::path::{Path, PathBuf};

use psa_server::{PdfFile, SavedFile, unbase64};
use serde_json::Value;

type R<T> = Result<T, String>;

/// One plain file name from text the server sent: separators and characters Windows refuses
/// become "-", dots and spaces trimmed from both ends. None when nothing is left.
pub fn file_part(s: &str) -> Option<String> {
    let mapped: String = s.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '-' } else { c }).collect();
    let t = mapped.trim_matches(|c: char| c == '.' || c.is_whitespace());
    (!t.is_empty()).then(|| t.to_string())
}

/// A place the person chose for a CSV (#68): an absolute path in a folder that exists, ending
/// in .csv (added when missing).
pub fn chosen_csv_path(p: &str) -> R<PathBuf> {
    let mut path = PathBuf::from(p);
    if !path.is_absolute() || !path.parent().is_some_and(|d| d.is_dir()) {
        return Err(format!("PSA cannot save to {p}: choose a folder that exists."));
    }
    if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("csv")) {
        path.set_extension("csv");
    }
    Ok(path)
}

/// The server's answer to `cmd` as the screens get it. A command that makes a file has it saved
/// on this computer, and the answer becomes the path; any other answer is passed on as it is.
/// `config` is this computer's settings folder. `save_to` is the place the person chose for an
/// asset export (#68).
pub fn keep(config: &Path, cmd: &str, answer: Value, save_to: Option<&str>) -> R<Value> {
    let save_to = save_to.map(str::trim).filter(|x| !x.is_empty());
    let path = match cmd {
        "export_assets" if save_to.is_some() => {
            let f: SavedFile = serde_json::from_value(answer).map_err(|e| e.to_string())?;
            let path = chosen_csv_path(save_to.unwrap_or(""))?;
            std::fs::write(&path, unbase64(&f.data)?).map_err(|e| format!("PSA cannot save {} ({e}). If the file is open in another program, close it, or choose another place.", path.display()))?;
            path
        }
        // The server makes the PDF (in team mode, on the server); it is saved on this computer,
        // in its documents folder (#48).
        "save_invoice_pdf" => {
            let f: PdfFile = serde_json::from_value(answer).map_err(|e| e.to_string())?;
            let dir = documents::kind_folder(config, documents::INVOICES)?;
            let name = file_part(&f.name).ok_or("The invoice has no number to name its file.")?;
            let path = dir.join(name);
            std::fs::write(&path, unbase64(&f.pdf)?)
                .map_err(|e| format!("PSA cannot save {} ({e}). If the PDF is open in a viewer, close it; or choose another folder in Settings, Documents.", path.display()))?;
            path
        }
        // Reports (#36) and accounting exports (#27): the server makes the file; it is saved
        // on this computer, in its documents folder's Reports or Exports.
        "save_report" | "save_export" | "save_attachment" | "export_assets" | "asset_import_template" | "save_quote_pdf" | "save_credit_note_pdf" | "export_schedule_ics" => {
            let f: SavedFile = serde_json::from_value(answer).map_err(|e| e.to_string())?;
            let name = file_part(&f.name).ok_or("The file has no name.")?;
            documents::save_file(config, &f.folder, &name, &unbase64(&f.data)?)?
        }
        _ => return Ok(answer),
    };
    Ok(Value::String(documents::plain_path(&path)))
}

/// A file PSA saved in this computer's documents folder that may be opened or shown: a PDF, or a
/// report's or export's CSV. Returns its path, plainly written.
pub fn openable(config: &Path, path: &str) -> R<String> {
    documents::saved_doc(config, path, &["pdf", "csv"]).map(|p| documents::plain_path(&p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psa-files-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_chosen_csv_place_is_a_real_folder_and_a_csv_name() {
        let d = std::env::temp_dir();
        let p = chosen_csv_path(&d.join("assets").to_string_lossy()).unwrap();
        assert_eq!(p, d.join("assets.csv"));
        assert_eq!(chosen_csv_path(&d.join("x.CSV").to_string_lossy()).unwrap(), d.join("x.CSV"));
        assert!(chosen_csv_path("relative.csv").is_err());
        assert!(chosen_csv_path(&d.join("no-such-folder-68").join("a.csv").to_string_lossy()).is_err());
    }

    #[test]
    fn saved_pdf_names_are_one_plain_name() {
        assert_eq!(file_part("INV-00042.pdf").as_deref(), Some("INV-00042.pdf"));
        assert_eq!(file_part("../../evil.pdf").as_deref(), Some("-..-evil.pdf"));
        assert_eq!(file_part("..").as_deref(), None);
        assert_eq!(file_part(r"C:\Windows\x.pdf").as_deref(), Some("C--Windows-x.pdf"));
    }

    #[test]
    fn a_made_file_is_saved_and_any_other_answer_passed_on() {
        let c = scratch("keep");
        let docs = c.join("docs");
        documents::choose(&c, Some(docs.to_str().unwrap())).unwrap();
        assert_eq!(keep(&c, "company", json!({ "a": 1 }), None).unwrap(), json!({ "a": 1 }));

        // "PSA" in base64.
        let pdf = keep(&c, "save_invoice_pdf", json!({ "name": "INV-1.pdf", "pdf": "UFNB" }), None).unwrap();
        assert_eq!(std::fs::read(docs.join("Invoices").join("INV-1.pdf")).unwrap(), b"PSA");
        assert_eq!(openable(&c, pdf.as_str().unwrap()).unwrap(), pdf.as_str().unwrap());

        let made = || json!({ "folder": "Exports", "name": "assets.csv", "data": "UFNB" });
        keep(&c, "export_assets", made(), None).unwrap();
        assert!(docs.join("Exports").join("assets.csv").is_file());
        let chosen = c.join("mine");
        let p = keep(&c, "export_assets", made(), Some(chosen.to_str().unwrap())).unwrap();
        assert_eq!(p, json!(c.join("mine.csv").to_string_lossy()));
        assert!(openable(&c, p.as_str().unwrap()).is_err(), "outside the documents folder");
    }
}
