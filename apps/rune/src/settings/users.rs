//! Users: who can sign in, their roles, their passwords and deactivating them. Changing anything
//! needs "Manage users and roles"; others see the list only.

use super::{Settings, head, refresh_me, reload};
use crate::backend::{Part, part};
use crate::lists::{self, By, Of};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, input_box};
use crate::State;
use rune::{Cursor, El, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Deserialize, Clone)]
pub struct User {
    id: i64,
    name: String,
    username: String,
    email: String,
    active: bool,
    has_password: bool,
    role_ids: Vec<i64>,
    role_names: Vec<String>,
    last_sign_in_text: String,
}

#[derive(Deserialize, Clone)]
pub struct Role {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
pub struct View {
    users: Vec<User>,
    roles: Vec<Role>,
}

struct Edit {
    name: TextEdit,
    email: TextEdit,
    roles: BTreeSet<i64>,
}

#[derive(Default)]
struct Add {
    name: TextEdit,
    username: TextEdit,
    password: TextEdit,
    email: TextEdit,
    roles: BTreeSet<i64>,
    /// Add was pressed, so what is missing is said.
    tried: bool,
}

#[derive(Default)]
pub struct Users {
    view: Option<View>,
    selected: Option<i64>,
    /// The chosen person, while being changed.
    edit: Option<Edit>,
    password: TextEdit,
    add: Add,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("users", json!({}), |s: &mut Settings, v: View| s.users.view = Some(v))]
}

fn manage(s: &State) -> bool {
    super::can(s, "action.manage_users")
}

fn select(s: &mut State, id: i64) {
    s.error = None;
    s.note = None;
    let page = &mut s.settings.users;
    if page.selected != Some(id) {
        page.selected = Some(id);
        page.edit = None;
        page.password = TextEdit::default();
    }
}

/// A person's row pressed: what was typed for the one open is asked about.
fn press(s: &mut State, id: i64) {
    let page = &s.settings.users;
    let lost = page.selected != Some(id) && (changed(s) || !page.password.text.is_empty());
    crate::leave::swap(s, lost, move |s| select(s, id));
}

/// The chosen person's name, email or roles have been typed over.
fn changed(s: &State) -> bool {
    s.settings.users.edit.as_ref().zip(chosen(s)).is_some_and(|(e, u)| e.name.text != u.name || e.email.text != u.email || e.roles != u.role_ids.iter().copied().collect())
}

/// The first person, chosen: for pictures.
pub fn choose_first(s: &mut State) {
    if let Some(id) = s.settings.users.view.as_ref().and_then(|v| v.users.first()).map(|u| u.id) {
        select(s, id);
    }
}

fn chosen(s: &State) -> Option<&User> {
    let page = &s.settings.users;
    page.view.as_ref()?.users.iter().find(|u| Some(u.id) == page.selected)
}

/// Sends a change to a person; the list and what the signed-in person may do are read again.
fn act(s: &mut State, cmd: &'static str, args: Value, said: String, done: fn(&mut State)) {
    s.change(cmd, args, move |s, _: Value| {
        s.note = Some(said);
        done(s);
        reload(s);
        refresh_me(s);
    });
}

fn edit_start(s: &mut State) {
    let Some(u) = chosen(s) else { return };
    let edit = Edit { name: TextEdit::new(u.name.clone()), email: TextEdit::new(u.email.clone()), roles: u.role_ids.iter().copied().collect() };
    s.settings.users.edit = Some(edit);
}

fn save_user(s: &mut State) {
    let (Some(u), Some(e)) = (chosen(s), &s.settings.users.edit) else { return };
    let args = json!({ "id": u.id, "name": e.name.text, "roleIds": e.roles, "email": e.email.text });
    let said = format!("Saved {}.", e.name.text);
    act(s, "update_user", args, said, |s| s.settings.users.edit = None);
}

fn set_password(s: &mut State) {
    let Some(u) = chosen(s) else { return };
    let said = format!("{} can now sign in as {} with that password.", u.name, u.username);
    let args = json!({ "id": u.id, "password": s.settings.users.password.text });
    act(s, "set_user_password", args, said, |s| s.settings.users.password = TextEdit::default());
}

fn set_active(s: &mut State) {
    let Some(u) = chosen(s) else { return };
    let said = if u.active { format!("{} is deactivated.", u.name) } else { format!("{} is active again.", u.name) };
    let args = json!({ "id": u.id, "active": !u.active });
    act(s, "set_user_active", args, said, |_| {});
}

fn add_user(s: &mut State) {
    let a = &mut s.settings.users.add;
    a.tried = true;
    if a.name.text.trim().is_empty() || a.username.text.trim().is_empty() {
        return;
    }
    let password = (!a.password.text.is_empty()).then(|| a.password.text.clone());
    let said = format!("Added {}{}.", a.name.text, if password.is_some() { "" } else { "; set a password before they can sign in" });
    let args = json!({ "name": a.name.text, "username": a.username.text, "password": password, "roleIds": a.roles, "email": a.email.text });
    act(s, "add_user", args, said, |s| s.settings.users.add = Add::default());
}

fn secret(edit: &TextEdit, key: &'static str, label: &str, hint: &str, p: &Pal, at: fn(&mut State) -> &mut TextEdit, submit: fn(&mut State)) -> El {
    let input = text_input(edit, BODY).key(key).label(label.to_string()).color(p.ink).placeholder(hint.to_string(), p.muted).single_line().secure()
        .on_edit(at).on_submit(move |s: &mut State, _: &mut Tx| submit(s));
    input_box(input, p).key(format!("box-{key}"))
}

fn role_picks(prefix: &'static str, roles: &[Role], on: impl Fn(i64) -> bool, p: &Pal, toggle: fn(&mut State, i64)) -> El {
    row().key(format!("{prefix}-roles")).w_full().gap(12.0).flex_wrap().children(roles.iter().map(|r| {
        let id = r.id;
        checkbox(format!("{prefix}-role-{id}"), &format!("{prefix} role {}", r.name), &r.name, on(id), p, move |s: &mut State| toggle(s, id))
    }))
}

fn flip(set: &mut BTreeSet<i64>, id: i64) {
    if !set.remove(&id) {
        set.insert(id);
    }
}

fn person_card(s: &State, v: &View, u: &User, p: &Pal) -> El {
    let page = &s.settings.users;
    let out = card("User", p).child(row().gap(8.0).child(t(u.name.clone(), STRONG, p.ink)).child(t(u.username.clone(), BODY, p.muted)));
    let read = |label: &str, value: &str| row().gap(8.0).child(row().w(60.0).min_w(60.0).child(t(label, SMALL, p.muted))).child(t(if value.is_empty() { "—" } else { value }.to_string(), BODY, p.ink));
    let out = match &page.edit {
        Some(e) => out
            .child(field(&e.name, "user-name", "User name", "Name", p, |s: &mut State| {
                let page = &mut s.settings.users;
                match page.edit.as_mut() {
                    Some(e) => &mut e.name,
                    None => &mut page.lost,
                }
            }, save_user))
            .child(field(&e.email, "user-email", "User email", "Email (optional)", p, |s: &mut State| {
                let page = &mut s.settings.users;
                match page.edit.as_mut() {
                    Some(e) => &mut e.email,
                    None => &mut page.lost,
                }
            }, save_user))
            .child(role_picks("User", &v.roles, |id| e.roles.contains(&id), p, |s, id| {
                if let Some(e) = &mut s.settings.users.edit {
                    flip(&mut e.roles, id);
                }
            }))
            .child(row().key("edit-actions").gap(8.0)
                .child(button("save-user", "Save user", true, p).on_press(save_user))
                .child(button("cancel-user", "Cancel", false, p).on_press(|s: &mut State| s.settings.users.edit = None))),
        None => out
            .child(read("Name", &u.name))
            .child(read("Email", &u.email))
            .child(read("Roles", &u.role_names.join(", ")))
            .child(row().key("edit-row").child(button("edit-user", "Edit", false, p).on_press(edit_start))),
    };
    out.child(t(if u.has_password { "NEW PASSWORD" } else { "PASSWORD (NEEDED TO SIGN IN)" }, SMALL, p.muted))
        .child(row().key("password-row").w_full().gap(8.0)
            .child(secret(&page.password, "set-password", "New password", "", p, |s| &mut s.settings.users.password, set_password).w(0.0).grow(1.0))
            .child(button("set-password-button", "Set password", false, p).h(28.0).on_press(set_password)))
        .child(row().key("active-row").child(button("set-active", if u.active { "Deactivate" } else { "Reactivate" }, false, p).on_press(set_active)))
}

fn add_card(v: &View, a: &Add, p: &Pal) -> El {
    let missing = |text: &str, edit: &TextEdit| (a.tried && edit.text.trim().is_empty()).then(|| t(text, BODY, p.bad).key(format!("missing-{text}")));
    card("Add a person", p)
        .child(row().key("add-fields").w_full().gap(8.0)
            .child(field(&a.name, "new-name", "New user name", "Name", p, |s: &mut State| &mut s.settings.users.add.name, add_user).w(200.0))
            .child(field(&a.username, "new-username", "New username", "Username", p, |s: &mut State| &mut s.settings.users.add.username, add_user).w(160.0))
            .child(secret(&a.password, "new-user-password", "New user password", "Password (optional)", p, |s| &mut s.settings.users.add.password, add_user).w(200.0))
            .child(field(&a.email, "new-email", "New user email", "Email (optional)", p, |s: &mut State| &mut s.settings.users.add.email, add_user).w(220.0)))
        .children(missing("Enter a name.", &a.name))
        .children(missing("Enter a username.", &a.username))
        .child(role_picks("New user", &v.roles, |id| a.roles.contains(&id), p, |s, id| flip(&mut s.settings.users.add.roles, id)))
        .child(row().key("add-row").child(button("add-user", "Add user", true, p).h(28.0).on_press(add_user)))
}

fn can_sign_in(u: &User) -> &'static str {
    if !u.active { "Deactivated" } else if u.has_password { "Yes" } else { "No password yet" }
}

fn sorted_by(u: &User, column: &str) -> By {
    By::Text(match column {
        "username" => u.username.clone(),
        "roles" => u.role_names.join(", "),
        "signin" => can_sign_in(u).to_string(),
        "email" => u.email.clone(),
        "last" => u.last_sign_in_text.clone(),
        _ => u.name.clone(),
    })
}

fn people(s: &State, v: &View, narrow: bool, layer: &mut Vec<El>, p: &Pal) -> El {
    let page = &s.settings.users;
    // Email and the last sign-in give way to the person's card.
    let columns: Vec<&lists::Column> = lists::shown(s, Of::Users).into_iter().filter(|c| !narrow || !matches!(c.key, "email" | "last")).collect();
    let line = || row().w_full().min_h(24.0).py(2.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line);
    let head = lists::header(s, Of::Users, line().key("head"), &columns, p);
    let rows = lists::ordered(s, Of::Users, &v.users, sorted_by).into_iter().map(|u| {
        let id = u.id;
        let on = page.selected == Some(id);
        let word = |w: &str| cut(w.to_string(), if on { STRONG } else { BODY }, if u.active { p.ink } else { p.muted });
        let cells = columns.iter().map(|c| match c.key {
            "username" => word(&u.username),
            "roles" => word(&if u.role_names.is_empty() { "—".to_string() } else { u.role_names.join(", ") }),
            "signin" => word(can_sign_in(u)),
            "email" => word(if u.email.is_empty() { "—" } else { &u.email }),
            "last" => word(&u.last_sign_in_text),
            _ => row().key("open").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Person {}", u.username))
                .child(cut(u.name.clone(), STRONG, p.accent))
                .on_press(move |s: &mut State| press(s, id)),
        }).collect();
        lists::fill(line().key(format!("user-{id}")), &columns, cells)
    });
    let tools = lists::toolbar(s, Of::Users, layer, p);
    card("People", p).child(tools).child(col().key("table").w_full().child(head).children(rows))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.users;
    let out = col().key("users").w_full().gap(10.0).child(head("Users",
        "Everyone signs in with a username and password. What they can do comes from their roles (Settings, Roles); with several roles the permissions add up. Nobody is ever deleted: deactivate people who leave, and their name stays on the work they did.", p));
    let Some(v) = &page.view else { return out.child(t("Loading…", BODY, p.muted)) };
    let open = chosen(s).filter(|_| manage(s));
    let people = people(s, v, open.is_some(), layer, p);
    out.child(row().key("people-row").w_full().gap(12.0).items_start()
            .child(col().key("people").w(0.0).grow(1.0).shrink().child(people))
            .children(open.map(|u| col().key("person").w(360.0).min_w(360.0).child(person_card(s, v, u, p)))))
        .children(manage(s).then(|| add_card(v, &page.add, p)))
        .children((!manage(s)).then(|| t("Your role can look at users but not change them.", BODY, p.muted).key("look")))
        .child(t("Sign-in decides who can do what in the app and stamps everything with who did it. It does not lock the data file: working on this computer's own file, anyone who can copy the file can read it without signing in. A team server keeps the file off the desktops.", BODY, p.muted).key("limit").wrap())
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.users;
    let a = &page.add;
    changed(s) || !page.password.text.is_empty() || !a.roles.is_empty() || [&a.name, &a.username, &a.password, &a.email].iter().any(|e| !e.text.is_empty())
}
