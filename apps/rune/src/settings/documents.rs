//! Documents: where this computer saves the files PSA makes. Kept on this computer, not in the data
//! file, so in team mode each desktop chooses its own.

use super::{Settings, head};
use crate::State;
use crate::backend::{Part, part};
use crate::files::{self, Dialog};
use crate::theme::*;
use crate::widgets::card;
use psa_files::documents::DocumentsView;
use rune::{El, FileDialogOptions, col, row};
use serde_json::json;

#[derive(Default)]
pub struct Documents {
    view: Option<DocumentsView>,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("documents_folder", json!({}), |s: &mut Settings, v: DocumentsView| s.documents.view = Some(v))]
}

/// For a picture, which reads and makes no folder.
pub fn scene(page: &mut Settings) {
    let path = "/home/sample/Documents/PSA Sample".to_string();
    page.documents.view = Some(DocumentsView { path: path.clone(), chosen: false, default_path: path, problem: None });
}

/// Saves the choice (none: the default folder). A folder PSA cannot save in is refused.
fn set(s: &mut State, path: Option<String>, said: &'static str) {
    s.change("set_documents_folder", json!({ "path": path }), move |s, v: DocumentsView| {
        s.settings.documents.view = Some(v);
        s.note = Some(said.to_string());
    });
}

fn choose(s: &mut State) {
    let start = s.settings.documents.view.as_ref().map(|v| v.path.clone().into());
    let options = FileDialogOptions { title: "Where PSA saves documents".to_string(), directory: start, ..Default::default() };
    files::choose(s, Dialog::Folder, options, |s, path| set(s, Some(path), "PSA now saves documents there."));
}

pub fn view(s: &State, p: &Pal) -> El {
    let out = col().key("documents").w_full().gap(10.0).child(head("Documents", "Where this computer saves invoice PDFs.", p));
    let Some(v) = &s.settings.documents.view else {
        return out.child(t("Loading…", BODY, p.muted));
    };
    let whose = if v.chosen { "Chosen on this computer." } else { "The default: your Documents folder, PSA Sample." };
    let mut buttons = row().key("buttons").gap(8.0).child(button("choose-folder", "Choose folder...", true, p).h(28.0).on_press(choose));
    if v.chosen {
        buttons = buttons.child(button("default-folder", "Use the default folder", false, p).h(28.0).on_press(|s: &mut State| set(s, None, "Back to the default folder.")));
    }
    let folder = card("Invoice PDFs", p)
        .child(t("Saved on this computer, in the Invoices folder inside the folder below. Reports, exports, quotes, credit notes and attachments have folders of their own beside it.", BODY, p.muted).wrap())
        .child(t(v.path.clone(), BODY, p.ink).key("folder").label("Documents folder".to_string()).wrap())
        .child(t(format!("{whose} This setting belongs to this computer, not to the shared data."), SMALL, p.muted).key("whose").wrap())
        .children(v.problem.as_deref().map(|x| banner(x, true, p).key("problem")))
        .child(buttons);
    out.child(folder.w(720.0))
}
