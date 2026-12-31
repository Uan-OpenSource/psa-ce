//! Files on this computer: saving what the server makes, opening it, choosing a folder or a file.
//! The rules are `psa_files`. `run` is the worker's half, so that no file
//! is touched on the window's thread; `poll` asks the window for what only it can do (open a saved
//! file, show a dialog).
//!
//! For the window checks, in debug builds only: `PSA_PICK` names a file holding what the person
//! "chose" in place of a dialog, and `PSA_NO_OPEN` prints what would have been opened.

use crate::State;
use crate::theme::*;
use psa_files::documents;
use rune::{El, FileDialogOptions, Tx, row};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The largest file read as a logo, so that a wrong choice does not fill the memory. The server
/// has its own, smaller limit.
const LOGO_READ_LIMIT: u64 = 20 * 1024 * 1024;

/// Runs one of the screens' commands on the worker: the ones about this computer's files here,
/// the rest through `send`, the server. A file the server makes is saved, and answers its path.
pub fn run(config: &Path, cmd: &str, args: Value, send: impl Fn(&str, &Value) -> Result<Value, String>) -> Result<Value, String> {
    documents::use_folder_name(crate::edition::DOCUMENTS);
    let text = |key: &str| args[key].as_str().unwrap_or_default().to_string();
    let as_json = |v: documents::DocumentsView| serde_json::to_value(v).map_err(|e| e.to_string());
    match cmd {
        "documents_folder" => as_json(documents::view(config)),
        "set_documents_folder" => documents::choose(config, args["path"].as_str()).and_then(as_json),
        "open_file" | "show_in_folder" => psa_files::openable(config, &text("path")).map(Value::String),
        "asset_import_file" => read_import(Path::new(&text("path"))),
        "set_logo_file" => send("set_logo", &json!({ "bytes": read_logo(Path::new(&text("path")))? })),
        "test_pick" if cfg!(debug_assertions) => {
            let chosen = std::fs::read_to_string(text("from")).map_err(|e| e.to_string())?;
            Ok(Some(chosen.trim()).filter(|c| !c.is_empty()).map_or(Value::Null, |c| json!(c)))
        }
        _ => send(cmd, &args).and_then(|v| psa_files::keep(config, cmd, v, args["saveTo"].as_str())),
    }
}

fn read_logo(path: &Path) -> Result<Vec<u8>, String> {
    let gone = |e: std::io::Error| format!("PSA cannot read {} ({e}).", path.display());
    if std::fs::metadata(path).map_err(gone)?.len() > LOGO_READ_LIMIT {
        return Err("That file is too large for a logo.".to_string());
    }
    std::fs::read(path).map_err(gone)
}

/// The most read as a file to import; the server has its own limit on rows.
const IMPORT_READ_LIMIT: u64 = 20 * 1024 * 1024;

/// A chosen file's name and contents, for the import's preview.
fn read_import(path: &Path) -> Result<Value, String> {
    let gone = |e: std::io::Error| format!("PSA cannot read {} ({e}).", path.display());
    if std::fs::metadata(path).map_err(gone)?.len() > IMPORT_READ_LIMIT {
        return Err("That file is too large to import.".to_string());
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(json!({ "name": name, "data": psa_server::base64_of(&std::fs::read(path).map_err(gone)?) }))
}

/// What to do with a file just saved.
#[derive(Clone, Copy, PartialEq)]
pub enum After {
    Nothing,
    Open,
    Show,
}

type Chosen = Box<dyn FnOnce(&mut State, String) + Send>;

#[derive(Clone, Copy)]
pub enum Dialog {
    Folder,
    Open,
    Save,
}

enum Ask {
    Open(String),
    Show(String),
    Dialog(Dialog, Box<FileDialogOptions>, Chosen),
}

#[derive(Default)]
pub struct Files {
    /// The last file saved: what on the screen it belongs to, and where it is.
    saved: Option<(String, String)>,
    /// Waiting for `poll`.
    asked: Vec<Ask>,
}

/// Sends a command that makes a file. `key` says what on the screen it is for, and `saved` shows
/// its path there.
pub fn save(s: &mut State, cmd: &'static str, args: Value, key: impl Into<String>, after: After) {
    let key = key.into();
    s.files.saved = None;
    s.change(cmd, args, move |s, path: String| {
        match after {
            After::Open => s.files.asked.push(Ask::Open(path.clone())),
            After::Show => s.files.asked.push(Ask::Show(path.clone())),
            After::Nothing => {}
        }
        s.files.saved = Some((key, path));
    });
}

/// Opens, or shows in its folder, a file PSA saved in the documents folder.
fn open(s: &mut State, show: bool, path: String) {
    s.error = None;
    let cmd = if show { "show_in_folder" } else { "open_file" };
    s.ask(cmd, json!({ "path": path }), move |s, p: String| s.files.asked.push(if show { Ask::Show(p) } else { Ask::Open(p) }));
}

/// Shows a dialog; `chosen` gets the path, unless the person cancels.
pub fn choose(s: &mut State, kind: Dialog, options: FileDialogOptions, chosen: impl FnOnce(&mut State, String) + Send + 'static) {
    s.error = None;
    s.note = None;
    let chosen: Chosen = Box::new(chosen);
    match pick_from() {
        Some(from) if cfg!(debug_assertions) => s.ask("test_pick", json!({ "from": from }), move |s, path: Option<String>| {
            if let Some(path) = path {
                chosen(s, path);
            }
        }),
        _ => s.files.asked.push(Ask::Dialog(kind, Box::new(options), chosen)),
    }
}

/// The file named by `PSA_PICK`. A test names its own, so that tests do not share one.
#[cfg(not(test))]
fn pick_from() -> Option<String> {
    std::env::var("PSA_PICK").ok()
}

#[cfg(test)]
fn pick_from() -> Option<String> {
    crate::ui_tests::kit::pick_from()
}

/// With `PSA_NO_OPEN`, prints what would have been opened instead of opening it.
#[cfg(not(test))]
fn not_opened(show: bool, path: &str) -> bool {
    let held = std::env::var_os("PSA_NO_OPEN").is_some();
    if held {
        eprintln!("PSA_OPEN {} {path}", if show { "show" } else { "open" });
    }
    held
}

/// A test never opens anything: it keeps what would have been opened.
#[cfg(test)]
fn not_opened(show: bool, path: &str) -> bool {
    crate::ui_tests::kit::opened(show, path);
    true
}

/// The documents folder's `sub` folder, to start a dialog in; `then` shows the dialog.
pub fn in_documents(s: &mut State, sub: &'static str, then: impl FnOnce(&mut State, Option<PathBuf>) + Send + 'static) {
    s.ask("documents_folder", json!({}), move |s, v: documents::DocumentsView| {
        let root = PathBuf::from(v.path);
        then(s, Some(if sub.is_empty() { root } else { root.join(sub) }));
    });
}

/// Does what was asked of the window.
pub fn poll(s: &mut State, tx: &mut Tx) {
    for ask in std::mem::take(&mut s.files.asked) {
        match ask {
            Ask::Open(path) => launch(s, tx, false, path),
            Ask::Show(path) => launch(s, tx, true, path),
            Ask::Dialog(kind, options, chosen) => {
                let answer = move |s: &mut State, result: rune::FileDialogResult, _: &mut Tx| match result {
                    Ok(Some(path)) => match path.into_os_string().into_string() {
                        Ok(path) => chosen(s, path),
                        Err(_) => s.error = Some("PSA cannot use that name: it is not text.".to_string()),
                    },
                    Ok(None) => {}
                    Err(e) => s.error = Some(format!("The file chooser could not be shown ({e}).")),
                };
                match kind {
                    Dialog::Folder => tx.open_folder(*options, answer),
                    Dialog::Open => tx.open_file(*options, answer),
                    Dialog::Save => tx.save_file(*options, answer),
                }
            }
        }
    }
}

fn launch(s: &mut State, tx: &mut Tx, show: bool, path: String) {
    if not_opened(show, &path) {
        return;
    }
    let done = if show { tx.reveal_path(&path) } else { tx.open_path(&path) };
    if let Err(e) = done {
        s.error = Some(format!("Could not open it: {e}"));
    }
}

/// "Saved <path>" for what `key` names, with the way to its folder for the files PSA opens.
pub fn saved(s: &State, key: &str, p: &Pal) -> Option<El> {
    let (_, path) = s.files.saved.as_ref().filter(|x| x.0 == key)?;
    let show = Path::new(path).extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf") || x.eq_ignore_ascii_case("csv")).then(|| path.clone()).map(|path| {
        button("saved-show", "Show in folder", false, p).h(22.0).on_press(move |s: &mut State| open(s, true, path.clone()))
    });
    Some(row().key("saved").w_full().h(26.0).min_h(26.0).gap(8.0).px(10.0).items_center().radius(5.0).fill(p.sel)
        .child(row().key("saved-path").w(0.0).grow(1.0).shrink().child(cut(format!("Saved {path}"), BODY, p.ink).help(path.clone())))
        .children(show))
}
