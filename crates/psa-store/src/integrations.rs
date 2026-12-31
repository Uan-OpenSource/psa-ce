//! The connector framework's shared storage (#70): every connector's settings and secrets (kept
//! here, on the server, never sent to a desktop), its on/off switch, its run state and failures in
//! a row (for the schedule's backoff), a run log kept 90 days, a mapping of the outside service's
//! orgs or groups to clients, and which connectors' permissions were handed out once.
//!
//! Level, Action1 and the support mailbox keep their own settings tables (they came first); they
//! use the switch, the failure count and the run log here. Every other connector uses all of it.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn layout46(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE integration_settings (
  connector TEXT NOT NULL,
  key TEXT NOT NULL,
  value TEXT NOT NULL,
  secret INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (connector, key)
);
CREATE TABLE integration_state (
  connector TEXT PRIMARY KEY,
  enabled INTEGER,
  last_try_at INTEGER,
  last_success_at INTEGER,
  last_error TEXT NOT NULL DEFAULT '',
  last_summary TEXT NOT NULL DEFAULT '',
  failures INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE integration_runs (
  id INTEGER PRIMARY KEY,
  connector TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('schedule','check','test','dry_run')),
  at INTEGER NOT NULL,
  ms INTEGER NOT NULL,
  ok INTEGER NOT NULL,
  sentence TEXT NOT NULL,
  by_id INTEGER REFERENCES techs(id)
);
CREATE INDEX integration_runs_at ON integration_runs(connector, at);
CREATE TABLE integration_mappings (
  connector TEXT NOT NULL,
  outside_id TEXT NOT NULL,
  outside_name TEXT NOT NULL,
  client_id INTEGER REFERENCES clients(id),
  seen_at INTEGER NOT NULL,
  PRIMARY KEY (connector, outside_id)
);
CREATE TABLE integration_grants (
  connector TEXT PRIMARY KEY,
  at INTEGER NOT NULL
);
"#,
    )
}

/// One run of a connector in its log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationRun {
    pub at: Ts,
    pub kind: RunKind,
    pub ms: i64,
    pub ok: bool,
    pub sentence: String,
    pub by: Option<String>,
}

/// One outside org or group and the client it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationMapping {
    pub outside_id: String,
    pub outside_name: String,
    pub client_id: Option<Id>,
}

impl Desk {
    /// A connector's saved values (secrets left out) and which secrets are set.
    pub fn integration_values(&self, connector: &str) -> R<(BTreeMap<String, String>, BTreeSet<String>)> {
        let mut st = self.conn.prepare("SELECT key, value, secret FROM integration_settings WHERE connector=?1").map_err(e)?;
        let mut values = BTreeMap::new();
        let mut secrets = BTreeSet::new();
        for r in st.query_map([connector], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?))).map_err(e)? {
            let (k, v, secret) = r.map_err(e)?;
            if secret {
                if !v.is_empty() {
                    secrets.insert(k);
                }
            } else {
                values.insert(k, v);
            }
        }
        Ok((values, secrets))
    }

    /// One secret (on the server only, for the connector's own calls).
    pub fn integration_secret(&self, connector: &str, key: &str) -> R<String> {
        Ok(self.conn.query_row("SELECT value FROM integration_settings WHERE connector=?1 AND key=?2 AND secret=1", [connector, key], |r| r.get(0)).optional().map_err(e)?.unwrap_or_default())
    }

    /// Saves values, and secrets given (None keeps the one kept, "" clears it), in one go.
    pub fn set_integration_values(&mut self, connector: &str, values: &BTreeMap<String, String>, secrets: &BTreeMap<String, Option<String>>) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        for (k, v) in values {
            tx.execute("INSERT INTO integration_settings(connector, key, value, secret) VALUES (?1,?2,?3,0) ON CONFLICT(connector, key) DO UPDATE SET value=excluded.value, secret=0", params![connector, k, v]).map_err(e)?;
        }
        for (k, v) in secrets {
            if let Some(v) = v {
                tx.execute("INSERT INTO integration_settings(connector, key, value, secret) VALUES (?1,?2,?3,1) ON CONFLICT(connector, key) DO UPDATE SET value=excluded.value, secret=1", params![connector, k, v.trim()]).map_err(e)?;
            }
        }
        tx.commit().map_err(e)?;
        Ok(())
    }

    /// The switch: None when nobody has switched it yet (the connector's default holds).
    pub fn integration_enabled(&self, connector: &str) -> R<Option<bool>> {
        Ok(self.conn.query_row("SELECT enabled FROM integration_state WHERE connector=?1", [connector], |r| r.get::<_, Option<bool>>(0)).optional().map_err(e)?.flatten())
    }

    pub fn set_integration_enabled(&mut self, connector: &str, on: bool) -> R<()> {
        self.conn
            .execute("INSERT INTO integration_state(connector, enabled) VALUES (?1,?2) ON CONFLICT(connector) DO UPDATE SET enabled=excluded.enabled", params![connector, on])
            .map_err(e)?;
        Ok(())
    }

    /// The generic run state (for connectors without their own) and failures in a row.
    pub fn integration_status(&self, connector: &str) -> R<(IntegrationStatus, i64)> {
        Ok(self
            .conn
            .query_row("SELECT last_try_at, last_success_at, last_error, last_summary, failures FROM integration_state WHERE connector=?1", [connector], |r| {
                Ok((IntegrationStatus { last_try_at: r.get(0)?, last_success_at: r.get(1)?, last_error: r.get(2)?, last_summary: r.get(3)? }, r.get(4)?))
            })
            .optional()
            .map_err(e)?
            .unwrap_or_default())
    }

    /// Records one run: always in the log (older than 90 days pruned); a scheduled run or Check
    /// now also moves the run state and the failures in a row.
    pub fn integration_record(&mut self, connector: &str, kind: RunKind, outcome: &Result<String, String>, at: Ts, ms: i64, by: Option<Id>) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        let (ok, sentence) = match outcome {
            Ok(s) => (true, s.trim().to_string()),
            Err(s) => (false, s.trim().to_string()),
        };
        tx.execute("INSERT INTO integration_runs(connector, kind, at, ms, ok, sentence, by_id) VALUES (?1,?2,?3,?4,?5,?6,?7)", params![connector, kind.key(), at, ms, ok, sentence, by]).map_err(e)?;
        tx.execute("DELETE FROM integration_runs WHERE connector=?1 AND at < ?2", params![connector, at - RUN_LOG_DAYS * 86_400]).map_err(e)?;
        if kind.counts_for_schedule() {
            tx.execute("INSERT INTO integration_state(connector) VALUES (?1) ON CONFLICT(connector) DO NOTHING", [connector]).map_err(e)?;
            if ok {
                tx.execute("UPDATE integration_state SET last_try_at=?2, last_success_at=?2, last_error='', last_summary=?3, failures=0 WHERE connector=?1", params![connector, at, sentence]).map_err(e)?;
            } else {
                tx.execute("UPDATE integration_state SET last_try_at=?2, last_error=?3, failures=failures+1 WHERE connector=?1", params![connector, at, sentence]).map_err(e)?;
            }
        }
        tx.commit().map_err(e)
    }

    /// The run log, newest first.
    pub fn integration_runs(&self, connector: &str, limit: i64) -> R<Vec<IntegrationRun>> {
        let mut st = self
            .conn
            .prepare("SELECT r.at, r.kind, r.ms, r.ok, r.sentence, t.name FROM integration_runs r LEFT JOIN techs t ON t.id = r.by_id WHERE r.connector=?1 ORDER BY r.at DESC, r.id DESC LIMIT ?2")
            .map_err(e)?;
        let rows = st
            .query_map(params![connector, limit], |r| Ok(IntegrationRun { at: r.get(0)?, kind: RunKind::from_key(&r.get::<_, String>(1)?), ms: r.get(2)?, ok: r.get(3)?, sentence: r.get(4)?, by: r.get(5)? }))
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }

    /// The outside orgs or groups a connector has seen and their clients.
    pub fn integration_mappings(&self, connector: &str) -> R<Vec<IntegrationMapping>> {
        let mut st = self.conn.prepare("SELECT outside_id, outside_name, client_id FROM integration_mappings WHERE connector=?1 ORDER BY outside_name COLLATE NOCASE, outside_id").map_err(e)?;
        let rows = st.query_map([connector], |r| Ok(IntegrationMapping { outside_id: r.get(0)?, outside_name: r.get(1)?, client_id: r.get(2)? })).map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }

    /// Orgs or groups a run found: added when new, renamed when changed; their clients kept.
    pub fn integration_mappings_seen(&mut self, connector: &str, seen: &[(String, String)], now: Ts) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        for (id, name) in seen {
            tx.execute(
                "INSERT INTO integration_mappings(connector, outside_id, outside_name, seen_at) VALUES (?1,?2,?3,?4) ON CONFLICT(connector, outside_id) DO UPDATE SET outside_name=excluded.outside_name, seen_at=excluded.seen_at",
                params![connector, id, name, now],
            )
            .map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(())
    }

    pub fn set_integration_mapping(&mut self, connector: &str, outside_id: &str, client: Option<Id>) -> R<()> {
        if let Some(c) = client {
            let ok: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM clients WHERE id=?1)", [c], |r| r.get(0)).map_err(e)?;
            if !ok {
                return Err("That client does not exist.".into());
            }
        }
        let n = self.conn.execute("UPDATE integration_mappings SET client_id=?3 WHERE connector=?1 AND outside_id=?2", params![connector, outside_id, client]).map_err(e)?;
        if n == 0 {
            return Err("That outside group is not known yet; run a check first.".into());
        }
        Ok(())
    }

    /// Hands out a connector's permissions once, the first time the server registers it: view to
    /// every role that may look at settings, change and run to every role that may change them
    /// (Admin holds everything anyway). A role edited later keeps what it was given.
    pub fn grant_integration_once(&mut self, connector: &'static str, now: Ts) -> R<bool> {
        let done: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM integration_grants WHERE connector=?1)", [connector], |r| r.get(0)).map_err(e)?;
        if done {
            return Ok(false);
        }
        let roles: Vec<Id> = {
            let mut st = self.conn.prepare("SELECT id FROM roles WHERE deleted=0 AND is_admin=0").map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<Id>, _>>().map_err(e)?;
            v
        };
        let mut grants = vec![];
        for role in roles {
            let have = self.role_permissions(role)?;
            if have.contains(&Permission::Can(Area::Settings, Verb::View)) {
                grants.push((role, Permission::Integration(connector, IntegrationVerb::View)));
            }
            if have.contains(&Permission::Do(Action::ChangeSettings)) {
                grants.push((role, Permission::Integration(connector, IntegrationVerb::Change)));
                grants.push((role, Permission::Integration(connector, IntegrationVerb::Run)));
            }
        }
        let tx = self.conn.transaction().map_err(e)?;
        crate::charges::grant_perms(&tx, &grants).map_err(e)?;
        tx.execute("INSERT INTO integration_grants(connector, at) VALUES (?1,?2)", params![connector, now]).map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(true)
    }
}

impl Desk {
    /// Runs `f` all or nothing: a savepoint, released when it succeeds and rolled back when it
    /// fails (the connectors keep their mappings in their own tables, so one transaction cannot
    /// be handed around; every method used inside writes with plain statements).
    pub fn all_or_nothing<T>(&mut self, f: impl FnOnce(&mut Desk) -> R<T>) -> R<T> {
        self.conn.execute_batch("SAVEPOINT all_or_nothing").map_err(e)?;
        match f(self) {
            Ok(v) => {
                self.conn.execute_batch("RELEASE all_or_nothing").map_err(e)?;
                Ok(v)
            }
            Err(why) => {
                self.conn.execute_batch("ROLLBACK TO all_or_nothing; RELEASE all_or_nothing").map_err(e)?;
                Err(why)
            }
        }
    }

    /// Makes a client from an outside group (#88): the name (as the person left it), an optional
    /// phone, and an optional email as the client's first contact. Its history opens with where
    /// it came from ("Created from Level group Hartwell"). Does not map the group.
    pub fn create_client_from_outside(&mut self, label: &str, outside_name: &str, name: &str, phone: &str, email: &str, by: Option<Id>, now: Ts) -> R<Id> {
        let name = validate_new_client_name(name)?;
        let email = email.trim();
        if !email.is_empty() && !email.contains('@') {
            return Err("That email address needs an @ in it.".into());
        }
        let id = self.add_client(&name, phone)?;
        if !email.is_empty() {
            self.add_contact(id, &name, email, phone)?;
        }
        self.log_interaction(
            &InteractionInput {
                client_id: id,
                contact_id: None,
                ticket_id: None,
                kind: InteractionKind::Note,
                direction: None,
                subject: created_from_sentence(label, outside_name.trim()).chars().take(200).collect(),
                details: String::new(),
                at: None,
                minutes: None,
            },
            by,
            now,
        )?;
        Ok(id)
    }

    /// Every client as (id, name), for matching a new name against them.
    pub fn client_names(&self) -> R<Vec<(Id, String)>> {
        let mut st = self.conn.prepare("SELECT id, name FROM clients ORDER BY id").map_err(e)?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }
}

/// Adds a client and the first line of its history inside a transaction already open (the asset
/// import makes its missing clients with this, #88).
pub(crate) fn create_client_in(tx: &Transaction, name: &str, source: &str, by: Option<Id>, now: Ts) -> R<Id> {
    let name = validate_new_client_name(name)?;
    tx.execute("INSERT INTO clients(name, phone) VALUES (?1, '')", [&name]).map_err(e)?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO interactions(client_id, kind, subject, details, at, by_id, logged_at) VALUES (?1,'note',?2,'',?3,?4,?3)",
        params![id, source.chars().take(200).collect::<String>(), now, by],
    )
    .map_err(e)?;
    Ok(id)
}
