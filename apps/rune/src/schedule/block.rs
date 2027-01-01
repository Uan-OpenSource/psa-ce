//! A booked entry on the grid, and how overlapping ones share the width.

use super::answers::Entry;
use super::{Carried, form};
use crate::State;
use crate::theme::*;
use rune::{Color, Cursor, DragPayload, El, Phase, Tx, col, row};

/// The smallest block, in points, so its title can be read (#105).
pub const MIN_H: f32 = 36.0;

/// Gives each `(from, to)` a lane and the number of lanes its cluster of overlapping spans needs,
/// in the order given.
pub fn lanes(spans: &[(i64, i64)]) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by_key(|&i| (spans[i].0, -spans[i].1));
    let mut out = vec![(0, 1); spans.len()];
    let (mut cluster, mut ends, mut cluster_end) = (Vec::new(), Vec::<i64>::new(), i64::MIN);
    for i in order {
        let (from, to) = spans[i];
        if from >= cluster_end {
            for c in cluster.drain(..) {
                let slot: &mut (usize, usize) = &mut out[c];
                slot.1 = ends.len();
            }
            ends.clear();
        }
        let lane = ends.iter().position(|&end| end <= from).unwrap_or(ends.len());
        if lane == ends.len() {
            ends.push(to);
        } else {
            ends[lane] = to;
        }
        out[i].0 = lane;
        cluster.push(i);
        cluster_end = cluster_end.max(to);
    }
    for c in cluster {
        out[c].1 = ends.len();
    }
    out
}

fn fill(kind: &str, p: &Pal) -> (Color, Color) {
    match kind {
        "on_site" => (p.good_soft, p.good),
        "time_off" => (p.sunk, p.muted),
        "blocked" => (p.warn_soft, p.muted),
        _ => (p.blue_soft, p.blue),
    }
}

/// The edge that makes a booking longer: along the bottom, or down the right side on the board.
/// `per_minute` is how many points a minute takes that way.
pub struct Edge {
    pub across: bool,
    pub per_minute: f32,
}

fn grip(e: &Entry, w: f32, h: f32, edge: Edge, p: &Pal) -> El {
    let id = e.entry.id;
    let length = super::dates::minutes_between(&e.start_input, &e.end_input);
    let grip = row().key("resize").hover_fill(p.ink.alpha(0.25)).on_drag(move |s: &mut State, d: &mut rune::Drag, _: &mut Tx| {
        let moved = if edge.across { d.dx } else { d.dy } / edge.per_minute;
        // Half hours, and never shorter than one.
        let more = ((moved / 30.0).round() as i64 * 30).max((30 - length).min(0));
        match d.phase {
            Phase::Down => s.schedule.stretching = Some((id, 0)),
            Phase::Move => s.schedule.stretching = Some((id, more)),
            Phase::Up => {
                if s.schedule.stretching.take().is_some() && more != 0 {
                    form::stretch(s, id, more);
                }
            }
        }
    });
    if edge.across { grip.absolute(w - 7.0, 0.0).w(7.0).h(h).cursor(Cursor::ResizeColumn) } else { grip.absolute(0.0, h - 7.0).w(w).h(7.0).cursor(Cursor::ResizeRow) }
}

/// The block for `e`, `w` by `h` points. A press changes it; with `edge` it can also be dragged to
/// another time and made longer. A clash shows as a red edge and a mark.
pub fn block(e: &Entry, w: f32, h: f32, edge: Option<Edge>, movable: bool, p: &Pal) -> El {
    let title = [&e.entry.title, &e.ticket_title, &e.kind_label].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_default();
    let under = if e.ticket_ref.is_empty() { e.kind_label.clone() } else { format!("{} · {}", e.ticket_ref, e.client) };
    let clash = !e.conflicts.is_empty();
    let under = if clash { format!("⚠ {under}") } else { under };
    let (bg, side) = fill(&e.entry.kind, p);
    // Lines of title there is room for, with the ticket line kept below.
    let lines = (((h - 4.0) / 17.0) as usize).saturating_sub(1).clamp(1, 4);
    let mut said = format!("{title}, {under}");
    for c in &e.conflicts {
        said = format!("{said}. {c}");
    }
    // Shown on pointing at the block: all of it, however small the block is.
    let of = if e.ticket_ref.is_empty() { &e.kind_label } else { &e.ticket_ref };
    let of = if e.client.is_empty() { of.clone() } else { format!("{of} · {}", e.client) };
    let mut help = vec![title.clone(), of, e.when.clone()];
    help.extend(e.conflicts.iter().map(|c| format!("⚠ {c}")));
    let id = e.entry.id;
    let mut out = col().w(w).h(h).pl(8.0).pr(4.0).py(1.0).radius(5.0).clip_x().clip_y().fill(bg)
        .border_sides([0.0, 0.0, 0.0, if clash { 6.0 } else { 3.0 }], if clash { p.bad } else { side })
        .cursor(Cursor::Pointer).focusable(true).role("button").label(said).help(help.join("\n")).on_press(move |s: &mut State| form::edit(s, id))
        .child(t(title.clone(), STRONG, p.ink).wrap().max_lines(lines))
        .child(cut(under, BODY, p.muted));
    if movable {
        out = out.on_drag_payload(move |_: &State| Some(DragPayload::new(Carried::Entry { id }))).drag_preview_label(title);
    }
    out.children(edge.map(|edge| grip(e, w, h, edge, p)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn overlapping_spans_share_the_width() {
        assert_eq!(super::lanes(&[(0, 60), (30, 90), (120, 180)]), vec![(0, 2), (1, 2), (0, 1)]);
    }
}
