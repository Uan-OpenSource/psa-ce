//! Saved views of a list (#97), the server's commands. Every signed-in person keeps their own views
//! of the list screens (filters, sort, columns); a shared view is the team's to use, and only its
//! owner changes it.

use super::*;

pub(crate) fn saved_views(s: &Ctx, screen: String) -> R<Vec<SavedView>> {
    let me = s.user_id()?;
    s.desk()?.saved_views(&screen, me)
}

pub(crate) fn save_view(s: &Ctx, screen: String, name: String, config: String, shared: bool) -> R<Id> {
    let me = s.user_id()?;
    s.desk()?.save_view(me, &screen, &name, &config, shared, now())
}

pub(crate) fn update_view(s: &Ctx, id: Id, config: String) -> R<()> {
    let me = s.user_id()?;
    s.desk()?.update_view(me, id, &config)
}

pub(crate) fn set_view_pinned(s: &Ctx, id: Id, pinned: bool) -> R<()> {
    let me = s.user_id()?;
    s.desk()?.set_view_pinned(me, id, pinned)
}

pub(crate) fn set_view_shared(s: &Ctx, id: Id, shared: bool) -> R<()> {
    let me = s.user_id()?;
    s.desk()?.set_view_shared(me, id, shared)
}

pub(crate) fn delete_view(s: &Ctx, id: Id) -> R<()> {
    let me = s.user_id()?;
    s.desk()?.delete_view(me, id)
}
