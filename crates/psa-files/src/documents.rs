//! Where this computer saves documents (#48): invoice PDFs go to `<documents folder>/Invoices/`.
//! The folder belongs to this computer, not to the shared data file (in team mode each desktop
//! has its own disks), so it is kept in the app's per-machine settings (`desktop.json` beside
//! `team.json`), never in psa.db. Default: the operating system's Documents folder plus `PSA`
//! (Windows `C:\Users\<me>\Documents\PSA`, Linux the XDG documents folder, macOS `~/Documents/PSA`,
//! the last by code path only, untested). If the OS reports none: the home folder plus
//! `PSA Documents`. A folder that is missing and cannot be made, or cannot be written to, is
//! refused with a sentence; nothing falls back silently to AppData.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

type R<T> = Result<T, String>;

/// The kind of document and its subfolder.
pub const INVOICES: &str = "Invoices";
/// Reports saved as PDF or CSV (#36).
pub const REPORTS: &str = "Reports";
/// Accounting exports (#27).
pub const EXPORTS: &str = "Exports";
/// Email attachments saved from a ticket (#23).
pub const ATTACHMENTS: &str = "Attachments";
/// Quotes saved as PDF (#41).
pub const QUOTES: &str = "Quotes";
/// Credit notes saved as PDF (#78).
pub const CREDIT_NOTES: &str = "Credit notes";
/// The subfolders a server-made file may be saved in (anything else is refused).
pub const FILE_FOLDERS: [&str; 5] = [REPORTS, EXPORTS, ATTACHMENTS, QUOTES, CREDIT_NOTES];

/// What this computer remembers (desktop.json in its settings folder).
#[derive(Serialize, Deserialize, Default)]
struct DesktopFile {
    /// The documents folder someone chose; None: the default.
    documents: Option<String>,
}

/// The documents folder as the settings screen shows it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DocumentsView {
    /// The folder in use now.
    pub path: String,
    /// True when someone chose it; false for the default.
    pub chosen: bool,
    /// The default folder, for "Use the default folder".
    pub default_path: String,
    /// Why PSA cannot save there now, in a sentence; None when it can.
    pub problem: Option<String>,
}

/// The folder's name inside Documents: `PSA`, or `PSA Live` in the build for real data (#130).
static FOLDER_NAME: OnceLock<&'static str> = OnceLock::new();

pub fn use_folder_name(name: &'static str) {
    let _ = FOLDER_NAME.set(name);
}

/// The default rule, from what the OS reports: Documents plus `PSA`, else home plus
/// `PSA Documents`, else `PSA Documents` beside the app.
pub fn default_from(documents: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    let name = FOLDER_NAME.get().copied().unwrap_or("PSA");
    match (documents, home) {
        (Some(d), _) => d.join(name),
        (None, Some(h)) => h.join(format!("{name} Documents")),
        (None, None) => PathBuf::from(format!("{name} Documents")),
    }
}

#[cfg(feature = "test-overrides")]
thread_local! {
    static TEST_DEFAULT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// For tests only: the default folder for what this thread does, in place of `PSA_DOCUMENTS`.
#[cfg(feature = "test-overrides")]
pub fn use_test_default(folder: PathBuf) {
    TEST_DEFAULT.set(Some(folder));
}

/// The default folder on this computer. `PSA_DOCUMENTS` (like `PSA_DATA`) replaces the OS
/// folder, so test runs never write into the real Documents folder.
pub fn default_folder() -> PathBuf {
    #[cfg(feature = "test-overrides")]
    if let Some(p) = TEST_DEFAULT.with_borrow(Clone::clone) {
        return p;
    }
    if let Ok(p) = std::env::var("PSA_DOCUMENTS") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    default_from(dirs::document_dir(), dirs::home_dir())
}

fn read(config: &Path) -> DesktopFile {
    std::fs::read_to_string(config.join("desktop.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write(config: &Path, f: &DesktopFile) -> R<()> {
    std::fs::create_dir_all(config).map_err(|e| format!("This computer's settings could not be saved ({e})."))?;
    std::fs::write(config.join("desktop.json"), serde_json::to_vec_pretty(f).unwrap_or_default()).map_err(|e| format!("This computer's settings could not be saved ({e})."))
}

/// The documents folder in use: the chosen one, else the default.
pub fn folder(config: &Path) -> PathBuf {
    read(config).documents.map(PathBuf::from).unwrap_or_else(default_folder)
}

/// Can PSA save in `dir`? Makes it if missing, then writes and removes a small file.
pub fn writable(dir: &Path) -> R<()> {
    let say = |why: String| format!("PSA cannot save documents in {} ({why}). Choose another folder in Settings, Documents.", dir.display());
    std::fs::create_dir_all(dir).map_err(|e| say(e.to_string()))?;
    let probe = dir.join(".psa-write-test");
    std::fs::write(&probe, b"psa").map_err(|e| say(e.to_string()))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

pub fn view(config: &Path) -> DocumentsView {
    let f = read(config);
    let path = folder(config);
    DocumentsView { problem: writable(&path).err(), path: path.display().to_string(), chosen: f.documents.is_some(), default_path: default_folder().display().to_string() }
}

/// Use `dir` from now on (None: the default). A folder PSA cannot save in is refused, and the
/// setting is left as it was.
pub fn choose(config: &Path, dir: Option<&str>) -> R<DocumentsView> {
    let chosen = match dir.map(str::trim).filter(|d| !d.is_empty()) {
        None => None,
        Some(d) => {
            let p = PathBuf::from(d);
            if !p.is_absolute() {
                return Err(format!("Choose a whole folder path, such as {}.", default_folder().display()));
            }
            writable(&p)?;
            Some(p.display().to_string())
        }
    };
    if chosen.is_none() {
        writable(&default_folder())?;
    }
    write(config, &DesktopFile { documents: chosen })?;
    Ok(view(config))
}

/// The folder for one kind of document, made and checked before anything is written.
pub fn kind_folder(config: &Path, kind: &str) -> R<PathBuf> {
    let root = folder(config);
    writable(&root)?;
    let dir = root.join(kind);
    writable(&dir)?;
    Ok(dir)
}

/// Is `path` a PDF PSA saved under the documents folder? (Open and Show in folder take nothing
/// else.) Returns the real path.
pub fn saved_pdf(config: &Path, path: &str) -> R<PathBuf> {
    saved_doc(config, path, &["pdf"])
}

/// Is `path` a file PSA saved under the documents folder with one of these extensions (a PDF,
/// or a report's or export's CSV, #36)? Returns the real path.
pub fn saved_doc(config: &Path, path: &str, exts: &[&str]) -> R<PathBuf> {
    let gone = || "That file is not there any more. Save it again.".to_string();
    let p = PathBuf::from(path).canonicalize().map_err(|_| gone())?;
    let root = folder(config).canonicalize().map_err(|_| gone())?;
    let ext = p.extension().and_then(|x| x.to_str()).map(|x| x.to_ascii_lowercase()).unwrap_or_default();
    if !p.starts_with(&root) || !p.is_file() || !exts.contains(&ext.as_str()) {
        return Err(if exts == ["pdf"] { "Only PDFs PSA saved in its documents folder are opened from here." } else { "Only files PSA saved in its documents folder are opened from here." }.into());
    }
    Ok(p)
}

/// Writes a file the server made into its subfolder (Reports or Exports only) of the documents
/// folder, under a plain name; returns where.
pub fn save_file(config: &Path, sub: &str, name: &str, bytes: &[u8]) -> R<PathBuf> {
    if !FILE_FOLDERS.contains(&sub) {
        return Err(format!("PSA does not save files in a folder called {sub}."));
    }
    let dir = kind_folder(config, sub)?;
    let path = dir.join(name);
    std::fs::write(&path, bytes).map_err(|e| format!("PSA cannot save {} ({e}). If the file is open in another program, close it; or choose another folder in Settings, Documents.", path.display()))?;
    Ok(path)
}

/// The path without Windows' \\?\ prefix when it names an ordinary drive path (C:\...), which
/// some viewers and Explorer refuse; unchanged elsewhere.
pub fn plain_path(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_string(),
        _ => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psa-docs-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_default_is_documents_then_home_never_app_data() {
        assert_eq!(default_from(Some("/home/a/Documents".into()), Some("/home/a".into())), PathBuf::from("/home/a/Documents/PSA"));
        assert_eq!(default_from(Some(r"C:\Users\me\Documents".into()), None), PathBuf::from(r"C:\Users\me\Documents").join("PSA"));
        assert_eq!(default_from(None, Some("/home/a".into())), PathBuf::from("/home/a/PSA Documents"));
        let d = default_folder();
        assert!(!d.to_string_lossy().contains("AppData") && !d.to_string_lossy().contains(".local/share"), "{}", d.display());
    }

    #[test]
    fn a_chosen_folder_is_kept_per_computer_and_the_default_comes_back() {
        let c = scratch("choose");
        let docs = c.join("My PSA documents");
        let v = choose(&c, Some(docs.to_str().unwrap())).unwrap();
        assert!(v.chosen && v.problem.is_none());
        assert_eq!(folder(&c), docs);
        assert!(std::fs::read_to_string(c.join("desktop.json")).unwrap().contains("My PSA documents"));
        let inv = kind_folder(&c, INVOICES).unwrap();
        assert_eq!(inv, docs.join("Invoices"));
        assert!(inv.is_dir());
        assert!(choose(&c, Some("relative/folder")).is_err(), "a whole path only");
        assert_eq!(folder(&c), docs, "a refused choice leaves the setting");
        std::env::set_var("PSA_DOCUMENTS", c.join("default-docs"));
        let v = choose(&c, None).unwrap();
        assert!(!v.chosen);
        assert_eq!(folder(&c), c.join("default-docs"));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_psa_cannot_write_to_is_refused_with_a_sentence() {
        use std::os::unix::fs::PermissionsExt;
        let c = scratch("locked");
        let locked = c.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        if std::fs::write(locked.join("x"), b"x").is_ok() {
            return; // running as root: permissions do not bind
        }
        let e = choose(&c, Some(locked.to_str().unwrap())).unwrap_err();
        assert!(e.starts_with("PSA cannot save documents in") && e.contains("Settings, Documents"), "{e}");
        // Chosen earlier, then locked: saving says so instead of writing elsewhere.
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        choose(&c, Some(locked.to_str().unwrap())).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        assert!(kind_folder(&c, INVOICES).unwrap_err().contains("cannot save"));
        assert!(view(&c).problem.is_some());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn only_pdfs_saved_in_the_documents_folder_are_opened() {
        let c = scratch("open");
        let docs = c.join("docs");
        choose(&c, Some(docs.to_str().unwrap())).unwrap();
        let inv = kind_folder(&c, INVOICES).unwrap();
        std::fs::write(inv.join("INV-1.pdf"), b"%PDF-").unwrap();
        std::fs::write(inv.join("run.bat"), b"x").unwrap();
        std::fs::write(c.join("outside.pdf"), b"%PDF-").unwrap();
        assert!(saved_pdf(&c, inv.join("INV-1.pdf").to_str().unwrap()).is_ok());
        assert!(saved_pdf(&c, inv.join("run.bat").to_str().unwrap()).is_err());
        assert!(saved_pdf(&c, c.join("outside.pdf").to_str().unwrap()).is_err());
        assert!(saved_pdf(&c, inv.join("../../outside.pdf").to_str().unwrap()).is_err());
        assert!(saved_pdf(&c, inv.join("gone.pdf").to_str().unwrap()).unwrap_err().contains("not there"));
    }

    #[test]
    fn server_files_go_only_into_reports_or_exports() {
        let c = scratch("files");
        let docs = c.join("docs");
        choose(&c, Some(docs.to_str().unwrap())).unwrap();
        let p = save_file(&c, REPORTS, "tickets-2026-12-01-to-2026-12-14.csv", b"Tickets\r\n").unwrap();
        assert_eq!(p, docs.join("Reports").join("tickets-2026-12-01-to-2026-12-14.csv"));
        assert!(save_file(&c, "Invoices", "x.csv", b"x").unwrap_err().contains("does not save"));
        assert!(save_file(&c, "../..", "x.csv", b"x").is_err());
        assert!(saved_doc(&c, p.to_str().unwrap(), &["pdf", "csv"]).is_ok());
        assert!(saved_pdf(&c, p.to_str().unwrap()).is_err(), "a CSV is not opened as a PDF");
        save_file(&c, EXPORTS, "batch-1.csv", b"x").unwrap();
        assert!(docs.join("Exports").join("batch-1.csv").is_file());
    }

    #[test]
    fn windows_long_paths_are_shown_plainly() {
        assert_eq!(plain_path(Path::new(r"\\?\C:\Users\me\Documents\PSA\Invoices\INV-1.pdf")), r"C:\Users\me\Documents\PSA\Invoices\INV-1.pdf");
        assert_eq!(plain_path(Path::new("/home/a/x.pdf")), "/home/a/x.pdf");
    }
}
