//! The Assets page, export and import (#68).

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC

fn setup() -> (Desk, Id, Id) {
    let d = Desk::open_in_memory().unwrap();
    let a = d.add_client("Acme", "555-0100").unwrap();
    let b = d.add_client("Brightline", "555-0101").unwrap();
    (d, a, b)
}

fn type_id(d: &Desk, name: &str) -> Id {
    d.asset_types().unwrap().into_iter().find(|t| t.name == name).unwrap().id
}

fn grid(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect()
}

fn opts() -> AssetImportOptions {
    AssetImportOptions::default()
}

fn statuses(p: &AssetImportPreview) -> Vec<(i64, AssetImportStatus)> {
    p.rows.iter().map(|r| (r.row, r.status)).collect()
}

fn import(d: &mut Desk, g: &[Vec<String>], o: &AssetImportOptions) -> AssetImportDone {
    let p = d.asset_import_preview("f.csv", g, o).unwrap();
    d.asset_import_confirm("f.csv", g, o, p.counts, None, NOW).unwrap()
}

fn count(d: &Desk) -> i64 {
    d.conn.query_row("SELECT COUNT(*) FROM assets", [], |r| r.get(0)).unwrap()
}

#[test]
fn matching_goes_outside_id_then_serial_then_client_and_name() {
    let (mut d, acme, bright) = setup();
    let pc = type_id(&d, "PC");
    let lvl = d.save_asset(&AssetInput { client_id: acme, type_id: pc, name: "L-1".into(), serial: "SER-L".into(), external_source: "level".into(), external_id: "dev-1".into(), ..Default::default() }, NOW).unwrap();
    let ser = d.save_asset(&AssetInput { client_id: bright, type_id: pc, name: "S-1".into(), serial: "SER-S".into(), ..Default::default() }, NOW).unwrap();
    let nam = d.save_asset(&AssetInput { client_id: acme, type_id: pc, name: "N-1".into(), ..Default::default() }, NOW).unwrap();
    let g = grid(&[
        &["Client", "Name", "Node type", "Serial", "Source", "Outside id", "Model"],
        // The outside id wins over a serial that names another asset.
        &["Acme", "L-1", "PC", "SER-S", "Level", "dev-1", "X1"],
        // No outside id: the serial (another client's asset; it moves).
        &["Acme", "Renamed", "pc", "ser-s", "", "", "X2"],
        // Neither: client and name, ignoring case.
        &["acme", "n-1", "PC", "", "", "", "X3"],
        &["Acme", "Brand new", "PC", "SER-NEW", "", "", ""],
    ]);
    let p = d.asset_import_preview("f.csv", &g, &opts()).unwrap();
    assert_eq!(p.mapping_from, "automatic");
    assert_eq!(p.rows.iter().map(|r| r.matched_by.as_str()).collect::<Vec<_>>(), vec!["outside id", "", "client and name", ""], "{:?}", p.rows);
    // Row 2 used SER-S, so row 3 is the same serial twice.
    assert_eq!(statuses(&p)[1].1, AssetImportStatus::Error);
    assert!(p.rows[1].reason.contains("also on row 2"), "{}", p.rows[1].reason);
    let g2 = grid(&[&["Client", "Name", "Node type", "Serial", "Model"], &["Acme", "Renamed", "PC", "SER-S", "X2"], &["Acme", "N-1", "PC", "", "X3"]]);
    // SER-S is Brightline's: a conflict until the person moves it (#71).
    let p2 = d.asset_import_preview("f.csv", &g2, &opts()).unwrap();
    assert_eq!(p2.rows.iter().map(|r| r.status).collect::<Vec<_>>(), vec![AssetImportStatus::Conflict, AssetImportStatus::Updated]);
    let moving = AssetImportOptions { move_rows: vec![2], ..opts() };
    let p2 = d.asset_import_preview("f.csv", &g2, &moving).unwrap();
    assert_eq!(p2.rows.iter().map(|r| (r.matched_by.as_str(), r.status)).collect::<Vec<_>>(), vec![("serial, moved from another client", AssetImportStatus::Updated), ("client and name", AssetImportStatus::Updated)]);
    assert!(p2.rows[0].reason.contains("client") && p2.rows[0].reason.contains("name") && p2.rows[0].reason.contains("model"), "{}", p2.rows[0].reason);
    assert_eq!(count(&d), 3, "a preview writes nothing");
    let done = d.asset_import_confirm("f.csv", &g2, &moving, p2.counts, None, NOW).unwrap();
    assert_eq!((done.counts.updated, done.counts.new), (2, 0));
    let s = d.asset(ser).unwrap();
    assert_eq!((s.client_id, s.name.as_str(), s.model.as_str(), s.import_batch_id), (acme, "Renamed", "X2", Some(done.batch_id)));
    assert_eq!(d.asset(nam).unwrap().model, "X3");
    assert_eq!(d.asset(lvl).unwrap().model, "", "untouched");
    // Skip and Add.
    let g3 = grid(&[&["Client", "Name", "Node type", "Model"], &["Acme", "N-1", "PC", "changed"]]);
    let p3 = d.asset_import_preview("f.csv", &g3, &AssetImportOptions { mode: AssetImportMode::Skip, ..opts() }).unwrap();
    assert_eq!(statuses(&p3), vec![(2, AssetImportStatus::Skipped)]);
    let p4 = d.asset_import_preview("f.csv", &g3, &AssetImportOptions { mode: AssetImportMode::Add, ..opts() }).unwrap();
    assert_eq!(statuses(&p4), vec![(2, AssetImportStatus::New)]);
    // Two assets of the client with one serial: an error, not a guess.
    d.save_asset(&AssetInput { client_id: acme, type_id: pc, name: "Dup".into(), serial: "SER-L".into(), ..Default::default() }, NOW).unwrap();
    let p5 = d.asset_import_preview("f.csv", &grid(&[&["Client", "Name", "Node type", "Serial"], &["Acme", "X", "PC", "SER-L"]]), &opts()).unwrap();
    assert!(p5.rows[0].status == AssetImportStatus::Error && p5.rows[0].reason.contains("2 assets of Acme already have the serial"), "{:?}", p5.rows[0]);
}

#[test]
fn a_mixed_file_previews_each_row_and_saves_only_on_confirm() {
    let (mut d, acme, _) = setup();
    let pc = type_id(&d, "PC");
    d.save_asset(&AssetInput { client_id: acme, type_id: pc, name: "PC-1".into(), serial: "A1".into(), ..Default::default() }, NOW).unwrap();
    let g = grid(&[
        &["Client", "Name", "Node type", "Serial", "Warranty end", "PC: Memory GB"],
        &["Acme", "PC-1", "PC", "A1", "2027-06-30", "16"],
        &["Acme", "PC-2", "PC", "A2", "", "8"],
        &["Nobody Ltd", "PC-3", "PC", "A3", "", ""],
        &["Acme", "PC-4", "PC", "A2", "", ""],
        &["Acme", "PC-5", "Toaster", "A5", "", ""],
        &["Acme", "PC-6", "PC", "A6", "soon", "lots"],
    ]);
    let p = d.asset_import_preview("mixed.csv", &g, &opts()).unwrap();
    use AssetImportStatus::*;
    assert_eq!(statuses(&p), vec![(2, Updated), (3, New), (4, Error), (5, Error), (6, Error), (7, Error)]);
    assert_eq!(p.counts, AssetImportCounts { new: 1, updated: 1, unchanged: 0, skipped: 0, errors: 4, conflicts: 0 });
    assert!(p.rows[2].reason.contains("no client called Nobody Ltd"));
    assert!(p.rows[3].reason.contains("serial A2 is also on row 3"));
    assert!(p.rows[4].reason.contains("no node type called Toaster"));
    assert!(p.rows[5].reason.contains("is not a MM/DD/YYYY date"));
    assert_eq!(count(&d), 1);
    // Counts that no longer hold are refused (someone changed the data meanwhile).
    let mut stale = p.counts;
    stale.new += 1;
    assert!(d.asset_import_confirm("mixed.csv", &g, &opts(), stale, None, NOW).unwrap_err().contains("Preview again"));
    assert_eq!(count(&d), 1);
    let done = d.asset_import_confirm("mixed.csv", &g, &opts(), p.counts, None, NOW).unwrap();
    assert_eq!(count(&d), 2);
    let b = &d.asset_import_batches().unwrap()[0];
    assert_eq!((b.id, b.file_name.as_str(), b.counts.errors), (done.batch_id, "mixed.csv", 4));
    let added = d.asset_list(&AssetListQuery { text: "PC-2".into(), ..Default::default() }, AssetSort::default(), 0, 10, NOW).unwrap().0;
    assert_eq!((added[0].asset.source.as_str(), added[0].asset.import_batch_id, added[0].asset.type_by_hand), ("import", Some(done.batch_id), true));
    // Create missing types: the Toaster row becomes new, with its field.
    let g2 = grid(&[&["Client", "Name", "Node type", "Toaster: Slots"], &["Acme", "T-1", "Toaster", "4"]]);
    let o = AssetImportOptions { create_types: true, ..opts() };
    let p2 = d.asset_import_preview("t.csv", &g2, &o).unwrap();
    assert_eq!((statuses(&p2), p2.types_to_add.clone()), (vec![(2, New)], vec!["Toaster".to_string()]));
    import(&mut d, &g2, &o);
    let t = d.asset_types().unwrap().into_iter().find(|t| t.name == "Toaster").unwrap();
    assert_eq!(t.fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["Slots"]);
}

#[test]
fn the_whole_import_is_one_transaction() {
    let (mut d, _, _) = setup();
    d.conn.execute_batch("CREATE TRIGGER boom BEFORE INSERT ON assets WHEN NEW.name = 'BOOM' BEGIN SELECT RAISE(ABORT, 'boom'); END;").unwrap();
    let g = grid(&[&["Client", "Name", "Node type"], &["Acme", "Fine-1", "PC"], &["Acme", "Fine-2", "PC"], &["Acme", "BOOM", "PC"]]);
    let o = AssetImportOptions { create_types: true, ..opts() };
    let p = d.asset_import_preview("f.csv", &g, &o).unwrap();
    assert_eq!(p.counts.new, 3);
    assert!(d.asset_import_confirm("f.csv", &g, &o, p.counts, None, NOW).is_err());
    assert_eq!(count(&d), 0, "the rows before the failure were not kept");
    assert!(d.asset_import_batches().unwrap().is_empty(), "nor the batch");
    let layouts: i64 = d.conn.query_row("SELECT COUNT(*) FROM asset_import_layouts", [], |r| r.get(0)).unwrap();
    assert_eq!(layouts, 0, "nor the mapping");
}

#[test]
fn export_escapes_formulas_and_custom_fields_round_trip_unchanged() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(200, NOW).unwrap();
    let c = d.list_clients("").unwrap()[0].id;
    let pc = type_id(&d, "PC");
    d.save_asset(
        &AssetInput {
            client_id: c,
            type_id: pc,
            name: "=CMD|' /C calc'!A0".into(),
            serial: "-12".into(),
            hostname: "fd-pc.local".into(),
            manufacturer: "Dell".into(),
            model: "OptiPlex 7010".into(),
            notes: "+notes, with \"quotes\"\nand a line".into(),
            values: vec![("Memory GB".into(), "32".into()), ("Operating system".into(), "@Windows".into())],
            ..Default::default()
        },
        NOW,
    )
    .unwrap();
    let q = AssetListQuery { state: AssetState::All, ..Default::default() };
    let table = d.asset_export_table(&q, AssetSort::default(), NOW).unwrap();
    assert_eq!(&table[0][..13], &["Client", "Name", "Node type", "Serial", "Hostname", "Manufacturer", "Model", "Location", "Warranty end", "Source", "Outside id", "Active", "Notes"]);
    assert!(table[0].contains(&"PC: Memory GB".to_string()) && table[0].contains(&"Server: Role".to_string()), "{:?}", table[0]);
    let bytes = asset_csv_bytes(&table);
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.starts_with('\u{feff}'));
    assert!(text.contains("'=CMD") && text.contains(",'-12,") && text.contains("'@Windows") && text.contains("\"'+notes"), "formulas escaped");
    assert!(text.contains(",level,dev-"), "Level's outside ids are exported");
    // Back in: every row unchanged, nothing to do.
    let back = asset_csv_parse(&bytes).unwrap();
    let p = d.asset_import_preview("export.csv", &back, &opts()).unwrap();
    assert_eq!(p.mapping_from, "automatic");
    assert!(p.problem.is_none());
    let bad: Vec<_> = p.rows.iter().filter(|r| r.status != AssetImportStatus::Unchanged).collect();
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(p.counts.unchanged as usize, table.len() - 1);
    // A changed field value comes back as one update of that field.
    let col = back[0].iter().position(|h| h == "PC: Memory GB").unwrap();
    let mut changed = back.clone();
    let row = changed.iter().position(|r| r[1] == "=CMD|' /C calc'!A0").unwrap();
    changed[row][col] = "64".into();
    let p = d.asset_import_preview("export.csv", &changed, &opts()).unwrap();
    assert_eq!((p.counts.updated, p.counts.unchanged as usize), (1, table.len() - 2));
    assert!(p.rows.iter().any(|r| r.reason.ends_with("changes fields.")));
}

#[test]
fn undo_puts_back_the_last_batch_only_while_untouched() {
    let (mut d, acme, _) = setup();
    let pc = type_id(&d, "PC");
    let old = d.save_asset(&AssetInput { client_id: acme, type_id: pc, name: "Old".into(), serial: "O1".into(), model: "M0".into(), ..Default::default() }, NOW).unwrap();
    let before = d.asset(old).unwrap();
    let g = grid(&[&["Client", "Name", "Node type", "Serial", "Model"], &["Acme", "Old", "PC", "O1", "M1"], &["Acme", "New", "PC", "N1", ""]]);
    let b1 = import(&mut d, &g, &opts()).batch_id;
    assert_eq!(count(&d), 2);
    let g2 = grid(&[&["Client", "Name", "Node type", "Serial"], &["Acme", "Newer", "PC", "N2"]]);
    let b2 = import(&mut d, &g2, &opts()).batch_id;
    assert!(d.undo_asset_import(b1, None, NOW).unwrap_err().contains("Only the last import"));
    assert_eq!(d.undo_asset_import(b2, None, NOW).unwrap().new, 1);
    assert!(d.undo_asset_import(b2, None, NOW).unwrap_err().contains("undone already"));
    // Batch 1 is now the last; a change since blocks it.
    let new_id = d.asset_list(&AssetListQuery { text: "New".into(), ..Default::default() }, AssetSort::default(), 0, 5, NOW).unwrap().0[0].asset.id;
    d.set_asset_retired(new_id, true, NOW).unwrap();
    assert!(d.asset_import_undo_blocked(b1).unwrap().unwrap().contains("New has changed since"));
    d.set_asset_retired(new_id, false, NOW).unwrap();
    assert_eq!(d.asset_import_undo_blocked(b1).unwrap(), None);
    let undone = d.undo_asset_import(b1, None, NOW + 60).unwrap();
    assert_eq!((undone.new, undone.updated), (1, 1));
    assert_eq!(count(&d), 1, "the added asset is gone");
    let back = d.asset(old).unwrap();
    assert_eq!((back.model.as_str(), back.import_batch_id, back.type_by_hand, back.values.clone()), (before.model.as_str(), None, before.type_by_hand, before.values.clone()));
    assert!(d.asset_import_batches().unwrap().iter().all(|b| b.undone_at.is_some()));
    // Deleting is for undo only.
    assert!(d.conn.execute("DELETE FROM assets WHERE id=?1", [old]).is_err());
}

#[test]
fn rmm_sync_keeps_what_an_import_set() {
    let (mut d, acme, bright) = setup();
    let (id, _) = d.import_asset("level", "dev-9", acme, "", "LVL-NAME", "LSER", None, NOW).unwrap();
    let server = type_id(&d, "Server");
    let g = grid(&[&["Client", "Name", "Node type", "Source", "Outside id"], &["Acme", "Front desk", "Server", "level", "dev-9"]]);
    import(&mut d, &g, &opts());
    let a = d.asset(id).unwrap();
    assert_eq!((a.name.as_str(), a.type_id, a.type_by_hand), ("Front desk", server, true));
    assert!(a.hand_fields.contains(&"name".to_string()));
    // Level reports its own name, client and a kind that maps elsewhere: the import's stay.
    d.import_asset("level", "dev-9", bright, "workstation", "LVL-NAME-2", "LSER2", None, NOW + 60).unwrap();
    let a = d.asset(id).unwrap();
    assert_eq!((a.name.as_str(), a.type_id, a.client_id, a.serial.as_str()), ("Front desk", server, bright, "LSER2"), "client and serial were not changed by the import, so Level's are taken");
    // Follow the RMM hands everything back.
    d.follow_rmm_type(id, NOW + 120).unwrap();
    d.import_asset("level", "dev-9", bright, "workstation", "LVL-NAME-2", "LSER2", None, NOW + 180).unwrap();
    assert_eq!(d.asset(id).unwrap().name, "LVL-NAME-2");
}

#[test]
fn the_page_filters_and_every_column_sorts_both_ways_without_loss() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(200, NOW).unwrap();
    let all = AssetListQuery { state: AssetState::All, ..Default::default() };
    let (_, total) = d.asset_list(&all, AssetSort::default(), 0, 1, NOW).unwrap();
    assert!(total > 10);
    for column in AssetSortColumn::ALL {
        for descending in [false, true] {
            let mut ids = vec![];
            let mut off = 0;
            loop {
                let (rows, _) = d.asset_list(&all, AssetSort { column, descending }, off, 3, NOW).unwrap();
                if rows.is_empty() {
                    break;
                }
                off += rows.len() as i64;
                ids.extend(rows.into_iter().map(|r| r.asset.id));
            }
            let mut u = ids.clone();
            u.sort();
            u.dedup();
            assert_eq!((ids.len() as i64, u.len() as i64), (total, total), "{column:?} {descending}");
        }
    }
    let names = |q: &AssetListQuery, s: AssetSort| d.asset_list(q, s, 0, 500, NOW).unwrap().0.into_iter().map(|r| r.asset.name).collect::<Vec<_>>();
    let up = names(&all, AssetSort { column: AssetSortColumn::Name, descending: false });
    let mut sorted = up.clone();
    sorted.sort_by_key(|s| s.to_lowercase());
    assert_eq!(up, sorted);
    // Search reaches a field's value (an IP address), and the filters.
    assert_eq!(d.asset_list(&AssetListQuery { text: "192.168.1.1".into(), ..Default::default() }, AssetSort::default(), 0, 10, NOW).unwrap().1, 1);
    let level = d.asset_list(&AssetListQuery { source: Some("level".into()), state: AssetState::All, ..Default::default() }, AssetSort::default(), 0, 500, NOW).unwrap().0;
    assert!(!level.is_empty() && level.iter().all(|r| r.asset.source == "level"));
    let soon = d.asset_list(&AssetListQuery { warranty_days: Some(30), ..Default::default() }, AssetSort::default(), 0, 50, NOW).unwrap().0;
    assert!(!soon.is_empty() && soon.iter().all(|r| r.asset.warranty_end.is_some()));
    let retired = d.asset_list(&AssetListQuery { state: AssetState::Retired, ..Default::default() }, AssetSort::default(), 0, 50, NOW).unwrap().0;
    assert!(retired.iter().all(|r| r.asset.retired));
    let not_billable = d.asset_list(&AssetListQuery { billable: Some(false), state: AssetState::All, ..Default::default() }, AssetSort::default(), 0, 500, NOW).unwrap().0;
    assert!(not_billable.iter().all(|r| !r.billable));
}

#[test]
fn a_remembered_mapping_is_used_for_the_same_layout() {
    let (mut d, _, _) = setup();
    let g = grid(&[&["Kunde", "Gerät", "Art"], &["Acme", "PC-9", "PC"]]);
    let p = d.asset_import_preview("de.csv", &g, &opts()).unwrap();
    assert!(p.problem.unwrap().contains("Map a column to Name"));
    let mut m = p.mapping.clone();
    m[0].column = Some(AssetColumn::Client);
    m[1].column = Some(AssetColumn::Name);
    m[2].column = Some(AssetColumn::Type);
    let o = AssetImportOptions { mapping: Some(m), ..opts() };
    import(&mut d, &g, &o);
    let g2 = grid(&[&[" kunde", "GERÄT", "Art"], &["Acme", "PC-10", "PC"]]);
    let p2 = d.asset_import_preview("de2.csv", &g2, &opts()).unwrap();
    assert_eq!((p2.mapping_from.as_str(), p2.counts.new), ("remembered", 1));
}

#[test]
fn layout44_file_gets_import_columns_sources_and_the_permission() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..43] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO assets(client_id, type_id, name, external_source, external_id, created_at, updated_at) VALUES (1, 1, 'WS', 'level', 'd1', 0, 0), (1, 4, 'Printer', NULL, NULL, 0, 0), (1, 4, 'A1', 'action1', 'e1', 0, 0);
             PRAGMA user_version=44;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout44-backup").exists());
    let src: Vec<String> = (1..=3).map(|i| d.asset(i).unwrap().source).collect();
    assert_eq!(src, vec!["level", "manual", "action1"]);
    assert_eq!(d.asset(1).unwrap().hostname, "");
    let manager = d.roles().unwrap().into_iter().find(|r| r.id == 2).unwrap();
    assert!(manager.permissions.contains(&"action.import_assets".to_string()));
    let tech = d.roles().unwrap().into_iter().find(|r| r.id == 3).unwrap();
    assert!(!tech.permissions.contains(&"action.import_assets".to_string()));
}

// ------------------------------------------------------------ #71 follow-ups

#[test]
fn a_serial_of_another_client_is_a_conflict_moved_only_when_chosen() {
    let (mut d, acme, bright) = setup();
    let pc = type_id(&d, "PC");
    let theirs = d.save_asset(&AssetInput { client_id: bright, type_id: pc, name: "BL-01".into(), serial: "SN-1".into(), ..Default::default() }, NOW).unwrap();
    let theirs2 = d.save_asset(&AssetInput { client_id: bright, type_id: pc, name: "BL-02".into(), serial: "SN-2".into(), ..Default::default() }, NOW).unwrap();
    // The same serial under the row's own client is still a plain match.
    let mine = d.save_asset(&AssetInput { client_id: acme, type_id: pc, name: "AC-03".into(), serial: "SN-3".into(), ..Default::default() }, NOW).unwrap();
    d.save_asset(&AssetInput { client_id: bright, type_id: pc, name: "BL-03".into(), serial: "SN-3".into(), ..Default::default() }, NOW).unwrap();
    let g = grid(&[
        &["Client", "Name", "Node type", "Serial", "Model"],
        &["Acme", "AC-01", "PC", "SN-1", "M1"],
        &["Acme", "AC-02", "PC", "SN-2", "M2"],
        &["Acme", "AC-03", "PC", "SN-3", "M3"],
    ]);
    let p = d.asset_import_preview("f.csv", &g, &opts()).unwrap();
    assert_eq!(statuses(&p), vec![(2, AssetImportStatus::Conflict), (3, AssetImportStatus::Conflict), (4, AssetImportStatus::Updated)]);
    assert!(p.rows[0].reason.contains("belongs to Brightline (BL-01)") && p.rows[0].reason.contains("Move it to Acme"), "{}", p.rows[0].reason);
    assert_eq!((p.counts.conflicts, p.counts.errors), (2, 0));
    // Importing now leaves both conflicts where they are; nothing moves silently.
    let done = d.asset_import_confirm("f.csv", &g, &opts(), p.counts, None, NOW).unwrap();
    assert_eq!(done.counts.updated, 1);
    assert_eq!((d.asset(theirs).unwrap().client_id, d.asset(theirs2).unwrap().client_id), (bright, bright));
    assert_eq!(d.asset(mine).unwrap().model, "M3");
    // One row moved by choice.
    let one = AssetImportOptions { move_rows: vec![2], ..opts() };
    let p = d.asset_import_preview("f.csv", &g, &one).unwrap();
    assert_eq!(statuses(&p), vec![(2, AssetImportStatus::Updated), (3, AssetImportStatus::Conflict), (4, AssetImportStatus::Unchanged)]);
    d.asset_import_confirm("f.csv", &g, &one, p.counts, None, NOW).unwrap();
    assert_eq!((d.asset(theirs).unwrap().client_id, d.asset(theirs2).unwrap().client_id), (acme, bright));
    // The whole file moved by choice.
    let all = AssetImportOptions { move_conflicts: true, ..opts() };
    let p = d.asset_import_preview("f.csv", &g, &all).unwrap();
    assert_eq!(p.counts.conflicts, 0);
    d.asset_import_confirm("f.csv", &g, &all, p.counts, None, NOW).unwrap();
    assert_eq!(d.asset(theirs2).unwrap().client_id, acme);
}

#[test]
fn refuse_the_whole_file_imports_nothing_when_any_row_has_an_error() {
    let (mut d, _, _) = setup();
    let g = grid(&[&["Client", "Name", "Node type"], &["Acme", "Good-1", "PC"], &["No such client", "Bad-1", "PC"], &["Acme", "Good-2", "PC"]]);
    let refuse = AssetImportOptions { refuse_on_error: true, ..opts() };
    let p = d.asset_import_preview("f.csv", &g, &refuse).unwrap();
    assert_eq!((p.counts.new, p.counts.errors), (2, 1));
    let err = d.asset_import_confirm("f.csv", &g, &refuse, p.counts, None, NOW).unwrap_err();
    assert!(err.contains("1 row of the file has errors") && err.contains("nothing was imported"), "{err}");
    assert_eq!(count(&d), 0);
    // Without the option the good rows import and the bad one is skipped.
    let done = import(&mut d, &g, &opts());
    assert_eq!((done.counts.new, done.counts.errors), (2, 1));
    assert_eq!(count(&d), 2);
}

#[test]
fn the_file_date_format_reads_day_first_and_never_guesses() {
    let (mut d, _, _) = setup();
    let g = grid(&[
        &["Client", "Name", "Node type", "Warranty end"],
        &["Acme", "D-1", "PC", "03/04/2027"],
        &["Acme", "D-2", "PC", "30/06/2027"],
        &["Acme", "D-3", "PC", "2027-01-31"],
        &["Acme", "D-4", "PC", "06/30/2027"],
    ]);
    let dmy = AssetImportOptions { date_format: AssetDateFormat::DayFirst, ..opts() };
    let p = d.asset_import_preview("f.csv", &g, &dmy).unwrap();
    assert_eq!(statuses(&p).iter().map(|x| x.1).collect::<Vec<_>>(), vec![AssetImportStatus::New, AssetImportStatus::New, AssetImportStatus::New, AssetImportStatus::Error]);
    assert!(p.rows[3].reason.contains("DD/MM/YYYY"), "{}", p.rows[3].reason);
    import(&mut d, &g, &dmy);
    let w = |name: &str| -> Option<String> { d.conn.query_row("SELECT warranty_end FROM assets WHERE name=?1", [name], |r| r.get(0)).unwrap() };
    assert_eq!((w("D-1").as_deref(), w("D-2").as_deref(), w("D-3").as_deref()), (Some("2027-04-03"), Some("2027-06-30"), Some("2027-01-31")));
    // The same file read month first: 03/04 is March 4 and 30/06 an error.
    let p = d.asset_import_preview("g.csv", &g, &AssetImportOptions { mode: AssetImportMode::Add, ..opts() }).unwrap();
    assert_eq!(statuses(&p).iter().map(|x| x.1).collect::<Vec<_>>(), vec![AssetImportStatus::New, AssetImportStatus::Error, AssetImportStatus::New, AssetImportStatus::New]);
}

#[test]
fn create_missing_clients_makes_each_once_shows_it_in_the_preview_and_never_duplicates() {
    let (mut d, _, _) = setup();
    let g = grid(&[
        &["Client", "Name", "Node type"],
        &["Zed Ltd", "Z-1", "PC"],
        &["zed ltd.", "Z-2", "PC"],
        &["ACME, Inc.", "A-1", "PC"],
        &["Newco", "", "PC"],
    ]);
    // Off: the unknown clients are errors that say how to fix it.
    let off = d.asset_import_preview("c.csv", &g, &opts()).unwrap();
    assert!(off.clients_to_add.is_empty() && off.counts.errors == 4, "{:?}", statuses(&off));
    assert!(off.rows[0].reason.contains("Create missing clients"), "{}", off.rows[0].reason);
    // On: Zed Ltd is made once for its two rows; Acme, Inc. looks like Acme, so that row is refused
    // rather than making a duplicate; Newco's only row has an error, so it is not made.
    let o = AssetImportOptions { create_clients: true, ..opts() };
    let p = d.asset_import_preview("c.csv", &g, &o).unwrap();
    assert_eq!(p.clients_to_add, vec!["Zed Ltd".to_string()]);
    use AssetImportStatus::{Error, New};
    assert_eq!(statuses(&p), vec![(2, New), (3, New), (4, Error), (5, Error)]);
    assert!(p.rows[0].client.contains("a new client"), "{}", p.rows[0].client);
    assert!(p.rows[2].reason.contains("looks like the same one") && p.rows[2].reason.contains("Acme"), "{}", p.rows[2].reason);
    let before = d.client_names().unwrap().len();
    assert_eq!(d.client_names().unwrap().len(), before, "a preview writes nothing");
    import(&mut d, &g, &o);
    let names = d.client_names().unwrap();
    assert_eq!(names.len(), before + 1);
    let zed = names.iter().find(|n| n.1 == "Zed Ltd").unwrap().0;
    assert_eq!(count(&d), 2);
    let rows = d.asset_list(&AssetListQuery { client_id: Some(zed), ..Default::default() }, AssetSort::default(), 0, 10, NOW).unwrap().0;
    assert_eq!(rows.len(), 2, "both rows went to the one new client");
    let parts = TimelineParts { tickets: false, invoices: false, payments: false };
    let (events, _) = d.client_timeline(zed, parts, None, 5).unwrap();
    assert!(format!("{events:?}").contains("Created from asset import file f.csv"), "{events:?}");
    // The option off by default and a client already there is used as before.
    let again = grid(&[&["Client", "Name", "Node type"], &["zed ltd", "Z-3", "PC"]]);
    assert_eq!(d.asset_import_preview("c.csv", &again, &opts()).unwrap().counts.new, 1);
}

#[test]
fn the_whole_import_including_its_new_clients_is_one_transaction() {
    let (mut d, _, _) = setup();
    d.conn.execute_batch("CREATE TRIGGER boom BEFORE INSERT ON assets WHEN NEW.name = 'BOOM' BEGIN SELECT RAISE(ABORT, 'boom'); END;").unwrap();
    let g = grid(&[&["Client", "Name", "Node type"], &["Zed Ltd", "Fine", "PC"], &["Zed Ltd", "BOOM", "PC"]]);
    let o = AssetImportOptions { create_clients: true, ..opts() };
    let p = d.asset_import_preview("f.csv", &g, &o).unwrap();
    assert!(d.asset_import_confirm("f.csv", &g, &o, p.counts, None, NOW).is_err());
    assert_eq!(d.client_names().unwrap().len(), 2, "the new client was not kept");
}
