//! The box under the timeline: a note or a reply, with its time, added in one step.

use super::{Detail, act, charges};
use crate::State;
use crate::theme::*;
use crate::widgets::{input_box, pick};
use rune::{El, Key, KeyEvent, TextEdit, Tx, auto_grow, col, row, text_input};
use serde_json::{Value, json};

fn visibility(s: &State) -> &'static str {
    if s.ticket.visibility.is_empty() { "internal" } else { s.ticket.visibility }
}

fn clear(s: &mut State) {
    s.ticket.note = TextEdit::default();
    s.ticket.update_minutes = TextEdit::default();
    s.ticket.use_timer = false;
    s.ticket.charges.update_item = None;
}

fn submit(s: &mut State) {
    let public = visibility(s) == "public";
    let running = s.ticket.detail.as_ref().is_some_and(|d| d.running_timer.is_some());
    let use_timer = s.ticket.use_timer && running;
    let work_type = s.lists.work_types.iter().filter(|w| !w.retired).find(|w| Some(w.id) == s.work_type).or_else(|| s.lists.work_types.iter().find(|w| !w.retired)).map(|w| w.id);
    let form = json!({
        "body": s.ticket.note.text.clone(),
        "kind": if s.ticket.kind.is_empty() { "update" } else { &s.ticket.kind },
        "visibility": visibility(s),
        "minutes": if use_timer { String::new() } else { s.ticket.update_minutes.text.clone() },
        "use_timer": use_timer,
        "work_type_id": work_type,
        "billable": null,
        "charge_item_id": if use_timer || !s.ticket.update_minutes.text.trim().is_empty() { s.ticket.charges.update_item } else { None },
        "email_contact": public && s.ticket.email_contact,
    });
    act(s, "post_update", json!({ "ticketId": s.ticket.id, "form": form }), |s, said: String| {
        clear(s);
        s.note = Some(said);
    });
}

fn resolve(s: &mut State) {
    let args = json!({ "ticketId": s.ticket.id, "note": s.ticket.note.text.clone() });
    act(s, "resolve_and_close", args, |s, _: Value| clear(s));
}

/// Ctrl+Shift+Enter in the note resolves and closes, with the note as the closing one.
fn note_key(s: &mut State, e: &KeyEvent, _: &mut Tx) -> bool {
    if e.key != Key::Enter || !e.mods.cmd || !e.mods.shift {
        return false;
    }
    if s.ticket.detail.as_ref().is_some_and(|d| d.can_resolve_close) {
        resolve(s);
    }
    true
}

/// None for a person who may only look, and for a merged ticket, which is read-only.
pub fn view(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let me = s.me.as_ref()?;
    if !me.can("tickets.edit") || d.merged_into.is_some() {
        return None;
    }
    let page = &s.ticket;
    let kind = s.lists.kinds.iter().find(|k| k.key == page.kind).or_else(|| s.lists.kinds.iter().find(|k| k.key == "update"));
    let kinds = s.lists.kinds.iter().map(|k| (k.label.clone(), k.key.clone())).collect();
    let kind = pick(s, layer, "kind", "Update kind", kind.map(|k| k.label.clone()).unwrap_or_default(), kinds, p, |s, v| s.ticket.kind = v);
    let canned: Vec<(String, String)> = s.lists.canned.iter().filter(|c| !c.retired).map(|c| (c.name.clone(), c.body.clone())).collect();
    let canned = (!canned.is_empty()).then(|| {
        pick(s, layer, "canned", "Canned response", "Insert a canned response".into(), canned, p, |s, body: String| {
            let now = s.ticket.note.text.trim_end();
            s.ticket.note = TextEdit::new(if now.is_empty() { body } else { format!("{now}\n\n{body}") });
        }).w(230.0)
    });
    let note = text_input(&page.note, BODY).key("note").label("Note".to_string()).color(p.ink)
        .placeholder("Write the update (Ctrl+Enter adds it)".to_string(), p.muted)
        .w_full().min_h(56.0).return_inserts_newline(true)
        .on_edit(|s: &mut State| &mut s.ticket.note).on_submit(|s: &mut State, _: &mut Tx| submit(s))
        .on_input_key(note_key);
    let note = col().w_full().px(8.0).py(6.0).radius(5.0).fill(p.bg).border(1.0, p.line).child(auto_grow(note, 3, 7));

    let mut top = row().w_full().gap(8.0).items_center().child(kind.w(170.0));
    top = top.children(canned).child(row().key("gap").grow(1.0));
    if me.can("time.create") {
        if d.running_timer.is_some() {
            let on = page.use_timer;
            top = top.child(button("use-timer", if on { "Using my timer" } else { "Use my timer" }, on, p).h(28.0).on_press(move |s: &mut State| s.ticket.use_timer = !on));
        }
        if !(page.use_timer && d.running_timer.is_some()) {
            let minutes = text_input(&page.update_minutes, BODY).key("update-minutes").label("Update minutes".to_string()).color(p.ink)
                .placeholder("Minutes".to_string(), p.muted).single_line()
                .on_edit(|s: &mut State| &mut s.ticket.update_minutes).on_submit(|s: &mut State, _: &mut Tx| submit(s));
            top = top.child(t("Time", BODY, p.muted).key("time-label")).child(input_box(minutes, p).key("time-box").w(80.0));
        }
    }

    let charged = (me.can("time.create")).then(|| {
        let which = charges::update_pick(s, p, layer)?;
        Some(row().key("charge-line").w_full().gap(8.0).items_center().child(t("Charge the time as", BODY, p.muted)).child(which.w(280.0)))
    }).flatten();
    let preview = charges::update_preview(s, p);

    let now = visibility(s);
    let choice = |value: &'static str, label: &str| button(format!("note-{value}"), label, now == value, p).h(28.0).on_press(move |s: &mut State| s.ticket.visibility = value);
    let hint = match now {
        "public" => "To the client; the ticket then waits on them.",
        "client" => "What the client said.",
        _ => "Techs only.",
    };
    let email = d.contact.as_ref().filter(|c| now == "public" && !c.email.is_empty()).map(|_| {
        let on = page.email_contact;
        button("email", if on { "Emailing contact" } else { "Email contact" }, on, p).h(28.0).on_press(move |s: &mut State| s.ticket.email_contact = !on)
    });
    let bottom = row().w_full().gap(6.0).items_center()
        .child(choice("internal", "Internal note"))
        .child(choice("public", "Public reply"))
        .child(choice("client", "Client's reply"))
        .children(email)
        .child(row().key("hint").w(0.0).grow(1.0).shrink().child(cut(hint, BODY, p.muted)))
        .children(d.can_resolve_close.then(|| button("resolve", "Resolve and close", false, p).h(28.0).on_press(resolve)))
        .child(button("add-update", "Add update", true, p).h(28.0).on_press(submit));
    Some(col().key("composer").w_full().padding(12.0).gap(8.0).fill(p.panel).border_sides([1.0, 0.0, 0.0, 0.0], p.line).child(top).children(charged).children(preview).child(note).child(bottom))
}
