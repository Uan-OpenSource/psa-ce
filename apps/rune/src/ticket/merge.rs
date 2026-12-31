//! Merging this ticket into another of the same client, and the links between merged tickets.

use super::{Detail, Merged, act};
use crate::State;
use crate::theme::*;
use crate::widgets::{card, input_box};
use rune::{El, ScrollSpec, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone)]
pub struct Candidate {
    pub id: i64,
    pub reference: String,
    pub title: String,
    pub status: String,
}

/// What `merge_preview` says would move.
#[derive(Deserialize, Clone)]
pub struct Preview {
    /// Why it cannot be merged, or "".
    pub refusal: String,
    pub source_reference: String,
    pub survivor_reference: String,
    pub survivor_title: String,
    pub notes: i64,
    pub time: String,
    pub charges: i64,
    pub charge_total: String,
}

#[derive(Default)]
pub struct Merge {
    /// The panel is showing.
    pub open: bool,
    search: TextEdit,
    candidates: Vec<Candidate>,
    /// The ticket chosen, and what merging into it would do.
    preview: Option<(i64, Preview)>,
}

/// The panel open with a ticket chosen, when the client has another one.
pub fn scene(out: &mut Merge, ask: &crate::backend::Ask, ticket: i64) -> Result<(), String> {
    out.open = true;
    out.candidates = ask.get("merge_targets", json!({ "ticketId": ticket, "text": "" }))?;
    if let Some(c) = out.candidates.first() {
        out.preview = Some((c.id, ask.get("merge_preview", json!({ "ticketId": ticket, "intoId": c.id }))?));
    }
    Ok(())
}

pub fn may(s: &State, d: &Detail) -> bool {
    d.merged_into.is_none() && s.me.as_ref().is_some_and(|m| m.can("tickets.edit") && m.can("action.merge_tickets"))
}

fn find(s: &mut State) {
    let (id, text) = (s.ticket.id, s.ticket.merge.search.text.clone());
    s.ask("merge_targets", json!({ "ticketId": id, "text": text }), move |s, c: Vec<Candidate>| {
        // Later letters have their own answer on the way.
        if s.ticket.id == id && s.ticket.merge.search.text == text {
            s.ticket.merge.candidates = c;
        }
    });
}

pub fn toggle(s: &mut State) {
    s.error = None;
    let open = !s.ticket.merge.open;
    s.ticket.merge = Merge { open, ..Default::default() };
    if open {
        find(s);
    }
}

fn choose(s: &mut State, into: i64) {
    let id = s.ticket.id;
    s.ask("merge_preview", json!({ "ticketId": id, "intoId": into }), move |s, p: Preview| {
        if s.ticket.id == id {
            s.ticket.merge.preview = Some((into, p));
        }
    });
}

fn merge(s: &mut State) {
    let Some((into, _)) = s.ticket.merge.preview else { return };
    act(s, "merge_ticket", json!({ "ticketId": s.ticket.id, "intoId": into }), move |s, said: String| {
        // Carry on where the work now is.
        crate::ticket::open(s, into);
        s.note = Some(said);
    });
}

/// A button that opens the other ticket of a merge.
fn goto(m: &Merged, p: &Pal) -> El {
    let id = m.id;
    button(format!("open-merged-{id}"), &format!("Open {}", m.reference), false, p).h(24.0).on_press(move |s: &mut State| crate::ticket::open(s, id))
}

/// Under the header: where this ticket went, or what was merged into it.
pub fn links(d: &Detail, p: &Pal) -> Vec<El> {
    let mut out = Vec::new();
    if let Some(m) = &d.merged_into {
        out.push(row().key("merged-into").w_full().px(10.0).py(6.0).gap(10.0).items_center().fill(p.sel)
            .child(col().w(0.0).grow(1.0).shrink().child(t(format!("This ticket was merged into {} {}. It is closed and read-only: carry on there.", m.reference, m.title), BODY, p.ink).wrap()))
            .child(goto(m, p)));
    }
    if !d.merged_from.is_empty() {
        let each = d.merged_from.iter().map(|m| {
            row().key(format!("merged-from-{}", m.id)).w_full().gap(10.0).items_center()
                .child(row().w(0.0).grow(1.0).shrink().child(cut(format!("{} {}", m.reference, m.title), BODY, p.ink)))
                .child(goto(m, p))
        });
        out.push(col().key("merged-from").w_full().px(10.0).py(6.0).gap(4.0).fill(p.sunk)
            .child(t("Merged into this ticket; their updates, time and charges show here.", BODY, p.muted).wrap())
            .children(each));
    }
    out
}

pub fn panel(s: &State, p: &Pal) -> Option<El> {
    let m = &s.ticket.merge;
    if !m.open {
        return None;
    }
    let search = text_input(&m.search, BODY).key("merge-search").label("Find the ticket to merge into".to_string()).color(p.ink)
        .placeholder("Find by number or title".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.ticket.merge.search)
        .on_submit(|s: &mut State, _: &mut Tx| find(s));
    let list = m.candidates.iter().map(|c| {
        let id = c.id;
        let on = m.preview.as_ref().is_some_and(|x| x.0 == id);
        row().key(format!("into-{id}")).w_full().h(26.0).min_h(26.0).px(8.0).gap(8.0).items_center().radius(4.0).fill(if on { p.sel } else { p.panel })
            .hover_fill(p.sel).cursor(rune::Cursor::Pointer).focusable(true).role("button").label(format!("Merge into {}", c.reference))
            .child(row().w(0.0).grow(1.0).shrink().child(cut(format!("{} {}", c.reference, c.title), BODY, p.ink)))
            .child(t(c.status.clone(), BODY, p.muted))
            .on_press(move |s: &mut State| choose(s, id))
    });
    let none = m.candidates.is_empty().then(|| t("No other ticket of this client matches.", BODY, p.muted).key("merge-none"));
    let preview = m.preview.as_ref().map(|(_, v)| {
        if !v.refusal.is_empty() {
            return col().key("merge-preview").w_full().child(t(v.refusal.clone(), BODY, p.bad).wrap());
        }
        let what = format!(
            "{} is closed and its {} notes, {} of time and {} charges ({}) show on {} {}. A merge cannot be undone.",
            v.source_reference, v.notes, v.time, v.charges, v.charge_total, v.survivor_reference, v.survivor_title
        );
        col().key("merge-preview").w_full().gap(6.0).child(t(what, BODY, p.ink).wrap())
            .child(row().child(button("merge-now", &format!("Merge into {}", v.survivor_reference), true, p).h(28.0).on_press(merge)))
    });
    Some(row().w_full().padding(12.0).child(card("Merge this ticket into another", p)
        .child(input_box(search, p))
        .child(col().key("merge-list").w_full().max_h(180.0).scroll(ScrollSpec::default()).child(col().w_full().children(list)))
        .children(none)
        .children(preview)))
}
