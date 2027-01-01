//! The tickets nobody has booked (#146): a list at the left, a table under the calendar or a drawer
//! over its right side. Each is found by search and by whose it is, and dragged onto a time.

use super::answers::Unscheduled;
use super::{Carried, Layout, Who, form, sort};
use crate::State;
use crate::theme::*;
use rune::{Cursor, DragPayload, El, Key, KeyEvent, Phase, ScrollSpec, Tx, col, row, text_input};

pub const SIDE_W: f32 = 390.0;
pub const DRAWER_W: f32 = 580.0;

fn is(who: Who, u: &Unscheduled, me: i64) -> bool {
    match who {
        Who::All => true,
        Who::Mine => u.assignee_id == Some(me),
        Who::Unassigned => u.assignee_id.is_none(),
    }
}

/// What the search and the choice of whose leave, in the server's order unless a column is sorted.
fn found(s: &State) -> Vec<&Unscheduled> {
    let page = &s.schedule;
    let wanted = page.search.text.trim().to_lowercase();
    let mut out: Vec<&Unscheduled> = page.view.unscheduled.iter()
        .filter(|u| is(page.who, u, page.view.me))
        .filter(|u| wanted.is_empty() || format!("{} {} {}", u.reference, u.title, u.client).to_lowercase().contains(&wanted))
        .collect();
    if page.layout == Layout::Table
        && let Some((column, up)) = page.sort
    {
        out.sort_by(|a, b| {
            let order = sort::natural(value(a, column), value(b, column));
            if up { order } else { order.reverse() }
        });
    }
    out
}

/// Makes a row a thing that can be dragged onto a time, and opens its ticket when pressed.
fn draggable(row: El, u: &Unscheduled, can_book: bool) -> El {
    let (id, reference) = (u.id, u.reference.clone());
    let mut row = row.focusable(true).role("button").label(format!("Open {}", u.reference)).on_press(move |s: &mut State| crate::ticket::open(s, id));
    if can_book {
        row = row.cursor(Cursor::Grab)
            .on_drag_payload(move |_: &State| Some(DragPayload::new(Carried::Ticket { id, reference: reference.clone() })))
            .drag_preview_label(u.reference.clone());
    }
    row
}

fn due(u: &Unscheduled, p: &Pal) -> El {
    t(u.sla.clone(), if u.late { STRONG } else { BODY }, if u.late { p.bad } else { p.muted })
}

fn whose(u: &Unscheduled) -> &str {
    if u.assignee.is_empty() { "unassigned" } else { &u.assignee }
}

/// Books with the form instead of a drag.
fn book_button(u: &Unscheduled, p: &Pal) -> El {
    let reference = u.reference.clone();
    button("book", "Book", false, p).h(22.0).label(format!("Book {}", u.reference)).on_press(move |s: &mut State| {
        let date = s.schedule.date.clone();
        form::new(s, date, 9 * 60, reference.clone());
    })
}

fn card(u: &Unscheduled, can_book: bool, p: &Pal) -> El {
    let card = col().key(format!("u{}", u.id)).mx(8.0).mb(6.0).px(10.0).py(8.0).gap(4.0).radius(6.0).fill(p.bg).border(1.0, p.line)
        .hover_fill(p.sunk)
        .child(row().w_full().gap(8.0)
            .child(col().w(0.0).grow(1.0).shrink().child(t(u.title.clone(), STRONG, p.ink).wrap()))
            .child(due(u, p)))
        .child(row().w_full().gap(8.0).items_center()
            .child(t(u.reference.clone(), BODY, p.accent))
            .child(row().w(0.0).grow(1.0).shrink().child(cut(format!("{} · {}", u.client, whose(u)), BODY, p.muted)))
            .children(can_book.then(|| book_button(u, p))));
    draggable(card, u, can_book)
}

/// The cards under a heading for each priority, in the order the priorities first appear.
fn cards(s: &State, can_book: bool, p: &Pal) -> El {
    let rows = found(s);
    let mut priorities: Vec<&str> = Vec::new();
    for u in &rows {
        if !priorities.contains(&u.priority.as_str()) {
            priorities.push(&u.priority);
        }
    }
    let mut out = col().w_full().pb(8.0);
    for priority in priorities {
        out = out.child(row().key(format!("p-{priority}")).px(10.0).h(26.0).items_center().child(t(priority.to_uppercase(), SMALL, p.muted)));
        out = out.children(rows.iter().filter(|u| u.priority == priority).map(|u| card(u, can_book, p)));
    }
    out.children(rows.is_empty().then(|| none(s, p)))
}

fn none(s: &State, p: &Pal) -> El {
    let text = if s.schedule.view.unscheduled.is_empty() { "Every active ticket is booked." } else { "No tickets match." };
    row().key("none").px(10.0).h(32.0).items_center().child(t(text, BODY, p.muted))
}

fn whose_buttons(s: &State, p: &Pal) -> El {
    let v = &s.schedule.view;
    let choice = |key: &'static str, who: Who, label: &str| {
        let count = v.unscheduled.iter().filter(|u| is(who, u, v.me)).count();
        button(key, &format!("{label} {count}"), s.schedule.who == who, p).on_press(move |s: &mut State| s.schedule.who = who)
    };
    row().key("whose").gap(4.0)
        .child(choice("who-mine", Who::Mine, "Mine"))
        .child(choice("who-unassigned", Who::Unassigned, "Unassigned"))
        .child(choice("who-all", Who::All, "All"))
}

fn clear_search(s: &mut State, e: &KeyEvent, _: &mut Tx) -> bool {
    if e.key != Key::Escape || s.schedule.search.text.is_empty() {
        return false;
    }
    s.schedule.search = Default::default();
    true
}

fn search(s: &State, p: &Pal) -> El {
    let input = text_input(&s.schedule.search, BODY).key("unscheduled-search").label("Search unscheduled tickets".to_string()).color(p.ink)
        .placeholder("Search tickets or clients".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.schedule.search).on_input_key(clear_search);
    row().key("search").h(28.0).px(10.0).items_center().radius(5.0).fill(p.bg).border(1.0, p.line).child(input.w(0.0).grow(1.0).shrink())
}

const HOW: &str = "Drag a ticket onto a time, or press Book. Drag a booked entry to move it, or its edge to change how long it is. A red stripe marks a clash; point at the entry or open it to see why.";

fn heading(s: &State, p: &Pal) -> El {
    let how = row().key("how").w(18.0).h(18.0).center().role("img").label("How to book").help(HOW).child(t("ⓘ", BODY, p.muted));
    row().key("heading").gap(4.0).items_center()
        .child(t(format!("UNSCHEDULED ({})", s.schedule.view.unscheduled.len()), SMALL, p.muted))
        .child(how)
}

fn hide(s: &State, p: &Pal) -> El {
    let label = if s.schedule.layout == Layout::Drawer { "Close" } else { "Hide" };
    button("hide-unscheduled", label, false, p).on_press(|s: &mut State| s.schedule.hidden = true)
}

/// The list of cards, for the side and the drawer.
fn stacked(s: &State, can_book: bool, p: &Pal) -> El {
    col().h_full().fill(p.panel)
        .child(row().key("head").w_full().h(40.0).min_h(40.0).px(10.0).items_center().child(heading(s, p)).child(row().grow(1.0)).child(hide(s, p)))
        .child(col().key("tools").w_full().px(8.0).pb(8.0).gap(6.0).border_sides([0.0, 0.0, 1.0, 0.0], p.line).child(whose_buttons(s, p)).child(search(s, p).w_full()))
        .child(col().key("cards").w_full().grow(1.0).min_h(0.0).pt(2.0).scroll(ScrollSpec::default()).instant_changes().child(cards(s, can_book, p)))
}

pub fn side(s: &State, can_book: bool, p: &Pal) -> El {
    stacked(s, can_book, p).key("side-list").w(SIDE_W).min_w(SIDE_W).border_sides([0.0, 1.0, 0.0, 0.0], p.line)
}

/// Over the right side of the screen, `left` points in and `height` tall.
pub fn drawer(s: &State, can_book: bool, left: f32, top: f32, height: f32, p: &Pal) -> El {
    stacked(s, can_book, p).key("drawer").absolute(left, top).w(DRAWER_W).h(height).hit()
        .border_sides([1.0, 0.0, 0.0, 1.0], p.line).shadow(8.0, 32.0, rune::Color::srgb(0).alpha(0.45))
}

/// The room for a row's Book button.
const BOOK_W: f32 = 56.0;

/// The table's columns; a width of 0 takes what is left.
const COLUMNS: [(&str, f32); 6] = [("Ticket", 90.0), ("Title", 0.0), ("Client", 220.0), ("Priority", 80.0), ("Assigned", 130.0), ("Due", 150.0)];

fn value(u: &Unscheduled, column: usize) -> &str {
    [&u.reference, &u.title, &u.client, &u.priority, &u.assignee, &u.sla][column]
}

fn cell(width: f32, e: El) -> El {
    if width == 0.0 { row().w(0.0).grow(1.0).shrink().child(e) } else { row().w(width).min_w(width).child(e) }
}

fn line(u: &Unscheduled, can_book: bool, p: &Pal) -> El {
    let cells = [
        t(u.reference.clone(), BODY, p.accent),
        cut(u.title.clone(), STRONG, p.ink),
        cut(u.client.clone(), BODY, p.ink),
        cut(u.priority.clone(), BODY, p.ink),
        cut(whose(u).to_string(), BODY, p.muted),
        due(u, p),
    ];
    let mut out = row().key(format!("u{}", u.id)).w_full().h(30.0).min_h(30.0).px(12.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line).hover_fill(p.sunk);
    for ((_, width), e) in COLUMNS.iter().zip(cells) {
        out = out.child(cell(*width, e));
    }
    out = out.child(row().key("act").w(BOOK_W).min_w(BOOK_W).children(can_book.then(|| book_button(u, p))));
    draggable(out, u, can_book)
}

pub const TABLE_H: f32 = 300.0;

pub fn table(s: &State, can_book: bool, p: &Pal) -> El {
    let height = if s.schedule.table_h == 0.0 { TABLE_H } else { s.schedule.table_h };
    // Dragging the top edge makes the table taller or shorter.
    let grip = row().key("grip").w_full().h(6.0).min_h(6.0).border_sides([2.0, 0.0, 0.0, 0.0], p.line).cursor(Cursor::ResizeRow)
        .on_drag(move |s: &mut State, d: &mut rune::Drag, _: &mut Tx| {
            if d.phase == Phase::Down {
                d.data = height;
            } else {
                s.schedule.table_h = (d.data - d.dy).clamp(140.0, 600.0);
            }
        });
    let tools = row().key("tools").w_full().h(34.0).min_h(34.0).px(12.0).gap(10.0).items_center()
        .child(heading(s, p))
        .child(whose_buttons(s, p))
        .child(search(s, p).w(320.0))
        .child(row().grow(1.0))
        .child(hide(s, p));
    let mut head = row().key("columns").w_full().h(28.0).min_h(28.0).px(12.0).gap(12.0).items_center().border_sides([1.0, 0.0, 1.0, 0.0], p.line);
    for (i, (label, width)) in COLUMNS.into_iter().enumerate() {
        let sorted = s.schedule.sort.filter(|x| x.0 == i);
        let arrow = sorted.map_or("", |x| if x.1 { " ▲" } else { " ▼" });
        let name = row().key(format!("sort-{i}")).h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Sort by {label}"))
            .child(t(format!("{}{arrow}", label.to_uppercase()), SMALL, if sorted.is_some() { p.ink } else { p.muted }))
            .on_press(move |s: &mut State| s.schedule.sort = Some((i, s.schedule.sort.is_none_or(|x| x.0 != i || !x.1))));
        head = head.child(cell(width, name));
    }
    head = head.child(row().key("act").w(BOOK_W).min_w(BOOK_W));
    let rows = found(s);
    let empty = rows.is_empty().then(|| none(s, p));
    let body = col().w_full().children(rows.into_iter().map(|u| line(u, can_book, p))).children(empty);
    col().key("table").w_full().h(height).min_h(height).fill(p.panel)
        .child(grip)
        .child(tools)
        .child(head)
        .child(col().key("rows").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).instant_changes().child(body))
}
