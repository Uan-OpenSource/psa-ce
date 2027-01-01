//! Statuses: the company's own list, for every board or one. A status has a kind (what it means to
//! the rules), a colour, whether it pauses the SLA clock, and its place in the order.

use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, grid, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

pub const COLOURS: [&str; 8] = ["grey", "blue", "green", "amber", "red", "purple", "teal", "pink"];
const KINDS: [(&str, &str); 4] = [("open", "Open"), ("waiting", "Waiting"), ("resolved", "Resolved"), ("closed", "Closed")];

#[derive(Deserialize, Clone, PartialEq)]
pub struct Status {
    id: i64,
    name: String,
    colour: String,
    kind: String,
    base: String,
    pauses_sla: bool,
    board_id: Option<i64>,
    retired: bool,
    builtin: bool,
}

#[derive(Deserialize)]
pub struct Workflow {
    statuses: Vec<Status>,
}

#[derive(Deserialize)]
pub struct Board {
    id: i64,
    name: String,
    retired: bool,
}

#[derive(Deserialize)]
pub struct Boards {
    boards: Vec<Board>,
}

/// What can be set on a status, as being typed or chosen.
struct Input {
    name: TextEdit,
    colour: &'static str,
    kind: &'static str,
    pauses: bool,
    board: Option<i64>,
}

impl Default for Input {
    fn default() -> Input {
        Input { name: TextEdit::default(), colour: "blue", kind: "open", pauses: false, board: None }
    }
}

impl Input {
    fn can_pause(&self) -> bool {
        self.kind == "open" || self.kind == "waiting"
    }

    fn args(&self) -> Value {
        json!({ "name": self.name.text, "colour": self.colour, "kind": self.kind, "pauses_sla": self.pauses && self.can_pause(), "board_id": self.board })
    }
}

struct Row {
    from: Status,
    input: Input,
}

impl Row {
    fn new(s: Status) -> Row {
        let colour = COLOURS.iter().find(|c| **c == s.colour).copied().unwrap_or("grey");
        let kind = KINDS.iter().find(|k| k.0 == s.kind).map_or("open", |k| k.0);
        Row { input: Input { name: TextEdit::new(s.name.clone()), colour, kind, pauses: s.pauses_sla, board: s.board_id }, from: s }
    }

    fn changed(&self) -> bool {
        let (a, b) = (&self.input, &self.from);
        a.name.text != b.name || a.colour != b.colour || a.kind != b.kind || a.pauses != b.pauses_sla || a.board != b.board_id
    }
}

#[derive(Default)]
pub struct Statuses {
    rows: Vec<Row>,
    loaded: bool,
    boards: Vec<Board>,
    new: Input,
    /// The one being retired, and where its open tickets go.
    retiring: Option<(i64, Option<i64>)>,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("workflow", json!({}), |s: &mut Settings, v: Workflow| {
            let page = &mut s.statuses;
            page.loaded = true;
            // What was typed on a status that has not changed stays.
            let mut old = std::mem::take(&mut page.rows);
            page.rows = v.statuses.into_iter().map(|x| match old.iter().position(|r| r.from == x) {
                Some(i) => old.swap_remove(i),
                None => Row::new(x),
            }).collect();
        }),
        part("boards", json!({}), |s: &mut Settings, v: Boards| s.statuses.boards = v.boards),
    ]
}

fn act(s: &mut State, cmd: &'static str, args: Value, said: &'static str) {
    s.change(cmd, args, move |s, _: Value| {
        s.settings.statuses.retiring = None;
        s.note = Some(said.to_string());
        reload(s);
    });
}

fn add(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let args = json!({ "input": s.settings.statuses.new.args() });
    s.change("add_status", args, |s, _: i64| {
        s.settings.statuses.new.name = TextEdit::default();
        s.note = Some("Status added.".to_string());
        reload(s);
    });
}

fn board_name(boards: &[Board], id: Option<i64>) -> String {
    match id {
        None => "Every board".to_string(),
        Some(id) => boards.iter().find(|b| b.id == id).map_or_else(|| format!("Board {id}"), |b| format!("{} only", b.name)),
    }
}

/// The colour, kind and board drop-downs, and the pause box, of the row `id` (0 is the new one).
fn input_of(s: &mut State, id: i64) -> Option<&mut Input> {
    let page = &mut s.settings.statuses;
    if id == 0 {
        return Some(&mut page.new);
    }
    page.rows.iter_mut().find(|r| r.from.id == id).map(|r| &mut r.input)
}

fn colour_pick(s: &State, layer: &mut Vec<El>, id: i64, label: &str, colour: &'static str, p: &Pal) -> El {
    let dot = row().w(10.0).min_w(10.0).h(10.0).radius(5.0).fill(chip_colour(colour, p));
    let options = COLOURS.iter().map(|c| (c.to_string(), *c)).collect();
    let choose = pick(s, layer, format!("colour-{id}"), label, colour.to_string(), options, p, move |s, c: &'static str| {
        if let Some(input) = input_of(s, id) {
            input.colour = c;
        }
    });
    row().gap(5.0).items_center().child(dot).child(choose.w(80.0))
}

fn kind_pick(s: &State, layer: &mut Vec<El>, id: i64, label: &str, kind: &'static str, p: &Pal) -> El {
    let current = KINDS.iter().find(|k| k.0 == kind).map_or("Open", |k| k.1);
    let options = KINDS.iter().map(|k| (k.1.to_string(), k.0)).collect();
    pick(s, layer, format!("kind-{id}"), label, current.to_string(), options, p, move |s, k: &'static str| {
        if let Some(input) = input_of(s, id) {
            input.kind = k;
        }
    }).w(100.0)
}

fn board_pick(s: &State, layer: &mut Vec<El>, id: i64, label: &str, board: Option<i64>, p: &Pal) -> El {
    let boards = &s.settings.statuses.boards;
    let options = std::iter::once(("Every board".to_string(), None))
        .chain(boards.iter().filter(|b| !b.retired || Some(b.id) == board).map(|b| (format!("{} only", b.name), Some(b.id))))
        .collect();
    pick(s, layer, format!("board-{id}"), label, board_name(boards, board), options, p, move |s, b: Option<i64>| {
        if let Some(input) = input_of(s, id) {
            input.board = b;
        }
    }).w(150.0)
}

fn pause_box(id: i64, label: &str, shown: &str, input: &Input, always: bool, p: &Pal) -> El {
    let on = input.pauses && input.can_pause();
    let can = input.can_pause() && !always;
    locked(checkbox(format!("pauses-{id}"), label, shown, on, p, move |s: &mut State| {
        if let Some(input) = input_of(s, id) {
            input.pauses = !input.pauses;
        }
    }), can)
}

fn line(s: &State, layer: &mut Vec<El>, i: usize, r: &Row, p: &Pal) -> (String, Vec<El>) {
    let page = &s.settings.statuses;
    let change = may_change(s);
    let (id, was) = (r.from.id, r.from.name.as_str());
    let name = field(&r.input.name, format!("status-name-{id}"), &format!("Name of status {was}"), "", p, move |s: &mut State| {
        let page = &mut s.settings.statuses;
        match page.rows.iter_mut().find(|r| r.from.id == id) {
            Some(r) => &mut r.input.name,
            None => &mut page.lost,
        }
    }, |_| {}).w_full();
    let kind = if r.from.builtin {
        t(KINDS.iter().find(|k| k.0 == r.from.kind).map_or("", |k| k.1), BODY, p.muted)
    } else {
        locked(kind_pick(s, layer, id, &format!("Kind of status {was}"), r.input.kind, p), change)
    };
    let board = if r.from.builtin {
        t("Every board", BODY, p.muted)
    } else {
        locked(board_pick(s, layer, id, &format!("Board of status {was}"), r.input.board, p), change)
    };
    let pauses = pause_box(id, &format!("{was} pauses the SLA clock"), "", &r.input, r.from.base == "new" || !change, p);
    let save = button(format!("save-status-{id}"), "Save", false, p).on_press(move |s: &mut State| {
        let Some(input) = input_of(s, id) else { return };
        let args = json!({ "id": id, "input": input.args() });
        act(s, "update_status", args, "Status saved.");
    });
    let arrow = |key: String, sign: &str, label: String, delta: i64| {
        button(key, sign, false, p).label(label).on_press(move |s: &mut State| act(s, "move_status_row", json!({ "id": id, "delta": delta }), "Order changed."))
    };
    let retired = r.from.retired;
    let retire = button(format!("retire-status-{id}"), if retired { "Restore" } else { "Retire" }, false, p)
        .label(format!("{} {was}", if retired { "Restore" } else { "Retire" }))
        .on_press(move |s: &mut State| {
            if retired {
                act(s, "set_status_retired", json!({ "id": id, "retired": false, "replacementId": null }), "Status restored.");
            } else {
                let page = &mut s.settings.statuses;
                page.retiring = if page.retiring.is_some_and(|x| x.0 == id) { None } else { Some((id, None)) };
            }
        });
    let delete = if r.from.builtin {
        row()
    } else {
        locked(button(format!("delete-status-{id}"), "Delete", false, p).label(format!("Delete {was}"))
            .on_press(move |s: &mut State| act(s, "delete_status", json!({ "id": id }), "Status deleted.")), change)
    };
    let cells = vec![
        locked(name, change),
        locked(colour_pick(s, layer, id, &format!("Colour of status {was}"), r.input.colour, p), change),
        kind,
        pauses,
        board,
        t(if retired { "Retired" } else { "Active" }, BODY, p.muted),
        locked(save, change && r.changed()),
        locked(arrow(format!("up-{id}"), "↑", format!("Move {was} up"), -1), change && i > 0),
        locked(arrow(format!("down-{id}"), "↓", format!("Move {was} down"), 1), change && i + 1 < page.rows.len()),
        locked(retire, change),
        delete,
    ];
    (format!("status-{id}"), cells)
}

/// Asked before retiring: where the open tickets that have it go.
fn retiring(s: &State, layer: &mut Vec<El>, p: &Pal) -> Option<El> {
    let page = &s.settings.statuses;
    let (id, chosen) = page.retiring?;
    let r = page.rows.iter().find(|r| r.from.id == id)?;
    let candidates: Vec<&Status> = page.rows.iter().map(|r| &r.from)
        .filter(|x| x.id != id && !x.retired && (x.kind == "open" || x.kind == "waiting") && (x.board_id.is_none() || x.board_id == r.from.board_id))
        .collect();
    let target = chosen.and_then(|c| candidates.iter().find(|x| x.id == c))
        .or_else(|| candidates.iter().find(|x| x.kind == r.from.kind))
        .or_else(|| candidates.first());
    let target_id = target.map(|x| x.id);
    let current = target.map_or_else(String::new, |x| x.name.clone());
    let options = candidates.iter().map(|x| (x.name.clone(), x.id)).collect();
    let name = r.from.name.clone();
    let replacement = pick(s, layer, "replacement", &format!("Replacement for {name}"), current, options, p, move |s, to: i64| {
        s.settings.statuses.retiring = Some((id, Some(to)));
    }).w(200.0);
    Some(card("Retire a status", p).child(row().gap(8.0).items_center()
        .child(t(format!("Open tickets with {name} move to"), BODY, p.ink))
        .child(replacement)
        .child(button("confirm-retire", &format!("Retire {name}"), true, p).h(28.0).on_press(move |s: &mut State| {
            act(s, "set_status_retired", json!({ "id": id, "retired": true, "replacementId": target_id }), "Status retired.");
        }))
        .child(button("cancel-retire", "Cancel", false, p).h(28.0).on_press(|s: &mut State| s.settings.statuses.retiring = None))))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.statuses;
    let change = may_change(s);
    let out = col().key("statuses").w_full().gap(10.0).child(head("Statuses",
        "A ticket is in one status. The kind says what the status means: open and waiting tickets are still being worked, resolved and closed ones are finished. A status that pauses the SLA clock stops the response and resolution clocks while a ticket is in it. A status can belong to every board or to one. A retired status is not offered, but tickets that are finished keep it; retiring one that open tickets have moves them to a status you choose. Changing the order changes the Status sort and every pick list.", p));
    if !page.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let rows = page.rows.iter().enumerate().map(|(i, r)| line(s, layer, i, r, p)).collect();
    let columns = [("Status", 0.0), ("Colour", 95.0), ("Kind", 100.0), ("Pauses", 45.0), ("Board", 150.0), ("State", 50.0), ("", 50.0), ("", 30.0), ("", 30.0), ("", 68.0), ("", 60.0)];
    let table = card("Statuses", p).child(t("Each row saves on its own.", BODY, p.muted)).child(grid(&columns, rows, p));
    let new = &page.new;
    let adding = card("Add status", p).child(row().w_full().gap(8.0).items_center()
        .child(field(&new.name, "new-status", "New status name", "Name", p, |s: &mut State| &mut s.settings.statuses.new.name, add).w(220.0))
        .child(colour_pick(s, layer, 0, "New status colour", new.colour, p))
        .child(kind_pick(s, layer, 0, "New status kind", new.kind, p))
        .child(pause_box(0, "New status pauses the SLA clock", "Pauses SLA", new, false, p))
        .child(board_pick(s, layer, 0, "New status board", new.board, p))
        .child(button("add-status", "Add status", false, p).h(28.0).on_press(add)));
    out.child(table).children(retiring(s, layer, p)).child(locked(adding, change))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.statuses;
    page.rows.iter().any(Row::changed) || !page.new.name.text.trim().is_empty()
}
