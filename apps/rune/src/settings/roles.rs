//! Roles: each is a grid of areas by view, create, edit and delete, plus named actions. Admin holds
//! everything and cannot be edited or deleted.

use super::{Settings, head, labelled, locked, refresh_me, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, grid};
use crate::State;
use rune::{Cursor, El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Deserialize, Clone)]
pub struct Role {
    id: i64,
    name: String,
    admin: bool,
    permissions: Vec<String>,
    users: i64,
}

#[derive(Deserialize)]
pub struct Area {
    key: String,
    label: String,
    cells: Vec<Option<String>>,
}

#[derive(Deserialize)]
pub struct Action {
    key: String,
    label: String,
    hint: String,
}

#[derive(Deserialize)]
pub struct Integration {
    key: String,
    label: String,
    cells: Vec<String>,
}

#[derive(Deserialize)]
pub struct Catalog {
    verbs: Vec<String>,
    areas: Vec<Area>,
    actions: Vec<Action>,
    integration_verbs: Vec<String>,
    integrations: Vec<Integration>,
}

#[derive(Deserialize)]
pub struct View {
    roles: Vec<Role>,
    catalog: Catalog,
}

#[derive(Default)]
pub struct Roles {
    view: Option<View>,
    /// The role shown; 0 is a new one.
    selected: i64,
    name: TextEdit,
    permissions: BTreeSet<String>,
}

impl Roles {
    /// Shows a role as it is stored.
    fn show(&mut self, id: i64) {
        let role = self.view.as_ref().and_then(|v| v.roles.iter().find(|r| r.id == id).or_else(|| (id != 0).then(|| v.roles.first()).flatten()));
        let (id, name, permissions) = role.map_or((0, String::new(), BTreeSet::new()), |r| (r.id, r.name.clone(), r.permissions.iter().cloned().collect()));
        self.selected = id;
        self.name = TextEdit::new(name);
        self.permissions = permissions;
    }
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("roles", json!({}), |s: &mut Settings, v: View| {
        let first = s.roles.view.is_none() && s.roles.selected == 0;
        s.roles.view = Some(v);
        s.roles.show(if first { 1 } else { s.roles.selected });
    })]
}

fn select(s: &mut State, id: i64) {
    s.error = None;
    s.note = None;
    s.settings.roles.show(id);
}

/// Another role, or a new one: what was typed on this one is asked about.
fn press(s: &mut State, id: i64) {
    let lost = s.settings.roles.selected != id && unsaved(s);
    crate::leave::swap(s, lost, move |s| select(s, id));
}

fn act(s: &mut State, cmd: &'static str, args: Value, said: String) {
    s.change(cmd, args, move |s, answer: Value| {
        s.note = Some(said);
        // A saved role answers with its id; a deleted one leaves the first shown.
        s.settings.roles.selected = answer.as_i64().unwrap_or(1);
        reload(s);
        refresh_me(s);
    });
}

fn save_role(s: &mut State) {
    let r = &s.settings.roles;
    let id = (r.selected != 0).then_some(r.selected);
    let args = json!({ "id": id, "name": r.name.text, "permissions": r.permissions });
    let said = format!("Saved the {} role.", r.name.text.trim());
    act(s, "save_role", args, said);
}

pub fn view(s: &State, p: &Pal) -> El {
    let page = &s.settings.roles;
    let manage = super::can(s, "action.manage_users");
    let out = col().key("roles").w_full().gap(10.0).child(head("Roles",
        "A role is a set of permissions. Give people one or more roles in Settings, Users; their permissions add up. A dash means nothing in the app uses that permission for the area.", p));
    let Some(v) = &page.view else { return out.child(t("Loading…", BODY, p.muted)) };
    let role = v.roles.iter().find(|r| r.id == page.selected);
    let admin = role.is_some_and(|r| r.admin);
    let editable = manage && !admin;
    let names = v.roles.iter().map(|r| {
        let id = r.id;
        let on = page.selected == id;
        row().key(format!("role-{id}")).w_full().h(28.0).px(8.0).items_center().radius(5.0).fill(if on { p.fill } else { p.panel })
            .hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Role {}", r.name))
            .child(cut(format!("{} ({})", r.name, r.users), BODY, if on { p.fill_ink } else { p.ink }))
            .on_press(move |s: &mut State| press(s, id))
    });
    let list = card("Roles", p).children(names)
        .children(manage.then(|| button("new-role", "New role", page.selected == 0, p).on_press(|s: &mut State| press(s, 0))));
    let tick = |key: &str, label: String, shown: &str| {
        let on = admin || page.permissions.contains(key);
        let key = key.to_string();
        locked(checkbox(format!("perm-{key}"), &label, shown, on, p, move |s: &mut State| {
            let set = &mut s.settings.roles.permissions;
            if !set.remove(&key) {
                set.insert(key.clone());
            }
        }), editable)
    };
    let mut columns: Vec<(&str, f32)> = vec![("Area", 0.0)];
    columns.extend(v.catalog.verbs.iter().map(|x| (x.as_str(), 70.0)));
    let areas = v.catalog.areas.iter().map(|a| {
        let mut cells = vec![t(a.label.clone(), BODY, p.ink)];
        cells.extend(a.cells.iter().zip(&v.catalog.verbs).map(|(k, verb)| match k {
            Some(k) => tick(k, format!("{}: {}", a.label, verb.to_lowercase()), ""),
            None => t("—", BODY, p.muted),
        }));
        (format!("area-{}", a.key), cells)
    }).collect();
    let integrations = (!v.catalog.integrations.is_empty()).then(|| {
        let mut columns: Vec<(&str, f32)> = vec![("Integration", 0.0)];
        columns.extend(v.catalog.integration_verbs.iter().map(|x| (x.as_str(), 70.0)));
        let rows = v.catalog.integrations.iter().map(|a| {
            let mut cells = vec![t(a.label.clone(), BODY, p.ink)];
            cells.extend(a.cells.iter().zip(&v.catalog.integration_verbs).map(|(k, verb)| tick(k, format!("{}: {verb}", a.label), "")));
            (format!("integration-{}", a.key), cells)
        }).collect();
        grid(&columns, rows, p).key("integrations")
    });
    let actions = v.catalog.actions.iter().map(|a| {
        col().key(format!("action-{}", a.key)).w_full()
            .child(tick(&a.key, a.label.clone(), &a.label))
            .child(row().w_full().pl(22.0).child(col().w_full().child(t(a.hint.clone(), BODY, p.muted).wrap())))
    });
    let title = role.map_or("New role".to_string(), |r| r.name.clone());
    let name = field(&page.name, "role-name", "Role name", "", p, |s: &mut State| &mut s.settings.roles.name, |s| {
        if super::can(s, "action.manage_users") {
            save_role(s);
        }
    }).w(240.0);
    let grid_card = card("Permissions", p)
        .child(t(title, TITLE, p.ink).key("role-title"))
        .child(labelled("Role name", locked(name, editable), p))
        .children(admin.then(|| t("Admin can do everything and cannot be changed or deleted.", BODY, p.muted).key("admin").wrap()))
        .child(grid(&columns, areas, p))
        .children(integrations)
        .child(t("ACTIONS", SMALL, p.muted))
        .children(actions);
    // Above the grid, which is long.
    let buttons = editable.then(|| {
        row().key("role-actions").gap(8.0)
            .child(button("save-role", "Save role", true, p).h(28.0).on_press(save_role))
            .children((page.selected != 0).then(|| {
                button("delete-role", "Delete role", false, p).h(28.0).on_press(|s: &mut State| {
                    let id = s.settings.roles.selected;
                    let said = format!("Deleted the {} role.", s.settings.roles.name.text);
                    act(s, "delete_role", json!({ "id": id }), said);
                })
            }))
    });
    out.child(row().key("roles-row").w_full().gap(12.0).items_start()
        .child(col().w(200.0).min_w(200.0).child(list))
        .child(col().w(0.0).grow(1.0).shrink().max_w(760.0).gap(8.0).children(buttons).child(grid_card)))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let r = &s.settings.roles;
    let Some(v) = &r.view else { return false };
    match v.roles.iter().find(|x| x.id == r.selected) {
        Some(x) => r.name.text != x.name || r.permissions != x.permissions.iter().cloned().collect(),
        None => !r.name.text.is_empty() || !r.permissions.is_empty(),
    }
}
