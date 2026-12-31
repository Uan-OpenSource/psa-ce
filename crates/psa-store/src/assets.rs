//! Assets (#37). Layout 38: asset types and their fields (retired, never deleted), assets per
//! client (never deleted; an outside source and id, the pair unique), field values, and links
//! to tickets (unlinking keeps the link with who and when). Rules: `psa_core::assets`.

use crate::charges::grant_new;
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};

pub(crate) fn layout38(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE asset_types (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX asset_types_name ON asset_types(name COLLATE NOCASE);
CREATE TRIGGER asset_types_no_delete BEFORE DELETE ON asset_types BEGIN SELECT RAISE(ABORT, 'asset types are retired, not deleted'); END;
CREATE TABLE asset_type_fields (
  id INTEGER PRIMARY KEY,
  type_id INTEGER NOT NULL REFERENCES asset_types(id),
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  kind TEXT NOT NULL CHECK (kind IN ('text','number','date','yes_no')),
  position INTEGER NOT NULL,
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX asset_type_fields_name ON asset_type_fields(type_id, name COLLATE NOCASE);
CREATE TRIGGER asset_type_fields_no_delete BEFORE DELETE ON asset_type_fields BEGIN SELECT RAISE(ABORT, 'asset fields are retired, not deleted'); END;
CREATE TABLE assets (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  type_id INTEGER NOT NULL REFERENCES asset_types(id),
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  location_id INTEGER REFERENCES client_locations(id),
  serial TEXT NOT NULL DEFAULT '',
  warranty_end TEXT,
  notes TEXT NOT NULL DEFAULT '',
  external_source TEXT,
  external_id TEXT,
  retired INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  CHECK ((external_source IS NULL) = (external_id IS NULL))
);
CREATE INDEX assets_client ON assets(client_id);
CREATE UNIQUE INDEX assets_external ON assets(external_source, external_id) WHERE external_source IS NOT NULL;
CREATE TRIGGER assets_no_delete BEFORE DELETE ON assets BEGIN SELECT RAISE(ABORT, 'assets are retired, not deleted'); END;
CREATE TABLE asset_values (
  asset_id INTEGER NOT NULL REFERENCES assets(id),
  field_id INTEGER NOT NULL REFERENCES asset_type_fields(id),
  value TEXT NOT NULL,
  PRIMARY KEY (asset_id, field_id)
);
CREATE TABLE ticket_assets (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  asset_id INTEGER NOT NULL REFERENCES assets(id),
  linked_at INTEGER NOT NULL,
  linked_by INTEGER REFERENCES techs(id),
  removed_at INTEGER,
  removed_by INTEGER REFERENCES techs(id)
);
CREATE UNIQUE INDEX ticket_assets_one ON ticket_assets(ticket_id, asset_id) WHERE removed_at IS NULL;
CREATE INDEX ticket_assets_asset ON ticket_assets(asset_id);
CREATE TRIGGER ticket_assets_no_delete BEFORE DELETE ON ticket_assets BEGIN SELECT RAISE(ABORT, 'asset links are history'); END;
CREATE TRIGGER ticket_assets_fixed BEFORE UPDATE OF ticket_id, asset_id, linked_at, linked_by ON ticket_assets
BEGIN SELECT RAISE(ABORT, 'an asset link keeps who linked it and when'); END;
"#,
    )?;
    for (name, fields) in starting_asset_types() {
        tx.execute("INSERT INTO asset_types(name) VALUES (?1)", [name])?;
        let id = tx.last_insert_rowid();
        for (k, (f, kind)) in fields.iter().enumerate() {
            tx.execute("INSERT INTO asset_type_fields(type_id, name, kind, position) VALUES (?1,?2,?3,?4)", params![id, f, kind.key(), k as i64])?;
        }
    }
    grant_new(tx, &[(2, Area::Assets, &[Verb::View, Verb::Create, Verb::Edit]), (3, Area::Assets, &[Verb::View, Verb::Create, Verb::Edit]), (4, Area::Assets, &[Verb::View])])
}

/// What an asset link looks like on a ticket or an asset.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetLink {
    pub ticket_id: Id,
    pub reference: String,
    pub title: String,
    pub asset_id: Id,
    pub asset: String,
    pub type_name: String,
    pub serial: String,
    pub linked_at: Ts,
    pub linked_by: Option<String>,
    pub removed_at: Option<Ts>,
    pub removed_by: Option<String>,
}

pub(crate) fn asset_row(r: &Row) -> rusqlite::Result<Asset> {
    Ok(Asset {
        id: r.get("id")?,
        client_id: r.get("client_id")?,
        type_id: r.get("type_id")?,
        name: r.get("name")?,
        location_id: r.get("location_id")?,
        serial: r.get("serial")?,
        warranty_end: r.get("warranty_end")?,
        notes: r.get("notes")?,
        external_source: r.get("external_source")?,
        external_id: r.get("external_id")?,
        retired: r.get("retired")?,
        values: vec![],
        type_by_hand: r.get("type_by_hand")?,
        device_kind: r.get("device_kind")?,
        last_seen_at: r.get("last_seen_at")?,
        hostname: r.get("hostname")?,
        manufacturer: r.get("manufacturer")?,
        model: r.get("model")?,
        source: r.get("source")?,
        import_batch_id: r.get("import_batch_id")?,
        hand_fields: crate::asset_io::hand_list(&r.get::<_, String>("hand_fields")?),
    })
}

impl Desk {
    pub fn asset_types(&self) -> R<Vec<AssetType>> {
        let mut st = self.conn.prepare("SELECT id, name, retired, billable FROM asset_types ORDER BY name COLLATE NOCASE").map_err(e)?;
        let types = st.query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?, r.get::<_, bool>(3)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        let mut fs = self.conn.prepare("SELECT id, name, kind, retired FROM asset_type_fields WHERE type_id=?1 ORDER BY position, id").map_err(e)?;
        let mut out = vec![];
        for (id, name, retired, billable) in types {
            let fields = fs
                .query_map([id], |r| Ok(AssetField { id: r.get(0)?, name: r.get(1)?, kind: AssetFieldKind::from_key(&r.get::<_, String>(2)?).unwrap_or(AssetFieldKind::Text), retired: r.get(3)? }))
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
            out.push(AssetType { id, name, fields, retired, billable });
        }
        Ok(out)
    }

    pub fn asset_type(&self, id: Id) -> R<AssetType> {
        self.asset_types()?.into_iter().find(|t| t.id == id).ok_or_else(|| "That asset type does not exist.".into())
    }

    /// Adds (id 0) or changes a type. Fields with id 0 are added; a field left out of the list
    /// is kept as it was (retire it instead); a field's kind changes only while no asset has a
    /// value for it.
    pub fn save_asset_type(&mut self, t: &AssetType) -> R<Id> {
        validate_asset_type(t)?;
        let tx = self.conn.transaction().map_err(e)?;
        let taken: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM asset_types WHERE name = ?1 COLLATE NOCASE AND id <> ?2)", params![t.name.trim(), t.id], |r| r.get(0)).map_err(e)?;
        if taken {
            return Err(format!("There is already an asset type called {}.", t.name.trim()));
        }
        let id = if t.id == 0 {
            tx.execute("INSERT INTO asset_types(name, retired, billable) VALUES (?1, ?2, ?3)", params![t.name.trim(), t.retired, t.billable]).map_err(e)?;
            tx.last_insert_rowid()
        } else {
            if tx.execute("UPDATE asset_types SET name=?2, retired=?3 WHERE id=?1", params![t.id, t.name.trim(), t.retired]).map_err(e)? == 0 {
                return Err("That asset type does not exist.".into());
            }
            t.id
        };
        // A field name is unique in the type, retired or not (the index says so).
        fn dup(f: &AssetField) -> impl Fn(rusqlite::Error) -> String + '_ {
            move |x: rusqlite::Error| if x.to_string().contains("UNIQUE") { format!("The type already has a field called {} (a retired one comes back by unticking Retired).", f.name.trim()) } else { e(x) }
        }
        for (k, f) in t.fields.iter().enumerate() {
            if f.id == 0 {
                tx.execute("INSERT INTO asset_type_fields(type_id, name, kind, position, retired) VALUES (?1,?2,?3,?4,?5)", params![id, f.name.trim(), f.kind.key(), k as i64, f.retired]).map_err(dup(f))?;
            } else {
                let old: Option<String> = tx.query_row("SELECT kind FROM asset_type_fields WHERE id=?1 AND type_id=?2", params![f.id, id], |r| r.get(0)).optional().map_err(e)?;
                let Some(old) = old else { return Err("That field is not on this type.".into()) };
                if old != f.kind.key() {
                    let used: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM asset_values WHERE field_id=?1 AND value <> '')", [f.id], |r| r.get(0)).map_err(e)?;
                    if used {
                        return Err(format!("{} already has values on assets, so its kind stays {}. Add a new field instead.", f.name.trim(), AssetFieldKind::from_key(&old).map(|k| k.label()).unwrap_or("")));
                    }
                }
                tx.execute("UPDATE asset_type_fields SET name=?2, kind=?3, position=?4, retired=?5 WHERE id=?1", params![f.id, f.name.trim(), f.kind.key(), k as i64, f.retired]).map_err(dup(f))?;
            }
        }
        tx.commit().map_err(e)?;
        Ok(id)
    }

    fn asset_values(&self, id: Id) -> R<Vec<(Id, String)>> {
        let mut st = self.conn.prepare("SELECT field_id, value FROM asset_values WHERE asset_id=?1 AND value <> '' ORDER BY field_id").map_err(e)?;
        let v = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    pub fn asset(&self, id: Id) -> R<Asset> {
        let mut a = self.conn.query_row("SELECT * FROM assets WHERE id=?1", [id], asset_row).optional().map_err(e)?.ok_or("That asset does not exist.")?;
        a.values = self.asset_values(id)?;
        Ok(a)
    }

    /// A client's assets by name (retired ones too when asked); `text` matches name or serial.
    pub fn client_assets(&self, client_id: Id, retired: bool, text: &str) -> R<Vec<Asset>> {
        let mut st = self
            .conn
            .prepare("SELECT * FROM assets WHERE client_id=?1 AND (?2 OR retired=0) AND (name LIKE ?3 ESCAPE '\\' OR serial LIKE ?3 ESCAPE '\\') ORDER BY retired, name COLLATE NOCASE, id")
            .map_err(e)?;
        let rows = st.query_map(params![client_id, retired, crate::like_escape(text.trim())], asset_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        rows.into_iter()
            .map(|mut a| {
                a.values = self.asset_values(a.id)?;
                Ok(a)
            })
            .collect()
    }

    /// Checks an input against its type and client; returns the warranty date, the outside pair
    /// and the values by field id.
    fn check_asset(&self, a: &AssetInput) -> R<(Option<String>, Option<(String, String)>, Vec<(Id, String)>)> {
        self.client(a.client_id)?;
        let t = self.asset_type(a.type_id)?;
        if a.name.trim().is_empty() {
            return Err("Give the asset a name (the computer's name, say).".into());
        }
        if a.name.trim().chars().count() > 120 || a.serial.trim().chars().count() > 120 {
            return Err("Keep the name and serial under 120 characters.".into());
        }
        if [&a.hostname, &a.manufacturer, &a.model].iter().any(|x| x.trim().chars().count() > 120) {
            return Err("Keep the hostname, manufacturer and model under 120 characters.".into());
        }
        if let Some(l) = a.location_id {
            let ok: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM client_locations WHERE id=?1 AND client_id=?2)", params![l, a.client_id], |r| r.get(0)).map_err(e)?;
            if !ok {
                return Err("Choose one of this client's locations.".into());
            }
        }
        let warranty = match a.warranty_end.trim() {
            "" => None,
            w => Some(date_text(parse_date(w).map_err(|x| format!("Warranty end: {x}"))?)),
        };
        let ext = asset_external(&a.external_source, &a.external_id)?;
        let mut values = vec![];
        for (name, value) in &a.values {
            let f = t
                .fields
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case(name.trim()))
                .ok_or_else(|| format!("The type {} has no field called {}. Add the field to the type first (Settings, Asset types).", t.name, name.trim()))?;
            values.push((f.id, asset_value(&f.name, f.kind, value)?));
        }
        Ok((warranty, ext, values))
    }

    fn write_values(tx: &Transaction, id: Id, values: &[(Id, String)]) -> R<()> {
        for (f, v) in values {
            tx.execute("INSERT INTO asset_values(asset_id, field_id, value) VALUES (?1,?2,?3) ON CONFLICT(asset_id, field_id) DO UPDATE SET value=excluded.value", params![id, f, v]).map_err(e)?;
        }
        Ok(())
    }

    /// Adds (id 0) or changes an asset by hand. Values not sent are kept.
    pub fn save_asset(&mut self, a: &AssetInput, now: Ts) -> R<Id> {
        let (warranty, ext, values) = self.check_asset(a)?;
        let (src, xid) = ext.map(|(s, i)| (Some(s), Some(i))).unwrap_or((None, None));
        let tx = self.conn.transaction().map_err(e)?;
        if let (Some(s), Some(i)) = (&src, &xid) {
            let holder: Option<Id> = tx.query_row("SELECT id FROM assets WHERE external_source=?1 AND external_id=?2", params![s, i], |r| r.get(0)).optional().map_err(e)?;
            if holder.is_some_and(|h| h != a.id) {
                return Err(format!("Another asset already has the outside id {s} {i}."));
            }
        }
        let id = if a.id == 0 {
            let source = match src.as_deref() {
                Some("level") => "level",
                Some("action1") => "action1",
                _ => "manual",
            };
            tx.execute(
                "INSERT INTO assets(client_id, type_id, name, location_id, serial, warranty_end, notes, external_source, external_id, created_at, updated_at, type_by_hand, hostname, manufacturer, model, source) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10,1,?11,?12,?13,?14)",
                params![a.client_id, a.type_id, a.name.trim(), a.location_id, a.serial.trim(), warranty, a.notes.trim(), src, xid, now, a.hostname.trim(), a.manufacturer.trim(), a.model.trim(), source],
            )
            .map_err(e)?;
            tx.last_insert_rowid()
        } else {
            // #68: a field the RMM writes that a person changes here is kept by the sync.
            let old: Option<(Id, String, String, String)> = tx.query_row("SELECT client_id, name, serial, hand_fields FROM assets WHERE id=?1", [a.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional().map_err(e)?;
            let Some((oc, on, os, hand)) = old else { return Err("That asset does not exist.".into()) };
            let mut hand = crate::asset_io::hand_list(&hand);
            for (k, changed) in [("client", oc != a.client_id), ("name", on != a.name.trim()), ("serial", os != a.serial.trim())] {
                if changed && !hand.iter().any(|h| h == k) {
                    hand.push(k.to_string());
                }
            }
            let n = tx
                .execute(
                    "UPDATE assets SET type_by_hand = CASE WHEN type_id <> ?3 THEN 1 ELSE type_by_hand END, client_id=?2, type_id=?3, name=?4, location_id=?5, serial=?6, warranty_end=?7, notes=?8, external_source=?9, external_id=?10, updated_at=?11,
                       hostname=?12, manufacturer=?13, model=?14, hand_fields=?15 WHERE id=?1",
                    params![a.id, a.client_id, a.type_id, a.name.trim(), a.location_id, a.serial.trim(), warranty, a.notes.trim(), src, xid, now, a.hostname.trim(), a.manufacturer.trim(), a.model.trim(), hand.join(",")],
                )
                .map_err(e)?;
            if n == 0 {
                return Err("That asset does not exist.".into());
            }
            a.id
        };
        Desk::write_values(&tx, id, &values)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// The import door (#37, fed by Level later): with an outside source and id, changes the
    /// asset holding that pair or adds one; without, adds. Returns the id and whether it was added.
    pub fn upsert_asset(&mut self, a: &AssetInput, now: Ts) -> R<(Id, bool)> {
        let ext = asset_external(&a.external_source, &a.external_id)?;
        let holder: Option<Id> = match &ext {
            Some((s, i)) => self.conn.query_row("SELECT id FROM assets WHERE external_source=?1 AND external_id=?2", params![s, i], |r| r.get(0)).optional().map_err(e)?,
            None => None,
        };
        let input = AssetInput { id: holder.unwrap_or(0), ..a.clone() };
        let id = self.save_asset(&input, now)?;
        Ok((id, holder.is_none()))
    }

    pub fn set_asset_retired(&mut self, id: Id, retired: bool, now: Ts) -> R<()> {
        if self.conn.execute("UPDATE assets SET retired=?2, updated_at=?3 WHERE id=?1", params![id, retired, now]).map_err(e)? == 0 {
            return Err("That asset does not exist.".into());
        }
        Ok(())
    }

    /// Links one of the ticket's client's active assets to the ticket.
    pub fn link_asset(&mut self, ticket: Id, asset: Id, by: Option<Id>, now: Ts) -> R<()> {
        let t = self.ticket(ticket)?;
        let a = self.asset(asset)?;
        if a.client_id != t.client_id {
            return Err("That asset belongs to another client. Link this client's assets only.".into());
        }
        if a.retired {
            return Err(format!("{} is retired. Restore it on the client's page first.", a.name));
        }
        self.conn
            .execute("INSERT INTO ticket_assets(ticket_id, asset_id, linked_at, linked_by) VALUES (?1,?2,?3,?4)", params![ticket, asset, now, by])
            .map_err(|x| if x.to_string().contains("UNIQUE") { format!("{} is already linked to this ticket.", a.name) } else { e(x) })?;
        Ok(())
    }

    pub fn unlink_asset(&mut self, ticket: Id, asset: Id, by: Option<Id>, now: Ts) -> R<()> {
        let n = self.conn.execute("UPDATE ticket_assets SET removed_at=?3, removed_by=?4 WHERE ticket_id=?1 AND asset_id=?2 AND removed_at IS NULL", params![ticket, asset, now, by]).map_err(e)?;
        if n == 0 {
            return Err("That asset is not linked to this ticket.".into());
        }
        Ok(())
    }

    fn asset_links(&self, cond: &str, id: Id) -> R<Vec<AssetLink>> {
        let sql = format!(
            "SELECT x.ticket_id, t.number, t.title, x.asset_id, a.name, y.name, a.serial, x.linked_at, lb.name, x.removed_at, rb.name
             FROM ticket_assets x JOIN tickets t ON t.id = x.ticket_id JOIN assets a ON a.id = x.asset_id JOIN asset_types y ON y.id = a.type_id
             LEFT JOIN techs lb ON lb.id = x.linked_by LEFT JOIN techs rb ON rb.id = x.removed_by WHERE {cond} ORDER BY x.removed_at IS NOT NULL, x.linked_at DESC, x.id DESC"
        );
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let rows = st
            .query_map([id], |r| {
                Ok((
                    (r.get::<_, Id>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, Id>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?),
                    (r.get::<_, Ts>(7)?, r.get::<_, Option<String>>(8)?, r.get::<_, Option<Ts>>(9)?, r.get::<_, Option<String>>(10)?),
                ))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|((ticket_id, number, title, asset_id, asset, type_name, serial), (linked_at, linked_by, removed_at, removed_by))| AssetLink {
                ticket_id,
                reference: self.reference(number),
                title,
                asset_id,
                asset,
                type_name,
                serial,
                linked_at,
                linked_by,
                removed_at,
                removed_by,
            })
            .collect())
    }

    /// A ticket's asset links, current first, then removed ones (history).
    pub fn ticket_assets(&self, ticket: Id) -> R<Vec<AssetLink>> {
        self.asset_links("x.ticket_id = ?1", ticket)
    }

    /// The tickets an asset was linked to.
    pub fn asset_tickets(&self, asset: Id) -> R<Vec<AssetLink>> {
        self.asset_links("x.asset_id = ?1", asset)
    }
}
