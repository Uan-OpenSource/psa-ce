//! Level.io (#24). Layout 41: Level's settings (the API key and the webhook secret stay in this
//! file on the server; the screens only learn whether one is kept), the groups Level has with the
//! client each is given to, one row per alert the PSA has acted on (the alert id is the key, so an
//! alert opens one ticket however often it is seen, by polling or by webhook), and every webhook
//! event taken (its stable event id is the key, so a retry is answered and not done twice).
//! Rules: `psa_core::level`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};
use std::collections::BTreeMap;

/// Layout 57 (#91): a minimum severity before an alert opens a ticket (default warning), and every
/// alert Level reports kept in `level_alerts_seen` with its latest severity; alerts that already
/// have a ticket are carried over so the record is whole.
pub(crate) fn layout57(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
ALTER TABLE level_settings ADD COLUMN alert_min_severity TEXT NOT NULL DEFAULT 'warning' CHECK (alert_min_severity IN ('information','warning','critical'));
CREATE TABLE level_alerts_seen (
  alert_id TEXT PRIMARY KEY,
  device_id TEXT NOT NULL,
  severity TEXT NOT NULL,
  name TEXT NOT NULL,
  first_seen_at INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL,
  resolved_at INTEGER,
  ticket_id INTEGER REFERENCES tickets(id)
);
CREATE INDEX level_alerts_seen_device ON level_alerts_seen(device_id);
CREATE TRIGGER level_alerts_seen_no_delete BEFORE DELETE ON level_alerts_seen BEGIN SELECT RAISE(ABORT, 'level alerts are history'); END;
INSERT INTO level_alerts_seen(alert_id, device_id, severity, name, first_seen_at, last_seen_at, resolved_at, ticket_id)
  SELECT alert_id, device_id, severity, name, opened_at, opened_at, resolved_at, ticket_id FROM level_alerts;
"#,
    )
}

pub(crate) fn layout41(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE level_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  api_key TEXT NOT NULL DEFAULT '',
  base_url TEXT NOT NULL DEFAULT 'https://api.level.io/v2',
  poll_minutes INTEGER NOT NULL DEFAULT 2 CHECK (poll_minutes BETWEEN 1 AND 60),
  resolve_tickets INTEGER NOT NULL DEFAULT 0,
  webhook_enabled INTEGER NOT NULL DEFAULT 0,
  webhook_listen TEXT NOT NULL DEFAULT '0.0.0.0:47321',
  webhook_secret TEXT NOT NULL DEFAULT '',
  last_try_at INTEGER,
  last_success_at INTEGER,
  last_error TEXT NOT NULL DEFAULT '',
  last_summary TEXT NOT NULL DEFAULT ''
);
INSERT INTO level_settings(id) VALUES (1);
CREATE TABLE level_groups (
  level_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  parent_id TEXT,
  client_id INTEGER REFERENCES clients(id),
  devices INTEGER NOT NULL DEFAULT 0,
  seen_at INTEGER NOT NULL
);
CREATE TABLE level_alerts (
  alert_id TEXT PRIMARY KEY,
  device_id TEXT NOT NULL,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  severity TEXT NOT NULL,
  name TEXT NOT NULL,
  opened_at INTEGER NOT NULL,
  opened_by TEXT NOT NULL CHECK (opened_by IN ('poll','webhook')),
  resolved_at INTEGER
);
CREATE INDEX level_alerts_open ON level_alerts(resolved_at);
CREATE TRIGGER level_alerts_no_delete BEFORE DELETE ON level_alerts BEGIN SELECT RAISE(ABORT, 'level alerts are history'); END;
CREATE TRIGGER level_alerts_fixed BEFORE UPDATE OF alert_id, device_id, ticket_id, opened_at, opened_by ON level_alerts
BEGIN SELECT RAISE(ABORT, 'a level alert keeps its ticket'); END;
CREATE TABLE level_webhook_events (
  event_id TEXT PRIMARY KEY,
  event_type TEXT NOT NULL,
  received_at INTEGER NOT NULL,
  outcome TEXT NOT NULL
);
CREATE TRIGGER level_webhook_events_no_delete BEFORE DELETE ON level_webhook_events BEGIN SELECT RAISE(ABORT, 'webhook events are history'); END;
CREATE TRIGGER level_webhook_events_no_update BEFORE UPDATE ON level_webhook_events BEGIN SELECT RAISE(ABORT, 'webhook events are history'); END;
"#,
    )
}

/// An alert Level reported, kept whether or not it opened a ticket (#91).
#[derive(Debug, Clone, PartialEq)]
pub struct LevelSeenAlert {
    pub alert_id: String,
    pub device_id: String,
    pub severity: String,
    pub name: String,
    pub first_seen_at: Ts,
    pub last_seen_at: Ts,
    pub resolved_at: Option<Ts>,
    pub ticket_id: Option<Id>,
}

fn seen_row(r: &rusqlite::Row) -> rusqlite::Result<LevelSeenAlert> {
    Ok(LevelSeenAlert { alert_id: r.get(0)?, device_id: r.get(1)?, severity: r.get(2)?, name: r.get(3)?, first_seen_at: r.get(4)?, last_seen_at: r.get(5)?, resolved_at: r.get(6)?, ticket_id: r.get(7)? })
}

/// A Level group as the settings screen lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelGroupRow {
    pub id: String,
    pub name: String,
    /// "Acme / Head office": the group's place in Level's tree.
    pub path: String,
    /// The group above it in Level's tree.
    pub parent_id: Option<String>,
    pub client_id: Option<Id>,
    /// The client its devices go to (its own, else the nearest one up the tree).
    pub effective_client: Option<String>,
    pub devices: i64,
}

/// One alert the PSA acted on.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelAlertRow {
    pub alert_id: String,
    pub ticket_id: Id,
    pub resolved_at: Option<Ts>,
}

fn status_of(r: &rusqlite::Row) -> rusqlite::Result<IntegrationStatus> {
    Ok(IntegrationStatus { last_try_at: r.get("last_try_at")?, last_success_at: r.get("last_success_at")?, last_error: r.get("last_error")?, last_summary: r.get("last_summary")? })
}

impl Desk {
    /// The settings, whether an API key and a webhook secret are kept, and how the last check went.
    pub fn level_settings(&self) -> R<(LevelSettings, bool, bool, IntegrationStatus)> {
        self.conn
            .query_row("SELECT * FROM level_settings WHERE id=1", [], |r| {
                Ok((
                    LevelSettings {
                        base_url: r.get("base_url")?,
                        poll_minutes: r.get("poll_minutes")?,
                        resolve_tickets: r.get("resolve_tickets")?,
                        webhook_enabled: r.get("webhook_enabled")?,
                        webhook_listen: r.get("webhook_listen")?,
                        alert_min_severity: r.get("alert_min_severity")?,
                    },
                    !r.get::<_, String>("api_key")?.is_empty(),
                    !r.get::<_, String>("webhook_secret")?.is_empty(),
                    status_of(r)?,
                ))
            })
            .map_err(e)
    }

    /// For the server's own use only: (API key, webhook secret).
    pub fn level_secrets(&self) -> R<(String, String)> {
        self.conn.query_row("SELECT api_key, webhook_secret FROM level_settings WHERE id=1", [], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)
    }

    /// Saves the settings. `api_key` and `secret`: None keeps the one kept, Some("") clears it.
    pub fn set_level_settings(&mut self, s: &LevelSettings, api_key: Option<&str>, secret: Option<&str>) -> R<()> {
        let s = validate_level_settings(s)?;
        let (key, sec) = self.level_secrets()?;
        let key = api_key.map(|k| k.trim().to_string()).unwrap_or(key);
        let sec = secret.map(|k| k.trim().to_string()).unwrap_or(sec);
        if key.chars().any(|c| c.is_whitespace() || c.is_control()) || key.len() > 512 {
            return Err("That does not look like a Level API key (no spaces; copy it again from Level).".into());
        }
        if s.webhook_enabled && sec.is_empty() {
            return Err("Webhooks need the signing secret Level shows for the webhook. Paste it, or leave webhooks off.".into());
        }
        let changed_key = api_key.is_some();
        self.conn
            .execute(
                "UPDATE level_settings SET base_url=?1, poll_minutes=?2, resolve_tickets=?3, webhook_enabled=?4, webhook_listen=?5, api_key=?6, webhook_secret=?7, alert_min_severity=?8 WHERE id=1",
                params![s.base_url, s.poll_minutes, s.resolve_tickets, s.webhook_enabled, s.webhook_listen, key, sec, s.alert_min_severity],
            )
            .map_err(e)?;
        if changed_key {
            // A new key starts a fresh history: the next tick checks at once.
            self.conn.execute("UPDATE level_settings SET last_try_at=NULL, last_error='', last_summary='' WHERE id=1", []).map_err(e)?;
        }
        Ok(())
    }

    /// Records one check of Level: Ok(what it found) or Err(why it failed).
    pub fn level_record_try(&mut self, outcome: &Result<String, String>, now: Ts) -> R<()> {
        match outcome {
            Ok(summary) => self.conn.execute("UPDATE level_settings SET last_try_at=?1, last_success_at=?1, last_error='', last_summary=?2 WHERE id=1", params![now, summary]),
            Err(why) => self.conn.execute("UPDATE level_settings SET last_try_at=?1, last_error=?2 WHERE id=1", params![now, why]),
        }
        .map_err(e)?;
        Ok(())
    }

    /// Level's groups as last seen, with their device counts. A group's client is kept.
    pub fn level_groups_seen(&mut self, groups: &[LevelGroup], devices: &BTreeMap<String, i64>, now: Ts) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        for g in groups {
            tx.execute(
                "INSERT INTO level_groups(level_id, name, parent_id, devices, seen_at) VALUES (?1,?2,?3,?4,?5)
                 ON CONFLICT(level_id) DO UPDATE SET name=excluded.name, parent_id=excluded.parent_id, devices=excluded.devices, seen_at=excluded.seen_at",
                params![g.id, g.name.trim(), g.parent_id, devices.get(&g.id).copied().unwrap_or(0), now],
            )
            .map_err(e)?;
        }
        tx.commit().map_err(e)
    }

    /// (parents, clients) for `level_group_client`.
    pub fn level_group_tree(&self) -> R<(BTreeMap<String, Option<String>>, BTreeMap<String, Id>)> {
        let mut st = self.conn.prepare("SELECT level_id, parent_id, client_id FROM level_groups").map_err(e)?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<Id>>(2)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        let parents = rows.iter().map(|(g, p, _)| (g.clone(), p.clone())).collect();
        let clients = rows.iter().filter_map(|(g, _, c)| c.map(|c| (g.clone(), c))).collect();
        Ok((parents, clients))
    }

    /// The groups for Settings > Level, in tree order (by path).
    pub fn level_groups(&self) -> R<Vec<LevelGroupRow>> {
        let mut st = self.conn.prepare("SELECT level_id, name, parent_id, client_id, devices FROM level_groups").map_err(e)?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<Id>>(3)?, r.get::<_, i64>(4)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let names: BTreeMap<String, (String, Option<String>)> = rows.iter().map(|(id, n, p, _, _)| (id.clone(), (n.clone(), p.clone()))).collect();
        let (parents, clients) = self.level_group_tree()?;
        let client_names: BTreeMap<Id, String> = self.list_clients("")?.into_iter().map(|c| (c.id, c.name)).collect();
        let mut out: Vec<LevelGroupRow> = rows
            .into_iter()
            .map(|(id, name, parent_id, client_id, devices)| {
                let mut path = vec![name.clone()];
                let mut at = names.get(&id).and_then(|x| x.1.clone());
                while let Some(p) = at {
                    if path.len() > 16 {
                        break;
                    }
                    match names.get(&p) {
                        Some((n, pp)) => {
                            path.insert(0, n.clone());
                            at = pp.clone();
                        }
                        None => break,
                    }
                }
                let effective_client = level_group_client(Some(&id), &parents, &clients).and_then(|c| client_names.get(&c).cloned());
                LevelGroupRow { id, name, path: path.join(" / "), parent_id, client_id, effective_client, devices }
            })
            .collect();
        out.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()));
        Ok(out)
    }

    /// Gives a Level group (and the groups under it without their own) to a client, or none.
    pub fn set_level_group_client(&mut self, group: &str, client: Option<Id>) -> R<()> {
        if let Some(c) = client {
            self.client(c)?;
        }
        if self.conn.execute("UPDATE level_groups SET client_id=?2 WHERE level_id=?1", params![group, client]).map_err(e)? == 0 {
            return Err("That Level group is not known yet. Check Level again first.".into());
        }
        Ok(())
    }

    /// Adds or updates the asset an outside system knows by `(source, id)`. Its node type comes
    /// from the device kind through the mapping table (#67; nothing maps: the first active
    /// type); an existing one gets the client, name, serial, device kind and last check-in from
    /// outside, and the mapped type unless a person chose its type; everything else people set
    /// by hand (location, warranty, notes, retired) is kept. Returns the asset and whether it
    /// was added.
    #[allow(clippy::too_many_arguments)]
    pub fn import_asset(&mut self, source: &str, ext_id: &str, client: Id, kind: &str, name: &str, serial: &str, last_seen: Option<Ts>, now: Ts) -> R<(Id, bool)> {
        self.import_asset_host(source, ext_id, client, kind, name, "", serial, last_seen, now)
    }

    /// `import_asset` that also stores the device's hostname in the asset's hostname field (#89;
    /// an empty hostname leaves what is there, and a hostname typed by hand is kept).
    #[allow(clippy::too_many_arguments)]
    pub fn import_asset_host(&mut self, source: &str, ext_id: &str, client: Id, kind: &str, name: &str, hostname: &str, serial: &str, last_seen: Option<Ts>, now: Ts) -> R<(Id, bool)> {
        let name = name.trim();
        let hostname = hostname.trim();
        if name.is_empty() || ext_id.trim().is_empty() {
            return Err("An imported asset needs a name and an outside id.".into());
        }
        let mapped = self.node_type_for_device(source, kind)?;
        let held: Option<Id> = self.conn.query_row("SELECT id FROM assets WHERE external_source=?1 AND external_id=?2", params![source, ext_id], |r| r.get(0)).optional().map_err(e)?;
        if let Some(id) = held {
            self.conn
                .execute(
                    "UPDATE assets SET client_id = CASE WHEN ',' || hand_fields || ',' LIKE '%,client,%' THEN client_id ELSE ?2 END,
                       name = CASE WHEN ',' || hand_fields || ',' LIKE '%,name,%' THEN name ELSE ?3 END,
                       serial = CASE WHEN ',' || hand_fields || ',' LIKE '%,serial,%' THEN serial ELSE ?4 END, updated_at=?5, device_kind=?6,
                       last_seen_at = CASE WHEN ?7 IS NULL THEN last_seen_at ELSE MAX(COALESCE(last_seen_at, ?7), ?7) END,
                       hostname = CASE WHEN ?9 = '' OR ',' || hand_fields || ',' LIKE '%,hostname,%' THEN hostname ELSE ?9 END,
                       type_id = CASE WHEN type_by_hand = 0 AND ?8 IS NOT NULL THEN ?8 ELSE type_id END WHERE id=?1",
                    params![id, client, name, serial.trim(), now, kind.trim(), last_seen, mapped, hostname],
                )
                .map_err(e)?;
            return Ok((id, false));
        }
        let type_id: Id = match mapped {
            Some(t) => t,
            None => self
                .conn
                .query_row("SELECT id FROM asset_types WHERE retired=0 ORDER BY id LIMIT 1", [], |r| r.get(0))
                .optional()
                .map_err(e)?
                .ok_or("There is no active asset type to put outside devices under. Add one in Settings > Asset types.")?,
        };
        self.conn
            .execute(
                "INSERT INTO assets(client_id, type_id, name, serial, external_source, external_id, created_at, updated_at, device_kind, last_seen_at, source, hostname) VALUES (?1,?2,?3,?4,?5,?6,?7,?7,?8,?9,
                   CASE WHEN ?5 IN ('level','action1') THEN ?5 ELSE 'manual' END, ?10)",
                params![client, type_id, name, serial.trim(), source, ext_id, now, kind.trim(), last_seen, hostname],
            )
            .map_err(e)?;
        Ok((self.conn.last_insert_rowid(), true))
    }

    /// The asset (and its client) an outside system knows by `(source, id)`.
    pub fn asset_by_external(&self, source: &str, ext_id: &str) -> R<Option<(Id, Id)>> {
        self.conn.query_row("SELECT id, client_id FROM assets WHERE external_source=?1 AND external_id=?2", params![source, ext_id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(e)
    }

    pub fn level_alert(&self, alert_id: &str) -> R<Option<LevelAlertRow>> {
        self.conn
            .query_row("SELECT alert_id, ticket_id, resolved_at FROM level_alerts WHERE alert_id=?1", [alert_id], |r| Ok(LevelAlertRow { alert_id: r.get(0)?, ticket_id: r.get(1)?, resolved_at: r.get(2)? }))
            .optional()
            .map_err(e)
    }

    /// Alerts with a ticket that Level has not said are resolved yet.
    pub fn level_open_alerts(&self) -> R<Vec<String>> {
        let mut st = self.conn.prepare("SELECT alert_id FROM level_alerts WHERE resolved_at IS NULL ORDER BY opened_at, alert_id").map_err(e)?;
        let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<String>, _>>().map_err(e)?;
        Ok(v)
    }

    /// The active Alerts board, made if there is none. A retired one is not used.
    fn alerts_board(&mut self) -> R<Id> {
        let b: Option<(Id, bool)> = self.conn.query_row("SELECT id, retired FROM boards WHERE name=?1 COLLATE NOCASE", [ALERTS_BOARD], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(e)?;
        match b {
            Some((id, false)) => Ok(id),
            Some((_, true)) => Err("The Alerts board is retired, so Level alerts cannot open tickets. Restore it in Settings > Boards.".into()),
            None => {
                let high = if self.check_priority_usable(Priority::High.builtin_id()).is_ok() { Priority::High.builtin_id() } else { Priority::Normal.builtin_id() };
                self.add_board(ALERTS_BOARD, high, None)
            }
        }
    }

    /// Opens the ticket for a new active alert on the Alerts board (priority from its severity,
    /// the device's asset linked when it is an asset of that client). Once per alert: a known
    /// alert returns its ticket and opens nothing.
    ///
    /// Below the connector's minimum severity (#91) the alert is only recorded (see
    /// `level_alerts_recorded`) and no ticket opens: `(None, false)`. When the same alert later
    /// reports a severity at or above the minimum, the ticket opens then, once.
    pub fn level_open_alert(&mut self, a: &LevelAlert, client: Id, via_webhook: bool, now: Ts) -> R<(Option<Id>, bool)> {
        if let Some(known) = self.level_alert(&a.id)? {
            return Ok((Some(known.ticket_id), false));
        }
        let min = self.level_settings()?.0.alert_min_severity;
        self.conn
            .execute(
                "INSERT INTO level_alerts_seen(alert_id, device_id, severity, name, first_seen_at, last_seen_at) VALUES (?1,?2,?3,?4,?5,?5)
                 ON CONFLICT(alert_id) DO UPDATE SET severity=excluded.severity, last_seen_at=excluded.last_seen_at, resolved_at=NULL",
                params![a.id, a.device_id, a.severity, a.name, now],
            )
            .map_err(e)?;
        if !alert_opens_ticket(&a.severity, &min) {
            return Ok((None, false));
        }
        let board = self.alerts_board()?;
        let nt = NewTicket {
            client_id: client,
            contact_id: None,
            title: level_alert_title(a),
            priority_id: Some(self.level_priority_id(&a.severity)?),
            assign: Assign::default(),
            description: String::new(),
            board_id: Some(board),
            category_id: None,
        };
        let ticket = self.create_ticket(&nt, None, now)?;
        // The alert's details as an internal note: from Level, not a reply from the client.
        self.add_note(ticket, None, &level_alert_description(a), true, now)?;
        if let Some((asset, asset_client)) = self.asset_by_external(LEVEL_SOURCE, &a.device_id)? {
            if asset_client == client {
                let _ = self.link_asset(ticket, asset, None, now);
            }
        }
        self.conn
            .execute(
                "INSERT INTO level_alerts(alert_id, device_id, ticket_id, severity, name, opened_at, opened_by) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![a.id, a.device_id, ticket, a.severity, a.name, now, if via_webhook { "webhook" } else { "poll" }],
            )
            .map_err(e)?;
        self.conn.execute("UPDATE level_alerts_seen SET ticket_id=?2 WHERE alert_id=?1", params![a.id, ticket]).map_err(e)?;
        self.auto_emit(Trigger::AssetAlert, ticket, None, now);
        Ok((Some(ticket), true))
    }

    /// Every alert Level reported, with or without a ticket (newest first), for the run log and the
    /// device's asset (#91).
    pub fn level_alerts_recorded(&self) -> R<Vec<LevelSeenAlert>> {
        let mut st = self.conn.prepare("SELECT alert_id, device_id, severity, name, first_seen_at, last_seen_at, resolved_at, ticket_id FROM level_alerts_seen ORDER BY first_seen_at DESC, alert_id").map_err(e)?;
        let v = st.query_map([], seen_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// The recorded alerts without a ticket for one Level device, still active.
    pub fn level_alerts_for_device(&self, device_id: &str) -> R<Vec<LevelSeenAlert>> {
        let mut st = self.conn.prepare("SELECT alert_id, device_id, severity, name, first_seen_at, last_seen_at, resolved_at, ticket_id FROM level_alerts_seen WHERE device_id=?1 AND ticket_id IS NULL AND resolved_at IS NULL ORDER BY first_seen_at DESC").map_err(e)?;
        let v = st.query_map([device_id], seen_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// Alerts recorded without a ticket that Level no longer lists as active are closed in the
    /// record. Returns how many.
    pub fn level_close_recorded_except(&mut self, active: &[String], now: Ts) -> R<usize> {
        let open: Vec<String> = {
            let mut st = self.conn.prepare("SELECT alert_id FROM level_alerts_seen WHERE ticket_id IS NULL AND resolved_at IS NULL").map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<String>, _>>().map_err(e)?;
            v
        };
        let mut n = 0;
        for id in open.iter().filter(|id| !active.contains(id)) {
            self.conn.execute("UPDATE level_alerts_seen SET resolved_at=?2 WHERE alert_id=?1", params![id, now]).map_err(e)?;
            n += 1;
        }
        Ok(n)
    }

    /// Level says the alert is resolved: a note on its ticket and, when `resolve` and the ticket
    /// is still active, Resolved. Once: an alert already resolved (or never ticketed) does nothing.
    pub fn level_resolve_alert(&mut self, a: &LevelAlert, resolve: bool, now: Ts) -> R<bool> {
        let Some(known) = self.level_alert(&a.id)? else { return Ok(false) };
        if known.resolved_at.is_some() {
            return Ok(false);
        }
        let t = self.ticket(known.ticket_id)?;
        let resolving = resolve && !matches!(t.status, Status::Resolved | Status::Closed);
        self.add_note(t.id, None, &level_resolved_note(a, resolving), true, now)?;
        if resolving {
            self.move_status(t.id, Status::Resolved, None, now)?;
        }
        self.conn.execute("UPDATE level_alerts SET resolved_at=?2 WHERE alert_id=?1", params![a.id, now]).map_err(e)?;
        Ok(true)
    }

    /// Whether a webhook event was taken before (its id is stable across Level's retries).
    pub fn level_webhook_seen(&self, event_id: &str) -> R<bool> {
        self.conn.query_row("SELECT EXISTS (SELECT 1 FROM level_webhook_events WHERE event_id=?1)", [event_id], |r| r.get(0)).map_err(e)
    }

    pub fn level_webhook_record(&mut self, event_id: &str, event_type: &str, outcome: &str, now: Ts) -> R<()> {
        self.conn
            .execute("INSERT INTO level_webhook_events(event_id, event_type, received_at, outcome) VALUES (?1,?2,?3,?4)", params![event_id, event_type, now, outcome])
            .map_err(|x| if x.to_string().contains("UNIQUE") { "That webhook event was taken already.".to_string() } else { e(x) })?;
        Ok(())
    }

    /// How many webhook events were taken (for tests and the settings screen).
    pub fn level_webhook_count(&self) -> R<i64> {
        self.conn.query_row("SELECT COUNT(*) FROM level_webhook_events", [], |r| r.get(0)).map_err(e)
    }
}
