//! Boards: add, rename, set defaults, manager and SLA policy, retire; and each board's categories.

use super::{Settings, head, labelled, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, empty, field, grid, pick};
use crate::State;
use rune::{Cursor, El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize, Clone, PartialEq)]
pub struct Board {
    id: i64,
    name: String,
    default_tech_id: Option<i64>,
    default_priority_id: i64,
    sla_policy_id: Option<i64>,
    retired: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct Category {
    id: i64,
    board_id: i64,
    parent_id: Option<i64>,
    name: String,
    retired: bool,
}

#[derive(Deserialize)]
pub struct Stored {
    boards: Vec<Board>,
    categories: Vec<Category>,
}

#[derive(Deserialize)]
pub struct Tech {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
pub struct Priority {
    id: i64,
    name: String,
    retired: bool,
}

#[derive(Deserialize)]
pub struct Boot {
    techs: Vec<Tech>,
    priorities: Vec<Priority>,
}

#[derive(Deserialize)]
pub struct Policy {
    id: i64,
    name: String,
    retired: bool,
}

#[derive(Deserialize)]
pub struct PolicyRow {
    policy: Policy,
}

#[derive(Deserialize, Default)]
pub struct Policies {
    policies: Vec<PolicyRow>,
    default_id: i64,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct Manager {
    board_id: i64,
    manager_id: Option<i64>,
    email: String,
}

/// A board's name and defaults, as being typed.
struct Edit {
    from: Board,
    name: TextEdit,
    priority: i64,
    tech: Option<i64>,
}

struct ManagerEdit {
    board: i64,
    from: Option<Manager>,
    manager: Option<i64>,
    email: TextEdit,
}

#[derive(Default)]
pub struct Boards {
    boards: Option<Vec<Board>>,
    categories: Vec<Category>,
    techs: Vec<Tech>,
    priorities: Vec<Priority>,
    policies: Policies,
    managers: Vec<Manager>,
    selected: Option<i64>,
    edit: Option<Edit>,
    manager: Option<ManagerEdit>,
    /// Each category's name as being typed, beside the stored one it started from.
    names: BTreeMap<i64, (String, TextEdit)>,
    new_board: TextEdit,
    new_priority: Option<i64>,
    new_tech: Option<i64>,
    new_category: TextEdit,
    parent: Option<i64>,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

impl Boards {
    fn chosen(&self) -> Option<&Board> {
        let list = self.boards.as_ref()?;
        list.iter().find(|b| Some(b.id) == self.selected).or_else(|| list.first())
    }

    /// Brings the boxes in step with what is stored; what was typed on something unchanged stays.
    fn sync(&mut self) {
        let Some(board) = self.chosen().cloned() else { return };
        self.selected = Some(board.id);
        if self.edit.as_ref().is_none_or(|e| e.from != board) {
            self.edit = Some(Edit { name: TextEdit::new(board.name.clone()), priority: board.default_priority_id, tech: board.default_tech_id, from: board.clone() });
        }
        let stored = self.managers.iter().find(|m| m.board_id == board.id).cloned();
        if self.manager.as_ref().is_none_or(|m| m.board != board.id || m.from != stored) {
            self.manager = Some(ManagerEdit {
                board: board.id,
                manager: stored.as_ref().and_then(|m| m.manager_id),
                email: TextEdit::new(stored.as_ref().map(|m| m.email.clone()).unwrap_or_default()),
                from: stored,
            });
        }
        for c in &self.categories {
            if self.names.get(&c.id).is_none_or(|(from, _)| from != &c.name) {
                self.names.insert(c.id, (c.name.clone(), TextEdit::new(c.name.clone())));
            }
        }
    }
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("boards", json!({}), |s: &mut Settings, v: Stored| {
            s.boards.boards = Some(v.boards);
            s.boards.categories = v.categories;
            s.boards.sync();
        }),
        part("boot", json!({}), |s: &mut Settings, v: Boot| (s.boards.techs, s.boards.priorities) = (v.techs, v.priorities)),
        part("sla_policies", json!({}), |s: &mut Settings, v: Policies| s.boards.policies = v),
        part("board_managers", json!({}), |s: &mut Settings, v: Vec<Manager>| {
            s.boards.managers = v;
            s.boards.sync();
        }),
    ]
}

fn select(s: &mut State, id: i64) {
    s.error = None;
    s.note = None;
    let page = &mut s.settings.boards;
    if page.selected != Some(id) {
        page.selected = Some(id);
        page.new_category = TextEdit::default();
        page.parent = None;
        page.sync();
    }
}

/// The open board's name, priority, tech or manager have been typed over.
fn changed(b: &Boards) -> bool {
    let board = b.edit.as_ref().is_some_and(|e| e.name.text.trim() != e.from.name || e.priority != e.from.default_priority_id || e.tech != e.from.default_tech_id);
    let manager = b.manager.as_ref().is_some_and(|m| {
        let stored = m.from.as_ref();
        m.manager != stored.and_then(|x| x.manager_id) || m.email.text.trim() != stored.map_or("", |x| x.email.as_str())
    });
    board || manager
}

/// Another board's row pressed: what was typed for the one open is asked about.
fn press(s: &mut State, id: i64) {
    let page = &s.settings.boards;
    let lost = page.selected != Some(id) && (changed(page) || !page.new_category.text.trim().is_empty());
    crate::leave::swap(s, lost, move |s| select(s, id));
}

/// A new board is opened when it is added, in place of the one open.
fn press_add(s: &mut State) {
    let lost = changed(&s.settings.boards);
    crate::leave::swap(s, lost, add_board);
}

fn act(s: &mut State, cmd: &'static str, args: Value, said: Option<&'static str>) {
    s.change(cmd, args, move |s, _: Value| {
        s.note = said.map(str::to_string);
        reload(s);
    });
}

fn add_board(s: &mut State) {
    let b = &s.settings.boards;
    let Some(priority) = b.new_priority.or_else(|| normal(&b.priorities)) else { return };
    let args = json!({ "name": b.new_board.text, "defaultPriorityId": priority, "defaultTechId": b.new_tech });
    s.change("add_board", args, |s, id: i64| {
        s.settings.boards.new_board = TextEdit::default();
        s.settings.boards.selected = Some(id);
        reload(s);
    });
}

fn normal(priorities: &[Priority]) -> Option<i64> {
    priorities.iter().find(|p| !p.retired && p.name == "Normal").or_else(|| priorities.iter().find(|p| !p.retired)).map(|p| p.id)
}

fn save_board(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let Some(e) = &s.settings.boards.edit else { return };
    let args = json!({ "id": e.from.id, "name": e.name.text, "defaultPriorityId": e.priority, "defaultTechId": e.tech });
    act(s, "update_board", args, Some("Board saved."));
}

fn save_manager(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let Some(m) = &s.settings.boards.manager else { return };
    let args = json!({ "boardId": m.board, "managerId": m.manager, "email": m.email.text });
    act(s, "set_board_manager", args, Some("Saved. Escalations on this board go to its manager."));
}

fn add_category(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let b = &s.settings.boards;
    let Some(board) = b.selected else { return };
    let args = json!({ "boardId": board, "parentId": b.parent, "name": b.new_category.text });
    s.change("add_category", args, |s, _: i64| {
        s.settings.boards.new_category = TextEdit::default();
        s.note = Some("Category added.".to_string());
        reload(s);
    });
}

fn rename_category(s: &mut State, id: i64) {
    let Some((_, name)) = s.settings.boards.names.get(&id) else { return };
    let args = json!({ "id": id, "name": name.text });
    act(s, "rename_category", args, Some("Category renamed."));
}

/// A drop-down of the active people, or nobody.
#[allow(clippy::too_many_arguments)]
fn tech_pick(s: &State, layer: &mut Vec<El>, id: &str, label: &str, none: &str, current: Option<i64>, p: &Pal, choose: impl Fn(&mut State, Option<i64>) + Clone + 'static) -> El {
    let techs = &s.settings.boards.techs;
    let name = current.map_or(none.to_string(), |c| techs.iter().find(|t| t.id == c).map_or("Nobody".to_string(), |t| t.name.clone()));
    let options = std::iter::once((none.to_string(), None)).chain(techs.iter().map(|t| (t.name.clone(), Some(t.id)))).collect();
    pick(s, layer, id, label, name, options, p, choose).w(170.0)
}

/// A drop-down of the priorities a new choice can be, and the one set.
#[allow(clippy::too_many_arguments)]
fn priority_pick(s: &State, layer: &mut Vec<El>, id: &str, label: &str, current: Option<i64>, p: &Pal, choose: impl Fn(&mut State, i64) + Clone + 'static) -> El {
    let priorities = &s.settings.boards.priorities;
    let name = priorities.iter().find(|x| Some(x.id) == current).map_or_else(String::new, |x| x.name.clone());
    let options = priorities.iter().filter(|x| !x.retired || Some(x.id) == current).map(|x| (x.name.clone(), x.id)).collect();
    pick(s, layer, id, label, name, options, p, choose).w(130.0)
}

fn list_card(s: &State, list: &[Board], p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.boards;
    let change = may_change(s);
    let rows = list.iter().map(|b| {
        let id = b.id;
        let on = page.selected == Some(id);
        let word = |w: &str| cut(w.to_string(), if on { STRONG } else { BODY }, if b.retired { p.muted } else { p.ink });
        let name = row().key("open").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Board {}", b.name))
            .child(cut(b.name.clone(), STRONG, p.accent))
            .on_press(move |s: &mut State| press(s, id));
        let priority = page.priorities.iter().find(|x| x.id == b.default_priority_id).map_or("", |x| x.name.as_str());
        let tech = b.default_tech_id.and_then(|t| page.techs.iter().find(|x| x.id == t)).map_or("Nobody", |x| x.name.as_str());
        (format!("board-{id}"), vec![name, word(priority), word(tech), word(if b.retired { "Retired" } else { "Active" })])
    }).collect();
    let add = card("Add board", p)
        .child(field(&page.new_board, "new-board", "New board name", "Name", p, |s: &mut State| &mut s.settings.boards.new_board, press_add).w(240.0))
        .child(row().key("new-picks").gap(8.0)
            .child(priority_pick(s, layer, "new-priority", "New board priority", page.new_priority.or_else(|| normal(&page.priorities)), p, |s, id| s.settings.boards.new_priority = Some(id)))
            .child(tech_pick(s, layer, "new-tech", "New board tech", "No default tech", page.new_tech, p, |s, id| s.settings.boards.new_tech = id)))
        .child(row().key("add-row").child(button("add-board", "Add board", false, p).on_press(press_add)));
    col().key("list").w(380.0).min_w(380.0).gap(10.0)
        .child(card("Boards", p).child(grid(&[("Board", 0.0), ("Priority", 60.0), ("Default tech", 100.0), ("State", 55.0)], rows, p)))
        .child(locked(add, change))
}

fn categories(s: &State, board: i64, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.boards;
    let change = may_change(s);
    let mine: Vec<&Category> = page.categories.iter().filter(|c| c.board_id == board).collect();
    let rows = mine.iter().filter_map(|c| {
        let id = c.id;
        let (from, edit) = page.names.get(&id)?;
        let name = field(edit, format!("category-{id}"), &format!("Name of {from}"), "", p, move |s: &mut State| {
            let page = &mut s.settings.boards;
            match page.names.get_mut(&id) {
                Some((_, edit)) => edit,
                None => &mut page.lost,
            }
        }, |_| {});
        let indent = if c.parent_id.is_some() { 24.0 } else { 0.0 };
        let name = row().w_full().pl(indent).child(locked(name.w(0.0).grow(1.0).shrink(), change));
        let renamed = &edit.text != from;
        let retired = c.retired;
        let rename = button(format!("rename-{id}"), "Rename", false, p).on_press(move |s: &mut State| rename_category(s, id));
        let retire = button(format!("retire-category-{id}"), if retired { "Restore" } else { "Retire" }, false, p).on_press(move |s: &mut State| {
            act(s, "set_category_retired", json!({ "id": id, "retired": !retired }), None)
        });
        Some((format!("category-row-{id}"), vec![name, t(if retired { "Retired" } else { "Active" }, BODY, p.muted), locked(rename, change && renamed), locked(retire, change)]))
    }).collect();
    let tops: Vec<(i64, String)> = mine.iter().filter(|c| c.parent_id.is_none() && !c.retired).map(|c| (c.id, c.name.clone())).collect();
    let current = tops.iter().find(|x| Some(x.0) == page.parent).map_or("Top level".to_string(), |x| format!("Under {}", x.1));
    let options = std::iter::once(("Top level".to_string(), None)).chain(tops.iter().map(|x| (format!("Under {}", x.1), Some(x.0)))).collect();
    let parent = pick(s, layer, "parent", "Parent category", current, options, p, |s, id: Option<i64>| s.settings.boards.parent = id).w(180.0);
    col().key("categories").w_full().gap(6.0)
        .child(t("CATEGORIES", SMALL, p.muted))
        .children(mine.is_empty().then(|| empty("No categories yet.", p)))
        .children((!mine.is_empty()).then(|| grid(&[("Category", 0.0), ("State", 60.0), ("", 80.0), ("", 80.0)], rows, p)))
        .child(row().key("add-category-row").gap(8.0).items_center()
            .child(locked(field(&page.new_category, "new-category", "New category name", "New category", p, |s: &mut State| &mut s.settings.boards.new_category, add_category).w(220.0), change))
            .child(locked(parent, change))
            .child(locked(button("add-category", "Add category", false, p).h(28.0).on_press(add_category), change)))
}

fn editor(s: &State, e: &Edit, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.boards;
    let change = may_change(s);
    let (id, retired) = (e.from.id, e.from.retired);
    let name = field(&e.name, "board-name", "Board name", "", p, |s: &mut State| {
        let page = &mut s.settings.boards;
        match page.edit.as_mut() {
            Some(e) => &mut e.name,
            None => &mut page.lost,
        }
    }, save_board).w(240.0);
    let priority = priority_pick(s, layer, "board-priority", "Board priority", Some(e.priority), p, |s, id| {
        if let Some(e) = &mut s.settings.boards.edit {
            e.priority = id;
        }
    });
    let tech = tech_pick(s, layer, "board-tech", "Board tech", "No default tech", e.tech, p, |s, id| {
        if let Some(e) = &mut s.settings.boards.edit {
            e.tech = id;
        }
    });
    let manager = page.manager.as_ref().map(|m| {
        let person = tech_pick(s, layer, "manager", "Board manager person", "Nobody", m.manager, p, |s, id| {
            if let Some(m) = &mut s.settings.boards.manager {
                m.manager = id;
            }
        });
        let email = field(&m.email, "escalation-email", "Escalation email", "servicedesk@example.com", p, |s: &mut State| {
            let page = &mut s.settings.boards;
            match page.manager.as_mut() {
                Some(m) => &mut m.email,
                None => &mut page.lost,
            }
        }, save_manager).w(260.0);
        col().key("manager").w_full().gap(6.0)
            .child(labelled("Manager", locked(person, change), p))
            .child(labelled("Escalation email", locked(email, change), p))
            .child(t("The email is used when the manager has none. The manager is told at 70%, 90% and 110% of a ticket's SLA target.", BODY, p.muted).wrap())
            .child(labelled("", locked(button("save-manager", "Save manager", false, p).on_press(save_manager), change), p))
    });
    let policies = &page.policies;
    let default = policies.policies.iter().find(|x| x.policy.id == policies.default_id).map_or("", |x| x.policy.name.as_str());
    let default = format!("Company default ({default})");
    let set = e.from.sla_policy_id;
    let current = set.and_then(|id| policies.policies.iter().find(|x| x.policy.id == id)).map_or_else(|| default.clone(), |x| x.policy.name.clone());
    let options = std::iter::once((default, None))
        .chain(policies.policies.iter().filter(|x| !x.policy.retired || Some(x.policy.id) == set).map(|x| (x.policy.name.clone(), Some(x.policy.id))))
        .collect();
    let policy = pick(s, layer, "policy", "Board SLA policy", current, options, p, move |s, policy: Option<i64>| {
        act(s, "set_board_policy", json!({ "boardId": id, "policyId": policy }), Some("SLA policy set; open tickets' deadlines moved."));
    }).w(260.0);
    card("Board", p)
        .child(t(e.from.name.clone(), TITLE, p.ink).key("board-title"))
        .child(labelled("Name", locked(name, change), p))
        .child(labelled("Default priority", locked(priority, change), p))
        .child(labelled("Default tech", locked(tech, change), p))
        .child(labelled("", row().gap(8.0)
            .child(locked(button("save-board", "Save board", true, p).h(28.0).on_press(save_board), change))
            .child(locked(button("retire-board", if retired { "Restore board" } else { "Retire board" }, false, p).h(28.0).on_press(move |s: &mut State| {
                act(s, "set_board_retired", json!({ "id": id, "retired": !retired }), Some(if retired { "Board restored." } else { "Board retired." }));
            }), change)), p))
        .children(manager)
        .child(labelled("SLA policy", locked(policy, change), p))
        .child(categories(s, id, p, layer))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.boards;
    let out = col().key("boards").w_full().gap(10.0).child(head("Boards",
        "A board groups tickets (Helpdesk, Projects, Alerts). New tickets take the board's priority and tech unless the form sets them. Retired boards keep their tickets but take no new ones.", p));
    let Some(list) = &page.boards else { return out.child(t("Loading…", BODY, p.muted)) };
    let left = list_card(s, list, p, layer);
    let right = page.edit.as_ref().map(|e| col().key("editor").w(0.0).grow(1.0).shrink().child(editor(s, e, p, layer)));
    out.child(row().key("boards-row").w_full().gap(12.0).items_start().child(left).children(right))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let b = &s.settings.boards;
    let renamed = b.names.values().any(|(from, typed)| typed.text.trim() != from);
    changed(b) || renamed || !b.new_board.text.trim().is_empty() || !b.new_category.text.trim().is_empty()
}
