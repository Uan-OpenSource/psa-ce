//! Action1 (#25): the secret kept here, organizations given to clients, endpoints tied to the
//! client's Level asset by serial then hostname (else a new asset), the Patch panel's figures,
//! and the layout-42 upgrade with the new permission.

use super::*;

const NOW: Ts = 1_797_244_680;

fn ep(id: &str, name: &str, serial: &str, critical: i64) -> Action1Endpoint {
    Action1Endpoint { id: id.into(), name: name.into(), serial: serial.into(), os: "Windows 11".into(), status: "Connected".into(), last_seen: String::new(), missing_critical: critical, missing_other: 1 }
}

#[test]
fn settings_keep_the_secret_here() {
    let mut d = Desk::open_in_memory().unwrap();
    let (s, set, st) = d.action1_settings().unwrap();
    assert_eq!((s.clone(), set, st.last_try_at), (Action1Settings::default(), false, None));
    d.set_action1_settings(&Action1Settings { client_id: "api-1".into(), ..s.clone() }, Some("sec-1")).unwrap();
    assert_eq!(d.action1_secret().unwrap(), "sec-1");
    d.set_action1_settings(&Action1Settings { client_id: "api-1".into(), poll_minutes: 30, ..s.clone() }, None).unwrap();
    assert_eq!((d.action1_secret().unwrap().as_str(), d.action1_settings().unwrap().0.poll_minutes), ("sec-1", 30), "None keeps the secret");
    assert!(d.set_action1_settings(&s, Some("a b")).is_err());
    assert!(d.set_action1_settings(&Action1Settings { region: Action1Region::Custom, custom_url: "x".into(), ..s }, None).is_err());
}

#[test]
fn endpoints_tie_to_the_clients_level_asset_by_serial_then_hostname() {
    let mut d = Desk::open_in_memory().unwrap();
    let acme = d.add_client("Acme", "").unwrap();
    let other = d.add_client("Other", "").unwrap();
    let (ws, _) = d.import_asset(LEVEL_SOURCE, "lv-1", acme, "workstation", "ACME-WS-01", "SN-1", None, NOW).unwrap();
    let (dc, _) = d.import_asset(LEVEL_SOURCE, "lv-2", acme, "server", "ACME-DC", "", None, NOW).unwrap();
    let (_elsewhere, _) = d.import_asset(LEVEL_SOURCE, "lv-3", other, "workstation", "ACME-NEW", "SN-3", None, NOW).unwrap();
    d.action1_orgs_seen(&[("org-1".into(), "Acme".into()), ("org-2".into(), "Unmapped".into())]).unwrap();
    assert!(d.set_action1_org_client("org-x", Some(acme)).unwrap_err().contains("not known"));
    d.set_action1_org_client("org-1", Some(acme)).unwrap();
    let added = d
        .action1_endpoints_seen("org-1", acme, &[ep("e1", "renamed-pc", "sn-1", 2), ep("e2", "acme-dc.acme.local", "", 0), ep("e3", "ACME-NEW", "SN-3", 1)], NOW)
        .unwrap();
    assert_eq!(added, 1, "only the endpoint with no match is a new asset");
    let asset_of = |d: &Desk, e: &str| -> Id { d.conn.query_row("SELECT asset_id FROM action1_endpoints WHERE endpoint_id=?1", [e], |r| r.get(0)).unwrap() };
    assert_eq!(asset_of(&d, "e1"), ws, "by serial");
    assert_eq!(asset_of(&d, "e2"), dc, "by hostname");
    let e3 = asset_of(&d, "e3");
    let a3 = d.asset(e3).unwrap();
    assert_eq!((a3.client_id, a3.external_source.as_deref()), (acme, Some(ACTION1_SOURCE)), "another client's asset is never matched");
    // Seen again: the same assets, nothing new; an endpoint gone drops off.
    assert_eq!(d.action1_endpoints_seen("org-1", acme, &[ep("e1", "renamed-pc", "sn-1", 2), ep("e2", "acme-dc", "", 0)], NOW + 60).unwrap(), 0);
    assert_eq!(asset_of(&d, "e1"), ws);
    assert_eq!(d.action1_orgs().unwrap()[0].endpoints, 2);
    // The Patch panel.
    assert!(d.client_patch(acme).unwrap().linked);
    d.action1_updates_seen("e1", &[Action1Update { name: "2026-12 Cumulative Update".into(), version: "KB5049999".into(), severity: "Critical".into(), released: "2026-12-09".into() }, Action1Update { name: "7-Zip".into(), version: "24.09".into(), severity: "Important".into(), released: String::new() }]).unwrap();
    let p = d.client_patch(acme).unwrap();
    assert_eq!((p.endpoints, p.checked_at, p.critical.len()), (2, None, 1), "not checked until the vulnerabilities are in");
    assert_eq!((p.critical[0].0.as_str(), p.critical[0].1), ("renamed-pc", ws));
    d.action1_vulns_seen("org-1", &[Action1Vuln { cve: "CVE-2026-1".into(), score: "7.5".into(), software: "Chrome".into(), endpoints: 1, status: "New".into() }, Action1Vuln { cve: "CVE-2026-2".into(), score: "9.8".into(), software: "Edge".into(), endpoints: 2, status: "New".into() }, Action1Vuln { cve: "CVE-2026-3".into(), score: "8.0".into(), software: "Old".into(), endpoints: 1, status: "Remediated".into() }], NOW).unwrap();
    let p = d.client_patch(acme).unwrap();
    assert_eq!(p.checked_at, Some(NOW));
    assert_eq!(p.vulns.iter().map(|v| v.cve.as_str()).collect::<Vec<_>>(), vec!["CVE-2026-2", "CVE-2026-1"], "open ones, worst first");
    // A check replaces the picture.
    d.action1_updates_seen("e1", &[]).unwrap();
    assert!(d.client_patch(acme).unwrap().critical.is_empty());
    assert!(!d.client_patch(other).unwrap().linked);
}

#[test]
fn layout41_file_gets_action1_and_the_patch_permission() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..40] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=41;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout41-backup").exists());
    let has = |role: Id| -> bool { d.conn.query_row("SELECT EXISTS (SELECT 1 FROM role_grants WHERE role_id = ?1 AND permission = 'patch.view' AND granted = 1)", [role], |r| r.get(0)).unwrap() };
    assert!(has(2) && has(3) && !has(4), "Manager and Technician, not Finance");
    assert!(d.action1_orgs().unwrap().is_empty());
}
