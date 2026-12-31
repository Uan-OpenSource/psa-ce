//! Interactions (#38): log a call, email, meeting or note with a client; the client's timeline
//! (money entries only for people who may see them); a ticket's interactions.

use super::*;

#[derive(Serialize)]
pub(crate) struct InteractionView {
    interaction: Interaction,
    headline: String,
    when: String,
}

#[derive(Serialize)]
pub(crate) struct ClientEventView {
    event: ClientEvent,
    /// "interactions", "tickets" or "money".
    group: String,
    when: String,
}

#[derive(Serialize)]
pub(crate) struct ClientTimelineView {
    events: Vec<ClientEventView>,
    more: bool,
    /// Which filters this person has (money only with Invoices or Payments: view).
    groups: Vec<String>,
}

pub(crate) fn log_interaction(s: &Ctx, input: InteractionInput) -> R<String> {
    let by = s.me()?;
    let mut d = s.desk()?;
    let id = d.log_interaction(&input, by, now())?;
    Ok(format!("Logged: {}.", d.interaction(id)?.headline()))
}

pub(crate) fn client_timeline(s: &Ctx, client_id: Id, limit: i64) -> R<ClientTimelineView> {
    let a = s.access()?;
    let parts = psa_store::TimelineParts { tickets: a.view(Area::Tickets), invoices: a.view(Area::Invoices), payments: a.view(Area::Payments) };
    let (events, more) = s.desk()?.client_timeline(client_id, parts, None, limit.clamp(1, 5000))?;
    let t = now();
    let mut groups = vec!["interactions".to_string()];
    if parts.tickets {
        groups.push("tickets".into());
    }
    if parts.invoices || parts.payments {
        groups.push("money".into());
    }
    Ok(ClientTimelineView {
        events: events.into_iter().map(|e| ClientEventView { group: e.kind.group().into(), when: short_local(e.at, t), event: e }).collect(),
        more,
        groups,
    })
}

pub(crate) fn ticket_interactions(s: &Ctx, ticket_id: Id) -> R<Vec<InteractionView>> {
    let t = now();
    Ok(s.desk()?.ticket_interactions(ticket_id)?.into_iter().map(|i| InteractionView { headline: i.headline(), when: short_local(i.at, t), interaction: i }).collect())
}
