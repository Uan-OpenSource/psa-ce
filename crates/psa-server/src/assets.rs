//! Assets (#37): asset types (Settings), a client's assets, the import door (`upsert_asset`, for
//! Level later), and links between tickets and assets.

use super::*;

#[derive(Serialize)]
pub(crate) struct AssetValueView {
    field_id: Id,
    name: String,
    kind: AssetFieldKind,
    value: String,
}

#[derive(Serialize)]
pub(crate) struct AssetView {
    asset: Asset,
    type_name: String,
    location: String,
    warranty: WarrantyState,
    /// "Under warranty until Dec 1, 2027".
    warranty_text: String,
    /// Every active field of the type, with this asset's value (or empty).
    fields: Vec<AssetValueView>,
    /// Open links to tickets.
    tickets: i64,
    /// Alerts the device raised that were below the connector's minimum, so no ticket was
    /// opened for them (#91, #92); empty for assets without a Level device.
    alerts_below: Vec<AssetAlertView>,
}

#[derive(Serialize)]
pub(crate) struct AssetAlertView {
    name: String,
    severity: String,
    first_seen: String,
}

pub(crate) fn asset_view(d: &Desk, a: Asset, types: &[AssetType], locations: &[Location], today: NaiveDate) -> R<AssetView> {
    let t = types.iter().find(|t| t.id == a.type_id);
    let (warranty, warranty_text) = warranty(a.warranty_end.as_deref(), today);
    let fields = t
        .map(|t| {
            t.fields
                .iter()
                .filter(|f| !f.retired || a.values.iter().any(|(id, _)| *id == f.id))
                .map(|f| AssetValueView { field_id: f.id, name: f.name.clone(), kind: f.kind, value: a.values.iter().find(|(id, _)| *id == f.id).map(|(_, v)| v.clone()).unwrap_or_default() })
                .collect()
        })
        .unwrap_or_default();
    let tickets = d.asset_tickets(a.id)?.iter().filter(|l| l.removed_at.is_none()).count() as i64;
    let zone = d.billing_zone()?;
    let alerts_below = match (a.external_source.as_deref(), a.external_id.as_deref()) {
        (Some(src), Some(dev)) if src.eq_ignore_ascii_case("level") => d
            .level_alerts_for_device(dev)?
            .into_iter()
            .map(|x| AssetAlertView { name: x.name, severity: x.severity, first_seen: fmt_local_datetime(&zone, x.first_seen_at) })
            .collect(),
        _ => vec![],
    };
    Ok(AssetView {
        alerts_below,
        type_name: t.map(|t| t.name.clone()).unwrap_or_default(),
        location: a.location_id.and_then(|l| locations.iter().find(|x| x.id == l)).map(|l| l.name.clone()).unwrap_or_default(),
        warranty,
        warranty_text,
        fields,
        tickets,
        asset: a,
    })
}

pub(crate) fn asset_types(s: &Ctx) -> R<Vec<AssetType>> {
    s.desk()?.asset_types()
}

pub(crate) fn save_asset_type(s: &Ctx, item: AssetType) -> R<Id> {
    s.desk()?.save_asset_type(&item)
}

pub(crate) fn client_assets(s: &Ctx, client_id: Id, retired: bool, text: String) -> R<Vec<AssetView>> {
    let d = s.desk()?;
    let types = d.asset_types()?;
    let locations = d.locations(client_id)?;
    let today = d.today(now())?;
    d.client_assets(client_id, retired, &text)?.into_iter().map(|a| asset_view(&d, a, &types, &locations, today)).collect()
}

/// Adds (id 0, Assets: create) or changes (Assets: edit) an asset.
pub(crate) fn save_asset(s: &Ctx, input: AssetInput) -> R<Id> {
    s.access()?.require(Permission::Can(Area::Assets, if input.id == 0 { Verb::Create } else { Verb::Edit }))?;
    s.desk()?.save_asset(&input, now())
}

pub(crate) fn set_asset_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_asset_retired(id, retired, now())
}

#[derive(Serialize)]
pub(crate) struct UpsertAnswer {
    id: Id,
    added: bool,
    said: String,
}

/// The import door: adds, or changes the asset holding the same outside source and id.
pub(crate) fn upsert_asset(s: &Ctx, input: AssetInput) -> R<UpsertAnswer> {
    let (id, added) = s.desk()?.upsert_asset(&input, now())?;
    Ok(UpsertAnswer { id, added, said: format!("{} {}.", if added { "Added" } else { "Updated" }, input.name.trim()) })
}

#[derive(Serialize)]
pub(crate) struct AssetLinkView {
    ticket_id: Id,
    reference: String,
    title: String,
    asset_id: Id,
    asset: String,
    type_name: String,
    serial: String,
    /// "Linked by Robin Tech, Dec 14 10:38", and "; removed by ..." when unlinked.
    said: String,
    current: bool,
}

fn link_views(v: Vec<psa_store::AssetLink>) -> Vec<AssetLinkView> {
    let t = now();
    v.into_iter()
        .map(|l| {
            let mut said = format!("Linked by {}, {}", l.linked_by.clone().unwrap_or_else(|| "the system".into()), short_local(l.linked_at, t));
            if let Some(r) = l.removed_at {
                said.push_str(&format!("; removed by {}, {}", l.removed_by.clone().unwrap_or_else(|| "the system".into()), short_local(r, t)));
            }
            AssetLinkView { current: l.removed_at.is_none(), ticket_id: l.ticket_id, reference: l.reference, title: l.title, asset_id: l.asset_id, asset: l.asset, type_name: l.type_name, serial: l.serial, said }
        })
        .collect()
}

pub(crate) fn ticket_assets(s: &Ctx, ticket_id: Id) -> R<Vec<AssetLinkView>> {
    Ok(link_views(s.desk()?.ticket_assets(ticket_id)?))
}

pub(crate) fn asset_tickets(s: &Ctx, asset_id: Id) -> R<Vec<AssetLinkView>> {
    Ok(link_views(s.desk()?.asset_tickets(asset_id)?))
}

pub(crate) fn link_asset(s: &Ctx, ticket_id: Id, asset_id: Id) -> R<()> {
    let by = s.me()?;
    s.desk()?.link_asset(ticket_id, asset_id, by, now())
}

pub(crate) fn unlink_asset(s: &Ctx, ticket_id: Id, asset_id: Id) -> R<()> {
    let by = s.me()?;
    s.desk()?.unlink_asset(ticket_id, asset_id, by, now())
}
