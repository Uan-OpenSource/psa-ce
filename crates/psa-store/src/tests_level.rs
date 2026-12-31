//! Level.io (#24): settings with the key kept here, groups given to clients, devices imported as
//! assets without losing what people set, one ticket per alert, resolved alerts, webhook events
//! once, and the layout-41 upgrade.

use super::*;
use std::collections::BTreeMap;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC

fn setup() -> (Desk, Id, Id) {
    let d = Desk::open_in_memory().unwrap();
    let a = d.add_client("Acme", "555-0100").unwrap();
    let b = d.add_client("Brightline", "555-0101").unwrap();
    (d, a, b)
}

fn alert(id: &str, device: &str, severity: &str) -> LevelAlert {
    LevelAlert { id: id.into(), device_id: device.into(), device_hostname: "ACME-WS-01".into(), name: "Low disk space".into(), description: "Disk free < 5%".into(), payload: String::new(), severity: severity.into(), is_resolved: false }
}

#[test]
fn settings_keep_the_key_here_and_say_only_whether_one_is_kept() {
    let (mut d, _, _) = setup();
    let (s, key, secret, st) = d.level_settings().unwrap();
    assert_eq!(s, LevelSettings::default());
    assert!(!key && !secret && st.last_try_at.is_none());
    d.set_level_settings(&s, Some("lvl_test_key"), None).unwrap();
    assert!(d.level_settings().unwrap().1);
    assert_eq!(d.level_secrets().unwrap().0, "lvl_test_key");
    // None keeps the key; Some("") clears it.
    d.set_level_settings(&LevelSettings { poll_minutes: 5, ..s.clone() }, None, None).unwrap();
    assert_eq!(d.level_secrets().unwrap().0, "lvl_test_key");
    assert_eq!(d.level_settings().unwrap().0.poll_minutes, 5);
    assert!(d.set_level_settings(&s, Some("has a space"), None).unwrap_err().contains("API key"));
    assert!(d.set_level_settings(&LevelSettings { webhook_enabled: true, ..s.clone() }, None, None).unwrap_err().contains("signing secret"));
    d.set_level_settings(&LevelSettings { webhook_enabled: true, ..s.clone() }, None, Some("whsec")).unwrap();
    assert!(d.level_settings().unwrap().2);
    d.set_level_settings(&s, Some(""), None).unwrap();
    assert!(!d.level_settings().unwrap().1);
    // A check is recorded with its time; a failure keeps the last success.
    d.level_record_try(&Ok("3 devices.".into()), NOW).unwrap();
    d.level_record_try(&Err("Level refused the API key.".into()), NOW + 120).unwrap();
    let st = d.level_settings().unwrap().3;
    assert_eq!((st.last_try_at, st.last_success_at, st.last_error.as_str()), (Some(NOW + 120), Some(NOW), "Level refused the API key."));
}

#[test]
fn groups_are_given_to_clients_and_devices_become_assets_keeping_what_people_set() {
    let (mut d, acme, bright) = setup();
    let groups = vec![
        LevelGroup { id: "g-acme".into(), name: "Acme".into(), parent_id: None },
        LevelGroup { id: "g-acme-hq".into(), name: "Head office".into(), parent_id: Some("g-acme".into()) },
        LevelGroup { id: "g-bright".into(), name: "Brightline".into(), parent_id: None },
    ];
    d.level_groups_seen(&groups, &BTreeMap::from([("g-acme-hq".to_string(), 2)]), NOW).unwrap();
    d.set_level_group_client("g-acme", Some(acme)).unwrap();
    assert!(d.set_level_group_client("nope", Some(acme)).unwrap_err().contains("not known"));
    assert!(d.set_level_group_client("g-bright", Some(9999)).is_err(), "an unknown client");
    let rows = d.level_groups().unwrap();
    assert_eq!(rows.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), vec!["Acme", "Acme / Head office", "Brightline"]);
    assert_eq!(rows[1].effective_client.as_deref(), Some("Acme"), "the sub-group follows its parent");
    assert_eq!((rows[1].client_id, rows[1].devices), (None, 2));
    // Seen again (renamed in Level): the client stays.
    d.level_groups_seen(&[LevelGroup { name: "Acme Ltd".into(), ..groups[0].clone() }], &BTreeMap::new(), NOW + 60).unwrap();
    assert_eq!(d.level_groups().unwrap()[0].client_id, Some(acme));
    let (parents, clients) = d.level_group_tree().unwrap();
    assert_eq!(level_group_client(Some("g-acme-hq"), &parents, &clients), Some(acme));
    // Import: added once, then updated by its outside id, keeping notes and the type.
    let (id, added) = d.import_asset(LEVEL_SOURCE, "dev-1", acme, "server", "ACME-DC", "SN-1", None, NOW).unwrap();
    assert!(added);
    let a = d.asset(id).unwrap();
    assert_eq!((a.name.as_str(), a.serial.as_str(), d.asset_type(a.type_id).unwrap().name.as_str()), ("ACME-DC", "SN-1", "Server"));
    let mut edit = AssetInput { id, client_id: acme, type_id: 5, name: "ACME-DC".into(), serial: "SN-1".into(), notes: "Rack 2".into(), warranty_end: "2028-01-31".into(), external_source: LEVEL_SOURCE.into(), external_id: "dev-1".into(), ..Default::default() };
    edit.type_id = d.asset_types().unwrap().iter().find(|t| t.name == "PC").unwrap().id;
    d.save_asset(&edit, NOW).unwrap();
    let (again, added) = d.import_asset(LEVEL_SOURCE, "dev-1", bright, "server", "ACME-DC2", "SN-2", None, NOW + 60).unwrap();
    assert_eq!((again, added), (id, false));
    let a = d.asset(id).unwrap();
    assert_eq!((a.client_id, a.name.as_str(), a.serial.as_str(), a.notes.as_str(), a.warranty_end.as_deref()), (bright, "ACME-DC2", "SN-2", "Rack 2", Some("2028-01-31")));
    assert_eq!(a.type_id, edit.type_id, "the type people chose stays");
    assert_eq!(d.asset_by_external(LEVEL_SOURCE, "dev-1").unwrap(), Some((id, bright)));
    assert_eq!(d.asset_by_external(LEVEL_SOURCE, "dev-x").unwrap(), None);
}

#[test]
fn an_alert_opens_one_ticket_on_the_alerts_board_and_resolving_is_once() {
    let (mut d, acme, _) = setup();
    let (asset, _) = d.import_asset(LEVEL_SOURCE, "dev-1", acme, "workstation", "ACME-WS-01", "", None, NOW).unwrap();
    let a = alert("al-1", "dev-1", "critical");
    let (t, opened) = d.level_open_alert(&a, acme, false, NOW).unwrap();
    let t = t.unwrap();
    assert!(opened);
    let (t2, opened2) = d.level_open_alert(&a, acme, true, NOW + 60).unwrap();
    let t2 = t2.unwrap();
    assert_eq!((t2, opened2), (t, false), "the same alert never opens a second ticket");
    let tk = d.ticket(t).unwrap();
    assert_eq!((tk.title.as_str(), tk.priority_id, tk.client_id), ("ACME-WS-01: Low disk space", Priority::High.builtin_id(), acme));
    let board = d.boards().unwrap().into_iter().find(|b| b.id == tk.board_id).unwrap();
    assert_eq!(board.name, "Alerts", "a new file gets an Alerts board with the first alert");
    assert_eq!(d.ticket_assets(t).unwrap().iter().map(|l| l.asset_id).collect::<Vec<_>>(), vec![asset], "the device's asset is linked");
    let notes: Vec<(bool, Option<Id>)> = d.conn.prepare("SELECT internal, author_id FROM notes WHERE ticket_id=?1").unwrap().query_map([t], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|x| x.unwrap()).collect();
    assert_eq!(notes, vec![(true, None)], "the alert's details are one internal note, not a client reply");
    assert_eq!(d.ticket(t).unwrap().reply, ReplyStatus::default());
    // An emergency is urgent; the Alerts board is reused.
    let (u, _) = d.level_open_alert(&alert("al-2", "dev-9", "emergency"), acme, false, NOW).unwrap();
    let u = u.unwrap();
    assert_eq!((d.ticket(u).unwrap().priority_id, d.ticket(u).unwrap().board_id), (Priority::Urgent.builtin_id(), tk.board_id));
    assert!(d.ticket_assets(u).unwrap().is_empty(), "an unknown device links nothing");
    assert_eq!(d.level_open_alerts().unwrap(), vec!["al-1".to_string(), "al-2".to_string()]);
    // Resolved: a note only (setting off), once.
    assert!(d.level_resolve_alert(&a, false, NOW + 600).unwrap());
    assert!(!d.level_resolve_alert(&a, true, NOW + 700).unwrap(), "only once");
    assert_eq!(d.ticket(t).unwrap().status, Status::New);
    // With the setting on, the ticket is resolved too.
    assert!(d.level_resolve_alert(&alert("al-2", "dev-9", "emergency"), true, NOW + 600).unwrap());
    assert_eq!(d.ticket(u).unwrap().status, Status::Resolved);
    assert!(d.level_open_alerts().unwrap().is_empty());
    assert!(!d.level_resolve_alert(&alert("al-never", "dev-1", "warning"), true, NOW).unwrap(), "an alert never ticketed does nothing");
    // A retired Alerts board is not silently replaced.
    d.set_board_retired(tk.board_id, true).unwrap();
    assert!(d.level_open_alert(&alert("al-3", "dev-1", "warning"), acme, false, NOW).unwrap_err().contains("Alerts board is retired"));
}

#[test]
fn webhook_events_are_taken_once() {
    let (mut d, _, _) = setup();
    assert!(!d.level_webhook_seen("ev-1").unwrap());
    d.level_webhook_record("ev-1", "alert_active", "Opened T-000001", NOW).unwrap();
    assert!(d.level_webhook_seen("ev-1").unwrap());
    assert!(d.level_webhook_record("ev-1", "alert_active", "again", NOW).unwrap_err().contains("taken already"));
    assert_eq!(d.level_webhook_count().unwrap(), 1);
}

#[test]
fn layout40_file_gets_level() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..39] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=40;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout40-backup").exists());
    assert_eq!(d.level_settings().unwrap().0, LevelSettings::default());
    assert!(d.level_groups().unwrap().is_empty());
}

/// #89: the hostname is stored; an empty one never wipes it; an unknown check-in never becomes
/// "now" and never erases a known one.
#[test]
fn import_stores_the_hostname_and_never_invents_a_check_in() {
    let mut d = Desk::open_in_memory().unwrap();
    let acme = d.add_client("Acme", "").unwrap();
    let seen = parse_seen("2026-12-10T08:15:30.000Z");
    let (id, _) = d.import_asset_host(LEVEL_SOURCE, "dev-1", acme, "workstation", "Reception iMac", "ACME-MAC-01", "SN", seen, NOW).unwrap();
    let a = d.asset(id).unwrap();
    assert_eq!((a.name.as_str(), a.hostname.as_str(), a.last_seen_at), ("Reception iMac", "ACME-MAC-01", seen));
    d.import_asset_host(LEVEL_SOURCE, "dev-1", acme, "workstation", "Reception iMac", "", "SN", None, NOW + 60).unwrap();
    let a = d.asset(id).unwrap();
    assert_eq!((a.hostname.as_str(), a.last_seen_at), ("ACME-MAC-01", seen), "empty and unknown change nothing");
    let (new, _) = d.import_asset_host(LEVEL_SOURCE, "dev-2", acme, "workstation", "X", "X-HOST", "", None, NOW).unwrap();
    assert_eq!(d.asset(new).unwrap().last_seen_at, None, "unknown is unknown, not the import time");
}

#[test]
fn an_alert_below_the_minimum_severity_is_recorded_without_a_ticket_and_one_that_rises_opens_one_once() {
    let (mut d, acme, _) = setup();
    assert_eq!(d.level_settings().unwrap().0.alert_min_severity, "warning", "the default");
    let tickets = |d: &Desk| d.level_open_alerts().unwrap().len();
    // Information: recorded, no ticket; the same alert again changes nothing.
    let (t, opened) = d.level_open_alert(&alert("al-1", "dev-1", "information"), acme, false, NOW).unwrap();
    assert_eq!((t, opened), (None, false));
    assert_eq!(d.level_open_alert(&alert("al-1", "dev-1", "information"), acme, true, NOW + 60).unwrap(), (None, false));
    assert_eq!(tickets(&d), 0);
    let seen = d.level_alerts_recorded().unwrap();
    assert_eq!((seen.len(), seen[0].alert_id.as_str(), seen[0].severity.as_str(), seen[0].ticket_id), (1, "al-1", "information", None));
    // Warning opens one.
    let (w, new) = d.level_open_alert(&alert("al-2", "dev-1", "warning"), acme, false, NOW).unwrap();
    assert!(w.is_some() && new);
    // The low alert rises to critical: one ticket now, and only once.
    let (r, new) = d.level_open_alert(&alert("al-1", "dev-1", "critical"), acme, false, NOW + 120).unwrap();
    assert!(r.is_some() && new);
    assert_eq!(d.level_open_alert(&alert("al-1", "dev-1", "critical"), acme, false, NOW + 180).unwrap(), (r, false));
    assert_eq!(tickets(&d), 2);
    assert_eq!(d.level_alerts_recorded().unwrap()[0].ticket_id, r);
    // A lower level takes information too, and a higher one holds back warnings; tickets already open stay.
    let mut s = d.level_settings().unwrap().0;
    s.alert_min_severity = "information".into();
    d.set_level_settings(&s, None, None).unwrap();
    assert!(d.level_open_alert(&alert("al-3", "dev-1", "information"), acme, false, NOW).unwrap().0.is_some());
    s.alert_min_severity = "critical".into();
    d.set_level_settings(&s, None, None).unwrap();
    assert_eq!(d.level_open_alert(&alert("al-4", "dev-1", "warning"), acme, false, NOW).unwrap().0, None);
    assert_eq!(tickets(&d), 3, "existing tickets for low alerts are left as they are");
    s.alert_min_severity = "emergency".into();
    assert!(d.set_level_settings(&s, None, None).is_err());
    assert_eq!(d.level_alerts_for_device("dev-1").unwrap().len(), 1, "al-4 shows on the device's asset");
    // An alert that is no longer active and never had a ticket is closed in the record.
    assert_eq!(d.level_close_recorded_except(&["al-4".to_string()], NOW + 300).unwrap(), 0);
    assert_eq!(d.level_close_recorded_except(&[], NOW + 300).unwrap(), 1);
    assert_eq!(d.level_alerts_recorded().unwrap().iter().filter(|a| a.resolved_at.is_none() && a.ticket_id.is_none()).count(), 0);
    // Recorded alerts for a device (its asset's view).
    assert_eq!(d.level_alerts_for_device("dev-1").unwrap().len(), 0, "closed");
}

#[test]
fn a_layout_56_file_gets_warning_as_the_minimum_severity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..55] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=56;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert_eq!(d.level_settings().unwrap().0.alert_min_severity, "warning");
}
