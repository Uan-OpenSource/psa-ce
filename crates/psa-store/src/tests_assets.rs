//! Assets (#37).

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC

fn setup() -> (Desk, Id, Id) {
    let d = Desk::open_in_memory().unwrap();
    let a = d.add_client("Acme", "555-0100").unwrap();
    let b = d.add_client("Brightline", "555-0101").unwrap();
    (d, a, b)
}

fn ws(client: Id, name: &str) -> AssetInput {
    AssetInput { client_id: client, type_id: 1, name: name.into(), ..Default::default() }
}

#[test]
fn types_start_with_the_common_kinds_and_fields_are_unique_and_retired() {
    let (mut d, _, _) = setup();
    let types = d.asset_types().unwrap();
    assert_eq!(types.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), vec!["Access point", "Edge device", "Firewall", "Laptop", "Mobile", "Network device", "Other", "PC", "Printer", "Server", "Switch", "Virtual server"]);
    // #67: the node types; the old Workstation and Phone or tablet were renamed PC and Mobile.
    assert_eq!(types.iter().filter(|t| t.billable).count(), 11, "every starting node type is billable; Network device is not");
    let mut lap = AssetType { id: 0, name: "Tablet".into(), fields: vec![AssetField { id: 0, name: "Encrypted".into(), kind: AssetFieldKind::YesNo, retired: false }], retired: false, billable: false };
    let id = d.save_asset_type(&lap).unwrap();
    assert!(d.save_asset_type(&AssetType { id: 0, name: "tablet".into(), fields: vec![], retired: false, billable: false }).unwrap_err().contains("already an asset type"));
    lap = d.asset_type(id).unwrap();
    lap.fields.push(AssetField { id: 0, name: "encrypted".into(), kind: AssetFieldKind::Text, retired: false });
    assert!(d.save_asset_type(&lap).is_err(), "two fields of one name");
    lap.fields.pop();
    lap.fields[0].retired = true;
    d.save_asset_type(&lap).unwrap();
    assert!(d.asset_type(id).unwrap().fields[0].retired);
    assert!(d.conn.execute("DELETE FROM asset_type_fields", []).is_err());
    assert!(d.conn.execute("DELETE FROM asset_types", []).is_err());
}

#[test]
fn assets_check_their_values_by_kind_and_refuse_unknown_fields() {
    let (mut d, a, b) = setup();
    let id = d.save_asset(&AssetInput { values: vec![("Memory GB".into(), "16".into()), ("Operating system".into(), "Windows 11".into())], warranty_end: "2027-01-05".into(), ..ws(a, "ACME-WS-01") }, NOW).unwrap();
    let got = d.asset(id).unwrap();
    assert_eq!(got.values.len(), 2);
    assert_eq!(got.warranty_end.as_deref(), Some("2027-01-05"));
    assert!(d.save_asset(&AssetInput { values: vec![("Memory GB".into(), "lots".into())], ..ws(a, "X") }, NOW).unwrap_err().contains("not a number"));
    assert!(d.save_asset(&AssetInput { values: vec![("Colour".into(), "red".into())], ..ws(a, "X") }, NOW).unwrap_err().contains("no field called Colour"));
    assert!(d.save_asset(&ws(a, " "), NOW).unwrap_err().contains("name"));
    assert!(d.save_asset(&AssetInput { warranty_end: "soon".into(), ..ws(a, "X") }, NOW).unwrap_err().starts_with("Warranty end"));
    let loc = d.add_location(&Location { id: 0, client_id: b, name: "Warehouse".into(), address: String::new() }).unwrap();
    assert!(d.save_asset(&AssetInput { location_id: Some(loc), ..ws(a, "X") }, NOW).unwrap_err().contains("this client's locations"));
    // A blank value clears; values not sent are kept.
    d.save_asset(&AssetInput { id, values: vec![("Memory GB".into(), " ".into())], ..ws(a, "ACME-WS-01") }, NOW).unwrap();
    assert_eq!(d.asset(id).unwrap().values.len(), 1);
    d.set_asset_retired(id, true, NOW).unwrap();
    assert!(d.client_assets(a, false, "").unwrap().is_empty());
    assert_eq!(d.client_assets(a, true, "ws-01").unwrap().len(), 1, "search by name, retired shown when asked");
    assert!(d.conn.execute("DELETE FROM assets", []).is_err());
}

/// #37: the import door adds, then updates the asset holding the same outside id.
#[test]
fn upsert_adds_then_updates_by_the_outside_id() {
    let (mut d, a, _) = setup();
    let lvl = |name: &str, os: &str| AssetInput { external_source: "level".into(), external_id: "dev-9".into(), values: vec![("Operating system".into(), os.into())], ..ws(a, name) };
    let (id, added) = d.upsert_asset(&lvl("ACME-WS-09", "Windows 10"), NOW).unwrap();
    assert!(added);
    let (again, added2) = d.upsert_asset(&lvl("ACME-WS-09 renamed", "Windows 11"), NOW + 60).unwrap();
    assert_eq!((again, added2), (id, false));
    let got = d.asset(id).unwrap();
    assert_eq!(got.name, "ACME-WS-09 renamed");
    assert_eq!(got.values[0].1, "Windows 11");
    assert_eq!(d.client_assets(a, true, "").unwrap().len(), 1);
    assert!(d.upsert_asset(&AssetInput { external_source: "level".into(), ..ws(a, "Y") }, NOW).unwrap_err().contains("needs"));
    // By hand, another asset cannot take the same pair.
    assert!(d.save_asset(&AssetInput { external_source: "level".into(), external_id: "dev-9".into(), ..ws(a, "Z") }, NOW).unwrap_err().contains("Another asset"));
    assert!(d.conn.execute("INSERT INTO assets(client_id, type_id, name, external_source, created_at, updated_at) VALUES (?1, 1, 'x', 'level', 0, 0)", [a]).is_err(), "both or neither");
}

#[test]
fn tickets_link_their_clients_assets_and_keep_the_history() {
    let (mut d, a, b) = setup();
    let robin = d.add_tech("Robin").unwrap();
    let mine = d.save_asset(&ws(a, "ACME-WS-01"), NOW).unwrap();
    let theirs = d.save_asset(&ws(b, "BL-WS-01"), NOW).unwrap();
    let t = d.create_ticket(&NewTicket { client_id: a, contact_id: None, title: "Slow PC".into(), priority_id: None, assign: Assign::default(), description: String::new(), board_id: None, category_id: None }, None, NOW).unwrap();
    assert!(d.link_asset(t, theirs, Some(robin), NOW).unwrap_err().contains("another client"));
    d.link_asset(t, mine, Some(robin), NOW).unwrap();
    assert!(d.link_asset(t, mine, Some(robin), NOW).unwrap_err().contains("already linked"));
    assert_eq!(d.ticket_assets(t).unwrap()[0].linked_by.as_deref(), Some("Robin"));
    assert_eq!(d.asset_tickets(mine).unwrap()[0].ticket_id, t);
    d.unlink_asset(t, mine, Some(robin), NOW + 60).unwrap();
    let h = d.ticket_assets(t).unwrap();
    assert_eq!((h.len(), h[0].removed_at), (1, Some(NOW + 60)), "kept as history");
    d.link_asset(t, mine, Some(robin), NOW + 120).unwrap();
    assert_eq!(d.ticket_assets(t).unwrap().len(), 2);
    assert!(d.conn.execute("DELETE FROM ticket_assets", []).is_err());
    assert!(d.conn.execute("UPDATE ticket_assets SET linked_by = NULL", []).is_err());
    d.set_asset_retired(mine, true, NOW).unwrap();
    let t2 = d.create_ticket(&NewTicket { client_id: a, contact_id: None, title: "Another".into(), priority_id: None, assign: Assign::default(), description: String::new(), board_id: None, category_id: None }, None, NOW).unwrap();
    assert!(d.link_asset(t2, mine, None, NOW).unwrap_err().contains("retired"));
}

#[test]
fn the_sample_has_assets_with_outside_ids_warranties_and_links() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let first = d.list_clients("").unwrap().into_iter().find(|c| c.open_tickets > 0).unwrap().id;
    let mine = d.client_assets(first, false, "").unwrap();
    assert!(mine.len() >= 5);
    assert!(mine.iter().any(|a| a.external_source.as_deref() == Some("level")));
    let today = d.today(NOW).unwrap();
    let states: Vec<WarrantyState> = mine.iter().map(|a| warranty(a.warranty_end.as_deref(), today).0).collect();
    assert!(states.contains(&WarrantyState::Expired) && states.contains(&WarrantyState::Covered));
    let linked: i64 = d.conn.query_row("SELECT COUNT(*) FROM ticket_assets WHERE removed_at IS NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(linked, 2);
}

#[test]
fn layout37_file_gets_the_asset_tables_types_and_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..36] {
            step(&tx).unwrap();
        }
        tx.execute("DELETE FROM role_grants WHERE permission LIKE 'assets.%'", []).ok();
        tx.execute_batch("PRAGMA user_version=37;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout37-backup").exists());
    // The five starting types, then layout 44's node types (#67): two renamed, seven added.
    assert_eq!(d.asset_types().unwrap().len(), 12);
    let has = |role: Id, p: &str| -> bool { d.conn.query_row("SELECT EXISTS (SELECT 1 FROM role_grants WHERE role_id = ?1 AND permission = ?2 AND granted = 1)", params![role, p], |r| r.get(0)).unwrap() };
    assert!(has(2, "assets.edit") && has(3, "assets.create") && has(4, "assets.view") && !has(4, "assets.edit"));
}
