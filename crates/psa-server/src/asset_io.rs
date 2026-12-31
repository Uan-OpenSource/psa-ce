//! The Assets page, its CSV export and imports (#68): the list across clients, an asset to
//! edit, the export of the filtered list (to the documents folder's Exports, or a path the
//! person chose), the template, and imports of CSV or Excel files with a preview, the batch
//! history and undo. Node types are asset types (#67); Settings > Node types adds and renames
//! them here too (`save_node_type`).

use super::*;

#[derive(Serialize)]
pub(crate) struct AssetRowView {
    id: Id,
    client_id: Id,
    client: String,
    name: String,
    type_name: String,
    billable: bool,
    serial: String,
    hostname: String,
    /// "Dell OptiPlex 7010".
    make_model: String,
    location: String,
    warranty: WarrantyState,
    /// "Jun 30, 2027", or empty.
    warranty_end: String,
    source: String,
    source_label: String,
    /// "level dev-1", or empty.
    outside: String,
    retired: bool,
    /// "Dec 14 10:38", or empty.
    last_seen: String,
}

#[derive(Serialize)]
pub(crate) struct AssetPage {
    rows: Vec<AssetRowView>,
    total: i64,
    offset: i64,
}

pub(crate) fn asset_list(s: &Ctx, query: AssetListQuery, sort: AssetSort, offset: i64, limit: i64) -> R<AssetPage> {
    let d = s.desk()?;
    let n = now();
    let today = d.today(n)?;
    let (rows, total) = d.asset_list(&query, sort, offset, limit, n)?;
    let rows = rows
        .into_iter()
        .map(|r| {
            let a = r.asset;
            let (warranty, _) = warranty(a.warranty_end.as_deref(), today);
            AssetRowView {
                id: a.id,
                client_id: a.client_id,
                client: r.client,
                type_name: r.type_name,
                billable: r.billable,
                serial: a.serial,
                hostname: a.hostname,
                make_model: [a.manufacturer.trim(), a.model.trim()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" "),
                location: r.location,
                warranty,
                warranty_end: a.warranty_end.as_deref().and_then(|w| parse_date(w).ok()).map(fmt_date_short).unwrap_or_default(),
                source_label: asset_source_label(&a.source).to_string(),
                source: a.source,
                outside: match (a.external_source, a.external_id) {
                    (Some(x), Some(i)) => format!("{x} {i}"),
                    _ => String::new(),
                },
                retired: a.retired,
                last_seen: a.last_seen_at.map(|t| short_local(t, n)).unwrap_or_default(),
                name: a.name,
            }
        })
        .collect();
    Ok(AssetPage { rows, total, offset })
}

/// One asset with its type's fields, to edit on the Assets page.
pub(crate) fn asset_detail(s: &Ctx, id: Id) -> R<AssetView> {
    let d = s.desk()?;
    let a = d.asset(id)?;
    let types = d.asset_types()?;
    let locations = d.locations(a.client_id)?;
    let today = d.today(now())?;
    assets::asset_view(&d, a, &types, &locations, today)
}

#[derive(Serialize)]
pub(crate) struct AssetClient {
    id: Id,
    name: String,
}

/// What the page's filters and the add form choose from (with Assets: view alone).
#[derive(Serialize)]
pub(crate) struct AssetPicks {
    clients: Vec<AssetClient>,
    locations: Vec<Location>,
    types: Vec<AssetType>,
}

pub(crate) fn asset_picks(s: &Ctx) -> R<AssetPicks> {
    let d = s.desk()?;
    let clients: Vec<AssetClient> = d.list_clients("")?.into_iter().map(|c| AssetClient { id: c.id, name: c.name }).collect();
    let mut locations = vec![];
    for c in &clients {
        locations.extend(d.locations(c.id)?);
    }
    Ok(AssetPicks { clients, locations, types: d.asset_types()? })
}

/// The Exports folder of the documents folder (#48).
pub const EXPORTS_FOLDER: &str = "Exports";

/// The filtered list as CSV (the shell saves it in Exports, or where the person chose).
pub(crate) fn export_assets(s: &Ctx, query: AssetListQuery, sort: AssetSort) -> R<SavedFile> {
    let d = s.desk()?;
    let n = now();
    let table = d.asset_export_table(&query, sort, n)?;
    let name = format!("assets-{}.csv", date_text(d.today(n)?));
    Ok(SavedFile { folder: EXPORTS_FOLDER.into(), name, data: base64(&asset_csv_bytes(&table)) })
}

pub(crate) fn asset_import_template(s: &Ctx) -> R<SavedFile> {
    let t = s.desk()?.asset_import_template()?;
    Ok(SavedFile { folder: EXPORTS_FOLDER.into(), name: "asset-import-template.csv".into(), data: base64(&asset_csv_bytes(&t)) })
}

/// An Excel date serial (days since 1899-12-30) as 2027-06-30.
fn excel_date(serial: f64) -> String {
    let base = NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or_default();
    date_text(base + DateSpan::days(serial.floor() as i64))
}

fn number_text(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        format!("{}", f as i64)
    } else {
        format!("{f}")
    }
}

/// A file's cells, header first: CSV (by its text), or the first sheet of an Excel workbook.
pub(crate) fn asset_grid(file_name: &str, bytes: &[u8]) -> R<Vec<Vec<String>>> {
    let ext = file_name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let grid = match ext.as_str() {
        "csv" | "txt" => asset_csv_parse(bytes)?,
        "xlsx" | "xlsm" | "xls" | "ods" => {
            use calamine::{open_workbook_auto_from_rs, Data, Reader};
            let mut wb = open_workbook_auto_from_rs(std::io::Cursor::new(bytes.to_vec())).map_err(|x| format!("PSA cannot read {file_name} as an Excel workbook ({x}). Save it again from Excel, or as CSV."))?;
            let range = wb.worksheet_range_at(0).ok_or("The workbook has no sheet.")?.map_err(|x| format!("PSA cannot read the first sheet of {file_name} ({x})."))?;
            let (top, left) = range.start().unwrap_or((0, 0));
            let mut rows: Vec<Vec<String>> = (0..top).map(|_| vec![]).collect();
            for r in range.rows() {
                let mut row: Vec<String> = (0..left).map(|_| String::new()).collect();
                row.extend(r.iter().map(|c| match c {
                    Data::Empty => String::new(),
                    Data::String(s) => asset_cell_unescape(s),
                    Data::Int(i) => i.to_string(),
                    Data::Float(f) => number_text(*f),
                    Data::Bool(b) => if *b { "yes".into() } else { "no".into() },
                    Data::DateTime(t) => excel_date(t.as_f64()),
                    Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
                    Data::Error(_) => String::new(),
                }));
                rows.push(row);
            }
            rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
            rows
        }
        _ => return Err("Import a CSV file or an Excel workbook (.xlsx).".into()),
    };
    if grid.is_empty() {
        return Err(format!("{file_name} is empty."));
    }
    Ok(grid)
}

pub(crate) fn asset_import_preview(s: &Ctx, file_name: String, data: String, options: AssetImportOptions) -> R<AssetImportPreview> {
    if options.create_clients {
        s.access()?.require(Permission::Can(Area::Clients, Verb::Create))?;
    }
    let grid = asset_grid(&file_name, &unbase64(&data)?)?;
    s.desk()?.asset_import_preview(file_name.trim(), &grid, &options)
}

#[derive(Serialize)]
pub(crate) struct AssetImportDoneView {
    batch_id: Id,
    said: String,
}

pub(crate) fn asset_import_confirm(s: &Ctx, file_name: String, data: String, options: AssetImportOptions, expect: AssetImportCounts) -> R<AssetImportDoneView> {
    if options.create_clients {
        s.access()?.require(Permission::Can(Area::Clients, Verb::Create))?;
    }
    let grid = asset_grid(&file_name, &unbase64(&data)?)?;
    let by = s.me()?;
    let done = s.desk()?.asset_import_confirm(file_name.trim(), &grid, &options, expect, by, now())?;
    let c = done.counts;
    let mut said = format!("Imported {}: {} added, {} updated, {} unchanged", file_name.trim(), c.new, c.updated, c.unchanged);
    if c.skipped > 0 {
        said.push_str(&format!(", {} skipped", c.skipped));
    }
    if c.errors > 0 {
        said.push_str(&format!(", {} rows with errors left out", c.errors));
    }
    if c.conflicts > 0 {
        said.push_str(&format!(", {} serial conflicts left out", c.conflicts));
    }
    said.push('.');
    if !done.types_added.is_empty() {
        said.push_str(&format!(" New node types: {}.", done.types_added.join(", ")));
    }
    Ok(AssetImportDoneView { batch_id: done.batch_id, said })
}

#[derive(Serialize)]
pub(crate) struct AssetImportBatchView {
    id: Id,
    /// "Jamie Tech, Dec 14 10:38".
    who_when: String,
    file_name: String,
    mode: AssetImportMode,
    counts: AssetImportCounts,
    types_added: Vec<String>,
    /// "Undone by Avery Tech, Dec 14 11:02", or empty.
    undone: String,
    /// Only for the newest import not undone: None when it can be undone, else why not.
    undo_blocked: Option<String>,
    can_undo: bool,
}

pub(crate) fn asset_import_batches(s: &Ctx) -> R<Vec<AssetImportBatchView>> {
    let d = s.desk()?;
    let n = now();
    let list = d.asset_import_batches()?;
    let last = list.iter().find(|b| b.undone_at.is_none()).map(|b| b.id);
    list.into_iter()
        .map(|b| {
            let blocked = if Some(b.id) == last { d.asset_import_undo_blocked(b.id)? } else { None };
            Ok(AssetImportBatchView {
                id: b.id,
                who_when: format!("{}, {}", b.by.clone().unwrap_or_else(|| "the system".into()), short_local(b.at, n)),
                file_name: b.file_name,
                mode: b.mode,
                counts: b.counts,
                types_added: b.types_added,
                undone: b.undone_at.map(|t| format!("Undone by {}, {}", b.undone_by.clone().unwrap_or_else(|| "the system".into()), short_local(t, n))).unwrap_or_default(),
                can_undo: Some(b.id) == last && blocked.is_none(),
                undo_blocked: blocked,
            })
        })
        .collect()
}

pub(crate) fn undo_asset_import(s: &Ctx, batch_id: Id) -> R<String> {
    let by = s.me()?;
    let c = s.desk()?.undo_asset_import(batch_id, by, now())?;
    Ok(format!("Import undone: {} added assets taken out, {} changed assets put back.", c.new, c.updated))
}

/// Settings > Node types (#68): add, rename, retire a node type and tick it billable. A node
/// type is an asset type; its fields are kept (they are edited in Settings > Asset types).
#[derive(Serialize, Deserialize)]
pub(crate) struct NodeTypeForm {
    /// 0 for a new one.
    id: Id,
    name: String,
    retired: bool,
    billable: bool,
}

pub(crate) fn save_node_type(s: &Ctx, item: NodeTypeForm) -> R<Id> {
    let mut d = s.desk()?;
    if item.id == 0 {
        return d.save_asset_type(&AssetType { id: 0, name: item.name, fields: vec![], retired: item.retired, billable: item.billable });
    }
    let mut t = d.asset_type(item.id)?;
    // The billable tick first while the type can still take it; renaming or retiring keeps it.
    if t.billable != item.billable {
        d.set_node_type_billable(item.id, item.billable)?;
    }
    t.name = item.name;
    t.retired = item.retired;
    d.save_asset_type(&t)
}
