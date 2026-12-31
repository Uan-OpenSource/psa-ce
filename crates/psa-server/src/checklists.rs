//! Checklists and ticket templates (#54).

use super::*;

pub(crate) fn checklist_templates(s: &Ctx) -> R<Vec<ChecklistTemplate>> {
    s.desk()?.checklist_templates()
}

pub(crate) fn save_checklist_template(s: &Ctx, item: ChecklistTemplate) -> R<Id> {
    s.access()?.require(Permission::Can(Area::TicketSetup, if item.id == 0 { Verb::Create } else { Verb::Edit }))?;
    s.desk()?.save_checklist_template(&item)
}

pub(crate) fn ticket_templates(s: &Ctx) -> R<Vec<TicketTemplate>> {
    s.desk()?.ticket_templates()
}

pub(crate) fn save_ticket_template(s: &Ctx, item: TicketTemplate) -> R<Id> {
    s.access()?.require(Permission::Can(Area::TicketSetup, if item.id == 0 { Verb::Create } else { Verb::Edit }))?;
    s.desk()?.save_ticket_template(&item)
}

#[derive(Serialize)]
pub(crate) struct ChecklistItemView {
    item: ChecklistItem,
    /// "Ticked by Avery Tech, Dec 14 3:10 PM", or empty.
    last: String,
    /// Every tick, oldest first, in sentences.
    history: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct TicketChecklistView {
    id: Id,
    name: String,
    progress: String,
    items: Vec<ChecklistItemView>,
}

pub(crate) fn ticket_checklists(s: &Ctx, ticket_id: Id) -> R<Vec<TicketChecklistView>> {
    let t = now();
    let said = |k: &Tick| format!("{} by {}, {}", if k.done { "Ticked" } else { "Unticked" }, k.by_name, short_local(k.at, t));
    Ok(s.desk()?
        .ticket_checklists(ticket_id)?
        .into_iter()
        .map(|c| TicketChecklistView {
            id: c.id,
            progress: c.progress(),
            name: c.name.clone(),
            items: c
                .items
                .into_iter()
                .map(|i| ChecklistItemView { last: i.ticks.last().map(&said).unwrap_or_default(), history: i.ticks.iter().map(&said).collect(), item: i })
                .collect(),
        })
        .collect())
}

pub(crate) fn add_checklist(s: &Ctx, ticket_id: Id, checklist_id: Id) -> R<Id> {
    let by = s.me()?;
    let id = s.desk()?.add_checklist(ticket_id, checklist_id, by, now())?;
    Ok(id)
}

pub(crate) fn tick_item(s: &Ctx, item_id: Id, done: bool) -> R<()> {
    let by = s.me()?;
    s.desk()?.tick_item(item_id, done, by, now())?;
    Ok(())
}

/// A new ticket from New ticket with the checklists its template brought (all or nothing).
pub(crate) fn create_ticket_with_checklists(s: &Ctx, input: NewTicket, checklists: Vec<Id>) -> R<Id> {
    let by = s.me()?;
    s.desk()?.create_ticket_with_checklists(&input, &checklists, by, now())
}
