//! Create a client from an outside group (#88), for every connector that has a mapping table:
//! one row, or all unmapped rows at once with a preview. It works through the framework's
//! `mappings` / `set_mapping_in`, so Level, Action1 and any later connector get it with no code
//! of their own. Needs the connector's change permission (the guard) and Clients: create (here).

use super::*;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub(crate) struct OutsidePlanRowView {
    outside_id: String,
    outside_name: String,
    action: OutsideAction,
    /// "Create client", "Use existing client", "Same client as the row above", "Goes with the group above".
    action_label: String,
    /// The client made, used or followed.
    client_name: String,
}

#[derive(Serialize)]
pub(crate) struct OutsidePlanView {
    label: String,
    rows: Vec<OutsidePlanRowView>,
    create: i64,
    existing: i64,
    with_parent: i64,
}

fn need_clients_create(s: &Ctx) -> R<()> {
    s.access()?.require(Permission::Can(Area::Clients, Verb::Create))
}

/// The connector's unmapped rows planned against the clients there are.
fn plan_of(s: &Ctx, id: &str, with_parent: bool) -> R<(String, Vec<OutsidePlanRow>, Vec<OutsideRow>)> {
    let c = s.srv.connector(id)?;
    let label = c.info().mapping.clone().ok_or_else(|| format!("{} does not map anything to clients.", c.info().name))?;
    let rows: Vec<OutsideRow> = c.mappings(s.srv)?.into_iter().map(|m| OutsideRow { id: m.outside_id, name: m.outside_name, parent: m.parent_id, client: m.client_id }).collect();
    let clients = s.desk()?.client_names()?;
    let mut plan = plan_outside_clients(&rows, &clients, with_parent);
    if c.children_inherit() {
        // A child already under a group with a client goes with it by itself: nothing to do.
        plan.retain(|p| !(p.action == OutsideAction::WithParent && p.client_id.is_some()));
    }
    Ok((label, plan, rows))
}

fn label_of(a: &OutsideAction) -> &'static str {
    match a {
        OutsideAction::Create => "Create client",
        OutsideAction::Existing => "Use the client that exists",
        OutsideAction::SameAsRow => "Same client as another row here",
        OutsideAction::WithParent => "Goes with the group above",
    }
}

/// What "Create clients for all unmapped" would do. Writes nothing.
pub(crate) fn integration_create_clients_preview(s: &Ctx, id: String, with_parent: bool) -> R<OutsidePlanView> {
    let (label, plan, _) = plan_of(s, &id, with_parent)?;
    let n = |a: OutsideAction| plan.iter().filter(|p| p.action == a).count() as i64;
    Ok(OutsidePlanView {
        label,
        create: n(OutsideAction::Create),
        existing: n(OutsideAction::Existing),
        with_parent: n(OutsideAction::WithParent),
        rows: plan.into_iter().map(|p| OutsidePlanRowView { outside_id: p.outside_id, outside_name: p.outside_name, action_label: label_of(&p.action).into(), action: p.action, client_name: p.target_name }).collect(),
    })
}

/// The client that is already the same as a name, to offer before a duplicate is made.
pub(crate) fn integration_client_suggestion(s: &Ctx, _id: String, name: String) -> R<Option<level::ClientPick>> {
    let clients = s.desk()?.client_names()?;
    Ok(matching_client(&name, &clients).map(|(id, name)| level::ClientPick { id: *id, name: name.clone() }))
}

/// Makes one client from an unmapped group and maps the group to it, in one step.
pub(crate) fn create_client_from_outside(s: &Ctx, id: String, outside_id: String, name: String, phone: String, email: String, allow_duplicate: bool) -> R<String> {
    need_clients_create(s)?;
    let c = s.srv.connector(&id)?;
    let label = c.info().mapping.clone().ok_or_else(|| format!("{} does not map anything to clients.", c.info().name))?;
    let row = c.mappings(s.srv)?.into_iter().find(|m| m.outside_id == outside_id).ok_or_else(|| format!("That {label} is not known yet; run a check first."))?;
    if row.client_id.is_some() {
        return Err(format!("{} already has a client. Change it in the list instead.", row.outside_name));
    }
    let name = validate_new_client_name(&name)?;
    let by = s.me()?;
    let mut d = s.desk()?;
    if !allow_duplicate {
        if let Some((_, existing)) = matching_client(&name, &d.client_names()?) {
            return Err(format!("A client called {existing} already exists. Map {} to it instead, or choose Create anyway to make another.", row.outside_name));
        }
    }
    let t = now();
    let cid = d.all_or_nothing(|d| {
        let cid = d.create_client_from_outside(&label, &row.outside_name, &name, &phone, &email, by, t)?;
        c.set_mapping_in(d, &outside_id, Some(cid))?;
        Ok(cid)
    })?;
    let _ = cid;
    Ok(format!("Client {name} created and {} mapped to it.", row.outside_name))
}

/// Makes the clients the preview listed and maps every unmapped group, all or nothing; refused
/// when the counts differ from the preview's (the groups changed meanwhile).
pub(crate) fn integration_create_clients(s: &Ctx, id: String, with_parent: bool, expect_create: i64, expect_existing: i64) -> R<String> {
    need_clients_create(s)?;
    let c = s.srv.connector(&id)?;
    let (label, plan, rows) = plan_of(s, &id, with_parent)?;
    let create = plan.iter().filter(|p| p.action == OutsideAction::Create).count() as i64;
    let existing = plan.iter().filter(|p| p.action == OutsideAction::Existing).count() as i64;
    if (create, existing) != (expect_create, expect_existing) {
        return Err("The groups or clients changed since the preview, so nothing was made. Preview again and check the list.".into());
    }
    if plan.is_empty() {
        return Err("Nothing to do: every group already has a client.".into());
    }
    let by = s.me()?;
    let t = now();
    let inherit = c.children_inherit();
    let own: BTreeMap<String, Id> = rows.iter().filter_map(|r| r.client.map(|c| (r.id.clone(), c))).collect();
    let mut d = s.desk()?;
    let (made, used, followed) = d.all_or_nothing(|d| {
        let mut client_of: BTreeMap<String, Id> = own.clone();
        let (mut made, mut used, mut followed) = (0, 0, 0);
        // The groups that get a client first, then the children that follow one.
        for p in plan.iter().filter(|p| p.action != OutsideAction::WithParent) {
            let cid = match p.action {
                OutsideAction::Create => {
                    made += 1;
                    d.create_client_from_outside(&label, &p.outside_name, &p.target_name, "", "", by, t)?
                }
                OutsideAction::Existing => {
                    used += 1;
                    p.client_id.ok_or("internal error: no client to use")?
                }
                _ => *client_of.get(p.anchor.as_deref().unwrap_or("")).ok_or("internal error: the other row has no client yet")?,
            };
            c.set_mapping_in(d, &p.outside_id, Some(cid))?;
            client_of.insert(p.outside_id.clone(), cid);
        }
        for p in plan.iter().filter(|p| p.action == OutsideAction::WithParent) {
            followed += 1;
            if !inherit {
                let cid = *client_of.get(p.anchor.as_deref().unwrap_or("")).ok_or("internal error: the group above has no client")?;
                c.set_mapping_in(d, &p.outside_id, Some(cid))?;
            }
        }
        Ok((made, used, followed))
    })?;
    let mut parts = vec![format!("{made} client{} created", if made == 1 { "" } else { "s" })];
    if used > 0 {
        parts.push(format!("{used} mapped to a client that already existed"));
    }
    if followed > 0 {
        parts.push(format!("{followed} sub-group{} follow the group above", if followed == 1 { "" } else { "s" }));
    }
    Ok(format!("{}.", parts.join("; ")))
}
