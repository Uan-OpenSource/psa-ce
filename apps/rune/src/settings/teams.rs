//! Teams: groups of people a ticket can be assigned to. A person holding a team's tickets that are
//! not closed cannot be taken out of it; a retired team takes no new tickets.

use super::{Settings, head, locked, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Deserialize, Clone, PartialEq)]
pub struct Team {
    id: i64,
    name: String,
    retired: bool,
    members: Vec<i64>,
    open_tickets: i64,
}

#[derive(Deserialize)]
pub struct Person {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
pub struct View {
    teams: Vec<Team>,
    people: Vec<Person>,
}

struct Card {
    team: Team,
    name: TextEdit,
    members: BTreeSet<i64>,
}

impl Card {
    fn new(team: Team) -> Card {
        Card { name: TextEdit::new(team.name.clone()), members: team.members.iter().copied().collect(), team }
    }

    fn renamed(&self) -> bool {
        self.name.text.trim() != self.team.name
    }

    fn moved(&self) -> bool {
        self.members != self.team.members.iter().copied().collect()
    }
}

#[derive(Default)]
pub struct Teams {
    loaded: bool,
    cards: Vec<Card>,
    people: Vec<Person>,
    new: TextEdit,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("teams", json!({}), |s: &mut Settings, v: View| {
        let page = &mut s.teams;
        page.loaded = true;
        page.people = v.people;
        // What was typed on a team that has not changed stays.
        let mut old = std::mem::take(&mut page.cards);
        page.cards = v.teams.into_iter().map(|team| match old.iter().position(|c| c.team == team) {
            Some(i) => old.swap_remove(i),
            None => Card::new(team),
        }).collect();
    })]
}

fn manage(s: &State) -> bool {
    super::can(s, "action.manage_teams")
}

fn add(s: &mut State) {
    let name = s.settings.teams.new.text.clone();
    s.change("add_team", json!({ "name": name }), |s, _: Value| {
        s.settings.teams.new = TextEdit::default();
        reload(s);
    });
}

fn members(s: &mut State, id: i64, members: BTreeSet<i64>) {
    s.change("set_team_members", json!({ "id": id, "members": members }), |s, _: Value| {
        s.note = Some("Team saved.".to_string());
        reload(s);
    });
}

/// The name first, then who is in it; a refused name leaves the members as they are.
fn save_team(s: &mut State, id: i64) {
    let Some(c) = s.settings.teams.cards.iter().find(|c| c.team.id == id) else { return };
    let (renamed, moved, name, chosen) = (c.renamed(), c.moved(), c.name.text.clone(), c.members.clone());
    if renamed {
        s.change("rename_team", json!({ "id": id, "name": name }), move |s, _: Value| {
            if moved {
                members(s, id, chosen);
            } else {
                s.note = Some("Team saved.".to_string());
                reload(s);
            }
        });
    } else if moved {
        members(s, id, chosen);
    }
}

fn team_card(page: &Teams, c: &Card, change: bool, p: &Pal) -> El {
    let id = c.team.id;
    let name = field(&c.name, format!("team-name-{id}"), &format!("Name of team {}", c.team.name), "", p, move |s: &mut State| {
        let page = &mut s.settings.teams;
        match page.cards.iter_mut().find(|c| c.team.id == id) {
            Some(c) => &mut c.name,
            None => &mut page.lost,
        }
    }, |_| {}).w(260.0);
    let n = c.team.open_tickets;
    let retired = c.team.retired;
    // People who are in the team but switched off stay listed so they can be taken out.
    let off = c.team.members.iter().filter(|m| !page.people.iter().any(|x| x.id == **m)).map(|m| (*m, format!("Person {m} (switched off)")));
    let listed = page.people.iter().map(|x| (x.id, x.name.clone())).chain(off);
    let boxes = listed.map(|(person, who)| {
        locked(checkbox(format!("member-{id}-{person}"), &format!("{who} in {}", c.team.name), &who, c.members.contains(&person), p, move |s: &mut State| {
            if let Some(c) = s.settings.teams.cards.iter_mut().find(|c| c.team.id == id)
                && !c.members.remove(&person)
            {
                c.members.insert(person);
            }
        }), change)
    });
    let dirty = c.renamed() || c.moved();
    card(&c.team.name, p)
        .key(format!("team-{id}"))
        .child(row().key("team-top").w_full().gap(10.0).items_center()
            .child(locked(name, change))
            .children(retired.then(|| t("Retired", SMALL, p.muted)))
            .child(t(format!("{n} ticket{} not closed", if n == 1 { "" } else { "s" }), BODY, p.muted))
            .child(row().grow(1.0))
            .children(change.then(|| {
                button(format!("retire-team-{id}"), if retired { "Bring back" } else { "Retire" }, false, p).on_press(move |s: &mut State| {
                    s.change("set_team_retired", json!({ "id": id, "retired": !retired }), |s, _: Value| reload(s));
                })
            })))
        .child(row().key("members").w_full().gap(14.0).flex_wrap().children(boxes))
        .children(change.then(|| row().key("save-row").child(locked(button(format!("save-team-{id}"), "Save team", true, p).on_press(move |s: &mut State| save_team(s, id)), dirty))))
}

pub fn view(s: &State, p: &Pal) -> El {
    let page = &s.settings.teams;
    let change = manage(s);
    let out = col().key("teams").w_full().max_w(820.0).gap(10.0).child(head("Teams",
        "A team is a group of people a ticket can be assigned to. A ticket has an optional team; when it also has an assignee, the assignee is in the team. The queue can show one team's tickets, My teams, or tickets with no team, and has an optional Team column.", p));
    if !page.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let adding = change.then(|| {
        card("Add a team", p).child(row().gap(8.0).items_center()
            .child(field(&page.new, "new-team", "New team name", "Team name", p, |s: &mut State| &mut s.settings.teams.new, add).w(260.0))
            .child(button("add-team", "Add team", true, p).h(28.0).on_press(add)))
    });
    out.children(adding)
        .children(page.cards.is_empty().then(|| t("No teams yet.", BODY, p.muted).key("none")))
        .children(page.cards.iter().map(|c| team_card(page, c, change, p)))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.teams;
    !page.new.text.trim().is_empty() || page.cards.iter().any(|c| c.renamed() || c.moved())
}
