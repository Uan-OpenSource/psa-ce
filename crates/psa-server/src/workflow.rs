//! Custom statuses and priorities (#77): the rows, their settings commands and the Level
//! severity map. Reading the rows is for anyone signed in (every pick list needs them); changing
//! them is the ticket settings permission, like boards.

use super::*;

pub(crate) fn workflow(s: &Ctx) -> R<WorkflowChoices> {
    s.desk()?.workflow_choices()
}

pub(crate) fn add_status(s: &Ctx, input: StatusInput) -> R<Id> {
    s.desk()?.add_status(&input)
}

pub(crate) fn update_status(s: &Ctx, id: Id, input: StatusInput) -> R<()> {
    s.desk()?.update_status(id, &input)
}

/// Retire or restore a status; `replacement_id` is where open tickets that have it move.
pub(crate) fn set_status_retired(s: &Ctx, id: Id, retired: bool, replacement_id: Option<Id>) -> R<()> {
    let by = s.me()?;
    s.desk()?.set_status_retired(id, retired, replacement_id, by, now())
}

pub(crate) fn delete_status(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.delete_status(id)
}

pub(crate) fn move_status_row(s: &Ctx, id: Id, delta: i64) -> R<()> {
    s.desk()?.move_status_row(id, delta)
}

pub(crate) fn add_priority(s: &Ctx, input: PriorityInput, like_id: Option<Id>) -> R<Id> {
    s.desk()?.add_priority(&input, like_id)
}

pub(crate) fn update_priority(s: &Ctx, id: Id, input: PriorityInput) -> R<()> {
    s.desk()?.update_priority(id, &input)
}

pub(crate) fn set_priority_retired(s: &Ctx, id: Id, retired: bool, replacement_id: Option<Id>) -> R<()> {
    s.desk()?.set_priority_retired(id, retired, replacement_id, now())
}

pub(crate) fn delete_priority(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.delete_priority(id)
}

pub(crate) fn move_priority_row(s: &Ctx, id: Id, delta: i64) -> R<()> {
    s.desk()?.move_priority_row(id, delta)
}

pub(crate) fn level_priority_map(s: &Ctx) -> R<LevelPriorityMap> {
    s.desk()?.level_map()
}

pub(crate) fn set_level_priority_map(s: &Ctx, map: LevelPriorityMap) -> R<()> {
    s.desk()?.set_level_map(&map)
}
