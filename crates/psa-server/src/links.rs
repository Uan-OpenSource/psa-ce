//! Linked tickets (#55): parent and children, both ways, and the closing rule's setting.

use super::*;

#[derive(Serialize)]
pub(crate) struct TicketLinksView {
    links: TicketLinks,
    history: Vec<String>,
}

pub(crate) fn ticket_links(s: &Ctx, ticket_id: Id) -> R<TicketLinksView> {
    let d = s.desk()?;
    let t = now();
    let names: std::collections::HashMap<Id, String> = d.techs()?.into_iter().map(|x| (x.id, x.name)).collect();
    let refer = |id: Id| d.ticket(id).map(|x| d.reference(x.number)).unwrap_or_default();
    let history = d
        .link_history(ticket_id)?
        .into_iter()
        .map(|(child, parent, linked, by, at)| {
            let who = by.and_then(|b| names.get(&b).cloned()).unwrap_or_else(|| "the server".into());
            let what = if linked { "linked as a child of" } else { "unlinked from" };
            format!("{} {what} {} by {who}, {}", refer(child), refer(parent), short_local(at, t))
        })
        .collect();
    Ok(TicketLinksView { links: d.ticket_links(ticket_id)?, history })
}

/// Links this ticket to another typed by reference: `as_parent` makes the other the parent of
/// this one; otherwise the other becomes a child of this one.
pub(crate) fn link_ticket(s: &Ctx, ticket_id: Id, other: String, as_parent: bool) -> R<String> {
    let by = s.me()?;
    let mut d = s.desk()?;
    let o = d.ticket_by_reference(&other)?;
    let (parent, child) = if as_parent { (o, ticket_id) } else { (ticket_id, o) };
    d.link_tickets(parent, child, by, now())?;
    let r = |id: Id| d.ticket(id).map(|x| d.reference(x.number)).unwrap_or_default();
    Ok(format!("{} is now a child of {}.", r(child), r(parent)))
}

pub(crate) fn unlink_ticket(s: &Ctx, child_id: Id) -> R<()> {
    let by = s.me()?;
    s.desk()?.unlink_ticket(child_id, by, now())
}

pub(crate) fn parent_waits(s: &Ctx) -> R<bool> {
    s.desk()?.parent_waits()
}

pub(crate) fn set_parent_waits(s: &Ctx, on: bool) -> R<()> {
    s.desk()?.set_parent_waits(on)
}
