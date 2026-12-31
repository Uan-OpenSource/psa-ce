//! Global search (#98) and the menu choice, the server's commands. `search` is open to every
//! signed-in person but looks only in what their role may open: a kind they cannot view is never
//! searched, so nothing leaks through the box that the screens would refuse.

use super::*;

/// Which kinds this person may see in a search, from their role.
pub(crate) fn scope_of(a: &Access) -> SearchScope {
    SearchScope { tickets: a.view(Area::Tickets), clients: a.view(Area::Clients), invoices: a.view(Area::Invoices), quotes: a.view(Area::Quotes), assets: a.view(Area::Assets) }
}

pub(crate) fn search(s: &Ctx, text: String) -> R<Vec<SearchHit>> {
    let scope = scope_of(&s.access()?);
    s.desk()?.search(&text, scope, 6)
}

pub(crate) fn set_menu_collapsed(s: &Ctx, collapsed: bool) -> R<()> {
    let me = s.user_id()?;
    s.desk()?.set_menu_collapsed(me, collapsed, now())
}
