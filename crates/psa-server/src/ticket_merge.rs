//! Queue columns and merging tickets (#80), the server's commands.

use super::*;

#[derive(Serialize)]
pub(crate) struct QueueColumnsView {
    /// Every column the queue can show.
    catalog: Vec<QueueColumnDef>,
    /// This person's columns, in order.
    mine: Vec<String>,
    /// The standard queue's columns.
    standard: Vec<String>,
}

fn columns_view(mine: Vec<String>) -> QueueColumnsView {
    QueueColumnsView { catalog: queue_column_catalog(), mine, standard: standard_queue_columns() }
}

/// The catalog and the signed-in person's own choice.
pub(crate) fn queue_columns(s: &Ctx) -> R<QueueColumnsView> {
    let me = s.me()?;
    Ok(columns_view(s.desk()?.queue_columns(me)?))
}

/// Saves the person's own choice (nobody can set another person's).
pub(crate) fn set_queue_columns(s: &Ctx, columns: Vec<String>) -> R<QueueColumnsView> {
    let me = s.user_id()?;
    Ok(columns_view(s.desk()?.set_queue_columns(me, &columns, now())?))
}

pub(crate) fn reset_queue_columns(s: &Ctx) -> R<QueueColumnsView> {
    let me = s.user_id()?;
    Ok(columns_view(s.desk()?.reset_queue_columns(me)?))
}

#[derive(Serialize)]
pub(crate) struct MergeCandidateView {
    id: Id,
    reference: String,
    title: String,
    status: String,
}

/// The tickets of the same client this one could be merged into.
pub(crate) fn merge_targets(s: &Ctx, ticket_id: Id, text: String) -> R<Vec<MergeCandidateView>> {
    Ok(s.desk()?.merge_candidates(ticket_id, &text, 20)?.into_iter().map(|c| MergeCandidateView { id: c.id, reference: c.reference, title: c.title, status: c.status }).collect())
}

#[derive(Serialize)]
pub(crate) struct MergePreviewView {
    /// Why it cannot be merged, or empty.
    refusal: String,
    source_reference: String,
    survivor_reference: String,
    survivor_title: String,
    notes: i64,
    /// "1h 00m", or "none".
    time: String,
    charges: i64,
    charge_total: String,
}

pub(crate) fn merge_preview(s: &Ctx, ticket_id: Id, into_id: Id) -> R<MergePreviewView> {
    let d = s.desk()?;
    let (refusal, c) = d.merge_preview(ticket_id, into_id)?;
    let (src, tgt) = (d.merged_ref(ticket_id)?, d.merged_ref(into_id)?);
    Ok(MergePreviewView {
        refusal: refusal.unwrap_or_default(),
        source_reference: src.reference,
        survivor_reference: tgt.reference,
        survivor_title: tgt.title,
        notes: c.notes,
        time: if c.minutes > 0 { fmt_minutes(c.minutes) } else { "none".into() },
        charges: c.charges,
        charge_total: fmt_money(c.charge_total),
    })
}

/// Merges the ticket into the other: closed, pointing to it, both timelines kept.
pub(crate) fn merge_ticket(s: &Ctx, ticket_id: Id, into_id: Id) -> R<String> {
    let by = s.me()?;
    let mut d = s.desk()?;
    let c = d.merge_tickets(ticket_id, into_id, by, now())?;
    let (src, tgt) = (d.merged_ref(ticket_id)?, d.merged_ref(into_id)?);
    Ok(format!("{} was merged into {}: {} notes, {} of time and {} charge{} now show there.", src.reference, tgt.reference, c.notes, if c.minutes > 0 { fmt_minutes(c.minutes) } else { "no time".into() }, c.charges, if c.charges == 1 { "" } else { "s" }))
}
