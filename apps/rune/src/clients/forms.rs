//! New and change: a client, a contact, a site and the notes. One form is open at a time, in the
//! card it belongs to; a refusal from the server leaves what was typed.

use super::summary::{Contact, Site};
use super::{load, reload, selected};
use crate::State;
use crate::theme::*;
use crate::widgets::input_box;
use rune::{El, TextEdit, Tx, auto_grow, col, row, text_input};
use serde_json::{Value, json};

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Kind {
    #[default]
    Client,
    Contact,
    Site,
    Notes,
}

#[derive(Default)]
pub struct Form {
    pub kind: Kind,
    /// What is being changed; 0 is a new one.
    pub id: i64,
    /// Name, then email and phone (contact), phone (client) or address (site); or the notes.
    pub a: TextEdit,
    pub b: TextEdit,
    pub c: TextEdit,
}

fn open(s: &mut State, form: Form, tx: &mut Tx) {
    s.clients.form = Some(form);
    s.error = None;
    s.note = None;
    tx.focus_when_shown("cf-a", false);
}

pub fn new_client(s: &mut State, tx: &mut Tx) {
    open(s, Form::default(), tx);
}

pub fn edit_client(s: &mut State, tx: &mut Tx) {
    let Some(c) = selected(s) else { return };
    let form = Form { kind: Kind::Client, id: c.id, a: TextEdit::new(c.name.clone()), b: TextEdit::new(c.phone.clone()), ..Default::default() };
    open(s, form, tx);
}

pub fn contact(s: &mut State, c: Option<&Contact>, tx: &mut Tx) {
    let mut form = Form { kind: Kind::Contact, ..Default::default() };
    if let Some(c) = c {
        (form.id, form.a, form.b, form.c) = (c.id, TextEdit::new(c.name.clone()), TextEdit::new(c.email.clone()), TextEdit::new(c.phone.clone()));
    }
    open(s, form, tx);
}

pub fn site(s: &mut State, site: Option<&Site>, tx: &mut Tx) {
    let mut form = Form { kind: Kind::Site, ..Default::default() };
    if let Some(l) = site {
        (form.id, form.a, form.b) = (l.id, TextEdit::new(l.name.clone()), TextEdit::new(l.address.clone()));
    }
    open(s, form, tx);
}

pub fn notes(s: &mut State, tx: &mut Tx) {
    let now = s.clients.page.summary.as_ref().map(|v| v.client.notes.clone()).unwrap_or_default();
    open(s, Form { kind: Kind::Notes, a: TextEdit::new(now), ..Default::default() }, tx);
}

fn save(s: &mut State) {
    let Some(f) = &s.clients.form else { return };
    if s.saving {
        return;
    }
    let client = s.clients.page.id;
    let (kind, id) = (f.kind, f.id);
    let (a, b, c) = (f.a.text.clone(), f.b.text.clone(), f.c.text.clone());
    let (cmd, args, said) = match kind {
        Kind::Client if id == 0 => ("add_client", json!({ "name": a, "phone": b }), "Client added."),
        Kind::Client => ("update_client", json!({ "clientId": id, "name": a, "phone": b }), "Client saved."),
        Kind::Contact if id == 0 => ("add_contact", json!({ "clientId": client, "name": a, "email": b, "phone": c }), "Contact added."),
        Kind::Contact => ("update_contact", json!({ "contactId": id, "clientId": client, "name": a, "email": b, "phone": c }), "Contact saved."),
        Kind::Site => ("save_location", json!({ "location": { "id": id, "client_id": client, "name": a, "address": b } }), "Site saved."),
        Kind::Notes => ("set_client_notes", json!({ "clientId": client, "notes": a }), "Notes saved."),
    };
    s.saving = true;
    s.error = None;
    s.note = None;
    s.ask(cmd, args, move |s, answer: Value| {
        s.saving = false;
        s.clients.form = None;
        s.note = Some(said.into());
        match answer.as_i64() {
            // A new client is shown, whatever was being searched for.
            Some(new) if cmd == "add_client" => {
                s.clients.search = TextEdit::default();
                s.clients.selected = Some(new);
                s.clients.reveal = Some(new);
                load(s);
            }
            _ => {
                reload(s);
                if kind == Kind::Client {
                    load(s);
                }
            }
        }
    });
}

fn cancel(s: &mut State) {
    s.clients.form = None;
    s.error = None;
}

macro_rules! field {
    ($f:ident, $p:ident, $name:ident, $key:literal, $label:literal) => {
        input_box(
            text_input(&$f.$name, BODY).key($key).label($label.to_string()).color($p.ink).placeholder($label.to_string(), $p.muted).single_line()
                .on_edit(|s: &mut State| &mut s.clients.form.get_or_insert_default().$name)
                .on_submit(|s: &mut State, _: &mut Tx| save(s)),
            $p,
        )
        .key(concat!("box-", $key))
    };
}

macro_rules! area {
    ($f:ident, $p:ident, $name:ident, $key:literal, $label:literal) => {
        col().key(concat!("box-", $key)).w_full().px(8.0).py(6.0).radius(5.0).fill($p.bg).border(1.0, $p.line).child(auto_grow(
            text_input(&$f.$name, BODY).key($key).label($label.to_string()).color($p.ink).placeholder($label.to_string(), $p.muted)
                .w_full().min_h(56.0).return_inserts_newline(true)
                .on_edit(|s: &mut State| &mut s.clients.form.get_or_insert_default().$name)
                .on_submit(|s: &mut State, _: &mut Tx| save(s)),
            3,
            8,
        ))
    };
}

/// The open form of this kind, if that is the one that is open.
pub fn view(s: &State, kind: Kind, p: &Pal) -> Option<El> {
    let f = s.clients.form.as_ref().filter(|f| f.kind == kind)?;
    let new = f.id == 0;
    let (title, action) = match kind {
        Kind::Client if new => ("NEW CLIENT", "Add client"),
        Kind::Client => ("CHANGE THE CLIENT", "Save client"),
        Kind::Contact if new => ("NEW CONTACT", "Add contact"),
        Kind::Contact => ("CHANGE THE CONTACT", "Save contact"),
        Kind::Site if new => ("NEW SITE", "Add site"),
        Kind::Site => ("CHANGE THE SITE", "Save site"),
        Kind::Notes => ("NOTES", "Save notes"),
    };
    let fields = match kind {
        Kind::Client => vec![field!(f, p, a, "cf-a", "Client name"), field!(f, p, b, "cf-b", "Phone")],
        Kind::Contact => vec![field!(f, p, a, "cf-a", "Contact name"), field!(f, p, b, "cf-b", "Email"), field!(f, p, c, "cf-c", "Contact phone")],
        Kind::Site => vec![field!(f, p, a, "cf-a", "Site name"), area!(f, p, b, "cf-b", "Address")],
        Kind::Notes => vec![area!(f, p, a, "cf-a", "Anything the team should know about this client")],
    };
    // + New > Contact can arrive here from elsewhere: a new contact names its client.
    let title = match super::selected(s) {
        Some(c) if kind == Kind::Contact && new => format!("{title} FOR {}", c.name.to_uppercase()),
        _ => title.to_string(),
    };
    let buttons = row().key("buttons").w_full().gap(8.0)
        .child(button("cf-save", action, true, p).on_press(save))
        .child(button("cf-cancel", "Cancel", false, p).on_press(cancel));
    Some(col().key("client-form").w_full().gap(6.0).padding(8.0).radius(5.0).border(1.0, p.accent)
        .child(t(title, SMALL, p.muted))
        .children(fields)
        .child(buttons))
}
