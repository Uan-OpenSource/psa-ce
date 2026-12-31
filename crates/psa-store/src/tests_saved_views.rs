//! Saved views (#97): a person's views of a list screen, pinned, shared with the team, kept per
//! person; a layout 67 file (a real older file shape) upgrades with a backup.

use super::tests_charges::{fix, NOW};
use super::*;

const CFG: &str = r#"{"filters":{"text":"acme"},"sort":{"column":"name","descending":false},"columns":["name","phone"]}"#;

#[test]
fn a_view_is_kept_per_person_pinned_shared_and_only_its_owner_changes_it() {
    let mut f = fix();
    let me = f.tech;
    let other = f.d.add_tech("Robin").unwrap();
    let d = &mut f.d;
    assert!(d.saved_views("clients", me).unwrap().is_empty());
    let v = d.save_view(me, "clients", "  Acme only ", CFG, false, NOW).unwrap();
    let mine = d.saved_views("clients", me).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!((mine[0].name.as_str(), mine[0].config.as_str(), mine[0].pinned, mine[0].shared, mine[0].mine, mine[0].owner.as_str()), ("Acme only", CFG, false, false, true, "Avery"));
    assert!(d.saved_views("clients", other).unwrap().is_empty(), "a private view is nobody else's");
    assert!(d.saved_views("assets", me).unwrap().is_empty(), "views belong to one screen");
    // Pin and share.
    d.set_view_pinned(me, v, true).unwrap();
    d.set_view_shared(me, v, true).unwrap();
    let theirs = d.saved_views("clients", other).unwrap();
    assert_eq!(theirs.len(), 1, "a shared view is the team's");
    assert!(!theirs[0].mine && theirs[0].shared && theirs[0].owner == "Avery");
    // Only the owner changes, pins, shares, deletes.
    for r in [d.update_view(other, v, "{}"), d.set_view_pinned(other, v, false), d.set_view_shared(other, v, false), d.delete_view(other, v)] {
        assert!(r.unwrap_err().contains("Only the person who made a view"), "owner only");
    }
    assert!(d.saved_views("clients", me).unwrap()[0].pinned);
    // The same name twice (any case) is refused for the same person, allowed for another.
    assert!(d.save_view(me, "clients", "acme ONLY", CFG, false, NOW).unwrap_err().contains("already have a view called"));
    d.save_view(other, "clients", "Acme only", CFG, false, NOW).unwrap();
    // Update, then delete.
    d.update_view(me, v, r#"{"filters":{}}"#).unwrap();
    assert_eq!(d.saved_views("clients", me).unwrap().iter().find(|x| x.id == v).unwrap().config, r#"{"filters":{}}"#);
    d.delete_view(me, v).unwrap();
    assert!(d.saved_views("clients", me).unwrap().is_empty());
    assert!(d.delete_view(me, v).unwrap_err().contains("no longer exists"));
}

#[test]
fn a_view_needs_a_name_json_and_a_small_size() {
    let mut f = fix();
    let me = f.tech;
    let d = &mut f.d;
    assert!(d.save_view(me, "clients", "   ", CFG, false, NOW).unwrap_err().contains("Give the view a name"));
    assert!(d.save_view(me, "clients", &"x".repeat(61), CFG, false, NOW).unwrap_err().contains("60 characters"));
    assert!(d.save_view(me, "clients", "Bad", "not json", false, NOW).unwrap_err().contains("could not be read"));
    assert!(d.save_view(me, "clients", "Big", &format!("\"{}\"", "x".repeat(9000)), false, NOW).unwrap_err().contains("too large"));
    assert!(d.save_view(me, "", "Nameless screen", CFG, false, NOW).unwrap_err().contains("cannot keep views"));
    assert!(d.saved_views("clients", me).unwrap().is_empty(), "a refused save keeps nothing");
}

#[test]
fn pinned_views_come_first_then_by_name_and_my_own_before_the_team_s() {
    let mut f = fix();
    let me = f.tech;
    let other = f.d.add_tech("Robin").unwrap();
    let d = &mut f.d;
    let b = d.save_view(me, "assets", "Beta", CFG, false, NOW).unwrap();
    d.save_view(me, "assets", "alpha", CFG, false, NOW).unwrap();
    let t = d.save_view(other, "assets", "Aardvark team", CFG, true, NOW).unwrap();
    d.set_view_pinned(other, t, true).unwrap();
    d.set_view_pinned(me, b, true).unwrap();
    let names: Vec<String> = d.saved_views("assets", me).unwrap().into_iter().map(|v| v.name).collect();
    assert_eq!(names, vec!["Beta", "alpha", "Aardvark team"]);
}

#[test]
fn a_layout_67_file_upgrades_with_a_backup_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..66] {
            step(&tx).unwrap();
        }
        tx.execute_batch("INSERT INTO techs(id, name, username) VALUES (1, 'Avery', 'avery'); INSERT INTO clients(id, name) VALUES (7, 'Kept Client'); PRAGMA user_version=67;").unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout67-backup").exists(), "VACUUM INTO backup named for the old layout");
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    let old = rusqlite::Connection::open(dir.path().join("psa.db.layout67-backup")).unwrap();
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 67, "the backup is the file as it was");
    assert!(old.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='saved_views'", [], |r| r.get::<_, i64>(0)).unwrap() == 0);
    assert_eq!(d.conn.query_row("SELECT name FROM clients WHERE id=7", [], |r| r.get::<_, String>(0)).unwrap(), "Kept Client");
    assert!(d.saved_views("clients", 1).unwrap().is_empty());
    d.save_view(1, "clients", "First", CFG, true, 1).unwrap();
    drop(d);
    assert_eq!(Desk::open(&path).unwrap().saved_views("clients", 1).unwrap().len(), 1, "opening again changes nothing");
}
