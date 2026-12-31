//! Action1 (#25). Layout 42: Action1's settings (the client secret stays in this file on the
//! server), its organizations with the client each is given to, the managed endpoints last seen
//! (each tied to one asset of that client), the missing updates of each endpoint and the open
//! vulnerabilities of each organization as Action1 last reported them (replaced at every check:
//! they are Action1's current picture, not PSA history), and the new "Patch status: view"
//! permission (Manager and Technician on upgrade). Rules: `psa_core::action1`.

use crate::charges::grant_new;
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout42(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE action1_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  region TEXT NOT NULL DEFAULT 'us' CHECK (region IN ('us','eu','au','custom')),
  custom_url TEXT NOT NULL DEFAULT '',
  client_id TEXT NOT NULL DEFAULT '',
  client_secret TEXT NOT NULL DEFAULT '',
  poll_minutes INTEGER NOT NULL DEFAULT 60 CHECK (poll_minutes BETWEEN 5 AND 1440),
  last_try_at INTEGER,
  last_success_at INTEGER,
  last_error TEXT NOT NULL DEFAULT '',
  last_summary TEXT NOT NULL DEFAULT ''
);
INSERT INTO action1_settings(id) VALUES (1);
CREATE TABLE action1_orgs (
  org_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  client_id INTEGER REFERENCES clients(id),
  checked_at INTEGER
);
CREATE TABLE action1_endpoints (
  endpoint_id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES action1_orgs(org_id),
  asset_id INTEGER NOT NULL REFERENCES assets(id),
  name TEXT NOT NULL,
  serial TEXT NOT NULL DEFAULT '',
  os TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT '',
  last_seen TEXT NOT NULL DEFAULT '',
  missing_critical INTEGER NOT NULL DEFAULT 0,
  missing_other INTEGER NOT NULL DEFAULT 0,
  checked_at INTEGER NOT NULL
);
CREATE INDEX action1_endpoints_org ON action1_endpoints(org_id);
CREATE TABLE action1_missing_updates (
  endpoint_id TEXT NOT NULL REFERENCES action1_endpoints(endpoint_id),
  name TEXT NOT NULL,
  version TEXT NOT NULL DEFAULT '',
  severity TEXT NOT NULL DEFAULT '',
  released TEXT NOT NULL DEFAULT ''
);
CREATE INDEX action1_missing_endpoint ON action1_missing_updates(endpoint_id);
CREATE TABLE action1_vulnerabilities (
  org_id TEXT NOT NULL REFERENCES action1_orgs(org_id),
  cve TEXT NOT NULL,
  score TEXT NOT NULL DEFAULT '',
  software TEXT NOT NULL DEFAULT '',
  endpoints INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT ''
);
CREATE INDEX action1_vulnerabilities_org ON action1_vulnerabilities(org_id);
"#,
    )?;
    grant_new(tx, &[(2, Area::Patch, &[Verb::View]), (3, Area::Patch, &[Verb::View])])
}

/// An Action1 organization as Settings > Action1 lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Action1OrgRow {
    pub id: String,
    pub name: String,
    pub client_id: Option<Id>,
    pub endpoints: i64,
    pub checked_at: Option<Ts>,
}

/// One endpoint as Action1 reported it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Action1Endpoint {
    pub id: String,
    pub name: String,
    pub serial: String,
    pub os: String,
    pub status: String,
    pub last_seen: String,
    pub missing_critical: i64,
    pub missing_other: i64,
}

/// One missing update of one endpoint.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Action1Update {
    pub name: String,
    pub version: String,
    pub severity: String,
    pub released: String,
}

/// One vulnerability of an organization.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Action1Vuln {
    pub cve: String,
    pub score: String,
    pub software: String,
    pub endpoints: i64,
    pub status: String,
}

/// What the Patch panel shows for one client.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClientPatch {
    /// The client has an Action1 organization.
    pub linked: bool,
    pub endpoints: i64,
    /// When Action1 was last read for this client's organizations (the oldest of them).
    pub checked_at: Option<Ts>,
    /// (endpoint, asset id, update) for missing critical updates, worst endpoints first.
    pub critical: Vec<(String, Id, Action1Update)>,
    /// Endpoints missing other updates (not critical), counted.
    pub other_missing: i64,
    pub vulns: Vec<Action1Vuln>,
}

impl Desk {
    pub fn action1_settings(&self) -> R<(Action1Settings, bool, IntegrationStatus)> {
        self.conn
            .query_row("SELECT * FROM action1_settings WHERE id=1", [], |r| {
                Ok((
                    Action1Settings {
                        region: Action1Region::from_key(&r.get::<_, String>("region")?).unwrap_or_default(),
                        custom_url: r.get("custom_url")?,
                        client_id: r.get("client_id")?,
                        poll_minutes: r.get("poll_minutes")?,
                    },
                    !r.get::<_, String>("client_secret")?.is_empty(),
                    IntegrationStatus { last_try_at: r.get("last_try_at")?, last_success_at: r.get("last_success_at")?, last_error: r.get("last_error")?, last_summary: r.get("last_summary")? },
                ))
            })
            .map_err(e)
    }

    /// For the server's own use only.
    pub fn action1_secret(&self) -> R<String> {
        self.conn.query_row("SELECT client_secret FROM action1_settings WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    /// `secret`: None keeps the one kept, Some("") clears it.
    pub fn set_action1_settings(&mut self, s: &Action1Settings, secret: Option<&str>) -> R<()> {
        let s = validate_action1_settings(s)?;
        let sec = match secret {
            Some(x) => x.trim().to_string(),
            None => self.action1_secret()?,
        };
        if sec.chars().any(|c| c.is_whitespace() || c.is_control()) || sec.len() > 512 {
            return Err("That does not look like an Action1 client secret (no spaces; copy it again from Action1).".into());
        }
        let (old, _, _) = self.action1_settings()?;
        self.conn
            .execute(
                "UPDATE action1_settings SET region=?1, custom_url=?2, client_id=?3, client_secret=?4, poll_minutes=?5 WHERE id=1",
                params![s.region.key(), s.custom_url, s.client_id, sec, s.poll_minutes],
            )
            .map_err(e)?;
        if secret.is_some() || old.client_id != s.client_id || old.region != s.region || old.custom_url != s.custom_url {
            self.conn.execute("UPDATE action1_settings SET last_try_at=NULL, last_error='', last_summary='' WHERE id=1", []).map_err(e)?;
        }
        Ok(())
    }

    pub fn action1_record_try(&mut self, outcome: &Result<String, String>, now: Ts) -> R<()> {
        match outcome {
            Ok(summary) => self.conn.execute("UPDATE action1_settings SET last_try_at=?1, last_success_at=?1, last_error='', last_summary=?2 WHERE id=1", params![now, summary]),
            Err(why) => self.conn.execute("UPDATE action1_settings SET last_try_at=?1, last_error=?2 WHERE id=1", params![now, why]),
        }
        .map_err(e)?;
        Ok(())
    }

    /// Organizations as Action1 lists them; each one's client is kept.
    pub fn action1_orgs_seen(&mut self, orgs: &[(String, String)]) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        for (id, name) in orgs {
            tx.execute("INSERT INTO action1_orgs(org_id, name) VALUES (?1,?2) ON CONFLICT(org_id) DO UPDATE SET name=excluded.name", params![id, name.trim()]).map_err(e)?;
        }
        tx.commit().map_err(e)
    }

    pub fn action1_orgs(&self) -> R<Vec<Action1OrgRow>> {
        let mut st = self
            .conn
            .prepare("SELECT o.org_id, o.name, o.client_id, (SELECT COUNT(*) FROM action1_endpoints x WHERE x.org_id=o.org_id), o.checked_at FROM action1_orgs o ORDER BY o.name COLLATE NOCASE, o.org_id")
            .map_err(e)?;
        let v = st
            .query_map([], |r| Ok(Action1OrgRow { id: r.get(0)?, name: r.get(1)?, client_id: r.get(2)?, endpoints: r.get(3)?, checked_at: r.get(4)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    pub fn set_action1_org_client(&mut self, org: &str, client: Option<Id>) -> R<()> {
        if let Some(c) = client {
            self.client(c)?;
        }
        if self.conn.execute("UPDATE action1_orgs SET client_id=?2 WHERE org_id=?1", params![org, client]).map_err(e)? == 0 {
            return Err("That Action1 organization is not known yet. Check Action1 again first.".into());
        }
        Ok(())
    }

    /// The asset an endpoint is: the one it was tied to before (if still that client's), else the
    /// client's asset with the same serial, else with the same hostname (Level's devices first,
    /// then any), else a new asset from Action1. Returns (asset, added).
    fn action1_asset_for(&mut self, client: Id, ep: &Action1Endpoint, now: Ts) -> R<(Id, bool)> {
        let before: Option<Id> = self
            .conn
            .query_row("SELECT x.asset_id FROM action1_endpoints x JOIN assets a ON a.id=x.asset_id WHERE x.endpoint_id=?1 AND a.client_id=?2", params![ep.id, client], |r| r.get(0))
            .optional()
            .map_err(e)?;
        let seen = parse_seen(&ep.last_seen);
        let mark_seen = |d: &Desk, a: Id| -> R<()> {
            // A check-in through Action1 counts for the asset whoever made it (#67).
            d.conn.execute("UPDATE assets SET last_seen_at = MAX(COALESCE(last_seen_at, ?2), ?2) WHERE id=?1 AND ?2 IS NOT NULL", params![a, seen]).map_err(e)?;
            Ok(())
        };
        if let Some(a) = before {
            mark_seen(self, a)?;
            return Ok((a, false));
        }
        let mut st = self.conn.prepare("SELECT id, serial, name, COALESCE(external_source,'') FROM assets WHERE client_id=?1 AND retired=0").map_err(e)?;
        let all: Vec<(Id, String, String, String)> = st.query_map([client], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        drop(st);
        let level: Vec<(Id, String, String)> = all.iter().filter(|a| a.3 == LEVEL_SOURCE).map(|a| (a.0, a.1.clone(), a.2.clone())).collect();
        let any: Vec<(Id, String, String)> = all.iter().map(|a| (a.0, a.1.clone(), a.2.clone())).collect();
        if let Some(a) = action1_match_asset(&ep.serial, &ep.name, &level).or_else(|| action1_match_asset(&ep.serial, &ep.name, &any)) {
            mark_seen(self, a)?;
            return Ok((a, false));
        }
        self.import_asset(ACTION1_SOURCE, &ep.id, client, &ep.os, &ep.name, &ep.serial, seen, now)
    }

    /// One organization's endpoints as Action1 reports them now. Returns the endpoints' assets
    /// and how many assets were added.
    pub fn action1_endpoints_seen(&mut self, org: &str, client: Id, eps: &[Action1Endpoint], now: Ts) -> R<usize> {
        let mut added = 0;
        let mut ids = vec![];
        for ep in eps {
            let (asset, new) = self.action1_asset_for(client, ep, now)?;
            added += new as usize;
            ids.push(ep.id.clone());
            self.conn
                .execute(
                    "INSERT INTO action1_endpoints(endpoint_id, org_id, asset_id, name, serial, os, status, last_seen, missing_critical, missing_other, checked_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
                     ON CONFLICT(endpoint_id) DO UPDATE SET org_id=excluded.org_id, asset_id=excluded.asset_id, name=excluded.name, serial=excluded.serial, os=excluded.os, status=excluded.status,
                       last_seen=excluded.last_seen, missing_critical=excluded.missing_critical, missing_other=excluded.missing_other, checked_at=excluded.checked_at",
                    params![ep.id, org, asset, ep.name, ep.serial, ep.os, ep.status, ep.last_seen, ep.missing_critical, ep.missing_other, now],
                )
                .map_err(e)?;
        }
        // Endpoints Action1 no longer lists for this organization: gone from the panel.
        let gone: Vec<String> = {
            let mut st = self.conn.prepare("SELECT endpoint_id FROM action1_endpoints WHERE org_id=?1").map_err(e)?;
            let all = st.query_map([org], |r| r.get::<_, String>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            all.into_iter().filter(|x| !ids.contains(x)).collect()
        };
        for g in gone {
            self.conn.execute("DELETE FROM action1_missing_updates WHERE endpoint_id=?1", [&g]).map_err(e)?;
            self.conn.execute("DELETE FROM action1_endpoints WHERE endpoint_id=?1", [&g]).map_err(e)?;
        }
        Ok(added)
    }

    /// An endpoint's missing updates as Action1 reports them now.
    pub fn action1_updates_seen(&mut self, endpoint: &str, updates: &[Action1Update]) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("DELETE FROM action1_missing_updates WHERE endpoint_id=?1", [endpoint]).map_err(e)?;
        for u in updates {
            tx.execute("INSERT INTO action1_missing_updates(endpoint_id, name, version, severity, released) VALUES (?1,?2,?3,?4,?5)", params![endpoint, u.name, u.version, u.severity, u.released]).map_err(e)?;
        }
        tx.commit().map_err(e)
    }

    /// An organization's vulnerabilities as Action1 reports them now; the organization is checked.
    pub fn action1_vulns_seen(&mut self, org: &str, vulns: &[Action1Vuln], now: Ts) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("DELETE FROM action1_vulnerabilities WHERE org_id=?1", [org]).map_err(e)?;
        for v in vulns {
            tx.execute("INSERT INTO action1_vulnerabilities(org_id, cve, score, software, endpoints, status) VALUES (?1,?2,?3,?4,?5,?6)", params![org, v.cve, v.score, v.software, v.endpoints, v.status]).map_err(e)?;
        }
        tx.execute("UPDATE action1_orgs SET checked_at=?2 WHERE org_id=?1", params![org, now]).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// The Patch panel: the client's Action1 organizations' endpoints, missing critical updates
    /// and open vulnerabilities, with when they were last checked.
    pub fn client_patch(&self, client: Id) -> R<ClientPatch> {
        let orgs: Vec<(String, Option<Ts>)> = {
            let mut st = self.conn.prepare("SELECT org_id, checked_at FROM action1_orgs WHERE client_id=?1").map_err(e)?;
            let v = st.query_map([client], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        if orgs.is_empty() {
            return Ok(ClientPatch::default());
        }
        let checked_at = if orgs.iter().any(|o| o.1.is_none()) { None } else { orgs.iter().filter_map(|o| o.1).min() };
        let mut p = ClientPatch { linked: true, checked_at, ..Default::default() };
        for (org, _) in &orgs {
            p.endpoints += self.conn.query_row("SELECT COUNT(*) FROM action1_endpoints WHERE org_id=?1", [org], |r| r.get::<_, i64>(0)).map_err(e)?;
            p.other_missing += self.conn.query_row("SELECT COUNT(*) FROM action1_endpoints WHERE org_id=?1 AND missing_other > 0", [org], |r| r.get::<_, i64>(0)).map_err(e)?;
            let mut st = self
                .conn
                .prepare(
                    "SELECT x.name, x.asset_id, u.name, u.version, u.severity, u.released FROM action1_missing_updates u JOIN action1_endpoints x ON x.endpoint_id=u.endpoint_id
                     WHERE x.org_id=?1 ORDER BY x.missing_critical DESC, x.name COLLATE NOCASE, u.name",
                )
                .map_err(e)?;
            let rows = st
                .query_map([org], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Id>(1)?, Action1Update { name: r.get(2)?, version: r.get(3)?, severity: r.get(4)?, released: r.get(5)? })))
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
            p.critical.extend(rows.into_iter().filter(|x| action1_is_critical(&x.2.severity)));
            let mut st = self.conn.prepare("SELECT cve, score, software, endpoints, status FROM action1_vulnerabilities WHERE org_id=?1").map_err(e)?;
            let vs = st
                .query_map([org], |r| Ok(Action1Vuln { cve: r.get(0)?, score: r.get(1)?, software: r.get(2)?, endpoints: r.get(3)?, status: r.get(4)? }))
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
            p.vulns.extend(vs.into_iter().filter(|v| action1_vuln_open(&v.status)));
        }
        p.vulns.sort_by(|a, b| cvss_rank(&b.score).cmp(&cvss_rank(&a.score)).then(a.cve.cmp(&b.cve)));
        Ok(p)
    }
}
