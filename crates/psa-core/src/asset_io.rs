//! The Assets page, its CSV export and the import of CSV or Excel files (#68). The rules here
//! need no data file: reading and writing CSV, the column mapping, and turning a file's rows
//! into records. Matching records to assets and saving them is the store's (`asset_io.rs`).
//!
//! - Export: UTF-8 with a byte-order mark so Excel opens it; a cell starting with `=`, `+`,
//!   `-`, `@`, a tab or a carriage return gets a leading `'` so no spreadsheet runs it as a
//!   formula. The import takes that `'` off again, so an export imports back unchanged.
//! - Columns: the fixed ones (`AssetColumn`) and one per custom field, named `Type: Field`.
//! - A file's layout is its header row (trimmed, ignoring case); a mapping chosen for a layout
//!   is remembered for the next file with the same layout. Without one the headers map
//!   themselves: the fixed names (and a few common other names), and `Type: Field`.
//! - A file is UTF-8 (with or without the mark) or else Windows-1252 (what Excel's plain "CSV"
//!   saves); comma, semicolon or tab separated (whichever the header row uses most).
//! - At most 20,000 rows.

use crate::{csv_row, date_text, parse_date, Id};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub const ASSET_IMPORT_MAX_ROWS: usize = 20_000;

/// The fixed columns of an asset list, in export order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetColumn {
    Client,
    Name,
    Type,
    Serial,
    Hostname,
    Manufacturer,
    Model,
    Location,
    WarrantyEnd,
    Source,
    OutsideId,
    Active,
    Notes,
}

impl AssetColumn {
    pub const ALL: [AssetColumn; 13] = [
        AssetColumn::Client,
        AssetColumn::Name,
        AssetColumn::Type,
        AssetColumn::Serial,
        AssetColumn::Hostname,
        AssetColumn::Manufacturer,
        AssetColumn::Model,
        AssetColumn::Location,
        AssetColumn::WarrantyEnd,
        AssetColumn::Source,
        AssetColumn::OutsideId,
        AssetColumn::Active,
        AssetColumn::Notes,
    ];
    /// The header the export writes.
    pub fn label(self) -> &'static str {
        match self {
            AssetColumn::Client => "Client",
            AssetColumn::Name => "Name",
            // The asset's type is its node type (#67): the same records.
            AssetColumn::Type => "Node type",
            AssetColumn::Serial => "Serial",
            AssetColumn::Hostname => "Hostname",
            AssetColumn::Manufacturer => "Manufacturer",
            AssetColumn::Model => "Model",
            AssetColumn::Location => "Location",
            AssetColumn::WarrantyEnd => "Warranty end",
            AssetColumn::Source => "Source",
            AssetColumn::OutsideId => "Outside id",
            AssetColumn::Active => "Active",
            AssetColumn::Notes => "Notes",
        }
    }
    /// Other headers taken as this column when a file has no remembered mapping.
    fn aliases(self) -> &'static [&'static str] {
        match self {
            AssetColumn::Client => &["customer", "company", "client name", "organization", "organisation"],
            AssetColumn::Name => &["asset", "asset name", "device", "device name", "computer", "computer name"],
            AssetColumn::Type => &["type", "asset type", "device type", "kind", "node"],
            AssetColumn::Serial => &["serial number", "serial no", "serial #", "s/n", "service tag"],
            AssetColumn::Hostname => &["host name", "host", "dns name"],
            AssetColumn::Manufacturer => &["make", "vendor", "brand"],
            AssetColumn::Model => &["model number", "product"],
            AssetColumn::Location => &["site", "office"],
            AssetColumn::WarrantyEnd => &["warranty", "warranty ends", "warranty expires", "warranty expiry", "warranty end date"],
            AssetColumn::Source => &[],
            AssetColumn::OutsideId => &["external id", "outside id", "rmm id", "device id"],
            AssetColumn::Active => &["status", "state"],
            AssetColumn::Notes => &["note", "comments", "description"],
        }
    }
}

/// Where one column of a file goes: a fixed column, a custom field (`type_name` and `field`),
/// or nowhere (`column` None and `field` empty).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssetColumnMap {
    pub header: String,
    pub column: Option<AssetColumn>,
    pub type_name: String,
    pub field: String,
}

impl AssetColumnMap {
    pub fn ignored(&self) -> bool {
        self.column.is_none() && self.field.trim().is_empty()
    }
}

/// What to do with a row that matches an asset already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AssetImportMode {
    /// Change the asset to what the row says.
    #[default]
    Update,
    /// Leave it as it is.
    Skip,
    /// Match nothing: every row is a new asset.
    Add,
}

impl AssetImportMode {
    pub fn key(self) -> &'static str {
        match self {
            AssetImportMode::Update => "update",
            AssetImportMode::Skip => "skip",
            AssetImportMode::Add => "add",
        }
    }
    pub fn from_key(s: &str) -> AssetImportMode {
        match s {
            "skip" => AssetImportMode::Skip,
            "add" => AssetImportMode::Add,
            _ => AssetImportMode::Update,
        }
    }
}

/// The choices made on the import screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AssetImportOptions {
    /// The mapping chosen on screen; None: the one remembered for this layout, else automatic.
    pub mapping: Option<Vec<AssetColumnMap>>,
    /// Every row goes to this client (the file's client column is then not read).
    pub client_id: Option<Id>,
    pub mode: AssetImportMode,
    /// Add types the file names that do not exist yet (with its `Type: Field` columns as text
    /// fields) instead of refusing those rows.
    pub create_types: bool,
    /// Add clients the file names that do not exist (and are not the same as one that does, #88)
    /// instead of refusing those rows.
    #[serde(default)]
    pub create_clients: bool,
    /// How the file writes dates (#71).
    #[serde(default)]
    pub date_format: AssetDateFormat,
    /// Refuse the whole file when any row has an error (else the good rows import, #71).
    #[serde(default)]
    pub refuse_on_error: bool,
    /// Move every asset whose serial belongs to another client to the row's client (#71).
    #[serde(default)]
    pub move_conflicts: bool,
    /// Rows (file line numbers) whose serial conflict is moved to the row's client.
    #[serde(default)]
    pub move_rows: Vec<i64>,
}

/// One row of a file as the mapping reads it. A fixed column the file does not have is None (the
/// asset keeps what it has); a blank cell is Some("") (clears it).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AssetImportRecord {
    /// The row's line in the file (the header is row 1).
    pub row: usize,
    pub fixed: Vec<(AssetColumn, String)>,
    /// (type name, field name, value) for every custom field column.
    pub values: Vec<(String, String, String)>,
}

impl AssetImportRecord {
    pub fn get(&self, c: AssetColumn) -> Option<&str> {
        self.fixed.iter().find(|(k, _)| *k == c).map(|(_, v)| v.as_str())
    }
    /// True when every mapped cell is blank (such rows are not counted).
    pub fn blank(&self) -> bool {
        self.fixed.iter().all(|(_, v)| v.trim().is_empty()) && self.values.iter().all(|(_, _, v)| v.trim().is_empty())
    }
}

// ---------------------------------------------------------------- CSV out

/// A cell a spreadsheet would run as a formula gets a leading `'`.
pub fn asset_cell_escape(s: &str) -> String {
    match s.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{s}"),
        _ => s.to_string(),
    }
}

/// The export's `'` taken off again (only before what it was put there for).
pub fn asset_cell_unescape(s: &str) -> String {
    let mut it = s.chars();
    if it.next() == Some('\'') && matches!(it.next(), Some('=' | '+' | '-' | '@' | '\t' | '\r')) {
        s[1..].to_string()
    } else {
        s.to_string()
    }
}

/// A table as CSV bytes: UTF-8 with a byte-order mark, every cell escaped, CRLF line ends.
pub fn asset_csv_bytes(rows: &[Vec<String>]) -> Vec<u8> {
    let mut s = String::from("\u{feff}");
    for r in rows {
        s.push_str(&csv_row(&r.iter().map(|c| asset_cell_escape(c)).collect::<Vec<_>>()));
    }
    s.into_bytes()
}

// ---------------------------------------------------------------- CSV in

const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// The file's text: UTF-8 (its mark dropped), else Windows-1252.
pub fn asset_decode_text(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| if (0x80..0xA0).contains(&c) { CP1252[(c - 0x80) as usize] } else { c as char }).collect(),
    }
}

/// The separator the header line uses most (outside quotes): comma, semicolon or tab.
fn separator(text: &str) -> char {
    let line = text.lines().next().unwrap_or("");
    let mut quoted = false;
    let (mut comma, mut semi, mut tab) = (0, 0, 0);
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => comma += 1,
            ';' if !quoted => semi += 1,
            '\t' if !quoted => tab += 1,
            _ => {}
        }
    }
    if semi > comma && semi >= tab {
        ';'
    } else if tab > comma && tab > semi {
        '\t'
    } else {
        ','
    }
}

/// A CSV file as rows of cells (RFC 4180: quotes, doubled quotes, line breaks inside quotes;
/// CRLF or LF). Cells keep their spaces; the export's formula `'` is taken off.
pub fn asset_csv_parse(bytes: &[u8]) -> Result<Vec<Vec<String>>, String> {
    let text = asset_decode_text(bytes);
    let sep = separator(&text);
    let mut rows: Vec<Vec<String>> = vec![];
    let mut row: Vec<String> = vec![];
    let mut cell = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let mut chars = text.chars().peekable();
    let finish = |cell: &mut String, was_quoted: &mut bool, row: &mut Vec<String>| {
        let c = std::mem::take(cell);
        row.push(asset_cell_unescape(&c));
        *was_quoted = false;
    };
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() && !was_quoted => {
                quoted = true;
                was_quoted = true;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                finish(&mut cell, &mut was_quoted, &mut row);
                rows.push(std::mem::take(&mut row));
            }
            x if x == sep => finish(&mut cell, &mut was_quoted, &mut row),
            x => cell.push(x),
        }
    }
    if quoted {
        return Err("The file ends inside a quoted cell (a \" is missing). Check the file and save it again.".into());
    }
    if !cell.is_empty() || !row.is_empty() {
        finish(&mut cell, &mut was_quoted, &mut row);
        rows.push(row);
    }
    // Rows with nothing in them are not rows.
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    Ok(rows)
}

// ---------------------------------------------------------------- mapping

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The layout of a file: its headers, trimmed and ignoring case.
pub fn asset_layout_key(headers: &[String]) -> String {
    headers.iter().map(|h| norm(h)).collect::<Vec<_>>().join("\u{1f}")
}

/// The mapping a file's headers give by themselves: a fixed column's name (or a common other
/// name), `Type: Field` for a custom field, else ignored. Each fixed column is taken once.
pub fn asset_auto_map(headers: &[String]) -> Vec<AssetColumnMap> {
    let mut taken: Vec<AssetColumn> = vec![];
    headers
        .iter()
        .map(|h| {
            let n = norm(h);
            let fixed = AssetColumn::ALL.into_iter().find(|c| !taken.contains(c) && (norm(c.label()) == n));
            let fixed = fixed.or_else(|| AssetColumn::ALL.into_iter().find(|c| !taken.contains(c) && c.aliases().contains(&n.as_str())));
            if let Some(c) = fixed {
                taken.push(c);
                return AssetColumnMap { header: h.clone(), column: Some(c), ..Default::default() };
            }
            match h.split_once(':') {
                Some((t, f)) if !t.trim().is_empty() && !f.trim().is_empty() => AssetColumnMap { header: h.clone(), column: None, type_name: t.trim().to_string(), field: f.trim().to_string() },
                _ => AssetColumnMap { header: h.clone(), ..Default::default() },
            }
        })
        .collect()
}

/// Checks a mapping against the file's headers and the options: one entry per header in order,
/// each fixed column at most once, Name and Type mapped, Client mapped unless a client was
/// chosen for the whole file, a custom field names its type.
pub fn asset_check_mapping(headers: &[String], mapping: &[AssetColumnMap], client_chosen: bool) -> Result<(), String> {
    if mapping.len() != headers.len() || mapping.iter().zip(headers).any(|(m, h)| norm(&m.header) != norm(h)) {
        return Err("The column mapping does not fit this file's columns. Map the columns again.".into());
    }
    let mut seen: Vec<AssetColumn> = vec![];
    for m in mapping {
        if let Some(c) = m.column {
            if seen.contains(&c) {
                return Err(format!("Two columns are mapped to {}. Map one of them to something else or to Not imported.", c.label()));
            }
            seen.push(c);
        } else if !m.field.trim().is_empty() && m.type_name.trim().is_empty() {
            return Err(format!("The column {} is mapped to a field without a type.", m.header));
        }
    }
    for need in [AssetColumn::Name, AssetColumn::Type] {
        if !seen.contains(&need) {
            return Err(format!("Map a column to {} (every asset needs one).", need.label()));
        }
    }
    if !client_chosen && !seen.contains(&AssetColumn::Client) {
        return Err("Map a column to Client, or choose one client for the whole file.".into());
    }
    Ok(())
}

/// The file's data rows as records (the first row is the header). Refuses more than 20,000.
pub fn asset_records(rows: &[Vec<String>], mapping: &[AssetColumnMap]) -> Result<Vec<AssetImportRecord>, String> {
    let data = rows.get(1..).unwrap_or(&[]);
    if data.len() > ASSET_IMPORT_MAX_ROWS {
        return Err(format!("The file has {} rows; an import takes at most {}. Split it into smaller files.", data.len(), fmt_count(ASSET_IMPORT_MAX_ROWS)));
    }
    Ok(data
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let cell = |i: usize| r.get(i).map(|c| c.trim().to_string()).unwrap_or_default();
            let mut rec = AssetImportRecord { row: k + 2, ..Default::default() };
            for (i, m) in mapping.iter().enumerate() {
                if let Some(c) = m.column {
                    rec.fixed.push((c, cell(i)));
                } else if !m.field.trim().is_empty() {
                    rec.values.push((m.type_name.trim().to_string(), m.field.trim().to_string(), cell(i)));
                }
            }
            rec
        })
        .filter(|r| !r.blank())
        .collect())
}

fn fmt_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// How the file writes dates (#71): the import asks, since 03/04/2027 is March 4 in the US and
/// 3 April in Trinidad, Guyana and the wider Caribbean. YYYY-MM-DD is always accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AssetDateFormat {
    /// YYYY-MM-DD only.
    Iso,
    /// MM/DD/YYYY (as Excel in the US writes it).
    #[default]
    MonthFirst,
    /// DD/MM/YYYY.
    DayFirst,
}

impl AssetDateFormat {
    pub fn label(self) -> &'static str {
        match self {
            AssetDateFormat::Iso => "YYYY-MM-DD",
            AssetDateFormat::MonthFirst => "MM/DD/YYYY",
            AssetDateFormat::DayFirst => "DD/MM/YYYY",
        }
    }
}

/// A warranty date as files write it: 2027-06-30 always, else the file's chosen format (month
/// first or day first). A date that does not fit the chosen format is an error, never guessed.
/// Blank is None.
pub fn asset_import_date(text: &str, format: AssetDateFormat) -> Result<Option<String>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if let Ok(d) = parse_date(t) {
        return Ok(Some(date_text(d)));
    }
    // An Excel date-time written as text: take the date.
    let first = t.split([' ', 'T']).next().unwrap_or(t);
    if let Ok(d) = parse_date(first) {
        return Ok(Some(date_text(d)));
    }
    let pattern = match format {
        AssetDateFormat::Iso => None,
        AssetDateFormat::MonthFirst => Some("%m/%d/%Y"),
        AssetDateFormat::DayFirst => Some("%d/%m/%Y"),
    };
    let norm = first.replace(['.', '-'], "/");
    let four_digit_year = norm.rsplit('/').next().is_some_and(|y| y.len() == 4);
    pattern
        .filter(|_| four_digit_year)
        .and_then(|p| NaiveDate::parse_from_str(&norm, p).ok())
        .map(|d| Some(date_text(d)))
        .ok_or_else(|| format!("Warranty end: {t} is not a {} date (the format chosen for this file). Write it as 2027-06-30, or choose the file's date format.", format.label()))
}

/// "yes", "active", "true", "1" or blank: active; "no", "retired", "inactive", "false", "0":
/// retired.
pub fn asset_import_active(text: &str) -> Result<bool, String> {
    match text.trim().to_lowercase().as_str() {
        "" | "yes" | "y" | "true" | "1" | "active" => Ok(true),
        "no" | "n" | "false" | "0" | "retired" | "inactive" => Ok(false),
        x => Err(format!("Active: write yes or no (not {x}).")),
    }
}

/// The source column as the import reads it: the outside system an outside id belongs to
/// (lower case), or None for a person's or an import's own asset.
pub fn asset_import_source(text: &str) -> Option<String> {
    match text.trim().to_lowercase().as_str() {
        "" | "manual" | "import" | "by hand" => None,
        x => Some(x.to_string()),
    }
}

/// Where an asset came from (#68): added by a person, by Level, by Action1, or by an import.
pub fn asset_source_label(source: &str) -> &'static str {
    match source {
        "level" => "Level",
        "action1" => "Action1",
        "import" => "Import",
        _ => "Manual",
    }
}

/// What an import does with one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetImportStatus {
    New,
    Updated,
    Unchanged,
    /// Matches an asset, which is left as it is (Skip matches).
    Skipped,
    /// The serial belongs to an asset of another client: not imported unless moved (#71).
    Conflict,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssetImportCounts {
    pub new: i64,
    pub updated: i64,
    pub unchanged: i64,
    pub skipped: i64,
    pub errors: i64,
    /// Rows whose serial belongs to another client, left out unless moved (#71).
    #[serde(default)]
    pub conflicts: i64,
}

impl AssetImportCounts {
    pub fn add(&mut self, s: AssetImportStatus) {
        match s {
            AssetImportStatus::New => self.new += 1,
            AssetImportStatus::Updated => self.updated += 1,
            AssetImportStatus::Unchanged => self.unchanged += 1,
            AssetImportStatus::Skipped => self.skipped += 1,
            AssetImportStatus::Error => self.errors += 1,
            AssetImportStatus::Conflict => self.conflicts += 1,
        }
    }
}

/// One row of the preview: what happens to it and why, in a sentence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetImportRowView {
    pub row: i64,
    pub status: AssetImportStatus,
    pub client: String,
    pub name: String,
    /// "outside id", "serial", "client and name", or empty.
    pub matched_by: String,
    pub reason: String,
}

/// What an import would do, before anything is saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AssetImportPreview {
    pub file_name: String,
    pub headers: Vec<String>,
    pub mapping: Vec<AssetColumnMap>,
    /// "remembered" (this layout was mapped before), "automatic" or "chosen".
    pub mapping_from: String,
    /// Why the mapping cannot be used yet (then there are no rows).
    pub problem: Option<String>,
    pub counts: AssetImportCounts,
    pub rows: Vec<AssetImportRowView>,
    /// Node types the import adds (Create missing types).
    pub types_to_add: Vec<String>,
    /// Clients the import adds (Create missing clients, #88).
    #[serde(default)]
    pub clients_to_add: Vec<String>,
}

/// The page's sort (#68): every column sorts; ties fall back to client, name and id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AssetSortColumn {
    /// Client, then name.
    #[default]
    Default,
    Name,
    Client,
    Type,
    Serial,
    Hostname,
    /// Manufacturer, then model.
    Model,
    Location,
    Warranty,
    Source,
    LastSeen,
    Active,
}

impl AssetSortColumn {
    pub const ALL: [AssetSortColumn; 12] = [
        AssetSortColumn::Default,
        AssetSortColumn::Name,
        AssetSortColumn::Client,
        AssetSortColumn::Type,
        AssetSortColumn::Serial,
        AssetSortColumn::Hostname,
        AssetSortColumn::Model,
        AssetSortColumn::Location,
        AssetSortColumn::Warranty,
        AssetSortColumn::Source,
        AssetSortColumn::LastSeen,
        AssetSortColumn::Active,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AssetSort {
    pub column: AssetSortColumn,
    pub descending: bool,
}

/// Active, retired, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AssetState {
    #[default]
    Active,
    Retired,
    All,
}

/// The page's filters (#68).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AssetListQuery {
    /// Name, serial, hostname, notes, and any field's value (an IP address kept in a field).
    pub text: String,
    pub client_id: Option<Id>,
    pub type_id: Option<Id>,
    /// Only assets of billable node types (true) or of the others (false).
    pub billable: Option<bool>,
    /// "manual", "level", "action1" or "import".
    pub source: Option<String>,
    pub state: AssetState,
    /// Only warranties ending from today to this many days ahead.
    pub warranty_days: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn formula_looking_cells_are_escaped_and_come_back() {
        for x in ["=SUM(A1)", "+1", "-5", "@cmd", "\tx", "\rx"] {
            let e = asset_cell_escape(x);
            assert!(e.starts_with('\''), "{x:?}");
            assert_eq!(asset_cell_unescape(&e), x);
        }
        for x in ["Acme", "5-port switch", "a=b", "", "'quoted'"] {
            assert_eq!(asset_cell_escape(x), x);
            assert_eq!(asset_cell_unescape(x), x);
        }
        let b = asset_csv_bytes(&[s(&["Name", "Notes"]), s(&["=HYPERLINK(\"x\")", "say \"hi\", ok"])]);
        assert!(b.starts_with(&[0xEF, 0xBB, 0xBF]), "UTF-8 with BOM");
        let t = String::from_utf8(b[3..].to_vec()).unwrap();
        assert_eq!(t, "Name,Notes\r\n\"'=HYPERLINK(\"\"x\"\")\",\"say \"\"hi\"\", ok\"\r\n");
    }

    #[test]
    fn csv_reads_back_what_the_export_writes() {
        let rows = vec![s(&["Client", "Name", "Notes"]), s(&["Acme, Inc.", "=1+1", "two\nlines \"quoted\""]), s(&["Bé", "-PC", ""])];
        let back = asset_csv_parse(&asset_csv_bytes(&rows)).unwrap();
        assert_eq!(back, rows);
        // LF only, a trailing blank line, and semicolons.
        assert_eq!(asset_csv_parse(b"a;b\n1;2\n\n").unwrap(), vec![s(&["a", "b"]), s(&["1", "2"])]);
        assert_eq!(asset_csv_parse(b"a\tb\r\n1\t2").unwrap(), vec![s(&["a", "b"]), s(&["1", "2"])]);
        assert!(asset_csv_parse(b"a,b\n\"open").unwrap_err().contains("quoted"));
        // Windows-1252 from Excel's plain CSV.
        assert_eq!(asset_csv_parse(b"Name\nCaf\xe9 \x80").unwrap()[1][0], "Café €");
    }

    #[test]
    fn headers_map_themselves_and_the_export_needs_no_mapping() {
        let mut h: Vec<String> = AssetColumn::ALL.iter().map(|c| c.label().to_string()).collect();
        h.push("PC: Memory GB".into());
        h.push("Something else".into());
        let m = asset_auto_map(&h);
        for (k, c) in AssetColumn::ALL.iter().enumerate() {
            assert_eq!(m[k].column, Some(*c));
        }
        assert_eq!((m[13].type_name.as_str(), m[13].field.as_str()), ("PC", "Memory GB"));
        assert!(m[14].ignored());
        asset_check_mapping(&h, &m, false).unwrap();
        // Other common names; a column is taken once.
        let m = asset_auto_map(&s(&["Customer", "Device Name", "Serial Number", "Serial", "Asset type"]));
        assert_eq!(m.iter().map(|x| x.column).collect::<Vec<_>>(), vec![Some(AssetColumn::Client), Some(AssetColumn::Name), Some(AssetColumn::Serial), None, Some(AssetColumn::Type)]);
        assert_eq!(asset_layout_key(&s(&[" Name ", "SERIAL"])), asset_layout_key(&s(&["name", "serial"])));
    }

    #[test]
    fn a_mapping_needs_name_type_and_a_client() {
        let h = s(&["Name", "Type", "Client"]);
        let m = asset_auto_map(&h);
        asset_check_mapping(&h, &m, false).unwrap();
        let no_client = asset_auto_map(&s(&["Name", "Type"]));
        assert!(asset_check_mapping(&s(&["Name", "Type"]), &no_client, false).unwrap_err().contains("Client"));
        asset_check_mapping(&s(&["Name", "Type"]), &no_client, true).unwrap();
        let mut twice = m.clone();
        twice[2].column = Some(AssetColumn::Name);
        assert!(asset_check_mapping(&h, &twice, false).unwrap_err().contains("Two columns"));
        assert!(asset_check_mapping(&s(&["Other"]), &m, false).unwrap_err().contains("does not fit"));
    }

    #[test]
    fn records_take_the_mapped_cells_and_blank_rows_are_dropped() {
        let rows = vec![s(&["Name", "Type", "PC: RAM", "Skip"]), s(&["PC-1", "PC", " 16 ", "x"]), s(&["", "", "", "y"])];
        let r = asset_records(&rows, &asset_auto_map(&rows[0])).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].row, 2);
        assert_eq!(r[0].get(AssetColumn::Name), Some("PC-1"));
        assert_eq!(r[0].get(AssetColumn::Notes), None, "a column the file does not have is left alone");
        assert_eq!(r[0].values, vec![("PC".into(), "RAM".into(), "16".into())]);
        let big: Vec<Vec<String>> = std::iter::once(s(&["Name"])).chain((0..20_001).map(|i| vec![format!("A{i}")])).collect();
        assert!(asset_records(&big, &asset_auto_map(&big[0])).unwrap_err().contains("20,000"));
        assert_eq!(asset_records(&big[..20_001], &asset_auto_map(&big[0])).unwrap().len(), 20_000);
    }

    #[test]
    fn dates_active_and_source_as_files_write_them() {
        let m = AssetDateFormat::MonthFirst;
        assert_eq!(asset_import_date("2027-06-30", m).unwrap().as_deref(), Some("2027-06-30"));
        assert_eq!(asset_import_date("6/30/2027", m).unwrap().as_deref(), Some("2027-06-30"));
        assert_eq!(asset_import_date("2027-06-30 00:00:00", m).unwrap().as_deref(), Some("2027-06-30"));
        assert_eq!(asset_import_date(" ", m).unwrap(), None);
        assert!(asset_import_date("soon", m).is_err());
        // Day first (#71): 03/04/2027 is 3 April; a date that fails the chosen format is an
        // error, never guessed the other way.
        let dmy = AssetDateFormat::DayFirst;
        assert_eq!(asset_import_date("03/04/2027", dmy).unwrap().as_deref(), Some("2027-04-03"));
        assert_eq!(asset_import_date("30/06/2027", dmy).unwrap().as_deref(), Some("2027-06-30"));
        assert_eq!(asset_import_date("30.06.2027", dmy).unwrap().as_deref(), Some("2027-06-30"));
        assert!(asset_import_date("06/30/2027", dmy).unwrap_err().contains("DD/MM/YYYY"));
        assert_eq!(asset_import_date("03/04/2027", m).unwrap().as_deref(), Some("2027-03-04"));
        assert!(asset_import_date("30/06/2027", m).is_err());
        assert!(asset_import_date("30/06/27", dmy).is_err(), "two-digit years are not guessed");
        // YYYY-MM-DD only: anything else is an error; ISO is always accepted.
        let iso = AssetDateFormat::Iso;
        assert!(asset_import_date("6/30/2027", iso).is_err());
        assert_eq!(asset_import_date("2027-06-30", iso).unwrap().as_deref(), Some("2027-06-30"));
        assert_eq!(asset_import_date("2027-06-30", dmy).unwrap().as_deref(), Some("2027-06-30"));
        assert!(asset_import_active("Yes").unwrap() && !asset_import_active("retired").unwrap() && asset_import_active("").unwrap());
        assert!(asset_import_active("maybe").is_err());
        assert_eq!(asset_import_source(" Level "), Some("level".into()));
        assert_eq!(asset_import_source("Manual"), None);
        assert_eq!(asset_import_source("import"), None);
    }
}
