//! #46: users, sign-in, roles and permissions in the store.

use super::*;

const NOW: Ts = 1_797_244_680;
const PW: &str = "test-password-1";

/// A file with the four sample people, no tickets to speak of.
fn sample() -> Desk {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(30, NOW).unwrap();
    d
}

fn admin_of(d: &mut Desk) -> SignedIn {
    d.setup_first_admin(Some(1), "", "avery", PW, NOW).unwrap()
}

#[test]
fn a_new_file_needs_setup_and_setup_happens_once() {
    let mut d = sample();
    assert!(d.needs_setup().unwrap());
    let people: Vec<String> = d.setup_people().unwrap().into_iter().map(|t| t.name).collect();
    assert_eq!(people, vec!["Avery Tech", "Jamie Tech", "Robin Tech", "Skyler Tech"]);
    assert!(d.setup_first_admin(Some(1), "", "avery", "short", NOW).unwrap_err().contains("8 to 128"));
    assert!(d.setup_first_admin(Some(1), "", "jamie", PW, NOW).unwrap_err().contains("taken"));
    let me = admin_of(&mut d);
    assert_eq!((me.id, me.name.as_str(), me.username.as_str()), (1, "Avery Tech", "avery"));
    assert!(!d.needs_setup().unwrap());
    assert!(d.setup_people().unwrap().is_empty());
    assert!(d.setup_first_admin(None, "Mallory", "mallory", PW, NOW).unwrap_err().contains("already been done"));
    assert!(d.access_of(me.id).unwrap().admin);
    // The wizard can also add someone new.
    let mut d = sample();
    let me = d.setup_first_admin(None, "Alex Moreno", "alex", PW, NOW).unwrap();
    assert_eq!(me.username, "alex");
    assert!(d.access_of(me.id).unwrap().admin);
    assert_eq!(d.users().unwrap().len(), 5);
}

#[test]
fn sign_in_gives_one_answer_for_every_failure_and_logs_it() {
    let mut d = sample();
    let admin = admin_of(&mut d);
    let robin = 3;
    assert_eq!(d.sign_in("AVERY ", PW, NOW).unwrap(), admin, "usernames ignore case and spaces");
    let wrong = d.sign_in("avery", "nope-nope-nope", NOW).unwrap_err();
    let unknown = d.sign_in("nobody", PW, NOW).unwrap_err();
    let no_password = d.sign_in("robin", PW, NOW).unwrap_err();
    d.set_user_password(admin.id, robin, PW, NOW).unwrap();
    d.set_user_active(admin.id, robin, false, NOW).unwrap();
    let inactive = d.sign_in("robin", PW, NOW).unwrap_err();
    for m in [&unknown, &no_password, &inactive] {
        assert_eq!(m, &wrong);
    }
    assert_eq!(wrong, "Wrong username or password.");
    let fails: i64 = d.conn.query_row("SELECT COUNT(*) FROM auth_events WHERE kind='sign_in_failed'", [], |r| r.get(0)).unwrap();
    assert_eq!(fails, 4);
    assert!(d.current_user(robin).unwrap_err().contains("deactivated"));
    assert_eq!(d.access_of(robin).unwrap(), Access::default(), "a deactivated person holds nothing");
}

#[test]
fn five_wrong_lock_for_a_minute_and_a_restart_does_not_clear_it() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut d = Desk::open_dir(dir.path()).unwrap();
        d.seed_demo(10, NOW).unwrap();
        d.set_sample_password(PW, NOW).unwrap();
        for i in 0..5 {
            assert_eq!(d.sign_in("jamie", "wrong-wrong", NOW + i).unwrap_err(), "Wrong username or password.");
        }
        assert!(d.sign_in("jamie", PW, NOW + 5).unwrap_err().contains("Try again in"), "even the right password waits");
    }
    let mut d = Desk::open_dir(dir.path()).unwrap();
    assert!(d.sign_in("jamie", PW, NOW + 30).unwrap_err().contains("Try again in 34 seconds"));
    d.sign_in("avery", PW, NOW + 30).expect("locking one person does not lock another");
    d.sign_in("jamie", PW, NOW + 65).expect("the lock ends after a minute");
}

#[test]
fn passwords_are_never_stored_as_text_and_equal_ones_hash_differently() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    let hashes: Vec<String> = {
        let mut d = Desk::open(&path).unwrap();
        d.seed_demo(10, NOW).unwrap();
        d.set_sample_password("same-secret-123", NOW).unwrap();
        let mut st = d.conn.prepare("SELECT password_hash FROM techs ORDER BY id").unwrap();
        let v = st.query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
        v
    };
    for blob in [std::fs::read(&path).unwrap(), std::fs::read(path.with_extension("db-wal")).unwrap_or_default()] {
        assert!(!blob.windows(15).any(|w| w == b"same-secret-123"), "the password appeared in the file");
    }
    assert_eq!(hashes.len(), 4);
    assert!(hashes.iter().all(|h| h.starts_with("$argon2id$")));
    let distinct: std::collections::BTreeSet<&String> = hashes.iter().collect();
    assert_eq!(distinct.len(), 4);
    let d = Desk::open(&path).unwrap();
    assert!(d.users().unwrap().iter().all(|u| u.has_password));
}

#[test]
fn starting_roles_permissions_add_up_and_the_newest_grant_wins() {
    let mut d = sample();
    let admin = admin_of(&mut d);
    let (jamie, robin, skyler) = (2, 3, 4);
    let manager = d.access_of(jamie).unwrap();
    let tech = d.access_of(robin).unwrap();
    let finance = d.access_of(skyler).unwrap();
    use Permission::{Can, Do};
    assert!(manager.can(Do(Action::FinalizeInvoice)) && !manager.can(Do(Action::ManageUsers)) && !manager.can(Do(Action::ChangeSettings)));
    assert!(tech.can(Can(Area::Tickets, Verb::Edit)) && !tech.view(Area::Invoices) && !tech.view(Area::DashboardMoney));
    assert!(finance.view(Area::Invoices) && !finance.view(Area::Tickets));
    // Two roles: the permissions add up.
    d.update_user(admin.id, robin, "Robin Tech", &[3, 4], NOW).unwrap();
    let both = d.access_of(robin).unwrap();
    assert!(both.can(Can(Area::Tickets, Verb::Edit)) && both.view(Area::Invoices) && both.can(Do(Action::RecordPayment)));
    // Withdrawing a permission from a role is a new row; the newest wins.
    let tech_role = d.roles().unwrap().into_iter().find(|r| r.name == "Technician").unwrap();
    let fewer: Vec<String> = tech_role.permissions.iter().filter(|k| *k != "tickets.create").cloned().collect();
    d.save_role(admin.id, Some(3), "Technician", &fewer, NOW).unwrap();
    d.update_user(admin.id, robin, "Robin Tech", &[3], NOW).unwrap();
    assert!(!d.access_of(robin).unwrap().can(Can(Area::Tickets, Verb::Create)));
    d.save_role(admin.id, Some(3), "Technician", &tech_role.permissions, NOW).unwrap();
    assert!(d.access_of(robin).unwrap().can(Can(Area::Tickets, Verb::Create)));
    let rows: i64 = d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE role_id=3 AND permission='tickets.create'", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 3, "granted at the start, withdrawn, granted again");
    // Saving with nothing changed adds no rows.
    let before: i64 = d.conn.query_row("SELECT COUNT(*) FROM role_grants", [], |r| r.get(0)).unwrap();
    d.save_role(admin.id, Some(3), "Technician", &tech_role.permissions, NOW).unwrap();
    assert_eq!(d.conn.query_row("SELECT COUNT(*) FROM role_grants", [], |r| r.get::<_, i64>(0)).unwrap(), before);
}

#[test]
fn only_someone_who_manages_users_changes_users_and_roles() {
    let mut d = sample();
    let admin = admin_of(&mut d);
    let jamie = 2; // Manager: everything but users and settings
    let refused = d.add_user(jamie, "Pat New", "patnew", Some(PW), &[3], NOW).unwrap_err();
    assert!(refused.contains("Manage users and roles"), "{refused}");
    assert!(d.save_role(jamie, None, "Dispatcher", &[], NOW).is_err());
    assert!(d.set_user_password(jamie, 3, PW, NOW).is_err());
    assert!(d.set_user_active(jamie, 3, false, NOW).is_err());
    assert!(d.update_user(jamie, 3, "Robin", &[1], NOW).is_err(), "a manager cannot make anyone admin");
    assert!(d.delete_role(jamie, 4, NOW).is_err());
    let id = d.add_user(admin.id, "Pat New", "PatNew", Some(PW), &[3], NOW).unwrap();
    assert_eq!(d.sign_in("patnew", PW, NOW).unwrap().id, id);
    assert!(d.add_user(admin.id, "Pat Two", "patnew", None, &[3], NOW).unwrap_err().contains("taken"));
    assert!(d.add_user(admin.id, "Pat Two", "pat2", None, &[], NOW).unwrap_err().contains("at least one role"));
    assert!(d.add_user(admin.id, "Pat Two", "pat2", None, &[99], NOW).unwrap_err().contains("does not exist"));
    // Without a password the new person cannot sign in until one is set.
    let pat2 = d.add_user(admin.id, "Pat Two", "pat2", None, &[3], NOW).unwrap();
    assert!(d.sign_in("pat2", PW, NOW).is_err());
    d.set_user_password(admin.id, pat2, PW, NOW).unwrap();
    d.sign_in("pat2", PW, NOW).unwrap();
    // Their own password, with the old one.
    assert!(d.change_own_password(pat2, "wrong-old-1", "new-password-2", NOW).unwrap_err().contains("current password"));
    d.change_own_password(pat2, PW, "new-password-2", NOW).unwrap();
    d.sign_in("pat2", "new-password-2", NOW).unwrap();
}

#[test]
fn the_last_administrator_cannot_be_removed_or_demoted() {
    let mut d = sample();
    let admin = admin_of(&mut d);
    assert!(d.set_user_active(admin.id, admin.id, false, NOW).unwrap_err().contains("at least one active administrator"));
    assert!(d.update_user(admin.id, admin.id, "Avery Tech", &[2], NOW).unwrap_err().contains("at least one active administrator"));
    // A second administrator who can sign in makes it possible.
    d.set_user_password(admin.id, 2, PW, NOW).unwrap();
    d.update_user(admin.id, 2, "Jamie Tech", &[1], NOW).unwrap();
    d.update_user(admin.id, admin.id, "Avery Tech", &[2], NOW).unwrap();
    assert!(!d.access_of(admin.id).unwrap().admin);
    assert!(d.set_user_active(2, 2, false, NOW).is_err(), "Jamie is now the last one");
}

#[test]
fn the_admin_role_is_fixed_and_a_role_in_use_cannot_go() {
    let mut d = sample();
    let admin = admin_of(&mut d);
    assert!(d.save_role(admin.id, Some(1), "Boss", &[], NOW).unwrap_err().contains("cannot be edited"));
    assert!(d.delete_role(admin.id, 1, NOW).unwrap_err().contains("cannot be deleted"));
    assert!(d.delete_role(admin.id, 4, NOW).unwrap_err().contains("Give them other roles first"));
    assert!(d.save_role(admin.id, None, "finance", &[], NOW).unwrap_err().contains("already a role"));
    assert!(d.save_role(admin.id, None, "Dispatcher", &["tickets.fly".into()], NOW).unwrap_err().contains("tickets.fly"));
    let disp = d.save_role(admin.id, None, "Dispatcher", &["tickets.view".into(), "tickets.edit".into()], NOW).unwrap();
    let r = d.roles().unwrap().into_iter().find(|r| r.id == disp).unwrap();
    assert_eq!(r.permissions, vec!["tickets.view", "tickets.edit"]);
    assert_eq!(d.roles().unwrap()[0].permissions.len(), Permission::all().len(), "Admin lists every permission");
    d.delete_role(admin.id, disp, NOW).unwrap();
    assert!(d.roles().unwrap().iter().all(|r| r.id != disp));
    d.save_role(admin.id, None, "Dispatcher", &[], NOW).expect("a deleted role's name is free again");
}

#[test]
fn the_database_itself_keeps_people_history_and_grants() {
    let mut d = sample();
    let admin = admin_of(&mut d);
    d.sign_in("avery", "wrong-wrong", NOW).unwrap_err();
    for sql in [
        "DELETE FROM techs WHERE id=4",
        "UPDATE techs SET username='boss' WHERE id=1",
        "UPDATE auth_events SET kind='x'",
        "DELETE FROM auth_events",
        "UPDATE role_grants SET granted=0",
        "DELETE FROM role_grants WHERE role_id=3",
        "INSERT INTO role_grants(role_id, permission, granted, at) VALUES (1, 'tickets.view', 0, 0)",
        "UPDATE roles SET name='Boss' WHERE id=1",
        "DELETE FROM roles WHERE id=4",
        "INSERT INTO roles(name, is_admin) VALUES ('Root', 1)",
        "INSERT INTO techs(name) VALUES ('No Username')",
    ] {
        assert!(d.conn.execute(sql, []).is_err(), "{sql} was allowed");
    }
    // A person with no password yet may still get another username (the wizard does this).
    d.conn.execute("UPDATE techs SET username='robin.t' WHERE id=3", []).unwrap();
    assert_eq!(admin.id, 1);
}

#[test]
fn entries_are_stamped_with_who_did_them() {
    let mut d = sample();
    let admin = admin_of(&mut d);
    let draft = d.invoices(None, Some(InvoiceState::Draft)).unwrap().remove(0);
    d.finalize_invoice_by(draft.id, Some(admin.id), NOW).unwrap();
    assert_eq!(d.finalized_by(draft.id).unwrap(), Some(admin.id));
    let inv = d.invoice_summary(draft.id).unwrap();
    let pay = d.record_payment_by(inv.id, d.today(NOW).unwrap(), 100, PaymentMethod::Check, "1001", Some(4), NOW).unwrap();
    assert_eq!(d.recorded_by(pay).unwrap(), Some(4));
}

/// A real layout-17 file (before #46) with three techs, two of the same first name.
#[test]
fn layout17_techs_become_users_with_no_password_and_keep_their_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..16] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "PRAGMA user_version=17;
             INSERT INTO techs(id, name) VALUES (1, 'Avery Tech'), (2, 'Avery Stone'), (3, 'Jo');
             INSERT INTO settings(key, value) VALUES ('current_tech', '2');
             INSERT INTO clients(id, name, phone) VALUES (1, 'Acme', '');
             INSERT INTO tickets(id, number, client_id, title, status, priority, prio_rank, assignee_id, created_at, updated_at) VALUES (1, 1, 1, 'Printer', 'open', 'normal', 1, 2, 1000, 1000);
             INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (1, 2, 'Looked at it', 1, 1100);",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert!(dir.path().join("psa.db.layout17-backup").exists());
    let users = d.users().unwrap();
    let names: Vec<(&str, &str, bool, Vec<Id>)> = users.iter().map(|u| (u.name.as_str(), u.username.as_str(), u.has_password, u.role_ids.clone())).collect();
    assert_eq!(
        names,
        vec![("Avery Stone", "avery2", false, vec![3]), ("Avery Tech", "avery", false, vec![3]), ("Jo", "jouser3", false, vec![3])],
        "every tech is a Technician with no password"
    );
    // History keeps its names; the ticket keeps its assignee.
    let det = d.ticket_detail(1, None, 5000).unwrap();
    assert_eq!(det.assignee_name.as_deref(), Some("Avery Stone"));
    assert!(det.timeline.iter().any(|i| matches!(i, TimelineItem::Note { by: Some(b), .. } if b == "Avery Stone")));
    let current: Option<String> = d.conn.query_row("SELECT value FROM settings WHERE key='current_tech'", [], |r| r.get(0)).optional().unwrap();
    assert_eq!(current, None, "the old tech picker setting is gone");
    // Nobody can sign in: the first-run wizard makes the first administrator.
    assert!(d.needs_setup().unwrap());
    assert!(d.sign_in("avery", PW, NOW).is_err());
    let me = d.setup_first_admin(Some(1), "", "avery", PW, NOW).unwrap();
    assert!(d.access_of(me.id).unwrap().admin);
    assert_eq!(d.roles().unwrap().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["Admin", "Manager", "Technician", "Finance"]);
    drop(d);
    let mut d = Desk::open(&path).unwrap();
    assert!(!dir.path().join("psa.db.layout17-backup-2").exists());
    d.sign_in("avery", PW, NOW).unwrap();
}
