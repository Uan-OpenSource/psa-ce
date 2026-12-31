//! What happened on the ticket, oldest first, with the newest in view.

use super::{Detail, Event};
use crate::State;
use crate::theme::*;
use rune::{Color, El, ScrollSpec, col, row};

fn event(i: usize, e: &Event, p: &Pal) -> El {
    let fill: Color = match e.kind.as_str() {
        "note" if e.internal => p.warn_soft,
        "note" => p.panel,
        _ if e.running => p.good_soft,
        _ => p.sunk,
    };
    let mut head = row().w_full().gap(8.0).items_center();
    if !e.from.is_empty() {
        head = head.child(t(format!("from {}", e.from), SMALL, p.muted));
    }
    head = head
        .child(t(e.title.clone(), STRONG, p.ink))
        .children((e.kind == "note").then(|| t(if e.internal { "INTERNAL" } else { "PUBLIC" }, SMALL, p.muted)))
        .child(row().w(0.0).grow(1.0).shrink().child(cut(e.who.clone(), BODY, p.muted)))
        .child(t(e.when.clone(), BODY, p.muted));
    col().key(format!("event-{i}")).w_full().px(10.0).py(5.0).gap(3.0).radius(6.0).fill(fill).border(1.0, p.line)
        .child(head)
        .children((!e.body.is_empty()).then(|| t(e.body.clone(), BODY, p.ink).wrap()))
}

pub fn view(s: &State, d: &Detail, p: &Pal) -> El {
    let list = col().w_full().padding(12.0).gap(6.0).children(d.events.iter().enumerate().map(|(i, e)| event(i, e, p)));
    col().w_full().h_full()
        .child(col().key(format!("timeline-{}", s.ticket.id)).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: true }).child(list))
}
