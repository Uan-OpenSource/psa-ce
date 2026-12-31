//! Users, sign-in, roles and permissions (#46). The people who were "techs" are the users: the
//! `techs` table keeps its name and ids, so every note, status change and time entry keeps its
//! author, and gains a username, an active flag and a password hash. Rules held here:
//! - nobody is ever deleted (deactivate instead); a username is fixed once the person has a
//!   password; the sign-in log and role grants are append-only (all enforced by triggers);
//! - the Admin role holds every permission without rows and cannot be edited or deleted;
//! - at least one active administrator who can sign in always exists once set up;
//! - an unknown username, a deactivated person, a person with no password and a wrong password
//!   get the same answer and take as long; five wrong in a row lock for a minute, counted from
//!   the log so a restart does not clear it;
//! - changing users or roles needs "manage users" here too, not only at the shell's guard.

use super::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};
use std::collections::BTreeSet;

/// Layout 18 (#46): users (the techs table grows username, active, password), roles with
/// append-only grants, who holds which role, the sign-in log, and who finalized an invoice or
/// recorded a payment. Every existing tech becomes a Technician with no password.
pub(crate) fn layout18(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
ALTER TABLE techs ADD COLUMN username TEXT;
ALTER TABLE techs ADD COLUMN active INTEGER NOT NULL DEFAULT 1;
ALTER TABLE techs ADD COLUMN password_hash TEXT;
ALTER TABLE techs ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
"#,
    )?;
    let people: Vec<(Id, String)> = {
        let mut st = tx.prepare("SELECT id, name FROM techs ORDER BY id")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        v
    };
    let mut taken = BTreeSet::new();
    for (id, name) in people {
        let base = username_from_name(&name, id);
        let mut u = base.clone();
        let mut n = 2;
        while !taken.insert(u.clone()) {
            u = format!("{base}{n}");
            n += 1;
        }
        tx.execute("UPDATE techs SET username=?2 WHERE id=?1", params![id, u])?;
    }
    tx.execute_batch(
        r#"
CREATE UNIQUE INDEX techs_username ON techs(username COLLATE NOCASE);
CREATE TRIGGER techs_no_delete BEFORE DELETE ON techs BEGIN SELECT RAISE(ABORT, 'people are never deleted; deactivate them'); END;
CREATE TRIGGER techs_username_fixed BEFORE UPDATE OF username ON techs
WHEN OLD.password_hash IS NOT NULL AND NEW.username IS NOT OLD.username
BEGIN SELECT RAISE(ABORT, 'a username cannot change once the person can sign in'); END;
CREATE TRIGGER techs_need_username BEFORE INSERT ON techs WHEN NEW.username IS NULL
BEGIN SELECT RAISE(ABORT, 'a person needs a username'); END;

CREATE TABLE roles (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  is_admin INTEGER NOT NULL DEFAULT 0,
  deleted INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX roles_name ON roles(name COLLATE NOCASE) WHERE deleted = 0;
CREATE TRIGGER roles_no_delete BEFORE DELETE ON roles BEGIN SELECT RAISE(ABORT, 'roles are kept; delete marks them deleted'); END;
CREATE TRIGGER roles_admin_fixed BEFORE UPDATE ON roles WHEN OLD.is_admin = 1 OR NEW.is_admin = 1
BEGIN SELECT RAISE(ABORT, 'the Admin role cannot be changed'); END;
CREATE TRIGGER roles_one_admin BEFORE INSERT ON roles WHEN NEW.is_admin = 1 AND EXISTS (SELECT 1 FROM roles WHERE is_admin = 1)
BEGIN SELECT RAISE(ABORT, 'there is one Admin role'); END;

-- One row per grant or withdrawal; the newest row for a role and permission says which.
CREATE TABLE role_grants (
  id INTEGER PRIMARY KEY,
  role_id INTEGER NOT NULL REFERENCES roles(id),
  permission TEXT NOT NULL,
  granted INTEGER NOT NULL,
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL
);
CREATE INDEX role_grants_role ON role_grants(role_id, permission, id);
CREATE TRIGGER role_grants_no_update BEFORE UPDATE ON role_grants BEGIN SELECT RAISE(ABORT, 'role grants are history'); END;
CREATE TRIGGER role_grants_no_delete BEFORE DELETE ON role_grants BEGIN SELECT RAISE(ABORT, 'role grants are history'); END;
CREATE TRIGGER role_grants_not_admin BEFORE INSERT ON role_grants WHEN (SELECT is_admin FROM roles WHERE id = NEW.role_id) = 1
BEGIN SELECT RAISE(ABORT, 'the Admin role holds every permission and cannot be edited'); END;

CREATE TABLE user_roles (
  user_id INTEGER NOT NULL REFERENCES techs(id),
  role_id INTEGER NOT NULL REFERENCES roles(id),
  PRIMARY KEY (user_id, role_id)
);

CREATE TABLE auth_events (
  id INTEGER PRIMARY KEY,
  at INTEGER NOT NULL,
  kind TEXT NOT NULL,
  user_id INTEGER REFERENCES techs(id),
  by_id INTEGER REFERENCES techs(id),
  detail TEXT NOT NULL DEFAULT ''
);
CREATE INDEX auth_events_user ON auth_events(user_id, kind, id);
CREATE TRIGGER auth_events_no_update BEFORE UPDATE ON auth_events BEGIN SELECT RAISE(ABORT, 'the sign-in log is history'); END;
CREATE TRIGGER auth_events_no_delete BEFORE DELETE ON auth_events BEGIN SELECT RAISE(ABORT, 'the sign-in log is history'); END;

ALTER TABLE invoices ADD COLUMN finalized_by INTEGER REFERENCES techs(id);
ALTER TABLE payments ADD COLUMN recorded_by INTEGER REFERENCES techs(id);
DELETE FROM settings WHERE key = 'current_tech';
"#,
    )?;
    for (id, name, perms) in starting_roles() {
        tx.execute("INSERT INTO roles(id, name, is_admin) VALUES (?1,?2,?3)", params![id, name, id == ADMIN_ROLE])?;
        // Permissions of areas added later are granted by their own layout step, so a new file
        // and an upgraded one take the same path.
        for p in perms.into_iter().filter(|p| !added_after_layout18(*p)) {
            tx.execute("INSERT INTO role_grants(role_id, permission, granted, by_id, at) VALUES (?1,?2,1,NULL,0)", params![id, p.key()])?;
        }
    }
    tx.execute("INSERT INTO user_roles(user_id, role_id) SELECT id, ?1 FROM techs", [TECHNICIAN_ROLE])?;
    Ok(())
}

/// Permissions that did not exist at layout 18 (#46): layout 19 adds Charges (#50).
pub(crate) fn added_after_layout18(p: Permission) -> bool {
    matches!(p, Permission::Can(Area::Charges, _))
}

struct Person {
    id: Id,
    name: String,
    username: String,
    active: bool,
    hash: Option<String>,
}

fn person_row(r: &rusqlite::Row) -> rusqlite::Result<Person> {
    Ok(Person { id: r.get(0)?, name: r.get(1)?, username: r.get(2)?, active: r.get(3)?, hash: r.get(4)? })
}

const PERSON: &str = "SELECT id, name, username, active, password_hash FROM techs";

fn event(tx: &rusqlite::Connection, at: Ts, kind: &str, user: Option<Id>, by: Option<Id>, detail: &str) -> R<()> {
    tx.execute("INSERT INTO auth_events(at, kind, user_id, by_id, detail) VALUES (?1,?2,?3,?4,?5)", params![at, kind, user, by, detail]).map_err(e)?;
    Ok(())
}

/// Active people who hold the Admin role and can sign in, leaving out `except`.
fn active_admins(c: &rusqlite::Connection, except: Option<Id>) -> R<i64> {
    c.query_row(
        "SELECT COUNT(DISTINCT u.id) FROM techs u JOIN user_roles ur ON ur.user_id = u.id JOIN roles r ON r.id = ur.role_id
         WHERE r.is_admin = 1 AND r.deleted = 0 AND u.active = 1 AND u.password_hash IS NOT NULL AND u.id IS NOT ?1",
        [except],
        |r| r.get(0),
    )
    .map_err(e)
}

/// The person is the only active administrator who can sign in.
fn is_last_admin(c: &rusqlite::Connection, id: Id) -> R<bool> {
    Ok(active_admins(c, None)? > 0 && active_admins(c, Some(id))? == 0)
}

const LAST_ADMIN: &str = "There must always be at least one active administrator who can sign in.";

impl Desk {
    fn person(&self, id: Id) -> R<Person> {
        self.conn.query_row(&format!("{PERSON} WHERE id=?1"), [id], person_row).optional().map_err(e)?.ok_or_else(|| "That person does not exist.".into())
    }

    fn signed_in(p: &Person) -> SignedIn {
        SignedIn { id: p.id, name: p.name.clone(), username: p.username.clone() }
    }

    /// True until an active administrator with a password exists: the app shows the first-run
    /// wizard instead of the sign-in screen.
    pub fn needs_setup(&self) -> R<bool> {
        Ok(active_admins(&self.conn, None)? == 0)
    }

    /// People in the file who cannot sign in yet, for the wizard's "who are you" (empty once set up).
    pub fn setup_people(&self) -> R<Vec<Tech>> {
        if !self.needs_setup()? {
            return Ok(vec![]);
        }
        let mut st = self.conn.prepare("SELECT id, name FROM techs WHERE active=1 AND password_hash IS NULL ORDER BY name COLLATE NOCASE").map_err(e)?;
        let v = st.query_map([], |r| Ok(Tech { id: r.get(0)?, name: r.get(1)? })).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// The first-run wizard: makes an existing person (one with no password yet) or a new one
    /// the first administrator, and signs them in. Refused once set up.
    pub fn setup_first_admin(&mut self, person: Option<Id>, name: &str, username: &str, password: &str, now: Ts) -> R<SignedIn> {
        if !self.needs_setup()? {
            return Err("Setup has already been done. Sign in instead.".into());
        }
        let username = normalize_username(username)?;
        validate_password(password)?;
        let hash = psa_auth::hash_password(password)?;
        let tx = self.conn.transaction().map_err(e)?;
        if taken(&tx, &username, person)? {
            return Err(format!("The username {username} is taken. Choose another."));
        }
        let id = match person {
            Some(id) => {
                let p = tx.query_row(&format!("{PERSON} WHERE id=?1"), [id], person_row).optional().map_err(e)?.ok_or("That person does not exist.")?;
                if !p.active || p.hash.is_some() {
                    return Err("Choose someone who is active and has no password yet, or add yourself as someone new.".into());
                }
                tx.execute("UPDATE techs SET username=?2, password_hash=?3 WHERE id=?1", params![id, username, hash]).map_err(e)?;
                id
            }
            None => {
                let name = clean_person_name(name)?;
                tx.execute("INSERT INTO techs(name, username, password_hash, created_at) VALUES (?1,?2,?3,?4)", params![name, username, hash, now]).map_err(e)?;
                tx.last_insert_rowid()
            }
        };
        tx.execute("INSERT OR IGNORE INTO user_roles(user_id, role_id) VALUES (?1,?2)", params![id, ADMIN_ROLE]).map_err(e)?;
        event(&tx, now, "setup", Some(id), Some(id), "first administrator")?;
        event(&tx, now, "sign_in", Some(id), None, "")?;
        tx.commit().map_err(e)?;
        Ok(Desk::signed_in(&self.person(id)?))
    }

    fn lock_left(&self, id: Id, now: Ts) -> R<Option<i64>> {
        let last_ok: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(id),0) FROM auth_events WHERE user_id=?1 AND kind IN ('sign_in','password_set','setup')", [id], |r| r.get(0))
            .map_err(e)?;
        let (fails, last): (i64, Option<Ts>) = self
            .conn
            .query_row("SELECT COUNT(*), MAX(at) FROM auth_events WHERE user_id=?1 AND kind='sign_in_failed' AND id>?2", params![id, last_ok], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(e)?;
        Ok(psa_auth::lock_remaining(fails, last, now))
    }

    /// Username and password. Every failure but a lock says the same sentence.
    pub fn sign_in(&mut self, username: &str, password: &str, now: Ts) -> R<SignedIn> {
        let uname = username.trim().to_lowercase();
        let found = self.conn.query_row(&format!("{PERSON} WHERE username=?1 COLLATE NOCASE"), [&uname], person_row).optional().map_err(e)?;
        let fail = |d: &mut Desk, who: Option<Id>, why: &str| -> R<SignedIn> {
            event(&d.conn, now, "sign_in_failed", who, None, why)?;
            Err(psa_auth::WRONG.into())
        };
        let Some(p) = found else {
            psa_auth::burn_time(password);
            return fail(self, None, "unknown username");
        };
        if !p.active {
            psa_auth::burn_time(password);
            return fail(self, Some(p.id), "deactivated");
        }
        if let Some(s) = self.lock_left(p.id, now)? {
            return Err(format!("Too many wrong passwords. Try again in {s} seconds."));
        }
        let Some(hash) = p.hash.as_deref() else {
            psa_auth::burn_time(password);
            return fail(self, Some(p.id), "no password set");
        };
        if !psa_auth::verify_password(password, hash) {
            return fail(self, Some(p.id), "wrong password");
        }
        event(&self.conn, now, "sign_in", Some(p.id), None, "")?;
        Ok(Desk::signed_in(&p))
    }

    pub fn sign_out(&mut self, id: Id, now: Ts) -> R<()> {
        event(&self.conn, now, "sign_out", Some(id), None, "")
    }

    /// The signed-in person as they are now (a deactivated person is refused).
    pub fn current_user(&self, id: Id) -> R<SignedIn> {
        let p = self.person(id)?;
        if !p.active {
            return Err("Your account has been deactivated. Sign in as someone else.".into());
        }
        Ok(Desk::signed_in(&p))
    }

    /// What a person may do: every permission of every role they hold, newest grant winning.
    /// An inactive or unknown person holds nothing.
    pub fn access_of(&self, id: Id) -> R<Access> {
        let active: Option<bool> = self.conn.query_row("SELECT active FROM techs WHERE id=?1", [id], |r| r.get(0)).optional().map_err(e)?;
        if active != Some(true) {
            return Ok(Access::default());
        }
        let admin: bool = self
            .conn
            .query_row("SELECT EXISTS (SELECT 1 FROM user_roles ur JOIN roles r ON r.id=ur.role_id WHERE ur.user_id=?1 AND r.is_admin=1 AND r.deleted=0)", [id], |r| r.get(0))
            .map_err(e)?;
        if admin {
            return Ok(Access::admin());
        }
        let mut st = self
            .conn
            .prepare(
                "SELECT g.permission FROM role_grants g JOIN user_roles ur ON ur.role_id = g.role_id JOIN roles r ON r.id = g.role_id
                 WHERE ur.user_id=?1 AND r.deleted=0 AND g.granted=1
                   AND g.id = (SELECT MAX(id) FROM role_grants x WHERE x.role_id=g.role_id AND x.permission=g.permission)",
            )
            .map_err(e)?;
        let keys = st.query_map([id], |r| r.get::<_, String>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(Access::of(keys.iter().filter_map(|k| Permission::from_key(k))))
    }

    pub(crate) fn role_permissions(&self, role: Id) -> R<BTreeSet<Permission>> {
        let mut st = self
            .conn
            .prepare("SELECT permission FROM role_grants g WHERE role_id=?1 AND granted=1 AND id=(SELECT MAX(id) FROM role_grants x WHERE x.role_id=g.role_id AND x.permission=g.permission)")
            .map_err(e)?;
        let keys = st.query_map([role], |r| r.get::<_, String>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(keys.iter().filter_map(|k| Permission::from_key(k)).collect())
    }

    fn require_manager(&self, actor: Id) -> R<()> {
        self.access_of(actor)?.require(Permission::Do(Action::ManageUsers))
    }

    // ------------------------------------------------------------ users

    pub fn users(&self) -> R<Vec<UserInfo>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT u.id, u.name, u.username, u.active, u.password_hash IS NOT NULL, u.email,
                   (SELECT group_concat(role_id) FROM user_roles ur JOIN roles r ON r.id=ur.role_id WHERE ur.user_id=u.id AND r.deleted=0),
                   (SELECT MAX(at) FROM auth_events a WHERE a.user_id=u.id AND a.kind IN ('sign_in','setup'))
                 FROM techs u ORDER BY u.active DESC, u.name COLLATE NOCASE",
            )
            .map_err(e)?;
        let v = st
            .query_map([], |r| {
                let roles: Option<String> = r.get(6)?;
                let mut role_ids: Vec<Id> = roles.unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect();
                role_ids.sort();
                Ok(UserInfo { id: r.get(0)?, name: r.get(1)?, username: r.get(2)?, active: r.get(3)?, has_password: r.get(4)?, email: r.get(5)?, role_ids, last_sign_in: r.get(7)? })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    fn check_roles(&self, roles: &[Id]) -> R<()> {
        if roles.is_empty() {
            return Err("Give the person at least one role.".into());
        }
        for r in roles {
            let ok: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM roles WHERE id=?1 AND deleted=0)", [r], |x| x.get(0)).map_err(e)?;
            if !ok {
                return Err("That role does not exist.".into());
            }
        }
        Ok(())
    }

    /// Adds a person. With no password they cannot sign in until one is set.
    pub fn add_user(&mut self, actor: Id, name: &str, username: &str, password: Option<&str>, roles: &[Id], now: Ts) -> R<Id> {
        self.require_manager(actor)?;
        let name = clean_person_name(name)?;
        let username = normalize_username(username)?;
        self.check_roles(roles)?;
        let hash = match password.filter(|p| !p.is_empty()) {
            Some(p) => {
                validate_password(p)?;
                Some(psa_auth::hash_password(p)?)
            }
            None => None,
        };
        let tx = self.conn.transaction().map_err(e)?;
        if taken(&tx, &username, None)? {
            return Err(format!("The username {username} is taken. Choose another."));
        }
        tx.execute("INSERT INTO techs(name, username, password_hash, created_at) VALUES (?1,?2,?3,?4)", params![name, username, hash, now]).map_err(e)?;
        let id = tx.last_insert_rowid();
        for r in roles {
            tx.execute("INSERT INTO user_roles(user_id, role_id) VALUES (?1,?2)", params![id, r]).map_err(e)?;
        }
        event(&tx, now, "user_added", Some(id), Some(actor), &format!("roles {roles:?}"))?;
        if hash.is_some() {
            event(&tx, now, "password_set", Some(id), Some(actor), "")?;
        }
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Changes a person's name and roles. Taking Admin from the last administrator is refused.
    pub fn update_user(&mut self, actor: Id, id: Id, name: &str, roles: &[Id], now: Ts) -> R<()> {
        self.require_manager(actor)?;
        self.person(id)?;
        let name = clean_person_name(name)?;
        self.check_roles(roles)?;
        let tx = self.conn.transaction().map_err(e)?;
        let was_admin: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM user_roles WHERE user_id=?1 AND role_id=?2)", params![id, ADMIN_ROLE], |r| r.get(0)).map_err(e)?;
        if was_admin && !roles.contains(&ADMIN_ROLE) && is_last_admin(&tx, id)? {
            return Err(LAST_ADMIN.into());
        }
        tx.execute("UPDATE techs SET name=?2 WHERE id=?1", params![id, name]).map_err(e)?;
        tx.execute("DELETE FROM user_roles WHERE user_id=?1", [id]).map_err(e)?;
        for r in roles {
            tx.execute("INSERT INTO user_roles(user_id, role_id) VALUES (?1,?2)", params![id, r]).map_err(e)?;
        }
        event(&tx, now, "user_changed", Some(id), Some(actor), &format!("name {name}, roles {roles:?}"))?;
        tx.commit().map_err(e)
    }

    /// Sets someone's own email address (#62): optional, checked like any address. Needs
    /// "manage users" like every other change to someone else.
    pub fn set_user_email(&mut self, actor: Id, id: Id, email: &str, now: Ts) -> R<()> {
        self.require_manager(actor)?;
        self.write_email(actor, id, email, now)
    }

    /// Anyone signed in sets their own email address (#62).
    pub fn set_own_email(&mut self, id: Id, email: &str, now: Ts) -> R<()> {
        self.write_email(id, id, email, now)
    }

    /// A person's own email address, or empty.
    pub fn user_email(&self, id: Id) -> R<String> {
        self.conn.query_row("SELECT email FROM techs WHERE id=?1", [id], |r| r.get(0)).optional().map_err(e)?.ok_or_else(|| "That person does not exist.".into())
    }

    fn write_email(&mut self, actor: Id, id: Id, email: &str, now: Ts) -> R<()> {
        self.person(id)?;
        let email = email.trim();
        if !email.is_empty() {
            validate_address(email)?;
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE techs SET email=?2 WHERE id=?1", params![id, email]).map_err(e)?;
        event(&tx, now, "email_set", Some(id), Some(actor), email)?;
        tx.commit().map_err(e)
    }

    /// Deactivated people cannot sign in and hold nothing; their history keeps their name.
    pub fn set_user_active(&mut self, actor: Id, id: Id, active: bool, now: Ts) -> R<()> {
        self.require_manager(actor)?;
        self.person(id)?;
        if !active && is_last_admin(&self.conn, id)? {
            return Err(LAST_ADMIN.into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE techs SET active=?2 WHERE id=?1", params![id, active]).map_err(e)?;
        event(&tx, now, if active { "user_activated" } else { "user_deactivated" }, Some(id), Some(actor), "")?;
        tx.commit().map_err(e)
    }

    /// Sets or resets someone's password (also clears a lock).
    pub fn set_user_password(&mut self, actor: Id, id: Id, password: &str, now: Ts) -> R<()> {
        self.require_manager(actor)?;
        self.person(id)?;
        validate_password(password)?;
        let hash = psa_auth::hash_password(password)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE techs SET password_hash=?2 WHERE id=?1", params![id, hash]).map_err(e)?;
        event(&tx, now, "password_set", Some(id), Some(actor), "")?;
        tx.commit().map_err(e)
    }

    /// Anyone signed in changes their own password, with the old one.
    pub fn change_own_password(&mut self, id: Id, old: &str, new: &str, now: Ts) -> R<()> {
        let p = self.person(id)?;
        if !p.hash.as_deref().is_some_and(|h| psa_auth::verify_password(old, h)) {
            return Err("The current password is wrong.".into());
        }
        validate_password(new)?;
        let hash = psa_auth::hash_password(new)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE techs SET password_hash=?2 WHERE id=?1", params![id, hash]).map_err(e)?;
        event(&tx, now, "password_set", Some(id), Some(id), "own")?;
        tx.commit().map_err(e)
    }

    /// Sample data only: gives every person without a password this one (tests set it through
    /// an environment variable; nothing in the app holds a real credential).
    pub fn set_sample_password(&mut self, password: &str, now: Ts) -> R<()> {
        validate_password(password)?;
        let ids: Vec<Id> = {
            let mut st = self.conn.prepare("SELECT id FROM techs WHERE password_hash IS NULL").map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        let tx = self.conn.transaction().map_err(e)?;
        for id in ids {
            tx.execute("UPDATE techs SET password_hash=?2 WHERE id=?1", params![id, psa_auth::hash_password(password)?]).map_err(e)?;
            event(&tx, now, "password_set", Some(id), None, "sample data")?;
        }
        tx.commit().map_err(e)
    }

    // ------------------------------------------------------------ roles

    pub fn roles(&self) -> R<Vec<RoleInfo>> {
        let rows: Vec<(Id, String, bool, i64)> = {
            let mut st = self
                .conn
                .prepare(
                    "SELECT r.id, r.name, r.is_admin, (SELECT COUNT(*) FROM user_roles ur JOIN techs u ON u.id=ur.user_id WHERE ur.role_id=r.id AND u.active=1)
                     FROM roles r WHERE r.deleted=0 ORDER BY r.is_admin DESC, r.id",
                )
                .map_err(e)?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
            v
        };
        rows.into_iter()
            .map(|(id, name, admin, users)| {
                let permissions = if admin { Access::admin().keys() } else { Access::of(self.role_permissions(id)?).keys() };
                Ok(RoleInfo { id, name, admin, permissions, users })
            })
            .collect()
    }

    /// Adds a role (id None) or changes one's name and permissions. Each permission that
    /// changes is one new grant row; the Admin role is refused.
    pub fn save_role(&mut self, actor: Id, id: Option<Id>, name: &str, permissions: &[String], now: Ts) -> R<Id> {
        self.require_manager(actor)?;
        validate_name("role", name)?;
        let want = parse_permissions(permissions)?;
        if let Some(id) = id {
            let admin: Option<bool> = self.conn.query_row("SELECT is_admin FROM roles WHERE id=?1 AND deleted=0", [id], |r| r.get(0)).optional().map_err(e)?;
            match admin {
                None => return Err("That role does not exist.".into()),
                Some(true) => return Err("The Admin role holds every permission and cannot be edited.".into()),
                _ => {}
            }
        }
        let dup: bool = self
            .conn
            .query_row("SELECT EXISTS (SELECT 1 FROM roles WHERE deleted=0 AND name=?1 COLLATE NOCASE AND id IS NOT ?2)", params![name.trim(), id], |r| r.get(0))
            .map_err(e)?;
        if dup {
            return Err(format!("There is already a role called {}.", name.trim()));
        }
        let have = match id {
            Some(id) => self.role_permissions(id)?,
            None => BTreeSet::new(),
        };
        let tx = self.conn.transaction().map_err(e)?;
        let id = match id {
            Some(id) => {
                tx.execute("UPDATE roles SET name=?2 WHERE id=?1", params![id, name.trim()]).map_err(e)?;
                id
            }
            None => {
                tx.execute("INSERT INTO roles(name) VALUES (?1)", [name.trim()]).map_err(e)?;
                tx.last_insert_rowid()
            }
        };
        for p in want.symmetric_difference(&have) {
            tx.execute("INSERT INTO role_grants(role_id, permission, granted, by_id, at) VALUES (?1,?2,?3,?4,?5)", params![id, p.key(), want.contains(p), actor, now]).map_err(e)?;
        }
        event(&tx, now, "role_saved", None, Some(actor), &format!("role {id} {}", name.trim()))?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Deletes a role nobody active holds (the row stays, marked deleted). Admin is refused.
    pub fn delete_role(&mut self, actor: Id, id: Id, now: Ts) -> R<()> {
        self.require_manager(actor)?;
        let r = self.roles()?.into_iter().find(|r| r.id == id).ok_or("That role does not exist.")?;
        if r.admin {
            return Err("The Admin role cannot be deleted.".into());
        }
        if r.users > 0 {
            return Err(format!("{} people hold the {} role. Give them other roles first.", r.users, r.name));
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("DELETE FROM user_roles WHERE role_id=?1", [id]).map_err(e)?;
        tx.execute("UPDATE roles SET deleted=1 WHERE id=?1", [id]).map_err(e)?;
        event(&tx, now, "role_deleted", None, Some(actor), &format!("role {id} {}", r.name))?;
        tx.commit().map_err(e)
    }
}

fn taken(c: &rusqlite::Connection, username: &str, except: Option<Id>) -> R<bool> {
    c.query_row("SELECT EXISTS (SELECT 1 FROM techs WHERE username=?1 COLLATE NOCASE AND id IS NOT ?2)", params![username, except], |r| r.get(0)).map_err(e)
}
