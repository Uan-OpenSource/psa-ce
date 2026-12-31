//! Changing what a ticket is filed under (board, category, due date, tags, who it waits on) and
//! who follows it (its team and watchers).

use super::{Detail, Named, act};
use crate::State;
use crate::backend::Ask;
use crate::theme::*;
use crate::widgets::{input_box, pick};
use rune::{El, TextEdit, Tx, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Board {
    pub id: i64,
    pub name: String,
    pub retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct Category {
    pub id: i64,
    pub board_id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub retired: bool,
}

/// `boards`, retired ones included.
#[derive(Deserialize, Default)]
pub struct Boards {
    pub boards: Vec<Board>,
    pub categories: Vec<Category>,
}

#[derive(Deserialize, Clone)]
pub struct Team {
    pub id: i64,
    pub name: String,
    pub retired: bool,
}

#[derive(Deserialize, Default)]
pub struct Teams {
    pub teams: Vec<Team>,
    pub people: Vec<Named>,
}

#[derive(Default)]
pub struct Edit {
    pub boards: Boards,
    pub teams: Teams,
    /// The due box: what was typed, and what the ticket last said.
    due: TextEdit,
    due_was: String,
    tag: TextEdit,
}

/// "2027-01-31T17:00" as the box shows it.
fn shown(due_input: &str) -> String {
    due_input.replace('T', " ")
}

impl Edit {
    /// Keeps what is being typed in the due box unless the ticket's due date changed.
    pub fn read(&mut self, d: &Detail) {
        let due = shown(&d.due_input);
        if due != self.due_was {
            self.due = TextEdit::new(due.clone());
            self.due_was = due;
        }
    }
}

pub fn load(s: &mut State) {
    s.ask("boards", json!({}), |s, b: Boards| s.ticket.edit.boards = b);
    s.ask("teams", json!({}), |s, t: Teams| s.ticket.edit.teams = t);
}

pub fn scene(edit: &mut Edit, ask: &Ask, d: &Detail) -> Result<(), String> {
    edit.boards = ask.get("boards", json!({}))?;
    edit.teams = ask.get("teams", json!({}))?;
    edit.read(d);
    Ok(())
}

fn send(s: &mut State, cmd: &'static str, mut args: Value, done: impl FnOnce(&mut State) + Send + 'static) {
    args["ticketId"] = json!(s.ticket.id);
    act(s, cmd, args, move |s, _: Value| done(s));
}

fn save_due(s: &mut State) {
    let due = s.ticket.edit.due.text.trim().to_string();
    // Forget what the ticket said, so the box takes the server's spelling of it.
    send(s, "set_due", json!({ "due": if due.is_empty() { None } else { Some(due) } }), |s| s.ticket.edit.due_was = "?".into());
}

fn add_tag(s: &mut State) {
    let tag = s.ticket.edit.tag.text.trim().to_string();
    if !tag.is_empty() {
        send(s, "add_tag", json!({ "tag": tag }), |s| s.ticket.edit.tag = TextEdit::default());
    }
}

fn label(text: &str, value: El, p: &Pal) -> El {
    row().key(format!("edit-{text}")).w_full().gap(8.0).items_center()
        .child(row().w(104.0).min_w(104.0).child(t(text, BODY, p.muted)))
        .child(row().w(0.0).grow(1.0).shrink().gap(6.0).items_center().child(value))
}

/// The rows of the Details section that change the ticket.
pub fn rows(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let e = &s.ticket.edit;
    let board = d.ticket.board_id;
    let boards = e.boards.boards.iter().filter(|b| !b.retired || b.id == board).map(|b| (b.name.clone(), b.id)).collect();
    let which_board = pick(s, layer, "board", "Board", d.board.name.clone(), boards, p, |s, id: i64| send(s, "set_board", json!({ "boardId": id, "categoryId": null }), |_| {}));
    let here = e.boards.categories.iter().filter(|c| c.board_id == board && (!c.retired || Some(c.id) == d.ticket.category_id));
    let mut categories: Vec<(String, Option<i64>)> = vec![("No category".into(), None)];
    categories.extend(here.map(|c| {
        let parent = c.parent_id.and_then(|p| e.boards.categories.iter().find(|x| x.id == p));
        (parent.map_or_else(|| c.name.clone(), |p| format!("{} › {}", p.name, c.name)), Some(c.id))
    }));
    let current = d.category_label.clone().unwrap_or_else(|| "No category".into());
    let which_category = pick(s, layer, "category", "Category", current, categories, p, move |s, id: Option<i64>| send(s, "set_board", json!({ "boardId": board, "categoryId": id }), |_| {}));

    let due = text_input(&e.due, BODY).key("due").label("Due".to_string()).color(if d.due_overdue { p.bad } else { p.ink })
        .placeholder("2027-01-31 17:00".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.ticket.edit.due)
        .on_submit(|s: &mut State, _: &mut Tx| save_due(s));
    let due = row().w_full().gap(6.0).items_center()
        .child(input_box(due, p).w(160.0))
        .child(crate::picker::button_for("due", &e.due.text, " 17:00", p, |s| &mut s.ticket.edit.due, save_due))
        .child(button("set-due", "Set", false, p).h(28.0).label("Set due date".to_string()).on_press(save_due))
        .children((!d.due_input.is_empty()).then(|| button("clear-due", "Clear", false, p).h(28.0).label("Clear due date".to_string()).on_press(|s: &mut State| {
            s.ticket.edit.due = TextEdit::default();
            save_due(s);
        })));

    let chips = d.tags.iter().enumerate().map(|(i, tag)| {
        let name = tag.clone();
        button(format!("remove-tag-{i}"), &format!("{tag} ✕"), false, p).h(22.0).label(format!("Remove tag {tag}"))
            .on_press(move |s: &mut State| send(s, "remove_tag", json!({ "tag": name }), |_| {}))
    });
    let new_tag = text_input(&e.tag, BODY).key("new-tag").label("Add tag".to_string()).color(p.ink).placeholder("Add tag".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.ticket.edit.tag)
        .on_submit(|s: &mut State, _: &mut Tx| add_tag(s));
    let tags = row().w_full().gap(6.0).flex_wrap().items_center().children(chips).child(input_box(new_tag, p).w(130.0));

    let waiting = |key: &'static str, reply: &'static str, words: &str| {
        let on = d.reply_label == words;
        button(key, words, on, p).h(28.0).on_press(move |s: &mut State| send(s, "set_reply", json!({ "reply": reply }), |_| {}))
    };
    let waits = row().gap(6.0).child(waiting("waiting-us", "waiting_on_us", "Waiting on us")).child(waiting("waiting-client", "waiting_on_client", "Waiting on client"));

    vec![
        label("Board", which_board.w_full(), p),
        label("Category", which_category.w_full(), p),
        label("Due", due, p),
        label("Tags", tags, p),
        label("Waiting on", waits, p),
    ]
}

/// The team and the watchers; `change` is whether this person may change them.
pub fn people(s: &State, d: &Detail, change: bool, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let e = &s.ticket.edit;
    let team = d.team.as_ref().map_or_else(|| "No team".to_string(), |t| t.name.clone());
    let watchers = d.watchers.iter().map(|w| {
        let id = w.tech_id;
        row().key(format!("watcher-{id}")).w_full().gap(8.0).items_center()
            .child(row().w(0.0).grow(1.0).shrink().child(cut(w.name.clone(), BODY, p.ink)))
            .children(change.then(|| button(format!("unwatch-{id}"), "Remove", false, p).h(22.0).label(format!("Remove watcher {}", w.name))
                .on_press(move |s: &mut State| send(s, "unwatch_ticket", json!({ "techId": id }), |_| {}))))
    });
    if !change {
        let mut out = vec![label("Team", t(team, BODY, p.ink), p)];
        out.extend(watchers);
        return out;
    }
    let mut teams: Vec<(String, Option<i64>)> = vec![("No team".into(), None)];
    teams.extend(e.teams.teams.iter().filter(|t| !t.retired).map(|t| (t.name.clone(), Some(t.id))));
    let which = pick(s, layer, "team", "Team", team, teams, p, |s, id: Option<i64>| send(s, "set_ticket_team", json!({ "teamId": id }), |_| {}));
    let others = e.teams.people.iter().filter(|x| !d.watchers.iter().any(|w| w.tech_id == x.id)).map(|x| (x.name.clone(), x.id)).collect();
    let add = pick(s, layer, "add-watcher", "Add watcher", "Add a watcher".into(), others, p, |s, id: i64| send(s, "watch_ticket", json!({ "techId": id }), |_| {}));
    let watching = d.watching;
    let mine = button("watch", if watching { "Stop watching" } else { "Watch" }, watching, p).h(28.0).on_press(move |s: &mut State| {
        send(s, if watching { "unwatch_ticket" } else { "watch_ticket" }, json!({ "techId": null }), |_| {});
    });
    let mut out = vec![label("Team", which.w_full(), p)];
    out.extend(watchers);
    out.push(row().key("watching").w_full().gap(8.0).items_center().child(mine).child(add.w(0.0).grow(1.0).shrink()));
    out
}
