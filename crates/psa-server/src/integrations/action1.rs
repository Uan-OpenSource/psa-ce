//! Action1 (#25) on the server: OAuth 2.0 client credentials against the region's own host (the
//! token kept in memory here, renewed a minute before it runs out or when Action1 refuses it),
//! `ResultPage` paging by `next_page`, the check the schedule runs (every hour by default), the
//! commands behind Settings > Action1, and the client page's Patch panel. Read-only: nothing is
//! sent to Action1 but the token request and GETs. The client secret never leaves the server.

use super::*;
use super::level::{http_agent, json_answer, ApiError};
use psa_store::{Action1Endpoint, Action1Update, Action1Vuln};

/// A token: (for which base and client id, the token, valid until).
pub(crate) type Action1Token = Option<(String, String, Instant)>;

pub(crate) struct Action1Api<'a> {
    srv: &'a Server,
    base: String,
    client_id: String,
    secret: String,
    agent: ureq::Agent,
}

fn num(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(0)
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

impl Action1Api<'_> {
    fn key(&self) -> String {
        format!("{}|{}", self.base, self.client_id)
    }

    /// A token for this base and client id: the one kept while it has over a minute left, else
    /// a new one from `<base>/oauth2/token`.
    fn token(&self, fresh: bool) -> Result<String, ApiError> {
        if !fresh {
            if let Some((k, t, until)) = lk(&self.srv.action1_token).as_ref() {
                if *k == self.key() && *until > Instant::now() + Duration::from_secs(60) {
                    return Ok(t.clone());
                }
            }
        }
        let url = format!("{}/oauth2/token", self.base);
        let r = self.agent.post(&url).send_form([("client_id", self.client_id.as_str()), ("client_secret", self.secret.as_str())]);
        let v = match json_answer("Action1", &self.base, r) {
            Err(ApiError { status: Some(400 | 401), sentence }) => {
                return Err(ApiError {
                    status: Some(401),
                    sentence: format!("Action1 refused the client id or secret ({}). Check them in Settings > Action1, and that the region is the account's own.", sentence.split('(').nth(1).and_then(|x| x.split(')').next()).unwrap_or("refused")),
                })
            }
            other => other?,
        };
        let tok = v["access_token"].as_str().filter(|t| !t.is_empty()).ok_or(ApiError { status: None, sentence: "Action1 answered the sign-in without a token.".into() })?.to_string();
        let life = num(&v["expires_in"]).clamp(60, 24 * 3600) as u64;
        *lk(&self.srv.action1_token) = Some((self.key(), tok.clone(), Instant::now() + Duration::from_secs(life)));
        Ok(tok)
    }

    fn get_url(&self, url: &str) -> Result<Value, ApiError> {
        let call = |tok: &str| self.agent.get(url).header("Authorization", &format!("Bearer {tok}")).header("Accept", "application/json").call();
        match json_answer("Action1", &self.base, call(&self.token(false)?)) {
            // The token was refused (run out early, revoked): one new one, one more try.
            Err(ApiError { status: Some(401), .. }) => json_answer("Action1", &self.base, call(&self.token(true)?)),
            r => r,
        }
    }

    /// Every item of a list, following `next_page` (never to another host).
    fn list(&self, path: &str) -> Result<Vec<Value>, ApiError> {
        let mut url = format!("{}{path}", self.base);
        let mut out = vec![];
        for _ in 0..400 {
            let v = self.get_url(&url)?;
            out.extend(v["items"].as_array().cloned().unwrap_or_default());
            let next = v["next_page"].as_str().unwrap_or("").trim().to_string();
            if next.is_empty() {
                return Ok(out);
            }
            if !next.starts_with(&self.base) {
                return Err(ApiError { status: None, sentence: format!("Action1 pointed the next page at another address ({next}); the PSA stopped there.") });
            }
            url = next;
        }
        Err(ApiError { status: None, sentence: "Action1 kept saying there was another page after 400 pages, so the PSA stopped reading.".into() })
    }
}

fn endpoint_of(v: &Value) -> Action1Endpoint {
    let s = |k: &str| text(&v[k]);
    Action1Endpoint {
        id: s("id"),
        name: if s("name").is_empty() { s("device_name") } else { s("name") },
        serial: s("serial"),
        os: s("OS"),
        status: s("status"),
        last_seen: s("last_seen"),
        missing_critical: num(&v["missing_critical_updates"]),
        missing_other: num(&v["missing_other_updates"]),
    }
}

fn update_of(v: &Value) -> Action1Update {
    let first = |ks: &[&str]| ks.iter().map(|k| text(&v[*k])).find(|x| !x.is_empty()).unwrap_or_default();
    Action1Update { name: first(&["name", "package_name", "title"]), version: first(&["version", "kb"]), severity: first(&["security_severity", "severity"]), released: first(&["release_date"]) }
}

fn vuln_of(v: &Value) -> Action1Vuln {
    let software = match &v["software"] {
        Value::Array(a) => a.iter().map(|x| if x.is_string() { text(x) } else { text(&x["name"]) }).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "),
        other => text(other),
    };
    let endpoints = match &v["endpoints"] {
        Value::Array(a) => a.len() as i64,
        _ => num(&v["endpoints_count"]),
    };
    Action1Vuln { cve: if text(&v["cve_id"]).is_empty() { text(&v["id"]) } else { text(&v["cve_id"]) }, score: text(&v["cvss_score"]), software, endpoints, status: text(&v["remediation_status"]) }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl Server {
    fn action1_api(&self) -> R<Action1Api<'_>> {
        let d = lk(&self.desk);
        let (s, _, _) = d.action1_settings()?;
        let secret = d.action1_secret()?;
        if s.client_id.is_empty() || secret.is_empty() {
            return Err("Action1 is not set up: add the API credential's client id and secret in Settings > Action1.".into());
        }
        Ok(Action1Api { srv: self, base: s.region.base_url(&s.custom_url), client_id: s.client_id, secret, agent: http_agent() })
    }


    /// One check of Action1, recorded with its time and outcome. Never two at once.
    pub fn action1_poll(&self, now: Ts) -> R<String> {
        if self.action1_busy.swap(true, Ordering::SeqCst) {
            return Err("Action1 is being checked right now; look again in a moment.".into());
        }
        let before = self.changes();
        let r = self.action1_poll_inner(now);
        let _ = lk(&self.desk).action1_record_try(&r, now);
        self.action1_busy.store(false, Ordering::SeqCst);
        if self.changes() != before {
            self.publish("action1");
        }
        r
    }

    fn action1_poll_inner(&self, now: Ts) -> R<String> {
        let api = self.action1_api()?;
        let e = |x: ApiError| x.sentence;
        let orgs: Vec<(String, String)> = api.list("/organizations").map_err(e)?.iter().map(|o| (text(&o["id"]), text(&o["name"]))).filter(|o| !o.0.is_empty()).collect();
        lk(&self.desk).action1_orgs_seen(&orgs)?;
        let mapped: Vec<(String, Id)> = lk(&self.desk).action1_orgs()?.into_iter().filter_map(|o| o.client_id.map(|c| (o.id, c))).filter(|o| orgs.iter().any(|x| x.0 == o.0)).collect();
        let (mut endpoints, mut added, mut critical, mut vulns) = (0, 0, 0, 0);
        for (org, client) in &mapped {
            let eps: Vec<Action1Endpoint> = api.list(&format!("/endpoints/managed/{org}?fields=%2A")).map_err(e)?.iter().map(endpoint_of).filter(|x| !x.id.is_empty()).collect();
            endpoints += eps.len();
            added += lk(&self.desk).action1_endpoints_seen(org, *client, &eps, now)?;
            for ep in &eps {
                let ups: Vec<Action1Update> = if ep.missing_critical > 0 { api.list(&format!("/endpoints/managed/{org}/{}/missing-updates", ep.id)).map_err(e)?.iter().map(update_of).collect() } else { vec![] };
                critical += ups.iter().filter(|u| action1_is_critical(&u.severity)).count();
                lk(&self.desk).action1_updates_seen(&ep.id, &ups)?;
            }
            let vs: Vec<Action1Vuln> = api.list(&format!("/vulnerabilities/{org}")).map_err(e)?.iter().map(vuln_of).filter(|v| !v.cve.is_empty()).collect();
            vulns += vs.iter().filter(|v| action1_vuln_open(&v.status)).count();
            lk(&self.desk).action1_vulns_seen(org, &vs, now)?;
        }
        let mut s = format!("{} ({} given to clients)", plural(orgs.len(), "organization", "organizations"), mapped.len());
        s.push_str(&format!("; {} ({}); {} missing; {}.", plural(endpoints, "endpoint", "endpoints"), plural(added, "new asset", "new assets"), plural(critical, "critical update", "critical updates"), plural(vulns, "open vulnerability", "open vulnerabilities")));
        Ok(s)
    }
}

// ------------------------------------------------------------ commands

#[derive(Serialize)]
pub(crate) struct Action1OrgView {
    id: String,
    name: String,
    client_id: Option<Id>,
    endpoints: i64,
    checked: String,
}

#[derive(Serialize)]
pub(crate) struct Action1View {
    settings: Action1Settings,
    secret_set: bool,
    status: String,
    failing: bool,
    orgs: Vec<Action1OrgView>,
    clients: Vec<ClientPick>,
    regions: Vec<Choice<Action1Region>>,
}

pub(crate) fn action1_settings(s: &Ctx) -> R<Action1View> {
    let t = now();
    let d = s.desk()?;
    let (settings, secret_set, st) = d.action1_settings()?;
    let orgs = d
        .action1_orgs()?
        .into_iter()
        .map(|o| Action1OrgView { id: o.id, name: o.name, client_id: o.client_id, endpoints: o.endpoints, checked: o.checked_at.map(|x| short_local(x, t)).unwrap_or_default() })
        .collect();
    let clients = d.list_clients("")?.into_iter().map(|c| ClientPick { id: c.id, name: c.name }).collect();
    Ok(Action1View {
        status: st.sentence(&|x| short_local(x, t)),
        failing: !st.last_error.is_empty(),
        settings,
        secret_set,
        orgs,
        clients,
        regions: Action1Region::ALL.iter().map(|r| Choice { key: *r, label: r.label() }).collect(),
    })
}

/// `client_secret`: None keeps the one kept, "" clears it. A changed credential drops the token.
pub(crate) fn save_action1_settings(s: &Ctx, settings: Action1Settings, client_secret: Option<String>) -> R<()> {
    s.srv.action1_save(&settings, client_secret.as_deref())
}

impl Server {
    pub(crate) fn action1_save(&self, settings: &Action1Settings, client_secret: Option<&str>) -> R<()> {
        lk(&self.desk).set_action1_settings(settings, client_secret)?;
        *lk(&self.action1_token) = None;
        Ok(())
    }

    pub(crate) fn action1_test_run(&self) -> R<String> {
        let api = self.action1_api()?;
        api.token(true).map_err(|x| x.sentence)?;
        let n = api.list("/organizations").map_err(|x| x.sentence)?.len();
        Ok(format!("Connected to Action1: the credential works and sees {}.", plural(n, "organization", "organizations")))
    }

    /// What a check would find (#70): the organizations and which have no client yet.
    pub(crate) fn action1_dry_run(&self) -> R<String> {
        let api = self.action1_api()?;
        let orgs = api.list("/organizations").map_err(|x| x.sentence)?;
        let known: std::collections::BTreeMap<String, Option<Id>> = lk(&self.desk).action1_orgs()?.into_iter().map(|o| (o.id, o.client_id)).collect();
        let ids: Vec<String> = orgs.iter().filter_map(|o| o["id"].as_str().map(String::from)).collect();
        let new = ids.iter().filter(|i| !known.contains_key(*i)).count();
        let mapped = ids.iter().filter(|i| known.get(*i).is_some_and(|c| c.is_some())).count();
        Ok(format!("Dry run, nothing changed: Action1 has {} ({new} new here, {mapped} with a client); a check reads the endpoints of those with a client.", plural(ids.len(), "organization", "organizations")))
    }
}

pub(crate) fn action1_test(s: &Ctx) -> R<String> {
    s.srv.integration_run(&super::adapters::Action1, RunKind::Test, now(), s.me()?)
}

pub(crate) fn set_action1_org_client(s: &Ctx, org_id: String, client_id: Option<Id>) -> R<()> {
    s.desk()?.set_action1_org_client(&org_id, client_id)
}

pub(crate) fn action1_check_now(s: &Ctx) -> R<String> {
    s.srv.integration_run(&super::adapters::Action1, RunKind::Check, now(), s.me()?)
}

#[derive(Serialize)]
pub(crate) struct PatchUpdateView {
    endpoint: String,
    asset_id: Id,
    update: String,
    version: String,
    severity: String,
    released: String,
}

#[derive(Serialize)]
pub(crate) struct PatchVulnView {
    cve: String,
    score: String,
    software: String,
    endpoints: i64,
}

/// The client page's Patch panel (#25).
#[derive(Serialize)]
pub(crate) struct PatchView {
    /// The client has an Action1 organization.
    linked: bool,
    endpoints: i64,
    /// "Checked Dec 14 20:01", or "Not checked yet".
    checked: String,
    critical: Vec<PatchUpdateView>,
    /// Endpoints missing other (not critical) updates.
    other_missing: i64,
    vulns: Vec<PatchVulnView>,
    /// The last check failed: why, with the last success.
    problem: Option<String>,
}

pub(crate) fn client_patch(s: &Ctx, client_id: Id) -> R<PatchView> {
    let t = now();
    let d = s.desk()?;
    let p = d.client_patch(client_id)?;
    let (_, _, st) = d.action1_settings()?;
    Ok(PatchView {
        linked: p.linked,
        endpoints: p.endpoints,
        checked: p.checked_at.map(|x| format!("Checked {}", short_local(x, t))).unwrap_or_else(|| "Not checked yet".into()),
        critical: p
            .critical
            .into_iter()
            .map(|(endpoint, asset_id, u)| PatchUpdateView { endpoint, asset_id, update: u.name, version: u.version, severity: u.severity, released: u.released })
            .collect(),
        other_missing: p.other_missing,
        vulns: p.vulns.into_iter().map(|v| PatchVulnView { cve: v.cve, score: v.score, software: v.software, endpoints: v.endpoints }).collect(),
        problem: (p.linked && !st.last_error.is_empty()).then(|| st.sentence(&|x| short_local(x, t))),
    })
}
