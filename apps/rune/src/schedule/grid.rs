//! One person's calendar: a column for each day shown, hours down the side.

use super::answers::Entry;
use super::block::{Edge, MIN_H, block, lanes};
use super::{FIRST, LAST, clock, drop_target, form, snap, tech};
use crate::State;
use crate::theme::*;
use rune::{El, PointerEvent, Tx, col, row};

pub const HOUR: f32 = 52.0;
pub const HOURS_W: f32 = 56.0;

fn y_of(minute: i64) -> f32 {
    (minute.clamp(FIRST, LAST) - FIRST) as f32 / 60.0 * HOUR
}

fn minute_at(y: f32) -> i64 {
    snap((y.max(0.0) / HOUR * 60.0) as i64)
}

fn hours(p: &Pal) -> El {
    col().w(HOURS_W).min_w(HOURS_W).children((FIRST..LAST).step_by(60).map(|m| row().h(HOUR).px(8.0).child(t(clock(m), BODY, p.muted))))
}

fn day(s: &State, i: usize, width: f32, p: &Pal) -> El {
    let v = &s.schedule.view;
    let height = y_of(LAST);
    let who = tech(s);
    // Working hours stand out from the rest of the day.
    let open = v.techs.iter().find(|c| c.id == who).and_then(|c| c.days.get(i)).and_then(|d| d.open_min.zip(d.close_min));
    let mut out = col().key(format!("day-{i}")).w(width).min_w(width).h(height).fill(p.sunk).border_sides([0.0, 0.0, 0.0, 1.0], p.line);
    if let Some((from, to)) = open {
        out = out.child(row().key("open").absolute(0.0, y_of(from)).w(width).h(y_of(to) - y_of(from)).fill(p.panel));
    }
    out = out.children((FIRST..LAST).step_by(60).map(|m| row().key(format!("hour-{m}")).absolute(0.0, y_of(m)).w(width).h(1.0).fill(p.line)));
    let booked: Vec<(&Entry, i64, i64)> = v.entries.iter().filter(|e| e.entry.tech_id == who)
        .flat_map(|e| e.blocks.iter().filter(|b| b.day == i as i64).map(move |b| (e, b.from_min, b.to_min)))
        .collect();
    // Lanes go by where a block is drawn, so a short one does not cover its neighbour.
    let least = (MIN_H / HOUR * 60.0) as i64;
    let spans: Vec<(i64, i64)> = booked.iter().map(|&(_, from, to)| {
        let from = from.clamp(FIRST, LAST - least);
        (from, to.clamp(FIRST, LAST).max(from + least))
    }).collect();
    let movable = s.me.as_ref().is_some_and(|m| m.can("schedule.edit"));
    let date = v.dates.get(i).cloned().unwrap_or_default();
    for ((e, _, _), ((from, to), (lane, of))) in booked.iter().zip(spans.iter().copied().zip(lanes(&spans))) {
        let w = (width - 6.0) / of as f32;
        let h = (y_of(to) - y_of(from) - 2.0 + s.schedule.stretched(e.entry.id) as f32 / 60.0 * HOUR).max(18.0);
        // Only the day an entry ends on has an end to drag.
        let edge = (movable && e.end_input.starts_with(&date)).then_some(Edge { across: false, per_minute: HOUR / 60.0 });
        out = out.child(block(e, w - 2.0, h, edge, movable, p).key(format!("e{}-{i}", e.entry.id)).absolute(3.0 + lane as f32 * w, y_of(from) + 1.0));
    }
    // Where a dragged ticket would land.
    if let Some(over) = s.schedule.over.as_ref().filter(|o| o.column == i) {
        let h = (over.minutes as f32 / 60.0 * HOUR).min(height - y_of(over.minute));
        out = out.child(row().key("landing").absolute(3.0, y_of(over.minute)).w(width - 6.0).h(h - 2.0).px(8.0).py(2.0).radius(5.0).fill(p.sel).border(2.0, p.accent).clip_x()
            .child(t(format!("{} {}", over.label, clock(over.minute)), STRONG, p.ink).wrap()));
    }
    let new = s.me.as_ref().is_some_and(|m| m.can("schedule.create"));
    let out = drop_target(out, i, who, i, |at| minute_at(at.y));
    if !new {
        return out;
    }
    // A double press on an empty time starts an entry there.
    out.on_background_press(move |s: &mut State, tx: &mut Tx| {
        if tx.press_clicks() != 2 {
            return;
        }
        let at: Option<PointerEvent> = tx.press_point();
        if let (Some(at), Some(date)) = (at, s.schedule.view.dates.get(i).cloned()) {
            form::new(s, date, minute_at(at.y), String::new());
        }
    })
}

/// The calendar across `width` points.
pub fn view(s: &State, width: f32, p: &Pal) -> El {
    let v = &s.schedule.view;
    let days = v.dates.len().max(1);
    let each = ((width - HOURS_W) / days as f32).floor().max(120.0);
    let labels = row().key("day-labels").h(26.0).min_h(26.0).pl(HOURS_W)
        .children(v.day_labels.iter().enumerate().map(|(i, label)| row().key(format!("label-{i}")).w(each).min_w(each).center().child(t(label.clone(), STRONG, p.ink))));
    col()
        .child(labels)
        .child(row().key("days").child(hours(p)).children((0..v.dates.len()).map(|i| day(s, i, each, p))))
}
