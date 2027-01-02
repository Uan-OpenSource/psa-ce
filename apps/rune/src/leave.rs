//! Asking before unsaved changes are dropped: the asset form, a contract being written, and the
//! forms on a Settings page. What would leave them calls `ask` when `unsaved`; what would put
//! another row into a page's form calls `swap`.

use crate::theme::*;
use crate::{Screen, State};
use rune::{El, Tx, col, row};

/// Where the person was going.
pub type Go = Box<dyn FnOnce(&mut State, &mut Tx)>;

pub struct Leave {
    /// The screen is left, so what was typed on it is cleared first. Not for another row of the
    /// same page: `go` replaces that form, and the rest of the page stays.
    screen: bool,
    go: Go,
}

/// The open screen has changes that leaving it would lose.
pub fn unsaved(s: &State) -> bool {
    match s.screen {
        Screen::Assets => crate::assets::unsaved(s),
        Screen::Contracts => crate::contracts::editor::changed(s),
        Screen::Settings => crate::settings::unsaved(s),
        _ => false,
    }
}

/// Puts the question; `go` runs if the changes may be dropped.
pub fn ask(s: &mut State, go: impl FnOnce(&mut State, &mut Tx) + 'static) {
    s.menu = None;
    s.leave = Some(Leave { screen: true, go: Box::new(go) });
}

/// Puts another row into the page's form, asking first if `lost`: typing there would be dropped.
pub fn swap(s: &mut State, lost: bool, go: impl FnOnce(&mut State) + 'static) {
    if lost {
        s.menu = None;
        s.leave = Some(Leave { screen: false, go: Box::new(move |s, _| go(s)) });
    } else {
        go(s);
    }
}

/// Goes, asking first if something would be lost.
pub fn then(s: &mut State, tx: &mut Tx, go: impl FnOnce(&mut State, &mut Tx) + 'static) {
    if unsaved(s) {
        ask(s, go);
    } else {
        go(s, tx);
    }
}

fn stay(s: &mut State) {
    s.leave = None;
}

fn drop_changes(s: &mut State, tx: &mut Tx) {
    let Some(Leave { screen, go }) = s.leave.take() else { return };
    match s.screen {
        _ if !screen => {}
        Screen::Assets => crate::assets::discard(s),
        Screen::Contracts => crate::contracts::editor::discard(s),
        // A Settings page is read afresh when it is opened.
        Screen::Settings => crate::settings::discard(s),
        _ => {}
    }
    go(s, tx);
}

/// The question, over everything.
pub fn popup(s: &State, p: &Pal, layer: &mut Vec<El>) {
    if s.leave.is_none() {
        return;
    }
    let card = col().key("leave").w(380.0).padding(16.0).gap(12.0).radius(8.0).fill(p.panel).border(1.0, p.line)
        .role("alertdialog").label("Unsaved changes".to_string())
        .modal(true, stay)
        .child(t("Leave without saving?", TITLE, p.ink))
        .child(t("You have changes that are not saved. If you leave now they are lost.", BODY, p.muted).wrap())
        .child(row().key("leave-buttons").w_full().gap(8.0).justify_end()
            .child(button("leave-stay", "Keep editing", true, p).h(28.0).on_press(stay))
            .child(button("leave-drop", "Leave without saving", false, p).h(28.0).on_press(drop_changes)));
    layer.push(col().key("leave-over").absolute(0.0, 0.0).w_full().h_full().items_center().justify_center().fill(p.bg.alpha(0.6)).child(card));
}
