//! Everybody's day (People): a row for each person, hours across.

use super::answers::{Column, Entry};
use super::block::{Edge, block, lanes};
use super::{FIRST, LAST, clock, drop_target, snap};
use crate::State;
use crate::theme::*;
use rune::{El, col, row};

const NAME_W: f32 = 120.0;
/// Points a minute takes, at least.
const PER_MINUTE: f32 = 1.25;
/// The narrowest block, so its title can be read.
const MIN_W: f32 = 75.0;
/// A lane: two lines of title over the ticket line.
const LANE: f32 = 56.0;

fn person(s: &State, i: usize, column: &Column, scale: f32, p: &Pal) -> El {
    let v = &s.schedule.view;
    let id = column.id;
    let x_of = move |minute: i64| (minute.clamp(FIRST, LAST) - FIRST) as f32 * scale;
    let width = x_of(LAST);
    let booked: Vec<(&Entry, i64, i64)> = v.entries.iter().filter(|e| e.entry.tech_id == id)
        .flat_map(|e| e.blocks.iter().filter(|b| b.day == 0).map(move |b| (e, b.from_min, b.to_min)))
        .collect();
    // Lanes go by where a block is drawn, so a short one does not cover its neighbour.
    let least = (MIN_W / scale) as i64;
    let spans: Vec<(i64, i64)> = booked.iter().map(|&(_, from, to)| {
        let from = from.clamp(FIRST, LAST - least);
        (from, to.clamp(FIRST, LAST).max(from + least))
    }).collect();
    let placed = lanes(&spans);
    let height = placed.iter().map(|x| x.1).max().unwrap_or(1) as f32 * LANE;
    let height = height.max(64.0);
    let open = column.days.first().and_then(|d| d.open_min.zip(d.close_min));
    let mut day = col().key(format!("row-{id}")).w(width).min_w(width).h(height).fill(p.sunk);
    if let Some((from, to)) = open {
        day = day.child(row().key("open").absolute(x_of(from), 0.0).w(x_of(to) - x_of(from)).h(height).fill(p.panel));
    }
    day = day.children((FIRST..LAST).step_by(60).map(|m| row().key(format!("hour-{m}")).absolute(x_of(m), 0.0).w(1.0).h(height).fill(p.line)));
    let movable = s.me.as_ref().is_some_and(|m| m.can("schedule.edit"));
    let date = v.dates.first().cloned().unwrap_or_default();
    for ((e, _, _), (&(from, to), &(lane, of))) in booked.iter().zip(spans.iter().zip(&placed)) {
        let h = height / of as f32;
        let w = (x_of(to) - x_of(from) - 2.0 + s.schedule.stretched(e.entry.id) as f32 * scale).max(18.0);
        let edge = (movable && e.end_input.starts_with(&date)).then_some(Edge { across: true, per_minute: scale });
        day = day.child(block(e, w, h - 2.0, edge, movable, p).key(format!("e{}", e.entry.id)).absolute(x_of(from) + 1.0, lane as f32 * h + 1.0));
    }
    // Where a dragged ticket would land.
    if let Some(over) = s.schedule.over.as_ref().filter(|o| o.column == i) {
        let x = x_of(over.minute);
        day = day.child(row().key("landing").absolute(x, 2.0).w((over.minutes as f32 * scale).min(width - x)).h(height - 4.0).px(6.0).items_center().radius(5.0).fill(p.sel).border(2.0, p.accent).clip_x()
            .child(t(format!("{} {}", over.label, clock(over.minute)), STRONG, p.ink)));
    }
    let day = drop_target(day, i, id, 0, move |at| snap((at.x.max(0.0) / scale) as i64));
    let name = v.people.iter().find(|t| t.id == id).map(|t| t.name.clone()).unwrap_or_default();
    row().key(format!("person-{id}")).h(height + 1.0).min_h(height + 1.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line)
        .child(row().key("name").w(NAME_W).min_w(NAME_W).h(height).px(10.0).items_center().fill(p.bg).sticky_left(0.0)
            .child(row().w(0.0).grow(1.0).shrink().child(cut(name, STRONG, p.ink))))
        .child(day)
}

/// The board across `width` points; wider than that when the hours need it.
pub fn view(s: &State, width: f32, p: &Pal) -> El {
    let scale = ((width - NAME_W) / (LAST - FIRST) as f32).max(PER_MINUTE);
    let across = (LAST - FIRST) as f32 * scale;
    let hours = row().key("hours").h(26.0).min_h(26.0)
        .child(row().w(NAME_W).min_w(NAME_W).h(26.0).fill(p.bg).sticky_left(0.0))
        .child(row().w(across).min_w(across).children((FIRST..LAST).step_by(60).map(|m| row().w(60.0 * scale).min_w(60.0 * scale).items_center().child(t(clock(m), BODY, p.muted)))));
    col().child(hours).children(s.schedule.view.techs.iter().enumerate().map(|(i, c)| person(s, i, c, scale, p)))
}
