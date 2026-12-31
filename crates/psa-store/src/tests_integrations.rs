//! The connector framework's shared storage (#70).

use super::*;
use std::collections::BTreeMap;

const NOW: Ts = 1_797_244_680;
const DAY: Ts = 86_400;

fn m(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

#[test]
fn values_and_secrets_are_kept_and_secrets_never_listed() {
    let mut d = Desk::open_in_memory().unwrap();
    let none: BTreeMap<String, Option<String>> = BTreeMap::new();
    d.set_integration_values("demo", &m(&[("url", "http://x"), ("poll", "5")]), &[("key".to_string(), Some(" s3cret ".to_string()))].into_iter().collect()).unwrap();
    let (v, s) = d.integration_values("demo").unwrap();
    assert_eq!(v, m(&[("poll", "5"), ("url", "http://x")]), "secrets are not among the values");
    assert!(s.contains("key"));
    assert_eq!(d.integration_secret("demo", "key").unwrap(), "s3cret");
    // None keeps the secret; "" clears it.
    d.set_integration_values("demo", &m(&[("poll", "6")]), &[("key".to_string(), None)].into_iter().collect()).unwrap();
    assert_eq!(d.integration_secret("demo", "key").unwrap(), "s3cret");
    d.set_integration_values("demo", &BTreeMap::new(), &[("key".to_string(), Some(String::new()))].into_iter().collect()).unwrap();
    assert!(d.integration_values("demo").unwrap().1.is_empty());
    d.set_integration_values("other", &m(&[("poll", "9")]), &none).unwrap();
    assert_eq!(d.integration_values("demo").unwrap().0["poll"], "6", "each connector its own");
}

#[test]
fn the_switch_runs_failures_and_the_log() {
    let mut d = Desk::open_in_memory().unwrap();
    assert_eq!(d.integration_enabled("demo").unwrap(), None, "the connector's default holds");
    d.set_integration_enabled("demo", false).unwrap();
    assert_eq!(d.integration_enabled("demo").unwrap(), Some(false));
    d.integration_record("demo", RunKind::Schedule, &Err("Down (503).".into()), NOW - 100 * DAY, 10, None).unwrap();
    d.integration_record("demo", RunKind::Schedule, &Err("Down (503).".into()), NOW - 2 * DAY, 10, None).unwrap();
    d.integration_record("demo", RunKind::Check, &Err("Down (503).".into()), NOW - DAY, 10, None).unwrap();
    let (st, failures) = d.integration_status("demo").unwrap();
    assert_eq!((failures, st.last_error.as_str(), st.last_success_at), (3, "Down (503).", None));
    // A test or dry run changes nothing, so it does not move the schedule.
    d.integration_record("demo", RunKind::Test, &Ok("Connected.".into()), NOW, 5, None).unwrap();
    assert_eq!(d.integration_status("demo").unwrap().1, 3);
    d.integration_record("demo", RunKind::Check, &Ok("2 found.".into()), NOW, 5, None).unwrap();
    let (st, failures) = d.integration_status("demo").unwrap();
    assert_eq!((failures, st.last_error.as_str(), st.last_success_at, st.last_summary.as_str()), (0, "", Some(NOW), "2 found."));
    assert_eq!(d.integration_enabled("demo").unwrap(), Some(false), "recording keeps the switch");
    // The log, newest first; the 100-day-old run is pruned (90 days kept).
    let runs = d.integration_runs("demo", 50).unwrap();
    assert_eq!(runs.iter().map(|r| (r.kind, r.ok)).collect::<Vec<_>>(), vec![(RunKind::Check, true), (RunKind::Test, true), (RunKind::Check, false), (RunKind::Schedule, false)]);
}

#[test]
fn mappings_keep_their_client_when_seen_again() {
    let mut d = Desk::open_in_memory().unwrap();
    let a = d.add_client("Acme", "").unwrap();
    assert!(d.set_integration_mapping("demo", "g1", Some(a)).unwrap_err().contains("not known yet"));
    d.integration_mappings_seen("demo", &[("g1".into(), "Acme HQ".into()), ("g2".into(), "Other".into())], NOW).unwrap();
    d.set_integration_mapping("demo", "g1", Some(a)).unwrap();
    assert!(d.set_integration_mapping("demo", "g2", Some(9999)).is_err());
    d.integration_mappings_seen("demo", &[("g1".into(), "Acme head office".into())], NOW + 60).unwrap();
    let rows = d.integration_mappings("demo").unwrap();
    assert_eq!(rows.iter().map(|r| (r.outside_name.as_str(), r.client_id)).collect::<Vec<_>>(), vec![("Acme head office", Some(a)), ("Other", None)]);
}

#[test]
fn a_connectors_permissions_are_handed_out_once_from_the_settings_permissions() {
    let mut d = Desk::open_in_memory().unwrap();
    assert!(d.grant_integration_once("demo", NOW).unwrap());
    let role = |d: &Desk, id: Id| d.roles().unwrap().into_iter().find(|r| r.id == id).unwrap().permissions;
    // Manager may look at settings but not change them; Technician neither.
    let mgr = role(&d, 2);
    assert!(mgr.contains(&"integration.demo.view".to_string()) && !mgr.contains(&"integration.demo.change".to_string()) && !mgr.contains(&"integration.demo.run".to_string()));
    assert!(!role(&d, 3).iter().any(|k| k.starts_with("integration.demo")));
    // A role edited afterwards keeps what it was given: the second registration grants nothing.
    let admin = d.setup_first_admin(None, "Ada Admin", "ada", "correct horse battery", NOW).unwrap().id;
    let keep: Vec<String> = mgr.into_iter().filter(|k| k != "integration.demo.view").collect();
    d.save_role(admin, Some(2), "Manager", &keep, NOW).unwrap();
    assert!(!d.grant_integration_once("demo", NOW + 1).unwrap());
    assert!(!role(&d, 2).contains(&"integration.demo.view".to_string()));
}

#[test]
fn layout45_file_gets_the_connector_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..44] {
            step(&tx).unwrap();
        }
        tx.execute_batch("INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', ''); PRAGMA user_version=45;").unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout45-backup").exists());
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert_eq!(d.integration_enabled("level").unwrap(), None);
    d.integration_mappings_seen("demo", &[("g".into(), "G".into())], NOW).unwrap();
    d.set_integration_mapping("demo", "g", Some(1)).unwrap();
}
