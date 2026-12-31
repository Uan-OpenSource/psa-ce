//! The Assets page, export and imports (#68) through the server's commands and the role guard.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa68";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb68";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(m) if m.contains(words))
}

fn xlsx(rows: &[&[&str]], date_col: Option<(usize, f64)>) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            if let Ok(n) = v.parse::<f64>() {
                ws.write_number(r as u32, c as u16, n).unwrap();
            } else {
                ws.write_string(r as u32, c as u16, *v).unwrap();
            }
        }
    }
    if let Some((c, serial)) = date_col {
        let f = rust_xlsxwriter::Format::new().set_num_format("yyyy-mm-dd");
        ws.write_number_with_format(1, c as u16, serial, &f).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

/// An Excel workbook imports like a CSV: numbers without ".0", a date cell as a date.
#[test]
fn an_excel_workbook_imports() {
    let s = sample_server();
    sign_in(&s, A, "jamie");
    let client = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["name"].as_str().unwrap().to_string();
    // 46568 is 2027-06-30 in Excel's days.
    let book = xlsx(&[&["Client", "Name", "Node type", "Serial", "Warranty end", "PC: Memory GB"], &[&client, "XL-PC-01", "PC", "12345", "", "16"]], Some((4, 46568.0)));
    let args = json!({ "fileName": "devices.xlsx", "data": base64_of(&book), "options": { "mapping": null, "client_id": null, "mode": "update", "create_types": false } });
    let p = s.call(A, None, "asset_import_preview", &args).unwrap();
    assert_eq!(p["counts"]["new"], 1, "{p}");
    let mut confirm = args.clone();
    confirm["expect"] = p["counts"].clone();
    let done = s.call(A, None, "asset_import_confirm", &confirm).unwrap();
    assert!(done["said"].as_str().unwrap().starts_with("Imported devices.xlsx: 1 added"), "{done}");
    let page = s.call(A, None, "asset_list", &json!({ "query": { "text": "XL-PC-01", "client_id": null, "type_id": null, "billable": null, "source": "import", "state": "active", "warranty_days": null }, "sort": { "column": "default", "descending": false }, "offset": 0, "limit": 10 })).unwrap();
    let row = &page["rows"][0];
    assert_eq!((row["serial"].as_str(), row["warranty_end"].as_str(), row["source_label"].as_str()), (Some("12345"), Some("Jun 30, 2027"), Some("Import")), "{row}");
    let a = s.call(A, None, "asset_detail", &json!({ "id": row["id"] })).unwrap();
    assert!(a["fields"].as_array().unwrap().iter().any(|f| f["name"] == "Memory GB" && f["value"] == "16"), "{a}");
    // A file that is neither: a sentence.
    assert!(refused(s.call(A, None, "asset_import_preview", &json!({ "fileName": "x.pdf", "data": base64_of(b"%PDF"), "options": { "mapping": null, "client_id": null, "mode": "update", "create_types": false } })), "CSV file or an Excel"));
}

/// Importing needs "Assets: import" (Manager and Admin); a technician sees and exports the list
/// but is refused every import command; Finance edits node types from Settings > Node types.
#[test]
fn imports_need_their_own_permission() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    sign_in(&s, B, "skyler");
    let q = json!({ "query": { "text": "", "client_id": null, "type_id": null, "billable": null, "source": null, "state": "all", "warranty_days": null }, "sort": { "column": "client", "descending": true } });
    let f = s.call(A, None, "export_assets", &q).unwrap();
    assert_eq!(f["folder"], "Exports");
    let csv = unbase64(f["data"].as_str().unwrap()).unwrap();
    assert!(csv.starts_with(&[0xEF, 0xBB, 0xBF]));
    let args = json!({ "fileName": "a.csv", "data": base64_of(&csv), "options": { "mapping": null, "client_id": null, "mode": "update", "create_types": false } });
    for c in ["asset_import_preview", "asset_import_template", "asset_import_batches"] {
        assert!(refused(s.call(A, None, c, &args), "Assets: import"), "{c}");
    }
    assert!(refused(s.call(A, None, "undo_asset_import", &json!({ "batchId": 1 })), "Assets: import"));
    assert!(refused(s.call(B, None, "asset_import_preview", &args), "Assets: import"));
    // The export imports back unchanged (as an administrator).
    sign_in(&s, A, "avery");
    let p = s.call(A, None, "asset_import_preview", &args).unwrap();
    assert_eq!(p["counts"]["new"].as_i64().unwrap() + p["counts"]["updated"].as_i64().unwrap() + p["counts"]["errors"].as_i64().unwrap(), 0, "{}", p["rows"]);
    // Node types: Finance adds one in Settings > Node types; a technician may not.
    let id = s.call(B, None, "save_node_type", &json!({ "item": { "id": 0, "name": "Kiosk", "retired": false, "billable": true } })).unwrap().as_i64().unwrap();
    let t = s.call(B, None, "node_settings", &json!({})).unwrap();
    assert!(t.to_string().contains("Kiosk"));
    s.call(B, None, "save_node_type", &json!({ "item": { "id": id, "name": "Kiosk PC", "retired": false, "billable": false } })).unwrap();
    let types = s.call(A, None, "asset_types", &json!({})).unwrap();
    let k = types.as_array().unwrap().iter().find(|t| t["id"] == id).unwrap();
    assert_eq!((k["name"].as_str(), k["billable"].as_bool()), (Some("Kiosk PC"), Some(false)), "the same record Asset types shows");
    sign_in(&s, A, "robin");
    assert!(refused(s.call(A, None, "save_node_type", &json!({ "item": { "id": 0, "name": "X", "retired": false, "billable": true } })), "Node billing: edit"));
}

/// #88: creating the file's missing clients needs Clients: create as well as Assets: import.
#[test]
fn creating_missing_clients_in_an_import_needs_clients_create() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let role = s.call(A, None, "save_role", &json!({ "id": null, "name": "Importer", "permissions": ["assets.view", "action.import_assets", "assets.create", "clients.view"] })).unwrap().as_i64().unwrap();
    s.call(A, None, "add_user", &json!({ "name": "Ida Import", "username": "ida", "password": crate::tests::PW, "roleIds": [role], "email": "" })).unwrap();
    sign_in(&s, B, "ida");
    let file = base64_of(b"Client,Name,Node type\nBrand New Co,NEW-PC-1,PC\n");
    let opts = |create: bool| json!({ "mapping": null, "client_id": null, "mode": "update", "create_types": false, "create_clients": create });
    // Off: the row is an error that says how to fix it.
    let off = s.call(B, None, "asset_import_preview", &json!({ "fileName": "n.csv", "data": file, "options": opts(false) })).unwrap();
    assert_eq!(off["counts"]["errors"], 1);
    assert!(refused(s.call(B, None, "asset_import_preview", &json!({ "fileName": "n.csv", "data": file, "options": opts(true) })), "Clients and contacts: create"));
    // An administrator sees the new client in the preview and makes it on confirm.
    let p = s.call(A, None, "asset_import_preview", &json!({ "fileName": "n.csv", "data": file, "options": opts(true) })).unwrap();
    assert_eq!(p["clients_to_add"], json!(["Brand New Co"]), "{p}");
    s.call(A, None, "asset_import_confirm", &json!({ "fileName": "n.csv", "data": file, "options": opts(true), "expect": p["counts"] })).unwrap();
    let found = s.call(A, None, "list_clients", &json!({ "text": "Brand New" })).unwrap();
    assert_eq!(found.as_array().unwrap().len(), 1);
}

#[test]
fn a_level_asset_lists_the_alerts_below_the_minimum_that_opened_no_ticket() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let (asset, client) = {
        let mut d = lk(&s.desk);
        let client: Id = d.client_names().unwrap()[0].0;
        let (id, _) = d.import_asset_host("level", "dev-below", client, "workstation", "ACME-WS-01", "acme-ws-01", "SER-1", None, now()).unwrap();
        (id, client)
    };
    assert!(s.call(A, None, "asset_detail", &json!({ "id": asset })).unwrap()["alerts_below"].as_array().unwrap().is_empty());
    {
        let mut d = lk(&s.desk);
        let mut set = d.level_settings().unwrap().0;
        set.alert_min_severity = "critical".into();
        d.set_level_settings(&set, None, None).unwrap();
        let alert = psa_core::LevelAlert { id: "al-below".into(), device_id: "dev-below".into(), device_hostname: "H".into(), name: "Low disk space".into(), description: String::new(), payload: String::new(), severity: "warning".into(), is_resolved: false };
        assert_eq!(d.level_open_alert(&alert, client, false, now()).unwrap().0, None);
    }
    let a = s.call(A, None, "asset_detail", &json!({ "id": asset })).unwrap();
    let below = a["alerts_below"].as_array().unwrap();
    assert_eq!(below.len(), 1);
    assert_eq!(below[0]["name"], "Low disk space");
    assert_eq!(below[0]["severity"], "warning");
}
