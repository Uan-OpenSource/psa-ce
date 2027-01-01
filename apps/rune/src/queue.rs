//! The ticket queue: the working order, narrowed by whose and by a search.

use crate::backend::Ask;
use crate::data::{Page, Row};
use crate::theme::*;
use crate::State;
use rune::{Cursor, El, ScrollPos, ScrollSpec, TextEdit, Tx, col, row, text_input};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Queue {
    pub page: Page,
    pub search: TextEdit,
    /// "anyone", "me" or "unassigned".
    pub whose: &'static str,
    /// Only this client's tickets (from "Show tickets" on the client page).
    pub client: Option<(i64, String)>,
    /// What a figure on the dashboard narrowed it to: a list by name, a board, a priority.
    pub set: Option<&'static str>,
    pub board: Option<(i64, String)>,
    pub priority: Option<(i64, String)>,
    /// The column and whether it descends; the working order when unset.
    pub sort: Option<(&'static str, bool)>,
    /// How far down the list is, and whether to go back there when it is next drawn.
    pub scroll: f32,
    pub restore: bool,
}

/// What a dashboard figure's list is called when the queue shows it.
fn set_label(set: &str) -> &'static str {
    match set {
        "breached" => "SLA breached",
        "at_risk" => "SLA at risk",
        "due_soon" => "Due in the next 4 hours",
        "new_unassigned" => "New and unassigned",
        "waiting_on_us" => "Waiting on us, longest first",
        "resolved30" => "Resolved in the last 30 days",
        "met30" => "Met SLA, last 30 days",
        "missed30" => "Missed SLA, last 30 days",
        "uncharged" => "Time not charged (last 90 days, any status)",
        "opened_today" => "Opened today (any status)",
        "closed_today" => "Resolved or closed today",
        "updated_today" => "Updated today (any status)",
        "due_today" => "Due today",
        "due_date_soon" => "Due in the next 3 days",
        "stale" => "Stale: no update for days",
        "responded30" => "Answered, made in the last 30 days (any status)",
        _ => "A dashboard list",
    }
}

/// Opens the queue narrowed as a dashboard figure says, in place of what it showed before.
pub fn show(s: &mut State, narrowed: Queue) {
    s.queue = Queue { page: Default::default(), ..narrowed };
    crate::shell::open(s, crate::Screen::Queue);
}

pub fn request(s: &State) -> Value {
    let whose = if s.queue.whose.is_empty() { "anyone" } else { s.queue.whose };
    let q = &s.queue;
    let (column, descending) = q.sort.unwrap_or(("queue", false));
    json!({
        "query": {
            "status_ids": [], "client_id": q.client.as_ref().map(|c| c.0), "assignee": whose, "text": q.search.text.clone(),
            "board_id": q.board.as_ref().map(|b| b.0), "category_id": null, "tag": null, "priority_id": q.priority.as_ref().map(|p| p.0), "set": q.set,
        },
        "sort": { "column": column, "descending": descending },
        "offset": 0,
        "limit": 500,
    })
}

pub fn load(s: &mut State) {
    s.ask("list_tickets", request(s), |s, page: Page| s.queue.page = page);
}

pub fn show_client(s: &mut State, id: i64, name: String) {
    show(s, Queue { client: Some((id, name)), whose: "anyone", ..Default::default() });
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.queue.page = ask.get("list_tickets", request(s))?;
    Ok(())
}

/// Widths of the columns; the title takes what is left.
const COLUMNS: [(&str, f32); 7] = [("Ticket", 90.0), ("Title", 0.0), ("Client", 190.0), ("Status", 130.0), ("Priority", 70.0), ("Assigned", 110.0), ("SLA", 150.0)];

fn cell(width: f32, e: El) -> El {
    if width == 0.0 { row().w(0.0).grow(1.0).shrink().child(e) } else { row().w(width).min_w(width).child(e) }
}

fn line(r: &Row, p: &Pal) -> El {
    let cells = [
        t(r.reference.clone(), BODY, p.accent),
        cut(r.title.clone(), STRONG, p.ink),
        cut(r.client_name.clone(), BODY, p.ink),
        cut(r.status.name.clone(), BODY, p.ink),
        cut(r.priority.name.clone(), BODY, p.ink),
        cut(r.assignee_name.clone().unwrap_or_else(|| "unassigned".into()), BODY, p.muted),
        cut(r.sla.clone(), if r.overdue { STRONG } else { BODY }, if r.overdue { p.bad } else { p.muted }),
    ];
    let mut out = row().key(format!("t{}", r.id)).h(30.0).px(12.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover_fill(p.sunk)
        .cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open {}", r.reference));
    let id = r.id;
    out = out.on_press(move |s: &mut State| crate::ticket::open(s, id));
    for ((_, w), e) in COLUMNS.iter().zip(cells) {
        out = out.child(cell(*w, e));
    }
    out
}

/// The list says where it is: first when it is drawn again, which is when it goes back.
fn scrolled(s: &mut State, at: ScrollPos, tx: &mut Tx) {
    if std::mem::take(&mut s.queue.restore) {
        tx.scroll_to_instant("queue-list", 0.0, s.queue.scroll);
    } else {
        s.queue.scroll = at.offset[1];
        tx.live_only();
    }
}

pub fn view(s: &State, p: &Pal) -> El {
    let whose = if s.queue.whose.is_empty() { "anyone" } else { s.queue.whose };
    let choice = |value: &'static str, label: &str| {
        button(value, label, whose == value, p).on_press(move |s: &mut State| {
            s.queue.whose = value;
            load(s);
        })
    };
    let search = text_input(&s.queue.search, BODY).key("queue-search").label("Search tickets".to_string()).color(p.ink).placeholder("Search tickets".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.queue.search).on_submit(|s: &mut State, _: &mut Tx| load(s));
    let tools = row().px(12.0).py(8.0).gap(8.0).items_center()
        .child(t("Queue", TITLE, p.ink))
        .child(t(format!("{} tickets", s.queue.page.total), BODY, p.muted))
        .children(s.queue.client.as_ref().map(|(_, name)| {
            button("client-filter", &format!("Client: {name}  ✕"), false, p).on_press(|s: &mut State| {
                s.queue.client = None;
                load(s);
            })
        }))
        .child(row().grow(1.0))
        .children(s.me.as_ref().is_some_and(|m| m.can("tickets.create")).then(|| button("new-ticket", "New ticket", true, p).on_press(crate::new_ticket::open)))
        .child(choice("anyone", "All"))
        .child(choice("me", "Mine"))
        .child(choice("unassigned", "Unassigned"))
        .child(row().w(280.0).h(28.0).px(10.0).items_center().radius(5.0).fill(p.panel).border(1.0, p.line).child(search.w(0.0).grow(1.0).shrink()));
    // What the dashboard narrowed it to, each with its way back.
    let chip = |key: &'static str, label: String, clear: fn(&mut Queue)| {
        button(key, &format!("{label}  ✕"), false, p).on_press(move |s: &mut State| {
            clear(&mut s.queue);
            load(s);
        })
    };
    let q = &s.queue;
    let chips = [
        q.set.map(|x| chip("set-filter", set_label(x).to_string(), |q| (q.set, q.sort) = (None, None))),
        q.board.as_ref().map(|(_, name)| chip("board-filter", format!("Board: {name}"), |q| q.board = None)),
        q.priority.as_ref().map(|(_, name)| chip("priority-filter", format!("Priority: {name}"), |q| q.priority = None)),
    ];
    let mut head = row().h(28.0).px(12.0).gap(12.0).items_center().border_sides([1.0, 0.0, 1.0, 0.0], p.line).fill(p.panel);
    for (label, w) in COLUMNS {
        head = head.child(cell(w, t(label, SMALL, p.muted)));
    }
    let list = col().w_full().children(s.queue.page.rows.iter().map(|r| line(r, p)));
    let chips: Vec<El> = chips.into_iter().flatten().collect();
    let narrowed = (!chips.is_empty()).then(|| row().key("narrowed").w_full().px(12.0).pb(8.0).gap(8.0).children(chips));
    col().w_full().h_full()
        .child(tools)
        .children(narrowed)
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .child(head)
        .child(col().key("queue-list").grow(1.0).min_h(0.0).w_full().scroll(ScrollSpec::default()).on_scroll_offset_state(scrolled).child(list))
}
