//! Per-person theme choice (#128): kept per person, validated, and a layout 68 file (a real older
//! file shape) upgrades with a backup. Favourite reports (#106) likewise, from layout 70.

use super::tests_charges::{fix, NOW};
use psa_core::ReportKind;
use super::*;

#[test]
fn a_theme_is_kept_per_person_and_changes_replace_it() {
    let mut f = fix();
    let me = f.tech;
    let other = f.d.add_tech("Robin").unwrap();
    let d = &mut f.d;
    assert_eq!(d.my_theme(me).unwrap(), None, "none until chosen");
    d.set_my_theme(me, "light", NOW).unwrap();
    d.set_my_theme(other, "system", NOW).unwrap();
    assert_eq!(d.my_theme(me).unwrap().as_deref(), Some("light"));
    assert_eq!(d.my_theme(other).unwrap().as_deref(), Some("system"));
    d.set_my_theme(me, " dark ", NOW + 1).unwrap();
    assert_eq!(d.my_theme(me).unwrap().as_deref(), Some("dark"));
    assert_eq!(d.conn.query_row("SELECT COUNT(*) FROM tech_prefs", [], |r| r.get::<_, i64>(0)).unwrap(), 2, "one row each");
    for bad in ["", "   ", "Light", "dark mode", "x'; drop table techs;--", &"a".repeat(41)] {
        assert!(d.set_my_theme(me, bad, NOW).unwrap_err().contains("cannot be kept"), "{bad:?}");
    }
    assert_eq!(d.my_theme(me).unwrap().as_deref(), Some("dark"), "a refused choice changes nothing");
}

#[test]
fn a_layout_68_file_upgrades_with_a_backup_and_keeps_its_views() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..67] {
            step(&tx).unwrap();
        }
        tx.execute_batch("INSERT INTO techs(id, name, username) VALUES (1, 'Avery', 'avery'); INSERT INTO saved_views(tech_id, screen, name, config, created_at) VALUES (1, 'clients', 'Kept view', '{}', 5); PRAGMA user_version=68;").unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout68-backup").exists(), "VACUUM INTO backup named for the old layout");
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    let old = rusqlite::Connection::open(dir.path().join("psa.db.layout68-backup")).unwrap();
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 68, "the backup is the file as it was");
    assert_eq!(old.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='tech_prefs'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert_eq!(d.saved_views("clients", 1).unwrap().len(), 1, "the saved view survived");
    assert_eq!(d.my_theme(1).unwrap(), None);
    d.set_my_theme(1, "dark", 9).unwrap();
    drop(d);
    assert_eq!(Desk::open(&path).unwrap().my_theme(1).unwrap().as_deref(), Some("dark"), "opening again changes nothing");
}

#[test]
fn report_favourites_are_kept_per_person_in_list_order() {
    let mut f = fix();
    let me = f.tech;
    let other = f.d.add_tech("Robin").unwrap();
    let d = &mut f.d;
    assert_eq!(d.report_favourites(me).unwrap(), vec![], "none until starred");
    d.set_report_favourite(me, ReportKind::Profit, true, NOW).unwrap();
    d.set_report_favourite(me, ReportKind::Profit, true, NOW + 1).unwrap();
    assert_eq!(d.set_report_favourite(me, ReportKind::Sla, true, NOW + 2).unwrap(), vec![ReportKind::Sla, ReportKind::Profit]);
    assert_eq!(d.report_favourites(other).unwrap(), vec![], "one person's stars are not another's");
    assert_eq!(d.set_report_favourite(me, ReportKind::Sla, false, NOW + 3).unwrap(), vec![ReportKind::Profit]);
    // A key this version does not know (a newer build's report) is left out, not an error.
    d.conn.execute("INSERT INTO report_favourites(tech_id, kind, added_at) VALUES (?1, 'future', 1)", [me]).unwrap();
    assert_eq!(d.report_favourites(me).unwrap(), vec![ReportKind::Profit]);
}

#[test]
fn a_layout_70_file_upgrades_with_a_backup_and_keeps_the_theme() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..69] {
            step(&tx).unwrap();
        }
        tx.execute_batch("INSERT INTO techs(id, name, username) VALUES (1, 'Avery', 'avery'); INSERT INTO tech_prefs(tech_id, theme, updated_at) VALUES (1, 'light', 5); PRAGMA user_version=70;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout70-backup").exists(), "backup named for the old layout");
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert_eq!(d.my_theme(1).unwrap().as_deref(), Some("light"));
    assert_eq!(d.report_favourites(1).unwrap(), vec![]);
}
