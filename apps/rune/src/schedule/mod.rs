//! The schedule (#40, #146): a person's calendar, with the tickets nobody has booked in a side
//! list, a table or a drawer. A ticket is dragged onto a time; the server books it and says so.

mod answers;
mod block;
mod board;
pub mod dates;
mod form;
mod grid;
mod toolbar;
pub(crate) mod sort;
mod unscheduled;

use crate::backend::{Ask, SAVE_UI_PREFS, UI_PREFS};
use crate::theme::*;
use crate::State;
use answers::Dispatch;
use rune::{Cx, DragAutoScroll, El, PayloadHover, PointerEvent, TextEdit, Tx, col, row};
use serde_json::{Value, json};

/// Where the unscheduled tickets are shown.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Layout {
    #[default]
    Side,
    Table,
    Drawer,
}

const LAYOUTS: [(Layout, &str, &str); 3] = [(Layout::Side, "side", "Side"), (Layout::Table, "table", "Table"), (Layout::Drawer, "drawer", "Drawer")];

/// Whose unscheduled tickets are listed.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Who {
    Mine,
    Unassigned,
    #[default]
    All,
}

/// Everybody's day, or one person's day or week.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Mode {
    People,
    #[default]
    Day,
    Week,
}

impl Mode {
    /// How far the arrows move.
    fn days(self) -> i64 {
        if self == Mode::Week { 7 } else { 1 }
    }
}

/// Where a dragged thing would land.
pub struct Over {
    pub column: usize,
    pub label: String,
    pub minute: i64,
    pub minutes: i64,
}

/// What a drag over the calendar carries.
pub enum Carried {
    Ticket { id: i64, reference: String },
    Entry { id: i64 },
}

#[derive(Default)]
pub struct Schedule {
    view: Dispatch,
    pub mode: Mode,
    pub date: String,
    /// Where the calendar writes the day to jump to.
    pub jump: rune::TextEdit,
    /// Counts the questions asked, so an answer to an earlier one is dropped.
    asked: u64,
    /// Whose day; none means the signed-in person's.
    pub tech: Option<i64>,
    over: Option<Over>,
    /// The entry form, when it is open.
    pub form: Option<form::Form>,
    /// The entry whose end is being dragged, and by how many minutes so far.
    stretching: Option<(i64, i64)>,
    pub layout: Layout,
    /// The unscheduled tickets are put away.
    pub hidden: bool,
    pub search: TextEdit,
    pub who: Who,
    /// The table's sorted column, and whether it goes up.
    pub sort: Option<(usize, bool)>,
    /// The table's height once it has been dragged; 0 is the usual one.
    pub table_h: f32,
}

impl Schedule {
    fn stretched(&self, id: i64) -> i64 {
        self.stretching.filter(|x| x.0 == id).map_or(0, |x| x.1)
    }

    /// The drawer covers the calendar, so it waits to be asked for.
    pub fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
        self.hidden = layout == Layout::Drawer;
    }
}

/// The grid shows 06:00 to 20:00; an entry outside it is pinned to the edge.
const FIRST: i64 = 6 * 60;
const LAST: i64 = 20 * 60;

/// The half hour `minutes` after the grid's start falls in, as a minute of the day.
fn snap(minutes: i64) -> i64 {
    (FIRST + minutes / 30 * 30).min(LAST - 30)
}

fn clock(minute: i64) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn tech(s: &State) -> i64 {
    s.schedule.tech.or_else(|| s.me.as_ref().map(|m| m.user.id)).unwrap_or(0)
}

/// Reads how the screen was left, once, when the app starts.
pub fn start(s: &mut State) {
    s.ask(UI_PREFS, json!({}), |s, prefs: Value| {
        if let Some(layout) = LAYOUTS.iter().find(|l| Some(l.1) == prefs["schedule_tickets"].as_str()) {
            s.schedule.set_layout(layout.0);
        }
    });
}

fn choose_layout(s: &mut State, layout: Layout) {
    s.schedule.set_layout(layout);
    s.schedule.hidden = false;
    let key = LAYOUTS.iter().find(|l| l.0 == layout).map_or("side", |l| l.1);
    s.ask(SAVE_UI_PREFS, json!({ "schedule_tickets": key }), |_, _: Value| {});
}

pub fn request(s: &State) -> Value {
    let page = &s.schedule;
    let techs = if page.mode == Mode::People { vec![] } else { vec![tech(s)] };
    let from = if page.mode == Mode::Week { dates::monday(&page.date) } else { page.date.clone() };
    json!({ "techs": techs, "from": from, "days": page.mode.days() })
}

pub fn open(s: &mut State) {
    s.schedule.hidden = s.schedule.layout == Layout::Drawer;
    s.schedule.over = None;
    s.schedule.stretching = None;
    s.schedule.form = None;
    // The server says what today is; the day is asked for once it has.
    if s.schedule.date.is_empty() {
        s.ask("today", json!({}), |s, today: String| {
            s.schedule.date = today;
            load(s);
        });
    } else {
        load(s);
    }
}

pub(crate) fn load(s: &mut State) {
    s.schedule.asked += 1;
    let asked = s.schedule.asked;
    s.ask("dispatch_view", request(s), move |s, view: Dispatch| {
        if s.schedule.asked == asked {
            s.schedule.view = view;
        }
    });
}

/// Shows something else: another view, day or person.
fn go(s: &mut State, change: impl FnOnce(&mut Schedule)) {
    change(&mut s.schedule);
    s.schedule.over = None;
    s.error = None;
    s.note = None;
    load(s);
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.schedule.date = ask.get("today", json!({}))?;
    s.schedule.view = ask.get("dispatch_view", request(s))?;
    Ok(())
}

/// The form on a day that has clashes in the sample data, when one can be found.
pub fn scene_entry(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.schedule.mode = Mode::People;
    scene(s, ask)?;
    s.schedule.mode = Mode::Day;
    let found = s.schedule.view.entries.iter().find(|e| !e.conflicts.is_empty()).or_else(|| s.schedule.view.entries.first());
    let (id, who) = found.map(|e| (e.entry.id, e.entry.tech_id)).ok_or("there is nothing booked")?;
    s.schedule.tech = Some(who);
    scene(s, ask)?;
    form::edit(s, id);
    Ok(())
}

fn book(s: &mut State, ticket: i64, tech: i64, date: &str, minute: i64) {
    s.error = None;
    s.note = None;
    let start = format!("{date}T{}", clock(minute));
    let args = json!({ "ticketId": ticket, "techId": tech, "start": start, "minutes": 60 });
    s.ask("book_ticket", args, |s, said: String| {
        s.note = Some(said);
        load(s);
    });
}

/// Lets `el` take what is dragged over it: `column` is where the landing shows, `tech` and the
/// day at `day` are whose time it is, and `minute_at` turns the pointer into a time.
fn drop_target(el: El, column: usize, tech: i64, day: usize, minute_at: impl Fn(PointerEvent) -> i64 + Copy + 'static) -> El {
    el.on_payload_hover(move |s: &mut State, h: &PayloadHover, _: &mut Tx| {
        let now = h.point().filter(|_| h.over()).and_then(|at| {
            let (label, minutes) = match h.downcast_ref::<Carried>()? {
                Carried::Ticket { reference, .. } => (format!("Book {reference} at"), 60),
                Carried::Entry { id } => {
                    let e = s.schedule.view.entries.iter().find(|e| e.entry.id == *id)?;
                    ("Move to".to_string(), dates::minutes_between(&e.start_input, &e.end_input))
                }
            };
            Some(Over { column, label, minute: minute_at(at), minutes })
        });
        // Leaving one column or row must not wipe what the next has just said.
        if now.is_some() || s.schedule.over.as_ref().is_some_and(|o| o.column == column) {
            s.schedule.over = now;
        }
    })
    .on_payload_drop_as(move |s: &mut State, carried: &Carried, at: PointerEvent, _: &mut Tx| {
        s.schedule.over = None;
        let Some(date) = s.schedule.view.dates.get(day).cloned() else { return };
        match *carried {
            Carried::Ticket { id, .. } => book(s, id, tech, &date, minute_at(at)),
            Carried::Entry { id } => form::move_to(s, id, tech, &date, minute_at(at)),
        }
    })
}

/// The side menu's width, which the schedule's own widths are worked out from.
const MENU_W: f32 = 150.0;

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>, cx: &mut Cx<State>) -> El {
    let (window_w, window_h) = cx.window_size();
    let page_w = window_w - MENU_W;
    let can_book = s.me.as_ref().is_some_and(|m| m.can("schedule.create"));
    let shown = !s.schedule.hidden;
    let layout = s.schedule.layout;
    let side = shown && layout == Layout::Side;
    let calendar_w = page_w - if side { unscheduled::SIDE_W } else { 0.0 } - 8.0;
    let drawn = if s.schedule.mode == Mode::People { board::view(s, calendar_w, p) } else { grid::view(s, calendar_w, p) };
    // A narrow edge: a drag up from the table crosses it, and should not run the calendar on.
    let calendar = col().key("calendar").w_full().grow(1.0).min_h(0.0).scroll_xy().scroll_drag_auto_scroll(DragAutoScroll::new(24.0, 240.0))
        .child(drawn);
    let main = col().key("main").w(0.0).grow(1.0).shrink().h_full()
        .child(toolbar::view(s, p, layer))
        .child(calendar)
        .children(form::view(s, p, layer))
        .children((shown && layout == Layout::Table).then(|| unscheduled::table(s, can_book, p)));
    let mut out = row().key("schedule").w_full().h_full()
        .children(side.then(|| unscheduled::side(s, can_book, p)))
        .child(main);
    if shown && layout == Layout::Drawer {
        // Under the toolbar, so the layout can still be changed.
        out = out.child(unscheduled::drawer(s, can_book, page_w - unscheduled::DRAWER_W, toolbar::HEIGHT, window_h - toolbar::HEIGHT, p));
    }
    out
}
