//! Assets (#37): types with their own fields, assets per client, links to tickets. Mostly fed
//! by Level later, so an asset may carry an outside source and id (both or neither, the pair
//! unique) and the import door (`upsert_asset` in the store) takes field values by name. Rules,
//! each tested here or in the store:
//! - A type has a name and up to 20 fields, each a name (unique in the type, ignoring case) and
//!   a kind: text, number, date (2026-12-14) or yes/no. Types and fields are retired, never
//!   deleted; a field's kind cannot change once an asset has a value for it.
//! - An asset has a client, a type, a name; optionally a location of that client, a serial, a
//!   warranty end date, notes and its type's field values (checked by kind; blank clears).
//! - A value for a field the type does not have is refused in a sentence (an import never drops
//!   data silently).
//! - Warranty in words: none recorded, expired, ends within 30 days, or covered until a date.

use crate::{fmt_date_short, parse_date, Id};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetFieldKind {
    Text,
    Number,
    Date,
    YesNo,
}

impl AssetFieldKind {
    pub const ALL: [AssetFieldKind; 4] = [AssetFieldKind::Text, AssetFieldKind::Number, AssetFieldKind::Date, AssetFieldKind::YesNo];
    pub fn key(self) -> &'static str {
        match self {
            AssetFieldKind::Text => "text",
            AssetFieldKind::Number => "number",
            AssetFieldKind::Date => "date",
            AssetFieldKind::YesNo => "yes_no",
        }
    }
    pub fn from_key(s: &str) -> Option<AssetFieldKind> {
        AssetFieldKind::ALL.into_iter().find(|k| k.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            AssetFieldKind::Text => "Text",
            AssetFieldKind::Number => "Number",
            AssetFieldKind::Date => "Date",
            AssetFieldKind::YesNo => "Yes/no",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetField {
    /// 0 for a new field.
    pub id: Id,
    pub name: String,
    pub kind: AssetFieldKind,
    pub retired: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetType {
    /// 0 for a new type.
    pub id: Id,
    pub name: String,
    pub fields: Vec<AssetField>,
    pub retired: bool,
    /// A billable node type (#67): its assets are counted for per-node billing. Set in
    /// Settings > Node types; saving the type keeps it.
    #[serde(default)]
    pub billable: bool,
}

pub const ASSET_MAX_FIELDS: usize = 20;
pub const ASSET_TEXT_MAX: usize = 500;

/// Checks a type before it is saved.
pub fn validate_asset_type(t: &AssetType) -> Result<(), String> {
    let name = t.name.trim();
    if name.is_empty() {
        return Err("Give the asset type a name.".into());
    }
    if name.chars().count() > 80 {
        return Err("Keep the type's name under 80 characters.".into());
    }
    if t.fields.len() > ASSET_MAX_FIELDS {
        return Err(format!("A type has at most {ASSET_MAX_FIELDS} fields."));
    }
    let mut seen: Vec<String> = vec![];
    for f in &t.fields {
        let n = f.name.trim();
        if n.is_empty() {
            return Err("Give every field a name (or take the empty row out).".into());
        }
        if n.chars().count() > 60 {
            return Err(format!("Keep the field name {n} under 60 characters."));
        }
        let low = n.to_lowercase();
        if seen.contains(&low) {
            return Err(format!("The type has two fields called {n}."));
        }
        seen.push(low);
    }
    Ok(())
}

/// A value as stored for a field of this kind, or why it cannot be. Blank stays blank (clears).
pub fn asset_value(field: &str, kind: AssetFieldKind, value: &str) -> Result<String, String> {
    let v = value.trim();
    if v.is_empty() {
        return Ok(String::new());
    }
    match kind {
        AssetFieldKind::Text => {
            if v.chars().count() > ASSET_TEXT_MAX {
                Err(format!("{field}: keep it under {ASSET_TEXT_MAX} characters."))
            } else {
                Ok(v.to_string())
            }
        }
        AssetFieldKind::Number => v.replace(',', "").parse::<f64>().ok().filter(|x| x.is_finite()).map(|_| v.replace(',', "")).ok_or_else(|| format!("{field}: {v} is not a number.")),
        AssetFieldKind::Date => parse_date(v).map(crate::date_text).map_err(|e| format!("{field}: {e}")),
        AssetFieldKind::YesNo => match v.to_lowercase().as_str() {
            "yes" | "y" | "true" | "1" => Ok("yes".into()),
            "no" | "n" | "false" | "0" => Ok("no".into()),
            _ => Err(format!("{field}: write yes or no.")),
        },
    }
}

/// An outside source and id: both or neither; trimmed; at most 80 characters each.
pub fn asset_external(source: &str, id: &str) -> Result<Option<(String, String)>, String> {
    let (s, i) = (source.trim(), id.trim());
    match (s.is_empty(), i.is_empty()) {
        (true, true) => Ok(None),
        (false, false) if s.chars().count() <= 80 && i.chars().count() <= 80 => Ok(Some((s.to_string(), i.to_string()))),
        (false, false) => Err("Keep the outside source and id under 80 characters each.".into()),
        _ => Err("An outside id needs its source (such as level), and a source needs the id.".into()),
    }
}

/// What a screen or an import sends to add or change an asset. Values are by field name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AssetInput {
    /// 0: a new asset (or, with an outside id, whichever asset holds it).
    pub id: Id,
    pub client_id: Id,
    pub type_id: Id,
    pub name: String,
    pub location_id: Option<Id>,
    pub serial: String,
    /// "2026-12-14" or blank.
    pub warranty_end: String,
    pub notes: String,
    pub external_source: String,
    pub external_id: String,
    /// (field name, value).
    pub values: Vec<(String, String)>,
    /// #68.
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub model: String,
}

/// A saved asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub id: Id,
    pub client_id: Id,
    pub type_id: Id,
    pub name: String,
    pub location_id: Option<Id>,
    pub serial: String,
    pub warranty_end: Option<String>,
    pub notes: String,
    pub external_source: Option<String>,
    pub external_id: Option<String>,
    pub retired: bool,
    /// (field id, value), only fields with a value.
    pub values: Vec<(Id, String)>,
    /// #67: the type was chosen by a person; the RMM sync keeps it.
    #[serde(default)]
    pub type_by_hand: bool,
    /// #67: the device kind the RMM last reported ("server", "Windows 11 Pro"), or empty.
    #[serde(default)]
    pub device_kind: String,
    /// #67: the RMM's last check-in.
    #[serde(default)]
    pub last_seen_at: Option<crate::Ts>,
    /// #68: hostname, manufacturer and model.
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub model: String,
    /// #68: where it came from: "manual", "level", "action1" or "import".
    #[serde(default)]
    pub source: String,
    /// #68: the import batch that last added or changed it.
    #[serde(default)]
    pub import_batch_id: Option<Id>,
    /// #68: the fields the RMM writes ("client", "name", "serial") that a person (by hand or by
    /// import) set: the RMM sync keeps them until Follow the RMM.
    #[serde(default)]
    pub hand_fields: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarrantyState {
    None,
    Expired,
    EndingSoon,
    Covered,
}

/// The warranty in words, and its state, on `today`.
pub fn warranty(end: Option<&str>, today: NaiveDate) -> (WarrantyState, String) {
    let Some(d) = end.and_then(|e| parse_date(e).ok()) else { return (WarrantyState::None, "No warranty recorded".into()) };
    let days = (d - today).num_days();
    if days < 0 {
        (WarrantyState::Expired, format!("Warranty expired {}", fmt_date_short(d)))
    } else if days <= 30 {
        (WarrantyState::EndingSoon, format!("Warranty ends {} ({} days)", fmt_date_short(d), days))
    } else {
        (WarrantyState::Covered, format!("Under warranty until {}", fmt_date_short(d)))
    }
}

/// The types every file starts with: (name, [(field, kind)]).
pub fn starting_asset_types() -> Vec<(&'static str, Vec<(&'static str, AssetFieldKind)>)> {
    use AssetFieldKind::*;
    vec![
        ("Workstation", vec![("Operating system", Text), ("Processor", Text), ("Memory GB", Number)]),
        ("Server", vec![("Operating system", Text), ("Role", Text)]),
        ("Network device", vec![("Firmware", Text), ("Management IP", Text)]),
        ("Printer", vec![]),
        ("Phone or tablet", vec![("Phone number", Text)]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    #[test]
    fn values_are_checked_by_their_kind() {
        use AssetFieldKind::*;
        assert_eq!(asset_value("Memory GB", Number, " 16 ").unwrap(), "16");
        assert_eq!(asset_value("Memory GB", Number, "1,024").unwrap(), "1024");
        assert!(asset_value("Memory GB", Number, "sixteen").unwrap_err().contains("not a number"));
        assert_eq!(asset_value("Bought", Date, "2026-01-05").unwrap(), "2026-01-05");
        assert!(asset_value("Bought", Date, "Jan 5").unwrap_err().starts_with("Bought:"));
        assert_eq!(asset_value("Encrypted", YesNo, "Y").unwrap(), "yes");
        assert!(asset_value("Encrypted", YesNo, "maybe").is_err());
        assert_eq!(asset_value("Anything", Text, "   ").unwrap(), "", "blank clears");
        assert!(asset_value("Notes", Text, &"x".repeat(501)).is_err());
    }

    #[test]
    fn types_need_a_name_and_distinct_fields() {
        let f = |n: &str| AssetField { id: 0, name: n.into(), kind: AssetFieldKind::Text, retired: false };
        let t = |name: &str, fields: Vec<AssetField>| AssetType { id: 0, name: name.into(), fields, retired: false, billable: false };
        assert!(validate_asset_type(&t("Workstation", vec![f("OS"), f("CPU")])).is_ok());
        assert!(validate_asset_type(&t(" ", vec![])).unwrap_err().contains("name"));
        assert!(validate_asset_type(&t("W", vec![f("OS"), f("os")])).unwrap_err().contains("two fields"));
        assert!(validate_asset_type(&t("W", vec![f("")])).is_err());
        assert!(validate_asset_type(&t("W", (0..21).map(|i| f(&format!("F{i}"))).collect())).is_err());
    }

    #[test]
    fn an_outside_id_needs_its_source() {
        assert_eq!(asset_external("", "").unwrap(), None);
        assert_eq!(asset_external(" level ", "dev-1").unwrap(), Some(("level".into(), "dev-1".into())));
        assert!(asset_external("level", "").is_err());
        assert!(asset_external("", "dev-1").is_err());
    }

    #[test]
    fn warranty_in_words() {
        let today = day("2026-12-14");
        assert_eq!(warranty(None, today).0, WarrantyState::None);
        assert_eq!(warranty(Some("2026-12-13"), today), (WarrantyState::Expired, "Warranty expired Dec 13, 2026".into()));
        assert_eq!(warranty(Some("2026-12-14"), today).0, WarrantyState::EndingSoon);
        assert_eq!(warranty(Some("2027-01-13"), today), (WarrantyState::EndingSoon, "Warranty ends Jan 13, 2027 (30 days)".into()));
        assert_eq!(warranty(Some("2027-01-14"), today).0, WarrantyState::Covered);
    }

    #[test]
    fn the_starting_types_are_valid() {
        for (name, fields) in starting_asset_types() {
            let t = AssetType { id: 0, name: name.into(), fields: fields.iter().map(|(n, k)| AssetField { id: 0, name: n.to_string(), kind: *k, retired: false }).collect(), retired: false, billable: false };
            validate_asset_type(&t).unwrap();
        }
    }
}
